//! Safe cleanup engine:
//! - CLI `clean [days]`: legacy permanent delete (skips in-use / fresh files).
//! - GUI: `regular`, `social`, and `large` scanners build inventories;
//!   `recycle()` sends selected paths strictly to the Recycle Bin
//!   (`SHFileOperationW` + `FOF_ALLOWUNDO`).
use std::fs;
use std::io::ErrorKind;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub mod large;
pub mod regular;
pub mod social;

static SCAN_CANCEL: AtomicBool = AtomicBool::new(false);

pub fn cancel_scan() {
    SCAN_CANCEL.store(true, Ordering::Relaxed);
}

pub fn reset_scan_cancel() {
    SCAN_CANCEL.store(false, Ordering::Relaxed);
}

pub fn scan_cancelled() -> bool {
    SCAN_CANCEL.load(Ordering::Relaxed)
}

pub(crate) const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
pub(crate) const PREVIEW_LIMIT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskUsage {
    pub letter: char,
    pub root: PathBuf,
    pub total: u64,
    pub free: u64,
}

pub fn disks() -> Vec<DiskUsage> {
    crate::ffi::fixed_drives()
        .into_iter()
        .map(|(letter, root, total, free)| DiskUsage {
            letter,
            root,
            total,
            free,
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: u64,
    pub is_dir: bool,
    pub ext: String,
}

#[derive(Clone, Debug)]
pub struct CleanCat {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub bytes: u64,
    pub count: u64,
    pub paths: Vec<PathBuf>,
    pub preview: Vec<FileEntry>,
    pub skipped: u64,
    pub needs_admin: bool,
    pub opt_in: bool,
}

#[derive(Clone, Default, Debug)]
pub struct ScanProgress {
    pub scanned_files: u64,
    pub scanned_bytes: u64,
    pub current_dir: String,
    pub phase: &'static str,
}

pub struct ProgressReporter {
    shared: Arc<Mutex<ScanProgress>>,
    files: u64,
    bytes: u64,
    phase: &'static str,
    current_dir: String,
    last_emit: Instant,
}

impl ProgressReporter {
    pub fn new(shared: Arc<Mutex<ScanProgress>>, phase: &'static str) -> Self {
        Self {
            shared,
            files: 0,
            bytes: 0,
            phase,
            current_dir: String::new(),
            last_emit: Instant::now(),
        }
    }

    pub fn set_phase(&mut self, phase: &'static str) {
        self.phase = phase;
        self.flush();
    }

    pub fn tick(&mut self, bytes: u64, dir: &Path) {
        self.files = self.files.saturating_add(1);
        self.bytes = self.bytes.saturating_add(bytes);
        if self.last_emit.elapsed() >= Duration::from_millis(120) || self.files % 250 == 0 {
            self.current_dir = dir.to_string_lossy().into_owned();
            self.flush();
        }
    }

    pub fn flush(&mut self) {
        if let Ok(mut g) = self.shared.lock() {
            g.scanned_files = self.files;
            g.scanned_bytes = self.bytes;
            g.phase = self.phase;
            if !self.current_dir.is_empty() {
                g.current_dir.clone_from(&self.current_dir);
            }
        }
        self.last_emit = Instant::now();
        crate::tray::wake_ui();
    }
}

/// Legacy CLI entrypoint (`barq.exe clean [days]`).
pub fn run(days: u64) -> (u64, u64) {
    regular::run_legacy_cli(days)
}

/// GUI regular cleanup scan. Returns `None` if cancelled mid-scan.
pub fn scan_regular(
    days: u64,
    include_dev: bool,
    progress: Arc<Mutex<ScanProgress>>,
) -> Option<Vec<CleanCat>> {
    regular::scan(days, include_dev, progress)
}

pub fn load_custom_dirs(key: &str) -> Vec<PathBuf> {
    let Some(raw) = crate::settings::get(key) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for part in raw.split('|') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = PathBuf::from(trimmed);
        let k = normalize_key(&p);
        if !k.is_empty() && seen.insert(k) {
            out.push(p);
        }
    }
    out
}

pub fn save_custom_dirs(key: &str, dirs: &[PathBuf]) {
    let mut seen = std::collections::HashSet::new();
    let mut parts = Vec::new();
    for p in dirs {
        let s = p.to_string_lossy().trim().to_string();
        if s.is_empty() {
            continue;
        }
        let k = normalize_key(Path::new(&s));
        if !k.is_empty() && seen.insert(k) {
            parts.push(s);
        }
    }
    crate::settings::set(key, &parts.join("|"));
}

#[repr(C)]
#[allow(non_snake_case)]
struct SHFILEOPSTRUCTW {
    hwnd: *mut std::ffi::c_void,
    wFunc: u32,
    pFrom: *const u16,
    pTo: *const u16,
    fFlags: u16,
    fAnyOperationsAborted: i32,
    hNameMappings: *mut std::ffi::c_void,
    lpszProgressTitle: *const u16,
}

#[link(name = "shell32")]
extern "system" {
    fn SHFileOperationW(op: *mut SHFILEOPSTRUCTW) -> i32;
}

const FO_DELETE: u32 = 3;
const FOF_ALLOWUNDO: u16 = 0x40;
const FOF_NOCONFIRMATION: u16 = 0x10;
const FOF_NOERRORUI: u16 = 0x400;
const FOF_SILENT: u16 = 0x4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeleteProbe {
    Deletable,
    InUse,
    AccessDenied,
    Other,
}

/// Fast Win32 probe checking whether a file/dir can be opened with DELETE
/// access right now without modifying it. Filters out active locks (Explorer
/// thumbcache, running browser cache DBs, open logs) before scan/recycle.
pub(crate) fn probe_deletable(path: &Path) -> DeleteProbe {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
    }
    const DELETE_ACCESS: u32 = 0x0001_0000;
    const SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    let w = crate::ffi::wide(&path.to_string_lossy());
    unsafe {
        let h = crate::ffi::CreateFileW(
            w.as_ptr(),
            DELETE_ACCESS,
            SHARE_ALL,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        );
        if h != crate::ffi::INVALID_HANDLE_VALUE && !h.is_null() {
            crate::ffi::CloseHandle(h);
            return DeleteProbe::Deletable;
        }
        match GetLastError() {
            2 | 3 => DeleteProbe::Deletable,
            32 | 33 => DeleteProbe::InUse,
            5 => DeleteProbe::AccessDenied,
            _ => DeleteProbe::Other,
        }
    }
}

