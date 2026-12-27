//! The engine's log files offered on the status port: the `logs` endpoint lists them and
//! `GET /logs/NAME` sends one (`crate::web`).
//!
//! The files are the ones the engine writes:
//! * `activity`: the activity log (`log.activity_file`, verityrf.log by default);
//! * `host`: the host log (`log.host_file`, host.log);
//! * `main`: standard error when it is a regular file (the engine's log lines, the service's
//!   or a `2> FILE` redirection), where its path is known (Linux, Windows);
//!
//! each with its rotated copies `NAME.1` … `NAME.100` that exist. A file is listed under its
//! plain file name; when two of them share a file name, each is listed as `KIND-NAME`. Only a
//! name from the list is sent, so no other file of the machine can be named.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::web::FileBody;

/// The most rotated copies looked for beside a log (`log.keep`'s highest value).
pub const MAX_ROTATED: u32 = 100;

/// The content type of a log file.
pub const CONTENT_TYPE: &str = "text/plain; charset=utf-8";

/// The engine's log files.
#[derive(Default)]
pub struct LogFiles {
    /// (kind, path) of each log the engine writes.
    files: Vec<(&'static str, PathBuf)>,
    /// Standard error is listed as `main` when it is a regular file.
    stderr: bool,
    /// Standard error's path when last found to be a regular file.
    stderr_seen: Mutex<Option<PathBuf>>,
}

/// One file of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The name it is listed and downloaded under.
    pub name: String,
    /// "main", "host" or "activity".
    pub kind: &'static str,
    pub path: PathBuf,
    pub size: u64,
    /// Seconds since 1970 (UTC).
    pub modified: f64,
    /// 0: the file being written; n: the rotated copy `NAME.n`.
    pub rotation: u32,
}

impl LogFiles {
    /// The logs at `files` ((kind, path)), and standard error as `main` when `stderr` and it is
    /// a regular file.
    pub fn new(files: Vec<(&'static str, PathBuf)>, stderr: bool) -> LogFiles {
        LogFiles { files, stderr, stderr_seen: Mutex::new(None) }
    }

    /// (kind, path) of each log, standard error first; one entry per path.
    pub fn sources(&self) -> Vec<(&'static str, PathBuf)> {
        let mut out: Vec<(&'static str, PathBuf)> = Vec::new();
        if self.stderr {
            let mut seen = self.stderr_seen.lock().unwrap();
            if let Some(p) = stderr_path() {
                *seen = Some(p);
            }
            if let Some(p) = seen.clone() {
                out.push(("main", p));
            }
        }
        for (k, p) in &self.files {
            if !out.iter().any(|(_, q)| same_file(q, p)) {
                out.push((k, p.clone()));
            }
        }
        out
    }

    /// The files that exist: each log, then its rotated copies, oldest last.
    pub fn list(&self) -> Vec<Entry> {
        let src = self.sources();
        let base = |p: &Path| p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut out = Vec::new();
        for (kind, path) in &src {
            let b = base(path);
            if b.is_empty() {
                continue;
            }
            let shared = src.iter().filter(|(_, q)| base(q) == b).count() > 1;
            let shown = if shared { format!("{kind}-{b}") } else { b };
            for n in 0..=MAX_ROTATED {
                let p = if n == 0 { path.clone() } else { verityrf_log::file::rotated(path, n) };
                let Ok(m) = std::fs::metadata(&p) else { continue };
                if !m.is_file() {
                    continue;
                }
                let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| (d.as_secs_f64() * 1000.0).round() / 1000.0).unwrap_or(0.0);
                let name = if n == 0 { shown.clone() } else { format!("{shown}.{n}") };
                out.push(Entry { name, kind, path: p, size: m.len(), modified, rotation: n });
            }
        }
        out
    }

    /// The `logs` endpoint's answer.
    pub fn json(&self) -> Value {
        let files = self.list();
        let total: u64 = files.iter().map(|e| e.size).sum();
        let logs: Vec<Value> = self.sources().iter()
            .map(|(k, p)| json!({"kind": k, "path": p.display().to_string()}))
            .collect();
        let mut v = json!({
            "logs": logs,
            "total_bytes": total,
            "files": files.iter().map(|e| json!({
                "name": e.name,
                "kind": e.kind,
                "path": e.path.display().to_string(),
                "size": e.size,
                "modified": e.modified,
                "rotation": e.rotation,
                "current": e.rotation == 0,
            })).collect::<Vec<_>>(),
        });
        if v["logs"].as_array().is_some_and(|a| a.is_empty()) {
            v["note"] = json!("this engine writes no log files (log.level off, log.host_file and \
                               log.activity_file off, standard error not a file)");
        }
        v
    }

    /// The file `/logs/NAME` sends: `name` from [`LogFiles::list`]; Err: the HTTP status and
    /// why. The file being written is sent as written so far, marked `X-VerityRF-Writing: 1`.
    pub fn open(&self, name: &str) -> Result<FileBody, (u16, String)> {
        if !crate::record::plain_name(name) {
            return Err((400, format!("{name:?}: a plain file name from the list is needed (no '/', '\\' or '..')")));
        }
        let e = self.list().into_iter().find(|e| e.name == name)
            .ok_or_else(|| (404, format!("{name}: not a log file of this engine (the logs endpoint lists them)")))?;
        let file = std::fs::File::open(&e.path).map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => (404, format!("{name}: no such log file")),
            _ => (500, format!("{name}: {err}")),
        })?;
        let m = file.metadata().map_err(|err| (500, format!("{name}: {err}")))?;
        if !m.is_file() {
            return Err((404, format!("{name}: no such log file")));
        }
        let headers = if e.rotation == 0 {
            vec![("X-VerityRF-Writing".to_string(), "1".to_string())]
        } else {
            Vec::new()
        };
        Ok(FileBody { file, len: m.len(), ctype: CONTENT_TYPE, name: e.name, headers })
    }
}

