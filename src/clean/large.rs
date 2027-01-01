//! Bounded Top-200 large file scanner with system/repo directory exclusions.
use super::{
    dedupe_parent_child, file_ext, is_reparse, modified_secs, reset_scan_cancel, scan_cancelled,
    FileEntry, ProgressReporter, ScanProgress,
};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

const TOP_LIMIT: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum LargeType {
    #[default]
    All,
    Video,
    Archive,
    ImageIso,
    Other,
}

impl LargeType {
    pub fn classify(ext: &str) -> Self {
        match ext.to_ascii_lowercase().as_str() {
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "ts" => {
                LargeType::Video
            }
            "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" => LargeType::Archive,
            "iso" | "img" | "vhd" | "vhdx" | "vmdk" | "exe" | "msi" | "msix" | "dmg" => {
                LargeType::ImageIso
            }
            _ => LargeType::Other,
        }
    }

    pub fn matches(self, ext: &str) -> bool {
        self == LargeType::All || Self::classify(ext) == self
    }

    pub fn label(self) -> &'static str {
        match self {
            LargeType::All => "全部",
            LargeType::Video => "视频",
            LargeType::Archive => "压缩包",
            LargeType::ImageIso => "镜像·安装",
            LargeType::Other => "其他",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum LargeSort {
    #[default]
    SizeDesc,
    TimeDesc,
    PathAsc,
}

impl LargeSort {
    pub fn label(self) -> &'static str {
        match self {
            LargeSort::SizeDesc => "按大小",
            LargeSort::TimeDesc => "按时间",
            LargeSort::PathAsc => "按路径",
        }
    }

    pub fn sort_entries(self, items: &mut [FileEntry]) {
        match self {
            LargeSort::SizeDesc => {
                items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
            }
            LargeSort::TimeDesc => {
                items.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.bytes.cmp(&a.bytes)));
            }
            LargeSort::PathAsc => {
                items.sort_by(|a, b| a.path.cmp(&b.path));
            }
        }
    }
}

/// Exclude VCS/dependency caches, recycle/volume metadata, and drive-level OS trees.
pub fn should_skip_dir(path: &Path) -> bool {
    let mut normals: Vec<String> = Vec::new();
    for c in path.components() {
        if let Component::Normal(s) = c {
            normals.push(s.to_string_lossy().to_ascii_lowercase());
        }
    }
    for part in &normals {
        if matches!(
            part.as_str(),
            ".git"
                | "node_modules"
                | "$recycle.bin"
                | "system volume information"
                | "recovery"
                | "perflogs"
        ) {
            return true;
        }
    }
    if let Some(first) = normals.first() {
        if matches!(
            first.as_str(),
            "windows" | "program files" | "program files (x86)"
        ) {
            return true;
        }
        if first == "programdata"
            && normals.get(1).map(String::as_str) == Some("microsoft")
        {
            return true;
        }
    }
    false
}

fn walk(
    dir: &Path,
    min_bytes: u64,
    reporter: &mut ProgressReporter,
    heap: &mut BinaryHeap<Reverse<(u64, u64, PathBuf)>>,
) {
    if should_skip_dir(dir) {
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
        if meta.is_dir() {
            walk(&p, min_bytes, reporter, heap);
        } else {
            let len = meta.len();
            reporter.tick(len, dir);
            if len < min_bytes {
                continue;
            }
            let modified = modified_secs(&meta);
            if heap.len() < TOP_LIMIT {
                heap.push(Reverse((len, modified, p)));
            } else if let Some(min) = heap.peek() {
                if len > min.0 .0 {
                    heap.pop();
                    heap.push(Reverse((len, modified, p)));
                }
            }
        }
    }
}