/// Compute total byte size of a file or directory (skipping reparse points).
pub fn path_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if is_reparse(&meta) {
        return 0;
    }
    if !meta.is_dir() {
        return meta.len();
    }
    let mut total = 0u64;
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    for e in entries.flatten() {
        total = total.saturating_add(path_size(&e.path()));
    }
    total
}

/// Detailed outcome of a Recycle Bin operation, separating active file locks
/// from real permission/system failures and tracking exact freed bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecycleReport {
    pub ok_count: u64,
    pub ok_bytes: u64,
    pub skipped_in_use: u64,
    pub failed_access: u64,
    pub failed_other: u64,
    pub failed_samples: Vec<String>,
}

impl RecycleReport {
    pub fn total_failed(&self) -> u64 {
        self.skipped_in_use + self.failed_access + self.failed_other
    }

    fn record_failure(&mut self, path: &Path, probe: DeleteProbe) {
        let reason = match probe {
            DeleteProbe::InUse => {
                self.skipped_in_use += 1;
                "占用中"
            }
            DeleteProbe::AccessDenied => {
                self.failed_access += 1;
                "权限不足"
            }
            DeleteProbe::Deletable | DeleteProbe::Other => {
                self.failed_other += 1;
                "移入失败"
            }
        };
        if self.failed_samples.len() < 5 {
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            self.failed_samples.push(format!("{name} ({reason})"));
        }
    }
}

fn sh_recycle_batch(paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    let mut buf: Vec<u16> = Vec::new();
    for p in paths {
        let s = p.to_string_lossy();
        let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
        buf.extend(s.encode_utf16());
        buf.push(0);
    }
    buf.push(0);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = buf.as_ptr();
    op.fFlags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT;
    let _ = unsafe { SHFileOperationW(&mut op) };
}

fn collect_leaf_files(dir: &Path, out: &mut Vec<(PathBuf, u64)>, subdirs: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if is_reparse(&meta) {
            continue;
        }
        if meta.is_dir() {
            collect_leaf_files(&p, out, subdirs);
            subdirs.push(p);
        } else {
            out.push((p, meta.len()));
        }
    }
}