/// `a` and `b` name the same file (the same path, or the same file when both exist).
fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// Standard error's path when it is a regular file whose path is known.
pub fn stderr_path() -> Option<PathBuf> {
    let p = stderr_path_os()?;
    std::fs::metadata(&p).ok().filter(|m| m.is_file()).map(|_| p)
}

#[cfg(target_os = "linux")]
fn stderr_path_os() -> Option<PathBuf> {
    let p = std::fs::read_link("/proc/self/fd/2").ok()?;
    (p.is_absolute() && !p.to_string_lossy().ends_with(" (deleted)")).then_some(p)
}

#[cfg(windows)]
fn stderr_path_os() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{GetFileType, GetFinalPathNameByHandleW, FILE_TYPE_DISK};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE};
    // SAFETY: the handle is the process's own and is only queried; the buffer is as long as
    // the length passed
    unsafe {
        let h = GetStdHandle(STD_ERROR_HANDLE);
        if h.is_null() || h == INVALID_HANDLE_VALUE || GetFileType(h) != FILE_TYPE_DISK {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let n = GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, 0) as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        let s = std::ffi::OsString::from_wide(&buf[..n]).to_string_lossy().into_owned();
        // `\\?\C:\…` → `C:\…`; `\\?\UNC\server\share\…` → `\\server\share\…`
        let s = match s.strip_prefix(r"\\?\") {
            Some(r) => match r.strip_prefix(r"UNC\") {
                Some(u) => format!(r"\\{u}"),
                None => r.to_string(),
            },
            None => s,
        };
        Some(PathBuf::from(s))
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn stderr_path_os() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("verityrf-logfiles-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lists_current_and_rotated() {
        let d = dir("list");
        std::fs::write(d.join("verityrf.log"), "a\n").unwrap();
        std::fs::write(d.join("verityrf.log.1"), "bb\n").unwrap();
        std::fs::write(d.join("verityrf.log.3"), "ccc\n").unwrap();
        std::fs::write(d.join("host.log.1"), "h\n").unwrap();
        std::fs::write(d.join("other.log"), "x\n").unwrap();
        let l = LogFiles::new(vec![("activity", d.join("verityrf.log")), ("host", d.join("host.log"))], false);
        let names: Vec<(String, &str, u32, u64)> = l.list().into_iter().map(|e| (e.name, e.kind, e.rotation, e.size)).collect();
        assert_eq!(names, vec![
            ("verityrf.log".to_string(), "activity", 0, 2),
            ("verityrf.log.1".to_string(), "activity", 1, 3),
            ("verityrf.log.3".to_string(), "activity", 3, 4),
            ("host.log.1".to_string(), "host", 1, 2),
        ]);
        let v = l.json();
        assert_eq!(v["total_bytes"], 11);
        assert_eq!(v["files"][0]["current"], true);
        assert_eq!(v["files"][1]["current"], false);
        assert!(v.get("note").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn same_names_get_the_kind() {
        let d = dir("same");
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::create_dir_all(d.join("b")).unwrap();
        std::fs::write(d.join("a/x.log"), "1").unwrap();
        std::fs::write(d.join("b/x.log"), "22").unwrap();
        std::fs::write(d.join("b/x.log.1"), "333").unwrap();
        let l = LogFiles::new(vec![("activity", d.join("a/x.log")), ("host", d.join("b/x.log"))], false);
        let names: Vec<String> = l.list().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["activity-x.log", "host-x.log", "host-x.log.1"]);
        assert_eq!(l.open("host-x.log.1").unwrap().len, 3);
        assert_eq!(l.open("x.log").err().map(|e| e.0), Some(404));
        // one file named twice is listed once
        let l = LogFiles::new(vec![("activity", d.join("a/x.log")), ("host", d.join("a/../a/x.log"))], false);
        assert_eq!(l.list().len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn open_only_listed_names() {
        let d = dir("open");
        std::fs::write(d.join("host.log"), "line\n").unwrap();
        std::fs::write(d.join("secret.txt"), "no").unwrap();
        let l = LogFiles::new(vec![("host", d.join("host.log"))], false);
        let f = l.open("host.log").unwrap();
        assert_eq!((f.len, f.ctype, f.headers.len()), (5, CONTENT_TYPE, 1));
        for bad in ["../host.log", "a/host.log", "a\\host.log", "..", "", ".host.log"] {
            assert_eq!(l.open(bad).err().map(|e| e.0), Some(400), "{bad}");
        }
        for missing in ["secret.txt", "host.log.1", "host.log.0"] {
            assert_eq!(l.open(missing).err().map(|e| e.0), Some(404), "{missing}");
        }
        assert!(LogFiles::default().json()["note"].is_string());
        let _ = std::fs::remove_dir_all(&d);
    }
}
