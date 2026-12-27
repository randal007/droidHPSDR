//! Sets `VERITYRF_COMMIT` (the source's short git commit: `VERITYRF_COMMIT` from the environment,
//! else `git rev-parse --short HEAD`, else empty) and `VERITYRF_TARGET` (the target triple) for
//! `build_info`.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn main() {
    println!("cargo:rerun-if-env-changed=VERITYRF_COMMIT");
    let commit = match std::env::var("VERITYRF_COMMIT") {
        Ok(c) => c.trim().to_string(),
        Err(_) => {
            if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
                println!("cargo:rerun-if-changed={dir}/HEAD");
                println!("cargo:rerun-if-changed={dir}/logs/HEAD");
            }
            git(&["rev-parse", "--short", "HEAD"]).unwrap_or_default()
        }
    };
    let commit: String = commit.chars().filter(|c| c.is_ascii_alphanumeric()).take(40).collect();
    println!("cargo:rustc-env=VERITYRF_COMMIT={commit}");
    println!("cargo:rustc-env=VERITYRF_TARGET={}", std::env::var("TARGET").unwrap_or_default());
}