/// When recycling an entire directory fails (e.g. a few locked files inside a
/// browser cache folder), recycle every unlocked leaf file inside it and prune
/// empty subdirectories so 95%+ of the cache is still cleanly recovered.
fn recycle_dir_children_best_effort(dir: &Path, report: &mut RecycleReport) {
    let mut files = Vec::new();
    let mut subdirs = Vec::new();
    collect_leaf_files(dir, &mut files, &mut subdirs);
    if files.is_empty() {
        if fs::remove_dir(dir).is_ok() {
            report.ok_count += 1;
        } else {
            report.record_failure(dir, probe_deletable(dir));
        }
        return;
    }
    for chunk in files.chunks(64) {
        let batch_paths: Vec<PathBuf> = chunk.iter().map(|(p, _)| p.clone()).collect();
        sh_recycle_batch(&batch_paths);
        for (p, sz) in chunk {
            if !p.exists() {
                report.ok_count += 1;
                report.ok_bytes = report.ok_bytes.saturating_add(*sz);
            } else {
                // SHFileOperationW aborts the rest of a batch upon hitting a locked item;
                // retry individually so unlocked siblings are still recycled.
                sh_recycle_batch(std::slice::from_ref(p));
                if !p.exists() {
                    report.ok_count += 1;
                    report.ok_bytes = report.ok_bytes.saturating_add(*sz);
                } else {
                    report.record_failure(p, probe_deletable(p));
                }
            }
        }
    }
    for sd in subdirs {
        let _ = fs::remove_dir(&sd);
    }
    let _ = fs::remove_dir(dir);
}

/// Send paths to the Recycle Bin with automatic single-item fallback (avoiding
/// `SHFileOperationW`'s batch-abort on the first locked file) and best-effort
/// leaf-file fallback for partially locked directories.
pub fn recycle_detailed(paths: &[PathBuf]) -> RecycleReport {
    let deduped = dedupe_parent_child(paths);
    let sized: Vec<(PathBuf, u64)> = deduped.into_iter().map(|p| { let sz = path_size(&p); (p, sz) }).collect();
    let mut report = RecycleReport::default();
    for chunk in sized.chunks(64) {
        let batch_paths: Vec<PathBuf> = chunk.iter().map(|(p, _)| p.clone()).collect();
        sh_recycle_batch(&batch_paths);
        let mut remaining: Vec<&(PathBuf, u64)> = Vec::new();
        for item in chunk {
            if !item.0.exists() {
                report.ok_count += 1;
                report.ok_bytes = report.ok_bytes.saturating_add(item.1);
            } else {
                remaining.push(item);
            }
        }
        for (p, sz) in remaining {
            sh_recycle_batch(std::slice::from_ref(p));
            if !p.exists() {
                report.ok_count += 1;
                report.ok_bytes = report.ok_bytes.saturating_add(*sz);
            } else if p.is_dir() {
                recycle_dir_children_best_effort(p, &mut report);
            } else {
                report.record_failure(p, probe_deletable(p));
            }
        }
    }
    report
}

/// Send paths to the Recycle Bin in chunks. Returns `(recycled_count, failed_count)`.
pub fn recycle(paths: &[PathBuf]) -> (u64, u64) {
    let rep = recycle_detailed(paths);
    (rep.ok_count, rep.total_failed())
}

pub fn fmt_size(bytes: u64) -> String {
    const GB: f64 = 1_073_741_824.0;
    const MB: f64 = 1_048_576.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn local_tz_offset_secs() -> i64 {
    let mut tzi: crate::ffi::TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    let id = unsafe { crate::ffi::GetTimeZoneInformation(&mut tzi) };
    let bias_mins = match id {
        2 => tzi.Bias.saturating_add(tzi.DaylightBias),
        1 => tzi.Bias.saturating_add(tzi.StandardBias),
        0 => tzi.Bias,
        _ => return 0,
    };
    -(bias_mins as i64) * 60
}

/// Howard Hinnant's civil_from_days: converts days since 1970-01-01 to `(y, m, d)`.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32)
}

