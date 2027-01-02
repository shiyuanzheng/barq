//! Regular system, browser, installer, and opt-in developer cache scanner.
use super::{
    cutoff_time, file_ext, insert_top_preview, is_access_denied, is_reparse, modified_secs,
    probe_deletable, reset_scan_cancel, scan_cancelled, CleanCat, DeleteProbe, FileEntry,
    ProgressReporter, ScanProgress, PREVIEW_LIMIT,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

const BROWSER_CACHE_SUBDIRS: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    r"Service Worker\CacheStorage",
];

const INSTALLER_EXTS: &[&str] = &["exe", "msi", "msix", "appx"];

fn clean_dir_legacy(dir: &Path, older_than_days: u64) -> (u64, u64) {
    let mut freed = 0u64;
    let mut count = 0u64;
    let cut = cutoff_time(older_than_days);
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return (0, 0),
    };
    for e in entries.flatten() {
        let p = e.path();
        let meta = match e.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if is_reparse(&meta) {
            continue;
        }
        let modified = meta.modified().unwrap_or_else(|_| SystemTime::now());
        if modified > cut {
            continue;
        }
        if meta.is_dir() {
            let (f, c) = clean_dir_legacy(&p, older_than_days);
            freed += f;
            count += c;
            let _ = fs::remove_dir(&p);
        } else {
            let len = meta.len();
            if fs::remove_file(&p).is_ok() {
                freed += len;
                count += 1;
            }
        }
    }
    (freed, count)
}

/// Exact legacy CLI behavior (`barq.exe clean [days]`).
pub fn run_legacy_cli(days: u64) -> (u64, u64) {
    let mut total = (0u64, 0u64);
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(t) = std::env::var("TEMP") {
        dirs.push(Path::new(&t).to_path_buf());
    }
    dirs.push(Path::new(r"C:\Windows\Temp").to_path_buf());
    for d in dirs {
        let (f, c) = clean_dir_legacy(&d, days);
        total.0 += f;
        total.1 += c;
    }
    total
}

/// Walk a subdirectory, pre-filtering files currently locked or access-denied
/// so browser caches and active temp folders only advertise genuinely cleanable files.
fn dir_size(
    dir: &Path,
    reporter: &mut ProgressReporter,
    preview: &mut Vec<FileEntry>,
    deletable_files: &mut Vec<PathBuf>,
) -> (u64, u64, u64, bool) {
    let mut bytes = 0u64;
    let mut count = 0u64;
    let mut skipped = 0u64;
    let mut denied = false;
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(err) => {
            if is_access_denied(&err) {
                denied = true;
            }
            skipped += 1;
            return (0, 0, skipped, denied);
        }
    };
    for e in entries.flatten() {
        if scan_cancelled() {
            break;
        }
        let Ok(meta) = e.metadata() else {
            skipped += 1;
            continue;
        };
        if is_reparse(&meta) {
            continue;
        }
        let p = e.path();
        if meta.is_dir() {
            let (b, c, s, d) = dir_size(&p, reporter, preview, deletable_files);
            bytes += b;
            count += c;
            skipped += s;
            denied |= d;
        } else {
            match probe_deletable(&p) {
                DeleteProbe::InUse => {
                    skipped += 1;
                    continue;
                }
                DeleteProbe::AccessDenied => {
                    denied = true;
                    skipped += 1;
                    continue;
                }
                DeleteProbe::Deletable | DeleteProbe::Other => {}
            }
            let len = meta.len();
            bytes += len;
            count += 1;
            reporter.tick(len, dir);
            deletable_files.push(p.clone());
            insert_top_preview(
                preview,
                FileEntry {
                    ext: file_ext(&p),
                    path: p,
                    bytes: len,
                    modified: modified_secs(&meta),
                    is_dir: false,
                },
                PREVIEW_LIMIT,
            );
        }
    }
    (bytes, count, skipped, denied)
}

