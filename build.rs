use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn rc_escape_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/app.ico");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let manifest_path = manifest_dir.join("app.manifest");
    let ico_path = manifest_dir.join("assets").join("app.ico");
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "msvc" {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest_path.display()
        );
    }

    let mut rc_contents = String::new();
    if ico_path.exists() {
        rc_contents.push_str(&format!("1 ICON \"{}\"\n", rc_escape_path(&ico_path)));
    }
    if target_env != "msvc" && manifest_path.exists() {
        rc_contents.push_str(&format!("1 24 \"{}\"\n", rc_escape_path(&manifest_path)));
    }

    if rc_contents.is_empty() {
        return;
    }

    let rc_path = out_dir.join("app.rc");
    if let Err(err) = fs::write(&rc_path, rc_contents) {
        panic!("Failed to write {}: {err}", rc_path.display());
    }

    if target_env == "msvc" {
        let res_path = out_dir.join("app.res");
        let status = Command::new("rc.exe")
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status()
            .or_else(|_| {
                Command::new("llvm-rc")
                    .arg("/fo")
                    .arg(&res_path)
                    .arg(&rc_path)
                    .status()
            });
        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
            Ok(s) => panic!("Resource compiler failed with status: {s}"),
            Err(e) => panic!("Failed to invoke rc.exe or llvm-rc: {e}"),
        }
    } else {
        let res_obj = out_dir.join("app_res.o");
        let status = Command::new("llvm-windres")
            .args(["-J", "rc", "-O", "coff", "-i"])
            .arg(&rc_path)
            .arg("-o")
            .arg(&res_obj)
            .status()
            .or_else(|_| {
                Command::new("windres")
                    .args(["-J", "rc", "-O", "coff", "-i"])
                    .arg(&rc_path)
                    .arg("-o")
                    .arg(&res_obj)
                    .status()
            });
        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg-bins={}", res_obj.display());
            }
            Ok(s) => panic!("windres failed with status: {s}"),
            Err(e) => panic!("Failed to invoke llvm-windres or windres: {e}"),
        }
    }
}
