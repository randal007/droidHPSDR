//! The web interface (the `frontend/` bundle, built by Vite) embedded: its files by path and
//! its build id, served by [`static_response`].

use crate::http::{content_type, Request, Response};

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

/// A file of the bundle by its path (`index.html`, `assets/index.js`, ...).
pub fn get(path: &str) -> Option<&'static [u8]> {
    FILES.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
}

/// Whether a bundle is embedded (a build without one serves a page saying how to make it).
pub fn present() -> bool {
    get("index.html").is_some()
}

const MISSING: &str = "<!doctype html><meta charset=utf-8><title>VerityRF Modem</title>\
<body style=\"font:15px system-ui;padding:2em\"><h2>VerityRF Modem</h2><p>This build has no web \
interface bundle. Build it with <code>npm ci &amp;&amp; npm run build</code> in \
<code>crates/verityrf-gui/frontend</code> (it writes <code>crates/verityrf-web/bundle/</code>), \
then rebuild.</p>";

/// The Content-Security-Policy of the page: scripts, styles, fonts and connections to this
/// server only (`ws://HOST` spelled out for browsers whose 'self' leaves out WebSockets).
pub fn csp(host: Option<&str>) -> String {
    let ws = host.filter(|h| h.chars().all(|c| c.is_ascii_alphanumeric() || "-.:[]".contains(c)))
        .map(|h| format!(" ws://{h} wss://{h}")).unwrap_or_default();
    format!("default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
             font-src 'self'; connect-src 'self'{ws}; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")
}

/// The answer to a GET/HEAD of the interface's files (`/`, `/index.html`, `/assets/...`,
/// `/favicon.ico`); None for any other path.
pub fn static_response(req: &Request) -> Option<Response> {
    if !req.is_read() {
        return None;
    }
    let path = match req.path.as_str() {
        "/" | "/index.html" => "index.html",
        "/favicon.ico" | "/favicon.svg" => "favicon.svg",
        p => p.strip_prefix('/').filter(|p| p.starts_with("assets/") && !p.contains(".."))?,
    };
    let Some(body) = get(path) else {
        if path == "index.html" {
            return Some(Response::new(200, "text/html; charset=utf-8", MISSING).with("Cache-Control", "no-cache")
                .with("Content-Security-Policy", csp(req.header("host"))).with("X-Frame-Options", "DENY"));
        }
        return None;
    };
    let mut r = Response::new(200, content_type(path), body).with("Cache-Control", "no-cache");
    if !BUILD_ID.is_empty() {
        r = r.with("ETag", format!("\"{BUILD_ID}\""));
    }
    if path == "index.html" {
        r = r.with("Content-Security-Policy", csp(req.header("host"))).with("X-Frame-Options", "DENY");
    }
    Some(r)
}

/// The build id of the interface sources under `frontend` (what `bundle/build-id` holds after a
/// build of them): SHA-1 over each file's path and contents, line ends normalised, in path
/// order; the first 16 hex digits. The files: `index.html`, `package.json`,
/// `package-lock.json`, `tsconfig.json`, `vite.config.ts` and everything under `src/` and
/// `public/`.
pub fn source_build_id(frontend: &std::path::Path) -> std::io::Result<String> {
    fn walk(d: &std::path::Path, base: &std::path::Path, out: &mut Vec<String>) -> std::io::Result<()> {
        if !d.is_dir() {
            return Ok(());
        }
        for e in std::fs::read_dir(d)? {
            let p = e?.path();
            if p.is_dir() {
                walk(&p, base, out)?;
            } else {
                out.push(p.strip_prefix(base).unwrap().components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"));
            }
        }
        Ok(())
    }
    let mut files: Vec<String> = ["index.html", "package.json", "package-lock.json", "tsconfig.json", "vite.config.ts"]
        .iter().filter(|f| frontend.join(f).is_file()).map(|f| f.to_string()).collect();
    walk(&frontend.join("src"), frontend, &mut files)?;
    walk(&frontend.join("public"), frontend, &mut files)?;
    files.sort();
    let mut all = Vec::new();
    for f in &files {
        let text = std::fs::read(frontend.join(f))?;
        let norm: Vec<u8> = text.iter().copied().filter(|&b| b != b'\r').collect();
        all.extend_from_slice(f.as_bytes());
        all.push(0);
        all.extend_from_slice(&norm);
        all.push(0);
    }
    Ok(crate::codec::hex(&crate::codec::sha1(&all))[..16].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get_req(p: &str) -> Request {
        Request::parse(&format!("GET {p} HTTP/1.1\r\nHost: 127.0.0.1:8320\r\n")).unwrap()
    }

    #[test]
    fn serves_the_page() {
        let r = static_response(&get_req("/")).unwrap();
        assert_eq!(r.status, 200);
        assert!(r.headers.iter().any(|(k, v)| k == "Content-Security-Policy" && v.contains("ws://127.0.0.1:8320")));
        assert!(static_response(&get_req("/api/x")).is_none());
        assert!(static_response(&get_req("/assets/../Cargo.toml")).is_none());
        for (p, _) in FILES {
            assert!(static_response(&get_req(&format!("/{p}"))).is_some() || *p == "favicon.svg" || !p.starts_with("assets/"), "{p}");
        }
    }

    /// The embedded bundle was built from the interface sources as they are: rebuild it
    /// (`npm run build` in crates/verityrf-gui/frontend) after changing them.
    #[test]
    fn bundle_is_current() {
        let fe = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../verityrf-gui/frontend");
        if !fe.join("src").is_dir() {
            eprintln!("no frontend sources here: skipped");
            return;
        }
        assert!(present(), "no bundle embedded");
        let want = source_build_id(&fe).unwrap();
        assert_eq!(BUILD_ID, want, "the embedded interface bundle is stale: run `npm run build` in crates/verityrf-gui/frontend");
    }
}
