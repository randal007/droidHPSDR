//! The logger's standard error: a descriptor of its own (Unix: a duplicate of descriptor 2, so
//! its lines still come out while descriptor 2 is on /dev/null around a device enumeration),
//! and, when standard error is a regular file, that file's size cap: at the cap it is rotated
//! (Linux: renamed `NAME.1` …, a new file put on descriptors 2 and 1 where they had the old
//! one) or, where its name is not known, cut to nothing.

use std::io::{self, Write};

use crate::file::Cap;

/// The writer to standard error a logger uses.
pub struct StderrSink {
    #[cfg(unix)]
    f: Option<std::fs::File>,
    #[cfg(unix)]
    regular: bool,
    /// The file last rotated away (device, inode): descriptors 2 and 1 found on it again (put
    /// back by a redirection made before the rotation) are moved to the current file.
    #[cfg(unix)]
    old: Option<(u64, u64)>,
    cap: Cap,
}

#[cfg(unix)]
struct Stat {
    id: (u64, u64),
    regular: bool,
    size: u64,
}

#[cfg(unix)]
fn stat(fd: i32) -> Option<Stat> {
    // SAFETY: fstat writes the struct it is given
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut st) } != 0 {
        return None;
    }
    Some(Stat {
        id: (st.st_dev as u64, st.st_ino as u64),
        regular: (st.st_mode as u32 & libc::S_IFMT as u32) == libc::S_IFREG as u32,
        size: st.st_size as u64,
    })
}

impl StderrSink {
    /// Standard error as it is now, with `cap` when it is a regular file.
    pub fn new(cap: Cap) -> StderrSink {
        #[cfg(unix)]
        {
            use std::os::fd::FromRawFd;
            // SAFETY: a new descriptor owned by the file made of it
            let fd = unsafe { libc::dup(2) };
            let f = (fd >= 0).then(|| unsafe { std::fs::File::from_raw_fd(fd) });
            let regular = f.is_some() && stat(fd).is_some_and(|s| s.regular);
            StderrSink { f, regular, old: None, cap }
        }
        #[cfg(not(unix))]
        StderrSink { cap }
    }

    /// Standard error is a regular file with a cap.
    pub fn capped(&self) -> bool {
        #[cfg(unix)]
        {
            self.regular && self.cap.max_bytes > 0
        }
        #[cfg(not(unix))]
        {
            false
        }
    }

    /// Before writing `n` bytes: rotate a file at its cap.
    #[cfg(unix)]
    fn before(&mut self, n: usize) {
        use std::os::fd::AsRawFd;
        if !self.capped() {
            return;
        }
        let Some(f) = &self.f else { return };
        let fd = f.as_raw_fd();
        if let Some(old) = self.old {
            for t in [2, 1] {
                if stat(t).is_some_and(|s| s.id == old) {
                    // SAFETY: both descriptors are open
                    unsafe { libc::dup2(fd, t) };
                }
            }
        }
        let Some(st) = stat(fd) else { return };
        if st.size == 0 || st.size + n as u64 <= self.cap.max_bytes {
            return;
        }
        if self.rotate(fd, st.id) {
            return;
        }
        // its name unknown: cut to nothing
        // SAFETY: descriptor open; the offset is shared with every duplicate
        unsafe {
            libc::ftruncate(fd, 0);
            libc::lseek(fd, 0, libc::SEEK_SET);
        }
    }

    /// Rename the file behind `fd` (identity `id`) to NAME.1 and put a new NAME on `fd` and on
    /// descriptors 2 and 1 where they had it.
    #[cfg(unix)]
    fn rotate(&mut self, fd: i32, id: (u64, u64)) -> bool {
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            let Ok(p) = std::fs::read_link(format!("/proc/self/fd/{fd}")) else { return false };
            if !p.is_absolute() || p.to_string_lossy().ends_with(" (deleted)") {
                return false;
            }
            if crate::file::shift(&p, self.cap.keep).is_err() {
                return false;
            }
            let Ok(nf) = std::fs::OpenOptions::new().create(true).append(true).open(&p) else { return false };
            let nfd = nf.as_raw_fd();
            for t in [2, 1] {
                if stat(t).is_some_and(|s| s.id == id) {
                    // SAFETY: both descriptors are open
                    unsafe { libc::dup2(nfd, t) };
                }
            }
            // SAFETY: both open; `fd` (owned by self.f) now names the new file
            unsafe { libc::dup2(nfd, fd) };
            self.old = Some(id);
            true
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (fd, id);
            false
        }
    }
}

impl Write for StderrSink {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        #[cfg(unix)]
        {
            self.before(b.len());
            if let Some(f) = &mut self.f {
                return f.write(b);
            }
        }
        io::stderr().write(b)
    }

    fn flush(&mut self) -> io::Result<()> {
        #[cfg(unix)]
        if let Some(f) = &mut self.f {
            return f.flush();
        }
        io::stderr().flush()
    }
}
