//! The recording writers read back: FLAC through an independent decoder (claxon, and the
//! `flac` tool's own test when it is installed), WAV through its header and samples. Every
//! sample comes back exactly, at both rates and with a short last block.

use std::io::Read;
use std::path::PathBuf;

use verityrf_audio::record::{Format, Sink, CHANNELS, PTT_HIGH};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("verityrf-rec-files-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

/// Three channels like a recording's: noise plus a tone, a burst, a PTT square, with
/// stretches of silence, `n` frames.
fn frames(n: usize) -> Vec<i16> {
    let mut seed = 9u64;
    let mut v = Vec::with_capacity(n * CHANNELS);
    for i in 0..n {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let noise = ((seed >> 52) as i32 - 2048) as f64;
        let rx = noise + 9000.0 * (i as f64 * 0.21).sin();
        let on = (i / 5000) % 3 == 1;
        let tx = if on { 20000.0 * (i as f64 * 0.37).sin() } else { 0.0 };
        v.extend_from_slice(&[rx.round() as i16, tx.round() as i16, if on { PTT_HIGH } else { 0 }]);
    }
    // full-scale extremes survive
    v.extend_from_slice(&[i16::MIN, i16::MAX, PTT_HIGH, i16::MAX, i16::MIN, 0]);
    v
}

fn write(path: &PathBuf, format: Format, rate: u32, x: &[i16]) -> u64 {
    let mut s = Sink::create(path, format, rate).unwrap();
    // in uneven pieces, as the recorder writes
    for c in x.chunks(3 * 1234) {
        s.write(c).unwrap();
    }
    let bytes = s.bytes();
    s.finish().unwrap();
    bytes
}

#[test]
fn flac_round_trip() {
    for rate in [12000u32, 48000] {
        let x = frames(50_001);
        let p = tmp(&format!("rt-{rate}.flac"));
        write(&p, Format::Flac, rate, &x);
        let mut r = claxon::FlacReader::open(&p).unwrap();
        let si = r.streaminfo();
        assert_eq!((si.sample_rate, si.channels, si.bits_per_sample), (rate, 3, 16));
        assert_eq!(si.samples, Some((x.len() / 3) as u64));
        let back: Vec<i16> = r.samples().map(|s| s.unwrap() as i16).collect();
        assert_eq!(back.len(), x.len());
        assert!(back == x, "samples differ");
        let size = std::fs::metadata(&p).unwrap().len();
        // smaller than the raw samples
        assert!(size < (x.len() * 2) as u64 * 3 / 4, "{size}");
        if std::process::Command::new("flac").arg("--version").output().is_ok() {
            let o = std::process::Command::new("flac").args(["-t", "-s"]).arg(&p).output().unwrap();
            assert!(o.status.success(), "flac -t: {}", String::from_utf8_lossy(&o.stderr));
        }
        std::fs::remove_file(&p).ok();
    }
}

#[test]
fn flac_silence_is_tiny() {
    // ten minutes of receive silence, no transmission: constant subframes
    let p = tmp("silence.flac");
    let x = vec![0i16; 12000 * 600 * 3];
    write(&p, Format::Flac, 12000, &x);
    let size = std::fs::metadata(&p).unwrap().len();
    assert!(size < 64 * 1024, "{size}");
    let mut r = claxon::FlacReader::open(&p).unwrap();
    assert_eq!(r.streaminfo().samples, Some(12000 * 600));
    assert!(r.samples().all(|s| s.unwrap() == 0));
    std::fs::remove_file(&p).ok();
}

#[test]
fn wav_round_trip() {
    let x = frames(30_000);
    let p = tmp("rt.wav");
    let bytes = write(&p, Format::Wav, 12000, &x);
    let mut b = Vec::new();
    std::fs::File::open(&p).unwrap().read_to_end(&mut b).unwrap();
    assert_eq!(b.len() as u64, bytes);
    assert_eq!(&b[..4], b"RIFF");
    assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize, b.len() - 8);
    assert_eq!(u16::from_le_bytes([b[20], b[21]]), 1);
    assert_eq!(u16::from_le_bytes([b[22], b[23]]), 3);
    assert_eq!(u32::from_le_bytes(b[24..28].try_into().unwrap()), 12000);
    assert_eq!(&b[36..40], b"data");
    assert_eq!(u32::from_le_bytes(b[40..44].try_into().unwrap()) as usize, x.len() * 2);
    let back: Vec<i16> = b[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    assert!(back == x);
    std::fs::remove_file(&p).ok();
}
