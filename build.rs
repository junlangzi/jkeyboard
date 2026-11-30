use std::{env, path::PathBuf, process::Command};

fn main() {
    for asset in [
        "icon.ico",
        "StatusViet.ico",
        "StatusEng.ico",
        "jkeyboard.rc",
        "jkeyboard.manifest",
        "reference_main.rc",
        "reference_ids.h",
    ] {
        println!("cargo:rerun-if-changed=assets/{asset}");
    }
    println!("cargo:rerun-if-env-changed=JKEYBOARD_WINDRES");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    assert_eq!(
        env::var("CARGO_CFG_TARGET_ENV").as_deref(),
        Ok("gnu"),
        "Build the Windows GUI for x86_64-pc-windows-gnu using build.ps1."
    );
    let compiler =
        env::var_os("JKEYBOARD_WINDRES").unwrap_or_else(|| "x86_64-w64-mingw32-windres".into());
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("jkeyboard.o");
    let status = Command::new(compiler)
        .args(["--codepage", "65001", "--input", "jkeyboard.rc", "--output-format", "coff", "--output"])
        .arg(&output).current_dir("assets").status()
        .expect("Windows resources are required. Set JKEYBOARD_WINDRES to LLVM-MinGW windres, or run build.ps1 -LlvmBin <bin>.");
    assert!(status.success(), "Windows resource compilation failed");
    for binary in ["Jkeyboard", "jkeyboard-kiem-thu"] {
        println!("cargo:rustc-link-arg-bin={binary}={}", output.display());
    }
}