pub(crate) fn scan_dir_entries(
    dir: &Path,
    min_age_days: Option<u64>,
    reporter: &mut ProgressReporter,
    cat: &mut CleanCat,
) {
    let cut = min_age_days.map(cutoff_time);
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(err) => {
            if is_access_denied(&err) {
                cat.needs_admin = true;
            } else if err.kind() != std::io::ErrorKind::NotFound {
                cat.skipped += 1;
            }
            return;
        }
    };
    for e in entries.flatten() {
        if scan_cancelled() {
            return;
        }
        let p = e.path();
        let meta = match e.metadata() {
            Ok(m) => m,
            Err(err) => {
                if is_access_denied(&err) {
                    cat.needs_admin = true;
                }
                cat.skipped += 1;
                continue;
            }
        };
        if is_reparse(&meta) {
            continue;
        }
        if let Some(c) = cut {
            let modified = meta.modified().unwrap_or_else(|_| SystemTime::now());
            if modified > c {
                cat.skipped += 1;
                continue;
            }
        }
        if meta.is_dir() {
            let mut dir_files = Vec::new();
            let (b, c, s, denied) = dir_size(&p, reporter, &mut cat.preview, &mut dir_files);
            if denied {
                cat.needs_admin = true;
            }
            cat.skipped += s;
            if b == 0 && c == 0 {
                continue;
            }
            cat.bytes += b;
            cat.count += c;
            // If any file inside the directory is locked/denied (common in running
            // browser caches), queue only the unlocked leaf files instead of the
            // parent folder so recycling succeeds cleanly.
            if s > 0 {
                cat.paths.extend(dir_files);
            } else {
                cat.paths.push(p);
            }
        } else {
            match probe_deletable(&p) {
                DeleteProbe::InUse => {
                    cat.skipped += 1;
                    continue;
                }
                DeleteProbe::AccessDenied => {
                    cat.needs_admin = true;
                    cat.skipped += 1;
                    continue;
                }
                DeleteProbe::Deletable | DeleteProbe::Other => {}
            }
            let len = meta.len();
            reporter.tick(len, dir);
            insert_top_preview(
                &mut cat.preview,
                FileEntry {
                    ext: file_ext(&p),
                    path: p.clone(),
                    bytes: len,
                    modified: modified_secs(&meta),
                    is_dir: false,
                },
                PREVIEW_LIMIT,
            );
            cat.bytes += len;
            cat.count += 1;
            cat.paths.push(p);
        }
    }
}

pub(crate) fn scan_browser_user_data(
    user_data_dir: &Path,
    reporter: &mut ProgressReporter,
    cat: &mut CleanCat,
) {
    let entries = match fs::read_dir(user_data_dir) {
        Ok(e) => e,
        Err(err) => {
            if is_access_denied(&err) {
                cat.needs_admin = true;
            }
            return;
        }
    };
    for e in entries.flatten() {
        if scan_cancelled() {
            return;
        }
        let Ok(meta) = e.metadata() else { continue };
        if is_reparse(&meta) || !meta.is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        let is_profile = name == "default" || name.starts_with("profile ");
        if !is_profile {
            continue;
        }
        let profile_dir = e.path();
        for sub in BROWSER_CACHE_SUBDIRS {
            if scan_cancelled() {
                return;
            }
            let target = profile_dir.join(sub);
            if target.is_dir() {
                scan_dir_entries(&target, None, reporter, cat);
            }
        }
    }
}

pub(crate) fn scan_thumbcache_dir(
    dir: &Path,
    reporter: &mut ProgressReporter,
    cat: &mut CleanCat,
) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(err) => {
            if is_access_denied(&err) {
                cat.needs_admin = true;
            }
            return;
        }
    };
    for e in entries.flatten() {
        if scan_cancelled() {
            return;
        }
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.starts_with("thumbcache_") || !name.ends_with(".db") {
            continue;
        }
        let Ok(meta) = e.metadata() else {
            cat.skipped += 1;
            continue;
        };
        if is_reparse(&meta) || meta.is_dir() {
            continue;
        }
        let p = e.path();
        match probe_deletable(&p) {
            DeleteProbe::InUse => {
                cat.skipped += 1;
                continue;
            }
            DeleteProbe::AccessDenied => {
                cat.needs_admin = true;
                cat.skipped += 1;
                continue;
            }
            DeleteProbe::Deletable | DeleteProbe::Other => {}
        }
        let len = meta.len();
        reporter.tick(len, dir);
        cat.bytes += len;
        cat.count += 1;
        cat.paths.push(p.clone());
        insert_top_preview(
            &mut cat.preview,
            FileEntry {
                ext: file_ext(&p),
                path: p,
                bytes: len,
                modified: modified_secs(&meta),
                is_dir: false,
            },
            PREVIEW_LIMIT,
        );
    }
}

