//! Log files with a size cap: at the cap the file is renamed `NAME.1` (the older ones
//! `NAME.2` … `NAME.keep`, the oldest removed) and a new one is started.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// A log file's size cap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cap {
    /// The size at which the file is rotated, bytes (0: no cap).
    pub max_bytes: u64,
    /// Rotated files kept beside it (`NAME.1` … `NAME.keep`).
    pub keep: u32,
}

/// The size cap of each log file by default, MB.
pub const MAX_MB: u64 = 5;
/// Rotated log files kept by default.
pub const KEEP: u32 = 2;

impl Cap {
    /// `max_mb` MB (0: no cap), `keep` rotated files.
    pub fn mb(max_mb: u64, keep: u32) -> Cap {
        Cap { max_bytes: max_mb.saturating_mul(1 << 20), keep }
    }

    /// No cap.
    pub fn none() -> Cap {
        Cap { max_bytes: 0, keep: 0 }
    }

    /// The most the file and its rotated files take together, bytes (None: no cap), for lines
    /// of at most `line` bytes.
    pub fn bound(&self, line: u64) -> Option<u64> {
        (self.max_bytes > 0).then(|| (self.max_bytes + line) * (1 + self.keep as u64))
    }
}

impl Default for Cap {
    fn default() -> Cap {
        Cap::mb(MAX_MB, KEEP)
    }
}

/// `path` with `.n` appended.
pub fn rotated(path: &Path, n: u32) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(format!(".{n}"));
    PathBuf::from(s)
}

/// Move `path` to `path.1` and each `path.n` to `path.n+1`; `path.keep` is replaced, and with
/// `keep` 0 `path` is removed.
pub fn shift(path: &Path, keep: u32) -> io::Result<()> {
    if keep == 0 {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    for n in (1..keep).rev() {
        let from = rotated(path, n);
        if from.exists() {
            std::fs::rename(&from, rotated(path, n + 1))?;
        }
    }
    std::fs::rename(path, rotated(path, 1))
}

/// A log file written a line at a time, rotated at its cap.
pub struct RotatingFile {
    path: PathBuf,
    f: File,
    size: u64,
    cap: Cap,
}

impl RotatingFile {
    /// Open `path` for appending (its folder made when missing).
    pub fn open(path: &Path, cap: Cap) -> io::Result<RotatingFile> {
        if let Some(d) = path.parent() {
            if !d.as_os_str().is_empty() {
                std::fs::create_dir_all(d)?;
            }
        }
        let f = OpenOptions::new().create(true).append(true).open(path)?;
        let size = f.metadata()?.len();
        Ok(RotatingFile { path: path.to_path_buf(), f, size, cap })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file's size as written through this, bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Append `text` and a newline (a file at its cap is rotated first).
    pub fn line(&mut self, text: &str) -> io::Result<()> {
        let mut b = Vec::with_capacity(text.len() + 1);
        b.extend_from_slice(text.as_bytes());
        b.push(b'\n');
        self.write_block(&b)
    }

    /// Append `b`, whole lines (a file at its cap is rotated first).
    pub fn write_block(&mut self, b: &[u8]) -> io::Result<()> {
        if self.cap.max_bytes > 0 && self.size > 0 && self.size + b.len() as u64 > self.cap.max_bytes {
            self.rotate()?;
        }
        self.f.write_all(b)?;
        self.size += b.len() as u64;
        Ok(())
    }

    /// Rotate now: the file becomes `NAME.1` and a new one is started.
    pub fn rotate(&mut self) -> io::Result<()> {
        let _ = self.f.flush();
        shift(&self.path, self.cap.keep)?;
        self.f = OpenOptions::new().create(true).append(true).open(&self.path)?;
        self.size = self.f.metadata()?.len();
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.f.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("verityrf-log-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn total(d: &Path) -> (u64, usize) {
        let mut n = 0;
        let mut files = 0;
        for e in std::fs::read_dir(d).unwrap() {
            n += e.unwrap().metadata().unwrap().len();
            files += 1;
        }
        (n, files)
    }

    #[test]
    fn rotates_at_the_cap_and_keeps_some() {
        let d = dir("rot");
        let p = d.join("host.log");
        let cap = Cap { max_bytes: 10_000, keep: 2 };
        let mut f = RotatingFile::open(&p, cap).unwrap();
        let line = "x".repeat(99);
        for _ in 0..10_000 {
            f.line(&line).unwrap();
            assert!(f.size() <= 10_000);
        }
        // 1 MB written, 30 kB kept: the file and two rotated ones, whole lines each
        let (n, files) = total(&d);
        assert_eq!(files, 3);
        assert!(n <= cap.bound(100).unwrap(), "{n}");
        assert!(n >= 25_000, "{n}");
        for q in [p.clone(), rotated(&p, 1), rotated(&p, 2)] {
            let s = std::fs::read_to_string(&q).unwrap();
            assert!(s.lines().all(|l| l == line));
        }
        assert!(!rotated(&p, 3).exists());
        // an existing file's size counts: a reopened file goes on from where it was
        drop(f);
        let f = RotatingFile::open(&p, cap).unwrap();
        assert_eq!(f.size(), std::fs::metadata(&p).unwrap().len());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn keep_none_and_no_cap() {
        let d = dir("keep0");
        let p = d.join("a.log");
        let mut f = RotatingFile::open(&p, Cap { max_bytes: 1000, keep: 0 }).unwrap();
        for _ in 0..1000 {
            f.line("0123456789").unwrap();
        }
        assert_eq!(total(&d).1, 1);
        assert!(total(&d).0 <= 1000);
        let p = d.join("b.log");
        let mut f = RotatingFile::open(&p, Cap::none()).unwrap();
        for _ in 0..1000 {
            f.line("0123456789").unwrap();
        }
        assert_eq!(std::fs::metadata(&p).unwrap().len(), 11_000);
        assert_eq!(Cap::mb(5, 2).bound(0), Some(15 << 20));
        let _ = std::fs::remove_dir_all(&d);
    }
}
