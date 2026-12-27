//! The input from standard input (`audio.input = "-"`): raw 32-bit float little-endian mono
//! samples at [`crate::RATE`] (48 kHz), the input's own format, fed to the input as they come.
//! The stream should arrive in real time (a sound program, an SDR); its arrival times are the
//! input's clock.
//!
//! One reader thread serves the process: it feeds the input set last ([`attach`]), so an engine
//! restarted in the same process takes the stream over. At the end of standard input the reader
//! stops and the input goes quiet (the engine reports its sound card missing).

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use crate::{Input, BLOCK};

/// The input name that means standard input.
pub const NAME: &str = "-";

/// `name` is standard input.
pub fn is_stdin(name: &str) -> bool {
    name.trim() == NAME
}

static TARGET: Mutex<Option<Weak<Input>>> = Mutex::new(None);
static READER: OnceLock<()> = OnceLock::new();
static RESERVED: AtomicBool = AtomicBool::new(false);

/// Standard input carries something else (a parent process's commands): [`attach`] refuses.
pub fn reserve() {
    RESERVED.store(true, Ordering::SeqCst);
}

/// Feed standard input to `input` from now on (the reader started on the first call).
pub fn attach(input: &Arc<Input>) -> Result<(), String> {
    if RESERVED.load(Ordering::SeqCst) {
        return Err("standard input carries the app's commands here (the engine started by the app): use a sound device".into());
    }
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::downgrade(input));
    READER.get_or_init(|| {
        let _ = std::thread::Builder::new().name("verityrf-stdin".into()).spawn(|| read(std::io::stdin().lock()));
    });
    Ok(())
}

/// Read `src` in blocks of samples and feed each to the input attached.
fn read(mut src: impl Read) {
    let mut buf = vec![0u8; BLOCK * 4];
    let mut have = 0usize;
    let mut x = Vec::with_capacity(BLOCK);
    loop {
        match src.read(&mut buf[have..]) {
            Ok(0) => {
                log::warn!("audio input: standard input ended");
                return;
            }
            Ok(n) => have += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                log::warn!("audio input: standard input: {e}");
                return;
            }
        }
        let whole = have - have % 4;
        x.clear();
        x.extend(buf[..whole].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)));
        buf.copy_within(whole..have, 0);
        have -= whole;
        if x.is_empty() {
            continue;
        }
        let target = TARGET.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(Weak::upgrade);
        if let Some(i) = target {
            i.feed(&x);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_fed_across_reads() {
        // f32 LE samples split at odd byte counts reach the input whole and in order
        let samples: Vec<f32> = (0..BLOCK * 3).map(|i| (i as f32 / 1000.0).sin() * 0.5).collect();
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        struct Odd(Vec<u8>, usize);
        impl Read for Odd {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                let n = 7.min(b.len()).min(self.0.len() - self.1);
                b[..n].copy_from_slice(&self.0[self.1..self.1 + n]);
                self.1 += n;
                Ok(n)
            }
        }
        let input = Arc::new(Input::link());
        *TARGET.lock().unwrap() = Some(Arc::downgrade(&input));
        read(Odd(bytes, 0));
        assert_eq!(input.n(), samples.len() as i64);
        assert_eq!(input.audio(0, samples.len() as i64), samples);
    }
}
