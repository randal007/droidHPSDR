//! Links the static Hamlib for the target: the build in `HAMLIB_DIR` when set (a directory with
//! `lib/libhamlib.a` and `lib/pkgconfig/hamlib.pc`), else the one `tools/hamlib.sh TARGET`
//! makes or finds in its cache. `VERITYRF_NO_HAMLIB=1`, or a target the script does not build
//! (MSVC), leaves Hamlib out: the crate's functions then report that it is not built in.
//! Hamlib's debug messages go through `shim.c` into the `log` crate; `caps.c` reads a model's
//! transmit ranges; `panel.c` reads an open rig's controls and sets them; `rigctl.c` runs one
//! rigctld command through Hamlib's rigctld parser (`lib/libhamlib_rigctl.a` of the build).

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(hamlib)");
    for v in ["HAMLIB_DIR", "VERITYRF_NO_HAMLIB", "NDK_HOME", "ANDROID_API", "HAMLIB_CACHE"] {
        println!("cargo:rerun-if-env-changed={v}");
    }
    let target = std::env::var("TARGET").unwrap();
    let tu = target.replace('-', "_");
    println!("cargo:rerun-if-env-changed=CC_{tu}");
    println!("cargo:rerun-if-env-changed=CC_{target}");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let tools = manifest.join("../../tools");
    for f in ["hamlib.sh", "hamlib"] {
        println!("cargo:rerun-if-changed={}", tools.join(f).display());
    }
    println!("cargo:rerun-if-changed=shim.c");
    println!("cargo:rerun-if-changed=caps.c");
    println!("cargo:rerun-if-changed=panel.c");
    println!("cargo:rerun-if-changed=rigctl.c");

    if std::env::var_os("VERITYRF_NO_HAMLIB").is_some_and(|v| !v.is_empty() && v != "0") {
        println!("cargo:warning=VERITYRF_NO_HAMLIB: Hamlib left out (rig control not built in)");
        return;
    }
    let dir = match std::env::var_os("HAMLIB_DIR") {
        Some(d) => PathBuf::from(d),
        None => {
            if target.contains("msvc") || !supported(&target) {
                println!("cargo:warning=no Hamlib build for {target}: rig control not built in (set HAMLIB_DIR)");
                return;
            }
            run_script(&tools.join("hamlib.sh"), &target)
        }
    };
    let lib = dir.join("lib");
    if !lib.join("libhamlib.a").exists() {
        panic!("{}: no libhamlib.a", lib.display());
    }
    if !lib.join("libhamlib_rigctl.a").exists() {
        panic!("{}: no libhamlib_rigctl.a (rigctld's parser; tools/hamlib.sh builds it)", lib.display());
    }
    println!("cargo:rerun-if-changed={}", lib.join("libhamlib.a").display());
    println!("cargo:rerun-if-changed={}", lib.join("libhamlib_rigctl.a").display());
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static=hamlib_rigctl");
    println!("cargo:rustc-link-lib=static=hamlib");
    for l in private_libs(&lib.join("pkgconfig/hamlib.pc")) {
        println!("cargo:rustc-link-lib=dylib={l}");
    }
    println!("cargo:root={}", dir.display());
    // the licence texts the program carries (`licences()`)
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    for f in ["LICENSE", "COPYING.LIB", "COPYING"] {
        let from = dir.join("LICENSES").join(f);
        let text = std::fs::read_to_string(&from).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
        std::fs::write(out.join(format!("hamlib-{f}")), text).unwrap();
    }
    cc::Build::new()
        .file("shim.c")
        .file("caps.c")
        .file("panel.c")
        .file("rigctl.c")
        .include(dir.join("include"))
        .warnings(false)
        .compile("verityrf_hamlib_shim");
    println!("cargo:rustc-cfg=hamlib");
}

fn supported(target: &str) -> bool {
    target.ends_with("-linux-gnu")
        || target.ends_with("-linux-gnueabihf")
        || target.ends_with("-windows-gnu")
        || target.contains("-linux-android")
        || target.ends_with("-apple-darwin")
}

/// `tools/hamlib.sh TARGET`: its last line on stdout is the build's directory.
fn run_script(script: &Path, target: &str) -> PathBuf {
    let out = Command::new("bash")
        .arg(script)
        .arg(target)
        .stderr(std::process::Stdio::inherit())
        .output()
        .unwrap_or_else(|e| panic!("running {}: {e} (bash is needed to build Hamlib)", script.display()));
    if !out.status.success() {
        panic!("{} {target} failed (above); set HAMLIB_DIR to a prebuilt Hamlib or VERITYRF_NO_HAMLIB=1 to build without rig control",
               script.display());
    }
    let s = String::from_utf8_lossy(&out.stdout);
    PathBuf::from(s.lines().last().unwrap_or("").trim())
}

/// The `-l` libraries of `Libs.private` in hamlib.pc (the system libraries a static Hamlib needs).
fn private_libs(pc: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(pc) else { return vec![] };
    text.lines()
        .filter_map(|l| l.strip_prefix("Libs.private:"))
        .flat_map(|l| l.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        .filter_map(|w| w.strip_prefix("-l").map(str::to_string))
        .collect()
}
