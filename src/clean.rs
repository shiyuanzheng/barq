//! Safe temp-file cleanup (user + windows temp). Skips in-use files.
use std::fs;
use std::path::Path;

fn clean_dir(dir: &Path, older_than_days: u64) -> (u64, u64) {
    let mut freed = 0u64; let mut count = 0u64;
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(older_than_days * 86400);
    let entries = match fs::read_dir(dir) { Ok(e) => e, Err(_) => return (0, 0) };
    for e in entries.flatten() {
        let p = e.path();
        let meta = match e.metadata() { Ok(m) => m, Err(_) => continue };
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