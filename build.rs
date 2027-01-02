use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(out) = Command::new("rc.exe").arg("/?").output() {
        if out.status.success() || !out.stdout.is_empty() || !out.stderr.is_empty() {
            return Some(PathBuf::from("rc.exe"));
        }
    }
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = fs::read_dir(kits_bin).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    versions.sort_by(|a, b| b.cmp(a));
    for dir in versions {
        let rc = dir.join("x64").join("rc.exe");
        if rc.exists() {
            return Some(rc);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=res/logo-centered.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    let ico_path = Path::new(&manifest_dir).join("res").join("logo-centered.ico");
    if !ico_path.exists() {
        println!("cargo:warning=res/logo-centered.ico not found; skipping exe icon");
        return;
    }

    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; skipping exe icon");
        return;
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_file = out_dir.join("barq.rc");
    let res_file = out_dir.join("barq.res");
    let ico_escaped = ico_path.to_string_lossy().replace('\\', "/");
    let pkg_ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let ver_parts: Vec<u16> = pkg_ver
        .split('.')
        .take(3)
        .map(|s| s.split('-').next().unwrap_or("0").parse::<u16>().unwrap_or(0))
        .collect();
    let (v_maj, v_min, v_pat) = (
        ver_parts.first().copied().unwrap_or(0),
        ver_parts.get(1).copied().unwrap_or(0),
        ver_parts.get(2).copied().unwrap_or(0),
    );
    let rc_content = format!(
        r#"1 ICON "{ico_escaped}"

1 VERSIONINFO
FILEVERSION {v_maj},{v_min},{v_pat},0
PRODUCTVERSION {v_maj},{v_min},{v_pat},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "Barq Contributors\0"
            VALUE "FileDescription", "Barq - ThinkBook System Control & Telemetry\0"
            VALUE "FileVersion", "{pkg_ver}\0"
            VALUE "InternalName", "barq\0"
            VALUE "LegalCopyright", "Copyright (C) 2026-2027 Barq Contributors (AGPL-3.0-or-later)\0"
            VALUE "OriginalFilename", "barq.exe\0"
            VALUE "ProductName", "Barq\0"
            VALUE "ProductVersion", "{pkg_ver}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    );
    fs::write(&rc_file, rc_content).expect("failed to write barq.rc");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");

    let status = Command::new(&rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_file)
        .arg(&rc_file)
        .status()
        .expect("failed to run rc.exe");
    if !status.success() {
        panic!("rc.exe failed with status: {status}");
    }

    println!("cargo:rustc-link-arg-bins={}", res_file.display());
}
