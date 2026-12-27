//! Who may use a server: the token, the Host header (DNS rebinding) and the Origin header
//! (other sites' pages).
//!
//! * **Token**: with one set, every guarded request carries it: `?token=T`, an
//!   `Authorization: Bearer T` header or an `X-VerityRF-Token: T` header (the observer also
//!   takes `X-Observer-Token`). Compared in constant time. A request from a loopback address
//!   (this machine: the app beside the engine) needs none when its Host is local as below.
//! * **Host**: a server bound to a loopback address without a token answers only requests whose
//!   Host is an IP address literal, `localhost` or a `*.localhost` name, so a DNS name another
//!   site points at 127.0.0.1 reaches nothing.
//! * **Origin**: a request with an `Origin` header is answered only when that origin's host and
//!   port are the request's Host (the page was served by this server); no CORS headers are
//!   ever sent, so other origins' scripts cannot read the answers either.
//! * **Binding**: [`bind_check`] refuses a non-loopback address without a token when the server
//!   requires one there (the modem), and words the warning a wider bind logs.

use std::net::{IpAddr, SocketAddr};

use crate::http::{Request, Response};

/// `a == b` in time independent of where they differ.
pub fn same_secret(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut d = (a.len() != b.len()) as u8;
    for i in 0..a.len().max(b.len()) {
        d |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
    }
    d == 0
}

/// The checks of one server.
#[derive(Clone, Debug, Default)]
pub struct Guard {
    /// The token every guarded request from another machine needs (None: none).
    pub token: Option<String>,
    /// The server listens on a loopback address only.
    pub loopback: bool,
}

/// The host part of a `Host` header or an origin's authority (`[::1]:8320` → `::1`).
pub fn host_part(authority: &str) -> &str {
    let a = authority.trim();
    if let Some(rest) = a.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    match a.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !h.contains(':') => h,
        _ => a,
    }
}

/// A Host a loopback server answers: an IP literal, `localhost`, `*.localhost`.
pub fn local_host_name(host: &str) -> bool {
    let h = host_part(host).trim_end_matches('.').to_ascii_lowercase();
    h.parse::<IpAddr>().is_ok() || h == "localhost" || h.ends_with(".localhost")
}

impl Guard {
    pub fn new(token: Option<&str>, bound: &SocketAddr) -> Guard {
        Guard { token: token.filter(|t| !t.is_empty()).map(String::from), loopback: bound.ip().is_loopback() }
    }

    /// Whether the request carries the token (always, when there is none).
    pub fn authorised(&self, req: &Request) -> bool {
        let Some(t) = &self.token else { return true };
        let bearer = req.header("authorization").and_then(|v| v.strip_prefix("Bearer "));
        [req.param("token"), bearer, req.header("x-verityrf-token"), req.header("x-observer-token")]
            .into_iter().flatten().any(|v| same_secret(v.trim(), t))
    }

    /// Whether the Host header is one this server answers (see the module notes).
    pub fn host_ok(&self, req: &Request) -> bool {
        if !self.loopback || self.token.is_some() {
            return true;
        }
        req.header("host").is_some_and(local_host_name)
    }

    /// Whether the Origin header, when there is one, is this server's own.
    pub fn origin_ok(&self, req: &Request) -> bool {
        let Some(o) = req.header("origin") else { return true };
        let Some(host) = req.header("host") else { return false };
        let Some((scheme, auth)) = o.split_once("://") else { return false };
        if scheme != "http" && scheme != "https" {
            return false;
        }
        let auth = auth.trim_end_matches('/');
        let norm = |a: &str, default: &str| -> String {
            let a = a.to_ascii_lowercase();
            let has_port = a.rsplit_once(':').is_some_and(|(h, p)| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) && (!h.contains(':') || h.ends_with(']')));
            if has_port { a } else { format!("{a}:{default}") }
        };
        let default = if scheme == "https" { "443" } else { "80" };
        norm(auth, default) == norm(host, default)
    }

    /// Whether a request from `peer` needs no token although one is set: it comes from this
    /// machine and its Host is local (see the module notes), so a page whose DNS name points
    /// at 127.0.0.1 still needs the token.
    pub fn local_exempt(&self, req: &Request, peer: IpAddr) -> bool {
        self.token.is_some() && peer.to_canonical().is_loopback() && req.header("host").is_some_and(local_host_name)
    }

    /// All three checks for a request from `peer`; Err: the response to send.
    pub fn check(&self, req: &Request, peer: IpAddr) -> Result<(), Response> {
        if !self.host_ok(req) {
            return Err(Response::text(403, "this server answers only localhost or an IP address in the Host header\n"));
        }
        if !self.origin_ok(req) {
            return Err(Response::text(403, "requests from other sites' pages are refused\n"));
        }
        if !self.local_exempt(req, peer) && !self.authorised(req) {
            return Err(Response::text(401, "a token is needed: ?token=T, or the header Authorization: Bearer T\n")
                .with("WWW-Authenticate", "Bearer"));
        }
        Ok(())
    }
}

