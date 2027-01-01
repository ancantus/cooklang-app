//! Build script: bake the exact source revision into the binary.
//!
//! `cargo publish` would reject a version like `0.1.0+abc1234.dirty`, so the
//! short SHA never goes into `Cargo.toml` directly. Instead it lands in
//! `COOKLANG_BUILD_INFO`, which the crate exposes via `option_env!` (see
//! `src/version.rs`). `scripts/deploy_cooklang_android.sh` additionally folds
//! the same string into the Android `versionName`, so `adb shell dumpsys
//! package org.cooklang.client` shows the commit the phone is actually
//! running.
//!
//! The script also writes `target/cooklang-build-info` (one line, no trailing
//! newline) for fast reuse; this script prefers that cache when present so an
//! incremental host `cargo test` doesn't have to shell out to git every time.

use std::path::{Path, PathBuf};
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout)
        .ok()
        .map(|s| s.trim().to_string())
}

fn cache_path() -> PathBuf {
    // OUT_DIR lives under target/, so this keeps the cache next to the
    // build artifacts without hard-coding a target dir layout.
    Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR set by cargo"))
        .parent()
        .expect("OUT_DIR has a parent")
        .parent()
        .expect("OUT_DIR has two parents")
        .join("cooklang-build-info")
}

fn build_info() -> String {
    let cache = cache_path();
    if let Ok(cached) = std::fs::read_to_string(&cache) {
        let trimmed = cached.trim().to_string();
        if !trimmed.is_empty() {
            return trimmed;
        }
    }

    let info = match git(&["rev-parse", "HEAD"]) {
        Some(sha) => {
            let short: String = sha.chars().take(7).collect();
            let dirty = if git(&["status", "--porcelain"])
                .map(|s| !s.is_empty())
                .unwrap_or(false)
            {
                "-dirty"
            } else {
                ""
            };
            format!("0.1.0+{short}{dirty}")
        }
        None => "0.1.0".to_string(),
    };

    // Best-effort cache write; a failure here just means a git call per build.
    let _ = std::fs::write(&cache, info.clone());
    info
}

fn main() {
    let info = build_info();
    println!("cargo:rustc-env=COOKLANG_BUILD_INFO={info}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=.git/HEAD");
}
