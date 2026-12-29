//! Safe temp-file cleanup (user + windows temp). Skips in-use files.
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::Path;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

fn clean_dir(dir: &Path, older_than_days: u64) -> (u64, u64) {
    let mut freed = 0u64; let mut count = 0u64;
    // saturating 并封顶 3650 天：极大 days 乘 86400 会 u64 回绕，cutoff 判断出错。
    let secs = older_than_days.saturating_mul(86400).min(3650 * 86400);
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(secs);
    let entries = match fs::read_dir(dir) { Ok(e) => e, Err(_) => return (0, 0) };
    for e in entries.flatten() {
        let p = e.path();
        let meta = match e.metadata() { Ok(m) => m, Err(_) => continue };
        // junction/symlink 一律跳过（不递归也不删）：指向祖先的 reparse point 会无限递归撑爆栈。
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
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(t) = std::env::var("TEMP") { dirs.push(Path::new(&t).to_path_buf()); }
    dirs.push(Path::new("C:\\Windows\\Temp").to_path_buf());
    for d in dirs {
        let (f, c) = clean_dir(&d, days);
        total.0 += f; total.1 += c;
    }
    total
}