fn fmt_date_with_offset(unix_secs: u64, offset_secs: i64) -> String {
    if unix_secs == 0 {
        return "—".to_string();
    }
    let local = unix_secs as i64 + offset_secs;
    let days = local.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Format unix timestamp as local `YYYY-MM-DD`, or `"—"` when 0.
pub fn fmt_date(unix_secs: u64) -> String {
    if unix_secs == 0 {
        return "—".to_string();
    }
    fmt_date_with_offset(unix_secs, local_tz_offset_secs())
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn is_reparse(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

pub(crate) fn modified_secs(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn cutoff_time(days: u64) -> SystemTime {
    let secs = days.saturating_mul(86400).min(3650 * 86400);
    SystemTime::now()
        .checked_sub(Duration::from_secs(secs))
        .unwrap_or(UNIX_EPOCH)
}

pub(crate) fn normalize_key(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let s = s.replace('/', "\\");
    let s = s.trim_end_matches('\\');
    s.to_ascii_lowercase()
}

/// Deduplicate identical paths (case-insensitive) and drop descendants whose
/// normalized ancestor is already kept.
pub(crate) fn dedupe_parent_child(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut keyed: Vec<(String, PathBuf)> = paths
        .iter()
        .map(|p| (normalize_key(p), p.clone()))
        .filter(|(k, _)| !k.is_empty())
        .collect();
    keyed.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.0.cmp(&b.0)));

    let mut kept_keys: Vec<String> = Vec::new();
    let mut kept_paths: Vec<PathBuf> = Vec::new();
    for (key, path) in keyed {
        let covered = kept_keys.iter().any(|k| {
            key == *k
                || (key.starts_with(k.as_str())
                    && key.as_bytes().get(k.len()) == Some(&b'\\'))
        });
        if !covered {
            kept_keys.push(key);
            kept_paths.push(path);
        }
    }
    kept_paths
}

pub(crate) fn is_access_denied(err: &std::io::Error) -> bool {
    err.kind() == ErrorKind::PermissionDenied || err.raw_os_error() == Some(5)
}

pub(crate) fn file_ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Insert `entry` into `preview`, keeping up to `limit` largest entries sorted
/// descending by `bytes`.
pub(crate) fn insert_top_preview(preview: &mut Vec<FileEntry>, entry: FileEntry, limit: usize) {
    if limit == 0 {
        return;
    }
    if preview.len() >= limit && entry.bytes <= preview[limit - 1].bytes {
        return;
    }
    let pos = preview
        .binary_search_by(|e| entry.bytes.cmp(&e.bytes))
        .unwrap_or_else(|i| i);
    if pos < limit {
        preview.insert(pos, entry);
        if preview.len() > limit {
            preview.truncate(limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedupe_handles_dupes_parents_case_and_sibling_prefix() {
        let input = vec![
            PathBuf::from(r"C:\Foo\sub\a.txt"),
            PathBuf::from(r"c:\foo\"),
            PathBuf::from(r"C:\FOO"),
            PathBuf::from(r"C:\FooBar\b.txt"),
            PathBuf::from(r"\\?\C:\Foo\other"),
            PathBuf::from(r"C:/FooBar/c.txt"),
            PathBuf::from(r"C:\FooBar"),
        ];
        let out = dedupe_parent_child(&input);
        let keys: Vec<String> = out.iter().map(|p| normalize_key(p)).collect();
        assert_eq!(keys, vec![r"c:\foo", r"c:\foobar"]);
    }

    #[test]
    fn fmt_size_boundaries() {
        assert_eq!(fmt_size(0), "0 B");
        assert_eq!(fmt_size(512), "512 B");
        assert_eq!(fmt_size(1024), "1 KB");
        assert_eq!(fmt_size(1_048_576), "1.0 MB");
        assert_eq!(fmt_size(1_073_741_824), "1.00 GB");
    }

    #[test]
    fn probe_deletable_detects_in_use_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let p = std::env::temp_dir().join(format!("barq_probe_lock_{}.tmp", std::process::id()));
        fs::write(&p, b"hello").unwrap();
        assert_eq!(probe_deletable(&p), DeleteProbe::Deletable);
        let locked = fs::OpenOptions::new().read(true).share_mode(0).open(&p).unwrap();
        assert_eq!(probe_deletable(&p), DeleteProbe::InUse);
        drop(locked);
        assert_eq!(probe_deletable(&p), DeleteProbe::Deletable);
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn recycle_detailed_does_not_abort_siblings_on_locked_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("barq_recycle_batch_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f1 = dir.join("01_locked.tmp");
        let f2 = dir.join("02_free.tmp");
        let f3 = dir.join("03_free.tmp");
        fs::write(&f1, vec![1u8; 64]).unwrap();
        fs::write(&f2, vec![2u8; 128]).unwrap();
        fs::write(&f3, vec![3u8; 256]).unwrap();
        let guard = fs::OpenOptions::new().read(true).share_mode(0).open(&f1).unwrap();
        let rep = recycle_detailed(&[f1.clone(), f2.clone(), f3.clone()]);
        drop(guard);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(rep.ok_count, 2);
        assert_eq!(rep.ok_bytes, 128 + 256);
        assert_eq!(rep.skipped_in_use, 1);
        assert_eq!(rep.failed_access, 0);
        assert_eq!(rep.failed_other, 0);
    }

    #[test]
    fn fmt_date_zero_and_known_dates() {
        assert_eq!(fmt_date(0), "—");
        assert_eq!(fmt_date_with_offset(0, 0), "—");
        // 1970-01-01 00:00:00 UTC -> +08:00 is still 1970-01-01
        assert_eq!(fmt_date_with_offset(1, 0), "1970-01-01");
        // 2024-02-29 12:00:00 UTC (leap day)
        assert_eq!(fmt_date_with_offset(1_709_208_000, 0), "2024-02-29");
        // Timezone rollover: 2024-02-28 23:00:00 UTC + 8h -> 2024-02-29
        assert_eq!(fmt_date_with_offset(1_709_161_200, 8 * 3600), "2024-02-29");
    }
}