pub(crate) fn scan_installers_dir(
    dir: &Path,
    reporter: &mut ProgressReporter,
    cat: &mut CleanCat,
) {
    scan_installers_depth(dir, 0, reporter, cat);
}

fn scan_installers_depth(
    dir: &Path,
    depth: u32,
    reporter: &mut ProgressReporter,
    cat: &mut CleanCat,
) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(err) => {
            if is_access_denied(&err) {
                cat.needs_admin = true;
            }
            return;
        }
    };
    for e in entries.flatten() {
        if scan_cancelled() {
            return;
        }
        let Ok(meta) = e.metadata() else {
            cat.skipped += 1;
            continue;
        };
        if is_reparse(&meta) {
            continue;
        }
        let p = e.path();
        if meta.is_dir() {
            if depth == 0 {
                scan_installers_depth(&p, 1, reporter, cat);
            }
            continue;
        }
        let ext = file_ext(&p);
        if !INSTALLER_EXTS.contains(&ext.as_str()) {
            continue;
        }
        let len = meta.len();
        reporter.tick(len, dir);
        cat.bytes += len;
        cat.count += 1;
        cat.paths.push(p.clone());
        insert_top_preview(
            &mut cat.preview,
            FileEntry {
                path: p,
                bytes: len,
                modified: modified_secs(&meta),
                is_dir: false,
                ext,
            },
            PREVIEW_LIMIT,
        );
    }
}

fn empty_cat(id: &'static str, name: &'static str, group: &'static str, opt_in: bool) -> CleanCat {
    CleanCat {
        id,
        name,
        group,
        bytes: 0,
        count: 0,
        paths: Vec::new(),
        preview: Vec::new(),
        skipped: 0,
        needs_admin: false,
        opt_in,
    }
}

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from)
}

