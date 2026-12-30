//! Safe temp-file cleanup. Two paths:
//! - CLI `clean [days]`: legacy permanent delete (skips in-use / fresh files).
//! - GUI: scan() builds per-category inventories, recycle() sends the
//!   selected files to the Recycle Bin (SHFileOperationW + FOF_ALLOWUNDO).
//!   Nothing is deleted without an explicit selection.
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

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

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

fn clean_dir(dir: &Path, older_than_days: u64) -> (u64, u64) {
    let mut freed = 0u64; let mut count = 0u64;
    let secs = older_than_days.saturating_mul(86400).min(3650 * 86400);
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(secs);
    let entries = match fs::read_dir(dir) { Ok(e) => e, Err(_) => return (0, 0) };
    for e in entries.flatten() {
        let p = e.path();
        let meta = match e.metadata() { Ok(m) => m, Err(_) => continue };
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { continue; }
        let modified = meta.modified().unwrap_or(std::time::SystemTime::now());
        if modified > cutoff { continue; }
        if meta.is_dir() {
            let (f, c) = clean_dir(&p, older_than_days);
            freed += f; count += c;
            let _ = fs::remove_dir(&p);
        } else {
            let len = meta.len();
            if fs::remove_file(&p).is_ok() { freed += len; count += 1; }
        }
    }
    (freed, count)
}

pub fn run(days: u64) -> (u64, u64) {
    let mut total = (0u64, 0u64);
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(t) = std::env::var("TEMP") { dirs.push(Path::new(&t).to_path_buf()); }
    dirs.push(Path::new("C:\\Windows\\Temp").to_path_buf());
    for d in dirs {
        let (f, c) = clean_dir(&d, days);
        total.0 += f; total.1 += c;
    }
    total
}

// ---------------- GUI scan / recycle ----------------

#[derive(Clone)]
pub struct CleanCat {
    pub name: &'static str,
    pub bytes: u64,
    pub count: u64,
    /// Top-level entries eligible for recycling (files + whole old dirs).
    pub paths: Vec<PathBuf>,
    /// Entries skipped because unreadable / in use / too fresh.
    pub skipped: u64,
}

fn cutoff(days: u64) -> std::time::SystemTime {
    let secs = days.saturating_mul(86400).min(3650 * 86400);
    std::time::SystemTime::now() - std::time::Duration::from_secs(secs)
}

/// Recursive size of a directory (reparse points skipped).
fn dir_size(dir: &Path) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut count = 0u64;
    let entries = match fs::read_dir(dir) { Ok(e) => e, Err(_) => return (0, 0) };
    for e in entries.flatten() {
        if scan_cancelled() { break; }
        let Ok(meta) = e.metadata() else { continue };
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { continue; }
        if meta.is_dir() {
            let (b, c) = dir_size(&e.path());
            bytes += b; count += c;
        } else {
            bytes += meta.len(); count += 1;
        }
    }
    (bytes, count)
}

/// Scan one directory: top-level entries older than `days` become selectable
/// recycle candidates. Fresh or locked entries are counted as skipped.
fn scan_dir(dir: &Path, days: u64) -> (u64, u64, Vec<PathBuf>, u64) {
    let cut = cutoff(days);
    let mut bytes = 0u64;
    let mut count = 0u64;
    let mut paths = Vec::new();
    let mut skipped = 0u64;
    let entries = match fs::read_dir(dir) { Ok(e) => e, Err(_) => return (0, 0, paths, 1) };
    for e in entries.flatten() {
        if scan_cancelled() { break; }
        let p = e.path();
        let Ok(meta) = e.metadata() else { skipped += 1; continue };
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { continue; }
        let modified = meta.modified().unwrap_or(std::time::SystemTime::now());
        if modified > cut { skipped += 1; continue; }
        let (b, c) = if meta.is_dir() { dir_size(&p) } else { (meta.len(), 1) };
        if b == 0 && c == 0 { continue; }
        bytes += b; count += c;
        paths.push(p);
    }
    (bytes, count, paths, skipped)
}

/// Full GUI scan (background thread). Returns None if cancelled mid-scan.
pub fn scan(days: u64) -> Option<Vec<CleanCat>> {
    reset_scan_cancel();
    let mut cats = Vec::new();
    let dirs = [
        ("用户临时文件", std::env::var("TEMP").ok().map(PathBuf::from)),
        ("系统临时文件", Some(PathBuf::from("C:\\Windows\\Temp"))),
        ("更新缓存", Some(PathBuf::from("C:\\Windows\\SoftwareDistribution\\Download"))),
    ];
    for (name, dir) in dirs {
        if scan_cancelled() {
            return None;
        }
        let Some(dir) = dir else {
            cats.push(CleanCat { name, bytes: 0, count: 0, paths: Vec::new(), skipped: 0 });
            continue;
        };
        let (bytes, count, paths, skipped) = scan_dir(&dir, days);
        if scan_cancelled() {
            return None;
        }
        cats.push(CleanCat { name, bytes, count, paths, skipped });
    }
    Some(cats)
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

/// Send paths to the Recycle Bin in chunks (double-NUL multi-string has a
/// practical length limit). Returns (recycled_count, failed_count) verified
/// by re-checking existence — SHFileOperation can partially succeed.
pub fn recycle(paths: &[PathBuf]) -> (u64, u64) {
    let mut ok = 0u64;
    let mut fail = 0u64;
    for chunk in paths.chunks(128) {
        let mut buf: Vec<u16> = Vec::new();
        for p in chunk {
            let s = p.to_string_lossy();
            // \\?\ prefixes are not understood by SHFileOperation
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
        for p in chunk {
            if !p.exists() {
                ok += 1;
            } else {
                fail += 1;
            }
        }
    }
    (ok, fail)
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