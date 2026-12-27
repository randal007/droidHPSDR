//! The parts of a link besides its turn rules: timers, the disconnect wishes, FILES staging
//! and reading, the B2F snoop (an "FS" proposal answer and "FQ"), ordered delivery of
//! frames that arrive with a gap, and TEXT inflation of received frames.

use std::collections::VecDeque;

use vara_dsp::compress::{files_units, inflate_raw};

use super::text::decompress;
use super::{Compression, Time, SECOND};

/// Data written within this pause of the last write goes in the same FILES unit.
const FILES_PAUSE: Time = SECOND * 3 / 20;
/// Plaintext per FILES unit.
pub const FILES_CHUNK: usize = 32_500;
const MAX_INFLATED: usize = 50_000;
/// Idle polls of a chat link before an idle Winlink link is closed.
pub const IDLE_POLL: Time = 10 * SECOND;
pub const IDLE_POLL_LIMIT: u32 = 7;
/// Unanswered transmissions with a disconnect pending before QRT.
pub const DISC_TIMEOUT_LIMIT: u32 = 3;

/// Units of `data` (FILES): deflated when smaller.
pub fn files_chunk(data: &[u8]) -> Vec<u8> {
    files_units(data, 6, FILES_CHUNK)
}

/// Queued data before the link comes up, as FILES units.
pub fn chunk_queue(buf: &mut VecDeque<u8>) {
    if !buf.is_empty() {
        let raw: Vec<u8> = buf.drain(..).collect();
        for c in raw.chunks(FILES_CHUNK) {
            buf.extend(files_chunk(c));
        }
    }
}

/// Collects host writes into FILES units.
#[derive(Clone, Debug, Default)]
pub struct FilesStager {
    stage: Vec<u8>,
    flush_at: Option<Time>,
}

impl FilesStager {
    pub fn len(&self) -> usize {
        self.stage.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stage.is_empty()
    }

    pub fn deadline(&self) -> Option<Time> {
        self.flush_at
    }

    pub fn due(&self, now: Time) -> bool {
        self.flush_at.is_some_and(|t| now >= t)
    }

    pub fn push(&mut self, now: Time, data: &[u8], out: &mut VecDeque<u8>) {
        self.stage.extend_from_slice(data);
        self.flush_at = Some(now + FILES_PAUSE);
        while self.stage.len() >= FILES_CHUNK {
            let rest = self.stage.split_off(FILES_CHUNK);
            let c = std::mem::replace(&mut self.stage, rest);
            out.extend(files_chunk(&c));
        }
    }

    pub fn flush(&mut self, out: &mut VecDeque<u8>) {
        self.flush_at = None;
        if !self.stage.is_empty() {
            let c = std::mem::take(&mut self.stage);
            out.extend(files_chunk(&c));
        }
    }
}

/// Splits a received FILES stream into units and inflates them.
#[derive(Clone, Debug, Default)]
pub struct FilesReader {
    buf: Vec<u8>,
}

impl FilesReader {
    pub fn push(&mut self, data: Vec<u8>) -> Vec<Vec<u8>> {
        self.buf.extend(data);
        let mut blocks = Vec::new();
        loop {
            if self.buf.len() < 2 {
                return blocks;
            }
            let len = usize::from(self.buf[0] & 0x7f) << 8 | usize::from(self.buf[1]);
            if self.buf.len() < 2 + len {
                return blocks;
            }
            let deflated = self.buf[0] & 0x80 != 0;
            let body: Vec<u8> = self.buf.drain(..2 + len).skip(2).collect();
            let out = if deflated {
                inflate_raw(&body).filter(|v| v.len() <= MAX_INFLATED).unwrap_or_default()
            } else {
                body
            };
            if !out.is_empty() {
                blocks.push(out);
            }
        }
    }
}

/// What a B2F (Winlink) exchange written by the host says about the link's end.
#[derive(Clone, Copy, Debug, Default)]
pub struct B2fSnoop {
    fs: bool,
    quit: bool,
}

impl B2fSnoop {
    pub fn observe(&mut self, block: &[u8]) {
        self.quit |= block == b"FQ\r";
        self.fs |= block.len() >= 5 && block.starts_with(b"FS ") && block.ends_with(b"\r");
    }

