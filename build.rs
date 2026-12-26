//! Build the unmodified upstream C sources and the differential-test oracle
//! into a static library used only by integration tests. The safe Rust library
//! never links to this archive.
//!
//! The C code is compiled from `upstream/` with the system C compiler and
//! system headers only; there are no vendored headers or shims. `CC`, `AR`,
//! `CPPFLAGS` and `CFLAGS` are honoured. Disable the default `c-oracle`
//! feature (`default-features = false`) to skip invoking the C compiler.
#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=tests/support/oracle.c");
    println!("cargo:rerun-if-changed=upstream/src/nanosvg.h");
    println!("cargo:rerun-if-changed=upstream/src/nanosvgrast.h");

    if env::var_os("CARGO_FEATURE_C_ORACLE").is_none() {
        return;
    }

    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let cc = env::var("CC").unwrap_or_else(|_| "gcc".to_string());
    let ar = env::var("AR").unwrap_or_else(|_| "ar".to_string());
    let cppflags: Vec<String> = env::var("CPPFLAGS")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| v.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    let cflags: Vec<String> = env::var("CFLAGS")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| v.split_whitespace().map(str::to_string).collect())
        .unwrap_or_else(|| {
            vec![
                "-std=c99".to_string(),
                "-O2".to_string(),
                "-ffp-contract=off".to_string(),
                "-fno-fast-math".to_string(),
            ]
        });

    let include = manifest.join("upstream/src");
    let obj = out_dir.join("oracle.o");
    let mut cmd = Command::new(&cc);
    cmd.args(&cppflags)
        .args(&cflags)
        .arg("-I")
        .arg(&include)
        .arg("-c")
        .arg(manifest.join("tests/support/oracle.c"))
        .arg("-o")
        .arg(&obj);
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("could not run C compiler {cc:?}: {e}"));
    assert!(
        out.status.success(),
        "C oracle compile failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let lib = out_dir.join("libnanosvg_oracle.a");
    let out = Command::new(&ar)
        .arg("rcs")
        .arg(&lib)
        .arg(&obj)
        .output()
        .unwrap_or_else(|e| panic!("could not run ar {ar:?}: {e}"));
    assert!(
        out.status.success(),
        "C oracle archive failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=nanosvg_oracle");
    println!("cargo:rustc-link-lib=m");
}