/// Scan `roots` for files `>= min_bytes`, returning the Top-200 largest entries
/// sorted descending by `bytes`, or `None` if cancelled mid-scan.
pub fn scan(
    roots: &[PathBuf],
    min_bytes: u64,
    progress: Arc<Mutex<ScanProgress>>,
) -> Option<Vec<FileEntry>> {
    reset_scan_cancel();
    let mut reporter = ProgressReporter::new(progress, "大文件");
    let deduped = dedupe_parent_child(roots);
    let mut heap: BinaryHeap<Reverse<(u64, u64, PathBuf)>> = BinaryHeap::with_capacity(TOP_LIMIT);

    for root in deduped {
        if scan_cancelled() {
            return None;
        }
        walk(&root, min_bytes, &mut reporter, &mut heap);
    }
    if scan_cancelled() {
        return None;
    }

    let mut out: Vec<FileEntry> = heap
        .into_iter()
        .map(|Reverse((bytes, modified, path))| FileEntry {
            ext: file_ext(&path),
            path,
            bytes,
            modified,
            is_dir: false,
        })
        .collect();
    LargeSort::SizeDesc.sort_entries(&mut out);
    reporter.flush();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "barq_large_test_{tag}_{}_{}",
            std::process::id(),
            super::super::now_secs()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn threshold_and_top_200_heap() {
        let root = mk_temp("top200");
        // Below threshold
        fs::write(root.join("tiny.bin"), vec![0u8; 10]).unwrap();
        // 250 files with sizes 100..=349
        for i in 0u64..250 {
            let sz = 100 + i;
            fs::write(root.join(format!("f_{i:03}.mp4")), vec![0u8; sz as usize]).unwrap();
        }
        let shared = Arc::new(Mutex::new(ScanProgress::default()));
        let res = scan(&[root.clone()], 100, shared).unwrap();
        assert_eq!(res.len(), 200);
        assert_eq!(res[0].bytes, 349);
        assert_eq!(res[199].bytes, 150);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn skip_rules_match_system_and_repo_dirs() {
        assert!(should_skip_dir(Path::new(r"C:\Windows\System32")));
        assert!(should_skip_dir(Path::new(r"C:\Program Files\Foo")));
        assert!(should_skip_dir(Path::new(r"C:\Program Files (x86)\Bar")));
        assert!(should_skip_dir(Path::new(r"C:\ProgramData\Microsoft\Windows")));
        assert!(should_skip_dir(Path::new(r"D:\repo\.git\objects")));
        assert!(should_skip_dir(Path::new(r"D:\app\node_modules\pkg")));
        assert!(should_skip_dir(Path::new(r"D:\$Recycle.Bin")));
        assert!(!should_skip_dir(Path::new(r"D:\Videos\Movies")));
        assert!(!should_skip_dir(Path::new(r"C:\Users\me\Downloads")));
    }

    #[test]
    fn large_type_and_sort() {
        assert_eq!(LargeType::classify("MP4"), LargeType::Video);
        assert_eq!(LargeType::classify("7z"), LargeType::Archive);
        assert_eq!(LargeType::classify("iso"), LargeType::ImageIso);
        assert_eq!(LargeType::classify("bin"), LargeType::Other);
        assert!(LargeType::All.matches("bin"));
        assert!(LargeType::Video.matches("mkv"));
        assert!(!LargeType::Video.matches("zip"));

        let mut items = vec![
            FileEntry { path: PathBuf::from("c"), bytes: 100, modified: 30, is_dir: false, ext: String::new() },
            FileEntry { path: PathBuf::from("a"), bytes: 300, modified: 10, is_dir: false, ext: String::new() },
            FileEntry { path: PathBuf::from("b"), bytes: 200, modified: 20, is_dir: false, ext: String::new() },
        ];
        LargeSort::SizeDesc.sort_entries(&mut items);
        assert_eq!(items[0].bytes, 300);
        LargeSort::TimeDesc.sort_entries(&mut items);
        assert_eq!(items[0].modified, 30);
        LargeSort::PathAsc.sort_entries(&mut items);
        assert_eq!(items[0].path, PathBuf::from("a"));
    }
}
