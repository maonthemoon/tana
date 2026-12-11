//! Windowsの標準EDITで候補の文字を表示できるように, マニフェストをexeにつなぐ.
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=tana.rc");
    println!("cargo:rerun-if-changed=tana.manifest");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("tana.manifest").display());
        return;
    }
    let resource = out.join("tana-res.o");
    let windres = if cfg!(windows) { "windres" } else { "x86_64-w64-mingw32-windres" };
    let status = Command::new(windres)
        .args(["-O", "coff", "-i", "tana.rc", "-o"])
        .arg(&resource)
        .status()
        .expect("windres was not found");
    assert!(status.success(), "windres failed");
    println!("cargo:rustc-link-arg-bins={}", resource.display());
}
