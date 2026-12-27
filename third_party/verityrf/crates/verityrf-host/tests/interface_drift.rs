//! The web interface and its hosts kept in step: every command the interface calls
//! (`invoke('NAME', …)` in `crates/verityrf-gui/frontend/src`) is an endpoint of the engine
//! (`webapi::ENDPOINTS`) or of the observer (`vara_observer::http::ENDPOINTS`), or the browser
//! runs it itself (`IN_BROWSER` in `web.ts`), or it is marked app-only (`APP_ONLY`); every
//! command the app's interface can call is a command of the app (`generate_handler!` in the
//! GUI's `lib.rs`); and no endpoint or list entry is left that nothing calls.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The quoted names in `src` from `start` to the next `close`.
fn quoted(src: &str, start: &str, close: char) -> BTreeSet<String> {
    let i = src.find(start).unwrap_or_else(|| panic!("{start} not found"));
    let body = &src[i + start.len()..];
    let body = &body[..body.find(close).unwrap()];
    body.split(['\'', '"']).enumerate().filter(|(k, _)| k % 2 == 1).map(|(_, s)| s.to_string()).collect()
}

/// The command names the frontend calls: `invoke('NAME'` / `invoke<T>('NAME'` and
/// `runTest(ID, 'NAME'`.
fn invoked(src: &str) -> Vec<String> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let lit = |mut i: usize| -> Option<String> {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) != Some(&b'\'') {
            return None;
        }
        let rest = &src[i + 1..];
        let n = rest.find('\'')?;
        let name = &rest[..n];
        name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_').then(|| name.to_string())
    };
    for (pos, _) in src.match_indices("invoke") {
        if pos > 0 && (b[pos - 1].is_ascii_alphanumeric() || b[pos - 1] == b'_') {
            continue;
        }
        let mut i = pos + "invoke".len();
        if b.get(i) == Some(&b'<') {
            let mut depth = 0;
            while i < b.len() {
                match b[i] {
                    b'<' => depth += 1,
                    b'>' => {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
        }
        if b.get(i) != Some(&b'(') {
            continue;
        }
        if let Some(n) = lit(i + 1) {
            out.push(n);
        }
    }
    for call in ["runTest(", "runCheck("] {
        for (pos, _) in src.match_indices(call) {
            let rest = &src[pos..];
            if let Some(c) = rest.find(',') {
                if let Some(n) = lit(pos + c + 1) {
                    out.push(n);
                }
            }
        }
    }
    out
}

#[test]
fn interface_commands_have_hosts() {
    let fe = root().join("verityrf-gui/frontend/src");
    if !fe.is_dir() {
        eprintln!("no frontend sources: skipped");
        return;
    }
    let mut calls = BTreeSet::new();
    for e in std::fs::read_dir(&fe).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "ts") {
            calls.extend(invoked(&std::fs::read_to_string(&p).unwrap()));
        }
    }
    assert!(calls.len() > 30, "the scan found too few commands: {calls:?}");
    let web = std::fs::read_to_string(fe.join("web.ts")).unwrap();
    let in_browser = quoted(&web, "export const IN_BROWSER = [", ']');
    let app_only = quoted(&web, "export const APP_ONLY = [", ']');
    let engine: BTreeSet<String> = verityrf_host::webapi::ENDPOINTS.iter().map(|s| s.to_string()).collect();
    let obs_src = std::fs::read_to_string(root().join("vara-observer/src/http.rs")).unwrap();
    let observer = quoted(&obs_src, "pub const ENDPOINTS: &[&str] = &[", ']');
    let gui = std::fs::read_to_string(root().join("verityrf-gui/src/lib.rs")).unwrap();
    let handlers: BTreeSet<String> = {
        let i = gui.find("generate_handler![").unwrap();
        let body = &gui[i + 18..];
        body[..body.find(']').unwrap()].split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
    };

    assert!(in_browser.is_disjoint(&app_only), "both in IN_BROWSER and APP_ONLY: {:?}", in_browser.intersection(&app_only).collect::<Vec<_>>());
    assert!(engine.is_disjoint(&app_only), "an engine endpoint marked app-only: {:?}", engine.intersection(&app_only).collect::<Vec<_>>());
    // the browser's own commands that are endpoints elsewhere
    let web_only: BTreeSet<String> = ["engine_restart"].iter().map(|s| s.to_string()).collect();
    for c in &calls {
        assert!(in_browser.contains(c) || app_only.contains(c) || engine.contains(c) || observer.contains(c),
                "the interface calls `{c}`, which no web host serves: add an endpoint (verityrf_host::webapi) or list it in web.ts (IN_BROWSER / APP_ONLY)");
        assert!(handlers.contains(c) || web_only.contains(c),
                "the interface calls `{c}`, which the app does not have (generate_handler! in verityrf-gui/src/lib.rs)");
    }
    for e in engine.iter().chain(observer.iter()).chain(app_only.iter()).chain(in_browser.iter()) {
        assert!(calls.contains(e), "`{e}` is served or listed but the interface never calls it");
    }
    for e in verityrf_host::demo::ENDPOINTS {
        assert!(engine.contains(*e), "the demo's endpoint `{e}` is not an engine endpoint");
    }
}
