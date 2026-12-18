use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=resources/app.rc");
    println!("cargo:rerun-if-changed=assets/gogoisland.ico");
    println!("cargo:rerun-if-changed=assets/gogoisland-mono.ico");
    println!("cargo:rerun-if-changed=assets/gogoisland-tray.ico");
    println!("cargo:rerun-if-changed=VERSION");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_path = manifest_dir.join("resources").join("app.rc");
    if !rc_path.is_file() {
        return;
    }

    let version_str = fs::read_to_string(manifest_dir.join("VERSION"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.2.0".into()));

    let mut parts = version_str.split('.');
    let major: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let minor: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(2);
    let patch: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);

    let header_path = out_dir.join("version_generated.h");
    let header = format!(
        "#pragma once\n\
         #define GOGO_VER_MAJOR {major}\n\
         #define GOGO_VER_MINOR {minor}\n\
         #define GOGO_VER_PATCH {patch}\n\
         #define GOGO_VERSION_STR \"{version_str}\"\n"
    );
    fs::write(&header_path, header).expect("write version_generated.h");

    let res_path = out_dir.join("gogoisland.res");
    if let Some((rc_exe, include_dirs)) = find_windows_rc() {
        let mut cmd = Command::new(&rc_exe);
        cmd.arg("/nologo")
            .arg("/fo")
            .arg(&res_path)
            .arg("/I")
            .arg(&out_dir)
            .arg("/I")
            .arg(manifest_dir.join("resources"));
        for inc in include_dirs {
            cmd.arg("/I").arg(inc);
        }
        cmd.arg(&rc_path);

        let status = cmd.status().expect("invoke Windows SDK rc.exe");
        assert!(
            status.success(),
            "rc.exe failed to compile {}",
            rc_path.display()
        );
        println!("cargo:rustc-link-arg-bin=GogoIsland={}", res_path.display());
    } else {
        println!("cargo:warning=Windows SDK rc.exe not found; skipping native icon/version resource embedding");
    }
}

fn find_windows_rc() -> Option<(PathBuf, Vec<PathBuf>)> {
    if let Ok(path) = env::var("PATH") {
        for dir in env::split_paths(&path) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some((candidate, sdk_include_dirs_from_bin(&dir)));
            }
        }
    }

    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for ver_dir in versions.into_iter().rev() {
            let x64_dir = ver_dir.join("x64");
            let candidate = x64_dir.join("rc.exe");
            if candidate.is_file() {
                return Some((candidate, sdk_include_dirs_from_bin(&x64_dir)));
            }
        }
    }
    None
}

fn sdk_include_dirs_from_bin(bin_arch_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    // Expecting ...\Windows Kits\10\bin\<version>\x64 -> ...\Windows Kits\10\Include\<version>\{um,shared}
    if let Some(ver_dir) = bin_arch_dir.parent() {
        if let Some(ver_name) = ver_dir.file_name() {
            if let Some(kits_root) = ver_dir.parent().and_then(|p| p.parent()) {
                let inc_ver = kits_root.join("Include").join(ver_name);
                for sub in ["um", "shared"] {
                    let p = inc_ver.join(sub);
                    if p.is_dir() {
                        dirs.push(p);
                    }
                }
            }
        }
    }
    dirs
}