/// Check a server's listen address against its token: Err when `require_token` and the address
/// is not loopback but no token is set; Ok(Some(warning)) for a non-loopback address.
pub fn bind_check(what: &str, addr: &SocketAddr, token: Option<&str>, require_token: bool) -> Result<Option<String>, String> {
    if addr.ip().is_loopback() {
        return Ok(None);
    }
    let has = token.is_some_and(|t| !t.is_empty());
    let wide = if addr.ip().is_unspecified() { "every interface".to_string() } else { addr.ip().to_string() };
    if require_token && !has {
        return Err(format!("{what} on {addr} ({wide}) needs a token: set one, or bind it to 127.0.0.1"));
    }
    Ok(Some(format!("{what} listens on {wide} (port {}): reachable from the network{}", addr.port(),
                    if has { ", every request from another machine needs the token" } else { "; read-only, no token" })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(h: &[(&str, &str)], q: &str) -> Request {
        let mut r = Request::parse(&format!("GET /ws{q} HTTP/1.1\r\n")).unwrap();
        r.headers = h.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        r
    }

    #[test]
    fn host_header() {
        let g = Guard::new(None, &"127.0.0.1:8320".parse().unwrap());
        for h in ["127.0.0.1:8320", "localhost:8320", "LOCALHOST", "[::1]:8320", "app.localhost:1", "192.0.2.7:8320"] {
            assert!(g.host_ok(&req(&[("host", h)], "")), "{h}");
        }
        for h in ["evil.example:8320", "example.com", "127.0.0.1.example"] {
            assert!(!g.host_ok(&req(&[("host", h)], "")), "{h}");
        }
        assert!(!g.host_ok(&req(&[], "")));
        // a token, or a wide bind: names allowed
        let t = Guard::new(Some("s3"), &"127.0.0.1:8320".parse().unwrap());
        assert!(t.host_ok(&req(&[("host", "example.com")], "")));
        let w = Guard::new(None, &"0.0.0.0:8321".parse().unwrap());
        assert!(w.host_ok(&req(&[("host", "station.lan:8321")], "")));
    }

    #[test]
    fn origin_header() {
        let g = Guard::new(None, &"127.0.0.1:8320".parse().unwrap());
        let ok = |h: &str, o: &str| g.origin_ok(&req(&[("host", h), ("origin", o)], ""));
        assert!(g.origin_ok(&req(&[("host", "127.0.0.1:8320")], "")));
        assert!(ok("127.0.0.1:8320", "http://127.0.0.1:8320"));
        assert!(ok("localhost:8320", "http://LOCALHOST:8320/"));
        assert!(ok("localhost", "http://localhost:80"));
        assert!(ok("[::1]:8320", "http://[::1]:8320"));
        assert!(!ok("127.0.0.1:8320", "http://127.0.0.1:8321"));
        assert!(!ok("127.0.0.1:8320", "http://evil.example"));
        assert!(!ok("127.0.0.1:8320", "null"));
        assert!(!ok("127.0.0.1:8320", "file://"));
        assert!(!g.origin_ok(&req(&[("origin", "http://127.0.0.1:8320")], "")));
    }

    #[test]
    fn token() {
        let g = Guard::new(Some("s3cret"), &"0.0.0.0:8320".parse().unwrap());
        assert!(!g.authorised(&req(&[], "")));
        assert!(g.authorised(&req(&[], "?token=s3cret")));
        assert!(!g.authorised(&req(&[], "?token=s3cre")));
        assert!(g.authorised(&req(&[("authorization", "Bearer s3cret")], "")));
        assert!(g.authorised(&req(&[("x-verityrf-token", "s3cret")], "")));
        assert!(g.authorised(&req(&[("x-observer-token", "s3cret")], "")));
        let remote: IpAddr = "192.0.2.7".parse().unwrap();
        let e = g.check(&req(&[("host", "a")], ""), remote).unwrap_err();
        assert_eq!(e.status, 401);
        // from this machine with a local Host: no token needed (IPv4, IPv6, IPv4-mapped)
        for p in ["127.0.0.1", "::1", "::ffff:127.0.0.1"] {
            let p: IpAddr = p.parse().unwrap();
            assert!(g.check(&req(&[("host", "127.0.0.1:8320")], ""), p).is_ok(), "{p}");
            assert!(g.check(&req(&[("host", "localhost:8320")], ""), p).is_ok(), "{p}");
            // a DNS name pointed at this machine still needs it
            assert_eq!(g.check(&req(&[("host", "rebind.example:8320")], ""), p).unwrap_err().status, 401);
        }
        assert_eq!(g.check(&req(&[("host", "127.0.0.1:8320")], ""), remote).unwrap_err().status, 401);
        assert!(same_secret("", "") && !same_secret("a", "") && !same_secret("ab", "ac"));
    }

    #[test]
    fn binding() {
        let lo: SocketAddr = "127.0.0.1:8320".parse().unwrap();
        let any: SocketAddr = "0.0.0.0:8320".parse().unwrap();
        assert_eq!(bind_check("status", &lo, None, true), Ok(None));
        assert!(bind_check("status", &any, None, true).unwrap_err().contains("needs a token"));
        assert!(bind_check("status", &any, Some(""), true).is_err());
        assert!(bind_check("status", &any, Some("t"), true).unwrap().unwrap().contains("needs the token"));
        assert!(bind_check("observer", &any, None, false).unwrap().unwrap().contains("read-only"));
    }
}
