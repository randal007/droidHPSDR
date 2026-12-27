//! Embeds the web interface bundle (`bundle/`, built by Vite from `../verityrf-gui/frontend`):
//! every file under it as `FILES` (published path, bytes) and the interface build id
//! (`bundle/build-id`) as `BUILD_ID`.

use std::path::{Path, PathBuf};

fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, base, out);
        } else if p.is_file() {
            let rel = p.strip_prefix(base).unwrap().components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
            out.push((rel, p));
        }
    }
}

fn main() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("bundle");
    println!("cargo:rerun-if-changed=bundle");
    let mut files = Vec::new();
    walk(&dir, &dir, &mut files);
    files.sort();
    let id = std::fs::read_to_string(dir.join("build-id")).map(|s| s.trim().to_string()).unwrap_or_default();
    let mut src = String::from("/// The interface bundle's files: (path, bytes), sorted by path.\npub static FILES: &[(&str, &[u8])] = &[\n");
    for (rel, p) in &files {
        if rel == "build-id" {
            continue;
        }
        src += &format!("    ({rel:?}, include_bytes!({:?})),\n", p.display().to_string());
    }
    src += "];\n";
    src += &format!("/// The interface's build id (empty: no bundle).\npub const BUILD_ID: &str = {id:?};\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("assets.rs");
    std::fs::write(out, src).unwrap();
}
