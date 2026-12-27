//! `verityrf-fm`: the VARA FM side of VerityRF, without I/O.
//!
//! * [`level`] — the 17 frame records of FM narrow and wide: OFDM layout, code rate, levels.
//! * [`tables`] — interleavers, marker cells, whitening and phase scrambling from the 24-bit
//!   generator.
//! * [`codec`] — frame bytes to coded bits on the air and back (turbo code, CRC).
//! * [`qam`] — the constellations.
//! * [`frame`] — data frame and connect request bodies.
//! * [`control`] — the three-tone control frames, their codebooks and lead-in.
//! * [`modulator`] — the OFDM transmitter.
//! * [`broadcast`] — KISS broadcasts in broadcast frames.
//! * [`rx`] — the streaming receiver: control-frame detector, OFDM frame search and decoding.
//! * [`arq`] — the FM ARQ session (connect, turns, acknowledgements, level changes).
//!
//! Audio is 48 kHz `f64`; times are sample counts at 48 kHz.
pub mod arq;
pub mod broadcast;
pub mod codec;
pub mod control;
pub mod frame;
pub mod level;
pub mod modulator;
pub mod qam;
pub mod rx;
pub mod station;
pub mod tables;