    pub fn fs(&self) -> bool {
        self.fs
    }

    pub fn clear_fs(&mut self) {
        self.fs = false;
    }

    pub fn take_quit(&mut self) -> bool {
        std::mem::take(&mut self.quit)
    }
}

/// Ordered delivery: a second frame received without its first leaves a gap the first's
/// repeat fills.
#[derive(Clone, Debug, Default)]
pub struct Reorder(VecDeque<Option<u8>>);

impl Reorder {
    /// Place `data` after `skip` free slots; returns the bytes now in order.
    pub fn put(&mut self, data: &[u8], skip: usize) -> Vec<u8> {
        let slots = &mut self.0;
        let (mut i, mut free, mut it) = (0, 0, data.iter().peekable());
        while it.peek().is_some() {
            if i == slots.len() {
                slots.push_back(None);
            }
            if slots[i].is_none() {
                if free >= skip {
                    slots[i] = it.next().copied();
                }
                free += 1;
            }
            i += 1;
        }
        let n = slots.iter().take_while(|s| s.is_some()).count();
        slots.drain(..n).flatten().collect()
    }
}

fn fired(t: &mut Option<Time>, now: Time) -> bool {
    let due = t.is_some_and(|t| now >= t);
    if due {
        *t = None;
    }
    due
}

/// A link's timers and buffers besides the turn state.
#[derive(Default, Debug)]
pub struct Link {
    pub reorder: Reorder,
    /// The peer's current turn is TEXT-compressed (from its first frame).
    pub rx_compressed: Option<bool>,
    pub comp: Compression,
    pub files: FilesStager,
    pub b2f: B2fSnoop,
    pub deadline: Option<Time>,
    pub watchdog: Option<Time>,
    pub idle_timer: Option<Time>,
    pub idle_ticks: u32,
    pub disc_now: bool,
    pub disc_after_tx: bool,
    pub disc_timeouts: u32,
    reader: FilesReader,
}

impl Link {
    pub fn next_deadline(&self) -> Option<Time> {
        [self.deadline, self.watchdog, self.idle_timer, self.files.deadline()].into_iter().flatten().min()
    }

    pub fn watchdog_fired(&mut self, now: Time) -> bool {
        fired(&mut self.watchdog, now)
    }

    pub fn deadline_fired(&mut self, now: Time) -> bool {
        fired(&mut self.deadline, now)
    }

    pub fn idle_fired(&mut self, now: Time) -> Option<u32> {
        fired(&mut self.idle_timer, now).then(|| {
            self.idle_ticks += 1;
            self.idle_ticks
        })
    }

    pub fn text(&self) -> bool {
        self.comp == Compression::Text
    }

    pub fn queue(&mut self, now: Time, connected: bool, data: &[u8], buf: &mut VecDeque<u8>) {
        self.b2f.observe(data);
        if connected && self.comp == Compression::Files {
            self.files.push(now, data, buf);
        } else {
            buf.extend(data);
        }
    }

    pub fn start_files(&self, buf: &mut VecDeque<u8>) {
        if self.comp == Compression::Files {
            chunk_queue(buf);
        }
    }

    pub fn inflate(&self, second: bool, compressed: bool, data: Vec<u8>) -> Option<Vec<u8>> {
        if self.text() && !second && compressed { decompress(&data) } else { Some(data) }
    }

    pub fn turn_quit(&mut self, buf: &mut VecDeque<u8>) {
        self.b2f.clear_fs();
        if self.b2f.take_quit() {
            self.disc_after_tx = true;
            buf.clear();
        }
    }

    pub fn wants_qrt(&self, queued: usize) -> bool {
        self.disc_now || self.disc_after_tx && queued + self.files.len() == 0
    }

    pub fn deliver(&mut self, data: &[u8], skip: usize, mut host: impl FnMut(Vec<u8>)) {
        let out = self.reorder.put(data, skip);
        if out.is_empty() {
            return;
        }
        if self.comp != Compression::Files {
            host(out);
            return;
        }
        for b in self.reader.push(out) {
            host(b);
        }
    }
}
