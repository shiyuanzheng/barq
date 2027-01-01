//! WeChat (4.x & classic) and QQ / QQNT safe cache, media, and received-file scanner.
//! Database and config directories (`db_storage`, `nt_db`, `config`, `Backup`,
//! `BackupFiles`, `All Users`, and non-allowlisted `Msg` subtrees) are hard-skipped.
use super::{
    is_reparse, modified_secs, normalize_key, reset_scan_cancel, scan_cancelled, ProgressReporter,
    ScanProgress,
};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_ITEMS: usize = 50_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SocialApp {
    WeChat,
    Qq,
}

impl SocialApp {
    pub fn label(self) -> &'static str {
        match self {
            SocialApp::WeChat => "微信",
            SocialApp::Qq => "QQ",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocialRoot {
    pub app: SocialApp,
    pub path: PathBuf,
    pub custom: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum AgeFilter {
    #[default]
    All,
    Days90,
    Days180,
    Days365,
}

impl AgeFilter {
    pub fn matches(self, modified_secs: u64, now_secs: u64) -> bool {
        let days = match self {
            AgeFilter::All => return true,
            AgeFilter::Days90 => 90u64,
            AgeFilter::Days180 => 180,
            AgeFilter::Days365 => 365,
        };
        now_secs.saturating_sub(modified_secs) >= days * 86_400
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SocialKind {
    Cache,
    Image,
    Video,
    FileRecv,
}

impl SocialKind {
    pub fn label(self) -> &'static str {
        match self {
            SocialKind::Cache => "缓存",
            SocialKind::Image => "图片",
            SocialKind::Video => "视频",
            SocialKind::FileRecv => "文件",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SocialItem {
    pub app: &'static str,
    pub account: String,
    pub kind: SocialKind,
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: u64,
    pub is_dir: bool,
}

/// Parse a WeChat/QQ config line into a path, handling UTF-8 BOM and `MyDocument:`.
pub fn parse_config_root(raw: &str, documents: &Path) -> Option<PathBuf> {
    let s = raw.trim().trim_start_matches('\u{feff}').trim();
    if s.is_empty() || s.eq_ignore_ascii_case("null") {
        return None;
    }
    if let Some(rest) = s
        .strip_prefix("MyDocument:")
        .or_else(|| s.strip_prefix("mydocument:"))
    {
        let rest = rest.trim_start_matches(['\\', '/']);
        return Some(if rest.is_empty() {
            documents.to_path_buf()
        } else {
            documents.join(rest)
        });
    }
    Some(PathBuf::from(s))
}

fn push_unique_root(
    out: &mut Vec<SocialRoot>,
    seen: &mut HashSet<String>,
    app: SocialApp,
    path: PathBuf,
    custom: bool,
) {
    let k = normalize_key(&path);
    if !k.is_empty() && seen.insert(k) {
        out.push(SocialRoot { app, path, custom });
    }
}

fn is_always_protected_name(lower: &str) -> bool {
    matches!(
        lower,
        "db_storage" | "config" | "nt_db" | "backup" | "backupfiles" | "all users" | "all_users"
    )
}

pub fn is_protected_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    is_always_protected_name(&lower) || lower == "msg"
}

/// Check whether `path` falls under a protected subtree relative to `root`.
/// `msg` is protected UNLESS the immediate next component is allowlisted:
/// - WeChat 4.x: `msg\{attach, video, file}`
/// - Classic WeChat: `msg\filestorage\{cache, temp, image, video, file}`
pub fn is_protected_path(root: &Path, path: &Path) -> bool {
    let rel = match path.strip_prefix(root) {
        Ok(r) => r,
        Err(_) => path,
    };
    let parts: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    for (i, part) in parts.iter().enumerate() {
        if is_always_protected_name(part) {
            return true;
        }
        if part == "msg" {
            let Some(next) = parts.get(i + 1) else {
                return true;
            };
            if matches!(next.as_str(), "attach" | "video" | "file") {
                continue;
            }
            if next == "filestorage" {
                let Some(third) = parts.get(i + 2) else {
                    return true;
                };
                if matches!(
                    third.as_str(),
                    "cache" | "temp" | "image" | "video" | "file"
                ) {
                    continue;
                }
                return true;
            }
            return true;
        }
    }
    false
}

/// Discover WeChat 4.x, classic WeChat, and QQ/QQNT data roots, then merge `custom`.
pub fn discover_roots(custom: &[PathBuf]) -> Vec<SocialRoot> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    let app_data = std::env::var_os("APPDATA").map(PathBuf::from);
    let user_profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let documents = user_profile
        .as_ref()
        .map(|u| u.join("Documents"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public\Documents"));

    let mut wechat_parents: Vec<PathBuf> = Vec::new();

    // 1. WeChat 4.x (xwechat_files)
    if let Some(ref ad) = app_data {
        let cfg_dir = ad.join(r"Tencent\xwechat\config");
        if let Ok(entries) = fs::read_dir(cfg_dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("ini"))
                    != Some(true)
                {
                    continue;
                }
                let Ok(text) = fs::read_to_string(&p) else {
                    continue;
                };
                let Some(first) = text.lines().next() else {
                    continue;
                };
                let Some(parsed) = parse_config_root(first, &documents) else {
                    continue;
                };
                let candidate = if parsed
                    .file_name()
                    .map(|n| n.to_string_lossy().eq_ignore_ascii_case("xwechat_files"))
                    == Some(true)
                {
                    parsed
                } else {
                    parsed.join("xwechat_files")
                };
                if candidate.is_dir() {
                    if let Some(parent) = candidate.parent() {
                        wechat_parents.push(parent.to_path_buf());
                    }
                    push_unique_root(&mut out, &mut seen, SocialApp::WeChat, candidate, false);
                }
            }
        }
    }
    let fallback_xwechat = documents.join("xwechat_files");
    if fallback_xwechat.is_dir() {
        if let Some(parent) = fallback_xwechat.parent() {
            wechat_parents.push(parent.to_path_buf());
        }
        push_unique_root(&mut out, &mut seen, SocialApp::WeChat, fallback_xwechat, false);
    }

    // 2. Classic WeChat (WeChat Files)
    if let Some(ref ad) = app_data {
        let cfg = ad.join(r"Tencent\WeChat\All Users\config\3ebffe94.ini");
        if let Ok(text) = fs::read_to_string(cfg) {
            if let Some(first) = text.lines().next() {
                if let Some(parsed) = parse_config_root(first, &documents) {
                    let candidate = if parsed
                        .file_name()
                        .map(|n| n.to_string_lossy().eq_ignore_ascii_case("wechat files"))
                        == Some(true)
                    {
                        parsed
                    } else {
                        parsed.join("WeChat Files")
                    };
                    if candidate.is_dir() {
                        if let Some(parent) = candidate.parent() {
                            wechat_parents.push(parent.to_path_buf());
                        }
                        push_unique_root(&mut out, &mut seen, SocialApp::WeChat, candidate, false);
                    }
                }
            }
        }
    }
    let fallback_wechat = documents.join("WeChat Files");
    if fallback_wechat.is_dir() {
        if let Some(parent) = fallback_wechat.parent() {
            wechat_parents.push(parent.to_path_buf());
        }
        push_unique_root(&mut out, &mut seen, SocialApp::WeChat, fallback_wechat, false);
    }

    // 3. QQ / QQNT
    for parent in &wechat_parents {
        for name in ["QQ Files", "Tencent Files"] {
            let cand = parent.join(name);
            if cand.is_dir() {
                push_unique_root(&mut out, &mut seen, SocialApp::Qq, cand, false);
            }
        }
    }
    let fallback_qq = documents.join("Tencent Files");
    if fallback_qq.is_dir() {
        push_unique_root(&mut out, &mut seen, SocialApp::Qq, fallback_qq, false);
    }
    if let Some(ref ad) = app_data {
        let ini = ad.join(r"Tencent\QQ\UserDataInfo.ini");
        if let Ok(text) = fs::read_to_string(ini) {
            for line in text.lines() {
                let line = line.trim().trim_start_matches('\u{feff}');
                if let Some((k, v)) = line.split_once('=') {
                    if k.trim().eq_ignore_ascii_case("UserDataSavePath") {
                        if let Some(p) = parse_config_root(v, &documents) {
                            if p.is_dir() {
                                push_unique_root(&mut out, &mut seen, SocialApp::Qq, p, false);
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. Custom roots (auto-discovered wins on duplicates)
    for p in custom {
        let lower = p.to_string_lossy().to_ascii_lowercase();
        let app = if lower.contains("qq") || lower.contains("tencent files") {
            SocialApp::Qq
        } else {
            SocialApp::WeChat
        };
        push_unique_root(&mut out, &mut seen, app, p.clone(), true);
    }

    out
}

fn dir_size_quick(dir: &Path, reporter: &mut ProgressReporter) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut max_mod = 0u64;
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return (0, 0),
    };
    for e in entries.flatten() {
        if scan_cancelled() {
            break;
        }
        let Ok(meta) = e.metadata() else { continue };
        if is_reparse(&meta) {
            continue;
        }
        if meta.is_dir() {
            let (b, m) = dir_size_quick(&e.path(), reporter);
            bytes += b;
            max_mod = max_mod.max(m);
        } else {
            let len = meta.len();
            bytes += len;
            max_mod = max_mod.max(modified_secs(&meta));
            reporter.tick(len, dir);
        }
    }
    (bytes, max_mod)
}

fn push_item(
    out: &mut Vec<SocialItem>,
    root: &Path,
    app: &'static str,
    account: &str,
    kind: SocialKind,
    path: PathBuf,
    bytes: u64,
    modified: u64,
    is_dir: bool,
) {
    if bytes == 0 || is_protected_path(root, &path) {
        return;
    }
    out.push(SocialItem {
        app,
        account: account.to_string(),
        kind,
        path,
        bytes,
        modified,
        is_dir,
    });
}

/// Collect immediate child dirs (with recursive size) and immediate files.
fn collect_shallow_entries(
    dir: &Path,
    root: &Path,
    app: &'static str,
    account: &str,
    kind: SocialKind,
    reporter: &mut ProgressReporter,
    out: &mut Vec<SocialItem>,
) {
    if !dir.is_dir() || is_protected_path(root, dir) {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for e in entries.flatten() {
        if scan_cancelled() {
            return;
        }
        let Ok(meta) = e.metadata() else { continue };
        if is_reparse(&meta) {
            continue;
        }
        let p = e.path();
        if is_protected_path(root, &p) {
            continue;
        }
        if meta.is_dir() {
            let (b, m) = dir_size_quick(&p, reporter);
            let modified = if m > 0 { m } else { modified_secs(&meta) };
            push_item(out, root, app, account, kind, p, b, modified, true);
        } else {
            let len = meta.len();
            reporter.tick(len, dir);
            push_item(out, root, app, account, kind, p, len, modified_secs(&meta), false);
        }
    }
}

/// Collect concrete files recursively under an allowlisted media/file directory.
fn collect_files_recursive(
    dir: &Path,
    root: &Path,
    app: &'static str,
    account: &str,
    kind: SocialKind,
    reporter: &mut ProgressReporter,
    out: &mut Vec<SocialItem>,
) {
    if !dir.is_dir() || is_protected_path(root, dir) {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for e in entries.flatten() {
        if scan_cancelled() {
            return;
        }
        let Ok(meta) = e.metadata() else { continue };
        if is_reparse(&meta) {
            continue;
        }
        let p = e.path();
        if is_protected_path(root, &p) {
            continue;
        }
        if meta.is_dir() {
            collect_files_recursive(&p, root, app, account, kind, reporter, out);
        } else {
            let len = meta.len();
            reporter.tick(len, dir);
            push_item(out, root, app, account, kind, p, len, modified_secs(&meta), false);
        }
    }
}

fn scan_wechat_account(
    acc_dir: &Path,
    root: &Path,
    account: &str,
    reporter: &mut ProgressReporter,
    out: &mut Vec<SocialItem>,
) {
    let app = SocialApp::WeChat.label();
    // WeChat 4.x layout
    for sub in ["cache", "temp", "apm_record"] {
        collect_shallow_entries(&acc_dir.join(sub), root, app, account, SocialKind::Cache, reporter, out);
        if scan_cancelled() { return; }
    }
    for (sub, kind) in [
        (r"msg\attach", SocialKind::Image),
        (r"msg\video", SocialKind::Video),
        (r"msg\file", SocialKind::FileRecv),
    ] {
        collect_files_recursive(&acc_dir.join(sub), root, app, account, kind, reporter, out);
        if scan_cancelled() { return; }
    }

    // Classic WeChat layout (FileStorage\* and Msg\FileStorage\*)
    for prefix in ["FileStorage", r"Msg\FileStorage"] {
        for sub in ["Cache", "Temp"] {
            collect_shallow_entries(
                &acc_dir.join(prefix).join(sub),
                root,
                app,
                account,
                SocialKind::Cache,
                reporter,
                out,
            );
            if scan_cancelled() { return; }
        }
        for (sub, kind) in [
            ("Image", SocialKind::Image),
            ("Video", SocialKind::Video),
            ("File", SocialKind::FileRecv),
        ] {
            collect_files_recursive(
                &acc_dir.join(prefix).join(sub),
                root,
                app,
                account,
                kind,
                reporter,
                out,
            );
            if scan_cancelled() { return; }
        }
    }
}

fn scan_qq_account(
    acc_dir: &Path,
    root: &Path,
    account: &str,
    reporter: &mut ProgressReporter,
    out: &mut Vec<SocialItem>,
) {
    let app = SocialApp::Qq.label();
    // Cache
    for sub in ["AppWebCache", r"nt_qq\nt_temp", r"nt_qq\global\nt_temp"] {
        collect_shallow_entries(&acc_dir.join(sub), root, app, account, SocialKind::Cache, reporter, out);
        if scan_cancelled() { return; }
    }
    // Image / Video / FileRecv
    for (sub, kind) in [
        ("Image", SocialKind::Image),
        (r"nt_qq\nt_data\Pic", SocialKind::Image),
        (r"nt_qq\global\nt_data\Pic", SocialKind::Image),
        ("Video", SocialKind::Video),
        (r"nt_qq\nt_data\Video", SocialKind::Video),
        (r"nt_qq\global\nt_data\Video", SocialKind::Video),
        ("FileRecv", SocialKind::FileRecv),
        (r"nt_qq\nt_data\File", SocialKind::FileRecv),
        (r"nt_qq\global\nt_data\File", SocialKind::FileRecv),
    ] {
        collect_files_recursive(&acc_dir.join(sub), root, app, account, kind, reporter, out);
        if scan_cancelled() { return; }
    }
}

fn looks_like_account_dir(dir: &Path) -> bool {
    [
        "cache",
        "temp",
        "msg",
        "FileStorage",
        "AppWebCache",
        "Image",
        "Video",
        "FileRecv",
        "nt_qq",
    ]
    .iter()
    .any(|sub| dir.join(sub).is_dir())
}

fn scan_root(root: &SocialRoot, reporter: &mut ProgressReporter, out: &mut Vec<SocialItem>) {
    if !root.path.is_dir() {
        return;
    }
    reporter.set_phase(root.app.label());

    // QQNT top-level `nt_qq\global\{...}` directly under QQ root
    if root.app == SocialApp::Qq {
        collect_shallow_entries(
            &root.path.join(r"nt_qq\global\nt_temp"),
            &root.path,
            root.app.label(),
            "nt_qq",
            SocialKind::Cache,
            reporter,
            out,
        );
        for (sub, kind) in [
            (r"nt_qq\global\nt_data\Pic", SocialKind::Image),
            (r"nt_qq\global\nt_data\Video", SocialKind::Video),
            (r"nt_qq\global\nt_data\File", SocialKind::FileRecv),
        ] {
            collect_files_recursive(
                &root.path.join(sub),
                &root.path,
                root.app.label(),
                "nt_qq",
                kind,
                reporter,
                out,
            );
            if scan_cancelled() { return; }
        }
    }

    // Custom root pointed directly at an account directory
    if root.custom && looks_like_account_dir(&root.path) {
        let account = root
            .path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "custom".to_string());
        match root.app {
            SocialApp::WeChat => scan_wechat_account(&root.path, &root.path, &account, reporter, out),
            SocialApp::Qq => scan_qq_account(&root.path, &root.path, &account, reporter, out),
        }
        return;
    }

    // Enumerate account subdirectories under root
    let entries = match fs::read_dir(&root.path) {
        Ok(e) => e,
        Err(_) => return,
    };
    for e in entries.flatten() {
        if scan_cancelled() {
            return;
        }
        let Ok(meta) = e.metadata() else { continue };
        if is_reparse(&meta) || !meta.is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if is_protected_dir_name(&name) || name.eq_ignore_ascii_case("nt_qq") {
            continue;
        }
        let acc_dir = e.path();
        match root.app {
            SocialApp::WeChat => scan_wechat_account(&acc_dir, &root.path, &name, reporter, out),
            SocialApp::Qq => scan_qq_account(&acc_dir, &root.path, &name, reporter, out),
        }
    }
}

/// Scan discovered/custom WeChat & QQ roots. Returns `None` if cancelled.
pub fn scan(
    roots: &[SocialRoot],
    progress: Arc<Mutex<ScanProgress>>,
) -> Option<Vec<SocialItem>> {
    reset_scan_cancel();
    let mut reporter = ProgressReporter::new(progress, "微信 · QQ");
    let mut out = Vec::new();
    for root in roots {
        if scan_cancelled() {
            return None;
        }
        scan_root(root, &mut reporter, &mut out);
    }
    if scan_cancelled() {
        return None;
    }
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    if out.len() > MAX_ITEMS {
        out.truncate(MAX_ITEMS);
    }
    reporter.flush();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "barq_social_test_{tag}_{}_{}",
            std::process::id(),
            super::super::now_secs()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_config_root_variants() {
        let docs = PathBuf::from(r"C:\Users\Test\Documents");
        assert_eq!(parse_config_root("", &docs), None);
        assert_eq!(parse_config_root("null", &docs), None);
        assert_eq!(
            parse_config_root("\u{feff} D:\\TencentData \r\n", &docs),
            Some(PathBuf::from(r"D:\TencentData"))
        );
        assert_eq!(
            parse_config_root("MyDocument:", &docs),
            Some(docs.clone())
        );
        assert_eq!(
            parse_config_root(r"MyDocument:\WeChat Files", &docs),
            Some(docs.join("WeChat Files"))
        );
    }

    #[test]
    fn protected_dirs_are_hard_skipped_and_allowlisted_subdirs_collected() {
        let root = mk_temp("wechat4");
        let acc = root.join("wxid_test123");
        // Protected dirs with large fake files
        for prot in [
            acc.join("db_storage"),
            acc.join("config"),
            acc.join("nt_db"),
            acc.join("Backup"),
            acc.join("msg").join("db"),
            acc.join("msg").join("secret"),
        ] {
            fs::create_dir_all(&prot).unwrap();
            fs::write(prot.join("big.dat"), vec![1u8; 4096]).unwrap();
        }
        // Allowlisted dirs
        fs::create_dir_all(acc.join("cache").join("2026-01")).unwrap();
        fs::write(acc.join("cache").join("2026-01").join("a.bin"), vec![1u8; 300]).unwrap();
        fs::create_dir_all(acc.join("msg").join("attach")).unwrap();
        fs::write(acc.join("msg").join("attach").join("img.jpg"), vec![1u8; 200]).unwrap();
        fs::create_dir_all(acc.join("msg").join("video")).unwrap();
        fs::write(acc.join("msg").join("video").join("vid.mp4"), vec![1u8; 500]).unwrap();
        fs::create_dir_all(acc.join("msg").join("file")).unwrap();
        fs::write(acc.join("msg").join("file").join("doc.pdf"), vec![1u8; 100]).unwrap();

        let roots = vec![SocialRoot {
            app: SocialApp::WeChat,
            path: root.clone(),
            custom: false,
        }];
        let shared = Arc::new(Mutex::new(ScanProgress::default()));
        let items = scan(&roots, shared).unwrap();

        assert_eq!(items.len(), 4);
        assert_eq!(items.iter().map(|i| i.bytes).sum::<u64>(), 300 + 200 + 500 + 100);
        for item in &items {
            assert!(!is_protected_path(&root, &item.path));
            let s = item.path.to_string_lossy().to_ascii_lowercase();
            assert!(!s.contains("db_storage"));
            assert!(!s.contains("nt_db"));
            assert!(!s.contains("config"));
            assert!(!s.contains("backup"));
            assert!(!s.contains("secret"));
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn age_filter_boundaries() {
        let now = 1_800_000_000u64;
        assert!(AgeFilter::All.matches(now, now));
        assert!(AgeFilter::All.matches(0, now));
        assert!(!AgeFilter::Days90.matches(now - 89 * 86_400, now));
        assert!(AgeFilter::Days90.matches(now - 90 * 86_400, now));
        assert!(!AgeFilter::Days180.matches(now - 179 * 86_400, now));
        assert!(AgeFilter::Days180.matches(now - 180 * 86_400, now));
        assert!(!AgeFilter::Days365.matches(now - 364 * 86_400, now));
        assert!(AgeFilter::Days365.matches(now - 365 * 86_400, now));
    }
}
