//! A 16-bit PCM WAV writer (format tag 1, any number of channels). The RIFF and data sizes are
//! rewritten by [`WavWriter::update`] (call it now and then, so a file cut short by a crash still
//! reads to the last update) and by [`WavWriter::finish`].

use std::io::{self, Seek, SeekFrom, Write};

/// The largest data chunk a WAV file can describe.
pub const MAX_DATA: u64 = u32::MAX as u64 - 64;

pub struct WavWriter<W: Write + Seek> {
    w: W,
    channels: u16,
    data: u64,
}

const HEADER: u64 = 44;

impl<W: Write + Seek> WavWriter<W> {
    pub fn new(mut w: W, rate: u32, channels: u16) -> io::Result<Self> {
        let mut h = Vec::with_capacity(HEADER as usize);
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&36u32.to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes());
        h.extend_from_slice(&channels.to_le_bytes());
        h.extend_from_slice(&rate.to_le_bytes());
        h.extend_from_slice(&(rate * 2 * channels as u32).to_le_bytes());
        h.extend_from_slice(&(2 * channels).to_le_bytes());
        h.extend_from_slice(&16u16.to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&0u32.to_le_bytes());
        w.write_all(&h)?;
        Ok(WavWriter { w, channels, data: 0 })
    }

    pub fn bytes(&self) -> u64 {
        HEADER + self.data
    }

    pub fn samples(&self) -> u64 {
        self.data / (2 * self.channels as u64)
    }

    /// Interleaved frames.
    pub fn write(&mut self, interleaved: &[i16]) -> io::Result<()> {
        let mut b = Vec::with_capacity(interleaved.len() * 2);
        for v in interleaved {
            b.extend_from_slice(&v.to_le_bytes());
        }
        self.w.write_all(&b)?;
        self.data += b.len() as u64;
        Ok(())
    }

    /// Rewrite the sizes in the header for what has been written.
    pub fn update(&mut self) -> io::Result<()> {
        let d = self.data.min(MAX_DATA) as u32;
        self.w.flush()?;
        let end = self.w.stream_position()?;
        self.w.seek(SeekFrom::Start(4))?;
        self.w.write_all(&(36 + d).to_le_bytes())?;
        self.w.seek(SeekFrom::Start(40))?;
        self.w.write_all(&d.to_le_bytes())?;
        self.w.seek(SeekFrom::Start(end))?;
        self.w.flush()
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.update()?;
        Ok(self.w)
    }
}