/// Full regular cleanup scan. Returns `None` if cancelled mid-scan.
pub fn scan(
    days: u64,
    include_dev: bool,
    progress: Arc<Mutex<ScanProgress>>,
) -> Option<Vec<CleanCat>> {
    reset_scan_cancel();
    let mut reporter = ProgressReporter::new(progress, "常规清理");
    let local_app = env_path("LOCALAPPDATA");
    let app_data = env_path("APPDATA");
    let user_profile = env_path("USERPROFILE");

    let mut cats = Vec::new();

    // 1. user_temp
    let mut c = empty_cat("user_temp", "用户临时文件", "系统临时", false);
    reporter.set_phase(c.name);
    if let Some(temp) = env_path("TEMP") {
        scan_dir_entries(&temp, Some(days), &mut reporter, &mut c);
    }
    if scan_cancelled() { return None; }
    cats.push(c);

    // 2. sys_temp
    let mut c = empty_cat("sys_temp", "系统临时文件", "系统临时", false);
    reporter.set_phase(c.name);
    scan_dir_entries(Path::new(r"C:\Windows\Temp"), Some(days), &mut reporter, &mut c);
    if scan_cancelled() { return None; }
    cats.push(c);

    // 3. wu_cache
    let mut c = empty_cat("wu_cache", "Windows 更新缓存", "系统临时", false);
    reporter.set_phase(c.name);
    scan_dir_entries(
        Path::new(r"C:\Windows\SoftwareDistribution\Download"),
        Some(days),
        &mut reporter,
        &mut c,
    );
    if scan_cancelled() { return None; }
    cats.push(c);

    // 4. browser_cache
    let mut c = empty_cat("browser_cache", "浏览器缓存", "浏览器", false);
    reporter.set_phase(c.name);
    if let Some(ref la) = local_app {
        for rel in [
            r"Microsoft\Edge\User Data",
            r"Google\Chrome\User Data",
            r"BraveSoftware\Brave-Browser\User Data",
        ] {
            if scan_cancelled() { return None; }
            scan_browser_user_data(&la.join(rel), &mut reporter, &mut c);
        }
    }
    if scan_cancelled() { return None; }
    cats.push(c);

    // 5. crash_dumps
    let mut c = empty_cat("crash_dumps", "崩溃转储与错误报告", "系统缓存", false);
    reporter.set_phase(c.name);
    if let Some(ref la) = local_app {
        scan_dir_entries(&la.join("CrashDumps"), None, &mut reporter, &mut c);
        scan_dir_entries(&la.join(r"Microsoft\Windows\WER"), None, &mut reporter, &mut c);
    }
    scan_dir_entries(Path::new(r"C:\Windows\Minidump"), None, &mut reporter, &mut c);
    scan_dir_entries(Path::new(r"C:\ProgramData\Microsoft\Windows\WER"), None, &mut reporter, &mut c);
    if scan_cancelled() { return None; }
    cats.push(c);

    // 6. thumbcache
    let mut c = empty_cat("thumbcache", "缩略图缓存", "系统缓存", false);
    reporter.set_phase(c.name);
    if let Some(ref la) = local_app {
        scan_thumbcache_dir(&la.join(r"Microsoft\Windows\Explorer"), &mut reporter, &mut c);
    }
    if scan_cancelled() { return None; }
    cats.push(c);

    // 7. delivery_opt
    let mut c = empty_cat("delivery_opt", "传输优化缓存", "系统缓存", false);
    reporter.set_phase(c.name);
    scan_dir_entries(
        Path::new(r"C:\Windows\ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache"),
        None,
        &mut reporter,
        &mut c,
    );
    if scan_cancelled() { return None; }
    cats.push(c);

    // 8. old_installers
    let mut c = empty_cat("old_installers", "Downloads 旧安装包", "安装包", false);
    reporter.set_phase(c.name);
    if let Some(ref up) = user_profile {
        scan_installers_dir(&up.join("Downloads"), &mut reporter, &mut c);
    }
    if scan_cancelled() { return None; }
    cats.push(c);

    // 9. Opt-in developer caches
    if include_dev {
        let mut c = empty_cat("dev_npm", "npm 缓存", "开发缓存", true);
        reporter.set_phase(c.name);
        if let Some(ref la) = local_app {
            scan_dir_entries(&la.join("npm-cache"), None, &mut reporter, &mut c);
        }
        if let Some(ref ad) = app_data {
            scan_dir_entries(&ad.join("npm-cache"), None, &mut reporter, &mut c);
        }
        if scan_cancelled() { return None; }
        cats.push(c);

        let mut c = empty_cat("dev_pip", "pip 缓存", "开发缓存", true);
        reporter.set_phase(c.name);
        if let Some(ref la) = local_app {
            scan_dir_entries(&la.join(r"pip\Cache"), None, &mut reporter, &mut c);
        }
        if scan_cancelled() { return None; }
        cats.push(c);

        let mut c = empty_cat("dev_cargo", "Cargo 注册表缓存", "开发缓存", true);
        reporter.set_phase(c.name);
        if let Some(ref up) = user_profile {
            scan_dir_entries(&up.join(r".cargo\registry\cache"), None, &mut reporter, &mut c);
            scan_dir_entries(&up.join(r".cargo\git\db"), None, &mut reporter, &mut c);
        }
        if scan_cancelled() { return None; }
        cats.push(c);

        let mut c = empty_cat("dev_nuget", "NuGet 包缓存", "开发缓存", true);
        reporter.set_phase(c.name);
        if let Some(ref up) = user_profile {
            scan_dir_entries(&up.join(r".nuget\packages"), None, &mut reporter, &mut c);
        }
        if scan_cancelled() { return None; }
        cats.push(c);
    }

    reporter.flush();
    Some(cats)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "barq_regular_test_{tag}_{}_{}",
            std::process::id(),
            super::super::now_secs()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn installers_filters_extensions_and_depth() {
        let root = mk_temp("installers");
        fs::write(root.join("setup.exe"), vec![1u8; 100]).unwrap();
        fs::write(root.join("patch.MSI"), vec![1u8; 200]).unwrap();
        fs::write(root.join("app.msix"), vec![1u8; 50]).unwrap();
        fs::write(root.join("pkg.appx"), vec![1u8; 60]).unwrap();
        fs::write(root.join("readme.txt"), vec![1u8; 500]).unwrap();
        fs::write(root.join("doc.pdf"), vec![1u8; 500]).unwrap();
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub").join("nested.exe"), vec![1u8; 80]).unwrap();
        fs::create_dir_all(root.join("sub").join("deep")).unwrap();
        fs::write(root.join("sub").join("deep").join("too_deep.exe"), vec![1u8; 90]).unwrap();

        let shared = Arc::new(Mutex::new(ScanProgress::default()));
        let mut reporter = ProgressReporter::new(shared, "test");
        let mut cat = empty_cat("old_installers", "Downloads 旧安装包", "安装包", false);
        scan_installers_dir(&root, &mut reporter, &mut cat);

        assert_eq!(cat.count, 5);
        assert_eq!(cat.bytes, 100 + 200 + 50 + 60 + 80);
        let names: Vec<String> = cat
            .paths
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_ascii_lowercase())
            .collect();
        assert!(!names.contains(&"readme.txt".to_string()));
        assert!(!names.contains(&"doc.pdf".to_string()));
        assert!(!names.contains(&"too_deep.exe".to_string()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn browser_cache_never_touches_sensitive_files() {
        let root = mk_temp("browser");
        let prof = root.join("Default");
        fs::create_dir_all(prof.join("Cache")).unwrap();
        fs::create_dir_all(prof.join("Code Cache")).unwrap();
        fs::create_dir_all(prof.join("GPUCache")).unwrap();
        fs::create_dir_all(prof.join(r"Service Worker\CacheStorage")).unwrap();
        fs::create_dir_all(prof.join("Local Storage")).unwrap();

        fs::write(prof.join("Cache").join("c1"), vec![1u8; 100]).unwrap();
        fs::write(prof.join("Code Cache").join("c2"), vec![1u8; 200]).unwrap();
        fs::write(prof.join("GPUCache").join("c3"), vec![1u8; 50]).unwrap();
        fs::write(prof.join(r"Service Worker\CacheStorage").join("c4"), vec![1u8; 75]).unwrap();

        fs::write(prof.join("Cookies"), vec![1u8; 1000]).unwrap();
        fs::write(prof.join("Login Data"), vec![1u8; 1000]).unwrap();
        fs::write(prof.join("Bookmarks"), vec![1u8; 1000]).unwrap();
        fs::write(prof.join("History"), vec![1u8; 1000]).unwrap();
        fs::write(prof.join("Local Storage").join("ls"), vec![1u8; 1000]).unwrap();

        let prof2 = root.join("Profile 1");
        fs::create_dir_all(prof2.join("Cache")).unwrap();
        fs::write(prof2.join("Cache").join("p2"), vec![1u8; 40]).unwrap();

        let shared = Arc::new(Mutex::new(ScanProgress::default()));
        let mut reporter = ProgressReporter::new(shared, "test");
        let mut cat = empty_cat("browser_cache", "浏览器缓存", "浏览器", false);
        scan_browser_user_data(&root, &mut reporter, &mut cat);

        assert_eq!(cat.count, 5);
        assert_eq!(cat.bytes, 100 + 200 + 50 + 75 + 40);
        for p in &cat.paths {
            let s = p.to_string_lossy().to_ascii_lowercase();
            assert!(!s.contains("cookies"));
            assert!(!s.contains("login data"));
            assert!(!s.contains("bookmarks"));
            assert!(!s.contains("history"));
            assert!(!s.contains("local storage"));
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn opt_in_dev_caches_excluded_by_default() {
        let shared = Arc::new(Mutex::new(ScanProgress::default()));
        let cats = scan(3650, false, shared).unwrap();
        assert!(!cats.iter().any(|c| c.opt_in));
        assert!(!cats.iter().any(|c| c.id.starts_with("dev_")));
    }
}
