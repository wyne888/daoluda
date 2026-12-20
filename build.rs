use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let cand = dir.join("rc.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits) {
        let mut versions: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        versions.sort();
        versions.reverse();
        for ver in versions {
            let cand = ver.join("x64").join("rc.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=assets/daoluda.ico");
    let icon = "assets/daoluda.ico";
    if !Path::new(icon).is_file() {
        return;
    }
    let Some(rc) = find_rc_exe() else {
        return;
    };
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico_dst = out_dir.join("app.ico");
    let rc_dst = out_dir.join("app.rc");
    let res_dst = out_dir.join("app.res");
    if fs::copy(icon, &ico_dst).is_err() {
        return;
    }
    if fs::write(&rc_dst, "1 ICON \"app.ico\"\n").is_err() {
        return;
    }
    let ok = Command::new(rc)
        .current_dir(&out_dir)
        .args(["/nologo", "/fo", "app.res", "app.rc"])
        .status()
        .is_ok_and(|s| s.success());
    if ok && res_dst.is_file() {
        println!("cargo:rustc-link-arg-bin=daoluda={}", res_dst.display());
    }
}
