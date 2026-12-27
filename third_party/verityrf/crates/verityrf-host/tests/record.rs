//! The recorder: channel alignment (a transmitted burst and its PTT edges on the samples the
//! engine placed them, the received audio of a loopback where it plays), the FLAC/WAV files
//! read back, one file per link with its pre-roll, post-roll, calls in the name and sidecar
//! (no token), rotation under the size cap, the free-space floor and a full disk.

use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK, PTT_OFF_LAG};
use verityrf_audio::record::{Event, Format, Out, PTT_HIGH};
use verityrf_audio::{Input, Output, RATE};
use verityrf_host::config::Config;
use verityrf_host::record::{self, Clock, Core, Mode, Settings, Store};

const T0: f64 = 1_782_000_000.0;
const R: i64 = RATE as i64;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("verityrf-record-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn settings(d: &Path, mode: Mode, format: Format, rate: u32) -> Settings {
    let mut c = Config::default();
    c.host.status_token = "tok-do-not-leak".into();
    Settings { dir: d.to_path_buf(), prefix: "verityrf".into(), format, mode, rate, max_bytes: 0, max_days: 0,
               min_free: 0, config: record::config_summary(&c) }
}

/// Output position w plays at input position w + `off`; input position p is at T0 + p / RATE.
struct FakeClock {
    off: i64,
}

impl Clock for FakeClock {
    fn out_to_in(&self, w: i64) -> Option<i64> {
        Some(w + self.off)
    }
    fn pos_at(&self, t: f64) -> i64 {
        ((t - T0) * RATE as f64).round() as i64
    }
    fn time_at(&self, pos: i64) -> f64 {
        T0 + pos as f64 / RATE as f64
    }
}

/// The disk, with free space set by the test and writes failing past a byte budget.
#[derive(Clone)]
struct FakeDisk {
    free: Arc<AtomicU64>,
    budget: Arc<AtomicU64>,
}

impl FakeDisk {
    fn new() -> Self {
        FakeDisk { free: Arc::new(AtomicU64::new(u64::MAX)), budget: Arc::new(AtomicU64::new(u64::MAX)) }
    }
}

struct Budgeted {
    f: std::fs::File,
    budget: Arc<AtomicU64>,
}

impl Write for Budgeted {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let left = self.budget.load(Ordering::SeqCst);
        if (b.len() as u64) > left {
            return Err(io::Error::new(io::ErrorKind::StorageFull, "No space left on device"));
        }
        self.budget.fetch_sub(b.len() as u64, Ordering::SeqCst);
        self.f.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.f.flush()
    }
}

impl Seek for Budgeted {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        self.f.seek(p)
    }
}

impl Store for FakeDisk {
    fn create(&self, path: &Path) -> io::Result<Box<dyn Out>> {
        Ok(Box::new(Budgeted { f: std::fs::File::create(path)?, budget: self.budget.clone() }))
    }
    fn free(&self, _dir: &Path) -> Option<u64> {
        Some(self.free.load(Ordering::SeqCst))
    }
}

/// Noise at about -40 dBFS.
fn noise(n: usize, seed: &mut u64) -> Vec<f32> {
    (0..n)
        .map(|_| {
            *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((*seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.02
        })
        .collect()
}

/// RX events of 10 ms from input position `from` for `secs`.
fn feed_rx(core: &mut Core, from: i64, secs: f64, seed: &mut u64) -> i64 {
    let n = (secs * RATE as f64) as i64;
    let mut p = from;
    while p < from + n {
        core.handle(Event::Rx { pos: p, x: noise(480, seed) });
        p += 480;
    }
    p
}

fn host(core: &mut Core, pos: i64, kind: &str, text: &str) {
    core.handle(Event::Line { t: T0 + pos as f64 / RATE as f64, source: "host", kind: kind.into(), text: text.into() });
}

/// A file's channels (rx, tx, ptt) and its rate.
fn read(path: &Path) -> (u32, [Vec<i16>; 3]) {
    let (rate, all): (u32, Vec<i16>) = if path.extension().unwrap() == "flac" {
        let mut r = claxon::FlacReader::open(path).unwrap();
        let rate = r.streaminfo().sample_rate;
        assert_eq!(r.streaminfo().channels, 3);
        (rate, r.samples().map(|s| s.unwrap() as i16).collect())
    } else {
        let b = std::fs::read(path).unwrap();
        assert_eq!(u16::from_le_bytes([b[22], b[23]]), 3);
        let rate = u32::from_le_bytes(b[24..28].try_into().unwrap());
        let n = u32::from_le_bytes(b[40..44].try_into().unwrap()) as usize;
        (rate, b[44..44 + n].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
    };
    let ch = |c: usize| all.iter().skip(c).step_by(3).copied().collect::<Vec<i16>>();
    (rate, [ch(0), ch(1), ch(2)])
}

fn first_over(x: &[i16], level: i16) -> Option<usize> {
    x.iter().position(|v| v.abs() > level)
}

fn files(d: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == ext)).collect();
    v.sort();
    v
}

#[test]
fn burst_and_ptt_land_on_the_engine_placement() {
    for (rate, format) in [(12000u32, Format::Flac), (48000, Format::Wav)] {
        let d = dir(&format!("align-{rate}"));
        let off = 7_777;
        let mut core = Core::new(settings(&d, Mode::Run, format, rate), Box::new(FakeClock { off }),
                                 Box::new(FakeDisk::new()));
        let mut seed = 1;
        let mut p = feed_rx(&mut core, 1000, 2.0, &mut seed);
        // a burst at output position 120_000 (input 127_777), 0.5 s, PTT host-style, handed
        // over before the input reaches it
        let (s, n) = (120_000i64, R / 2);
        let burst: Vec<f32> = (0..n).map(|i| 0.1 * ((i as f32) * 0.2).sin() + 0.3).collect();
        core.handle(Event::Ptt { pos: s, on: true });
        core.handle(Event::Ptt { pos: s + n + (PTT_OFF_LAG * RATE as f64) as i64, on: false });
        for (k, c) in burst.chunks(CHUNK).enumerate() {
            core.handle(Event::Tx { pos: s + (k * CHUNK) as i64, x: c.to_vec() });
        }
        p = feed_rx(&mut core, p, 3.0, &mut seed);
        let _ = p;
        core.finish();
        let f = files(&d, format.ext());
        assert_eq!(f.len(), 1, "{f:?}");
        let (r, [rx, tx, ptt]) = read(&f[0]);
        assert_eq!(r, rate);
        let step = (RATE / rate) as i64;
        // the file starts at input position 1000
        let at = |inp: i64| ((inp - 1000) as f64 / step as f64).ceil() as usize;
        let on = at(s + off);
        let off_at = at(s + off + n + (PTT_OFF_LAG * RATE as f64) as i64);
        assert_eq!(ptt.iter().position(|&v| v == PTT_HIGH), Some(on));
        assert_eq!(ptt.iter().rposition(|&v| v == PTT_HIGH), Some(off_at - 1));
        assert!(ptt.iter().all(|&v| v == 0 || v == PTT_HIGH));
        // the burst's onset (a step to 0.25): its first sample over half that level
        let b = first_over(&tx, 4000).unwrap() as i64;
        assert!((b - on as i64).abs() <= 1, "burst at {b}, PTT ON at {on}");
        let last = tx.iter().rposition(|v| v.abs() > 4000).unwrap() as i64;
        assert!((last - (at(s + off + n) as i64 - 1)).abs() <= 1, "burst ends {last}");
        assert!(rx.iter().all(|v| v.abs() < 1000));
        assert_eq!(rx.len() as i64, 5 * R / step);
        let side: serde_json::Value = serde_json::from_slice(&std::fs::read(f[0].with_extension("json")).unwrap()).unwrap();
        assert_eq!(side["stream_position"], 1000);
        assert_eq!(side["rate"], rate);
        assert_eq!(side["channels"], serde_json::json!(["rx", "tx", "ptt"]));
        std::fs::remove_dir_all(&d).ok();
    }
}

/// A gap in the received audio (the input dead for 5 min: not tapped) is written as
/// `MAX_GAP` of silence; the rest is left out of the file, and audio, bursts and PTT edges
/// after it are where the engine placed them on the input's positions less the part left out.
#[test]
fn a_long_dead_stretch_is_left_out_and_the_channels_stay_aligned() {
    for (rate, format) in [(12000u32, Format::Flac), (48000, Format::Wav)] {
        let d = dir(&format!("gap-{rate}"));
        let off = 7_777;
        let mut core = Core::new(settings(&d, Mode::Run, format, rate), Box::new(FakeClock { off }),
                                 Box::new(FakeDisk::new()));
        let mut seed = 3;
        let p = feed_rx(&mut core, 1000, 2.0, &mut seed);
        // the input back after 5 min; a burst handed over before the input reaches it
        let back = p + 300 * R;
        let p = feed_rx(&mut core, back, 0.01, &mut seed);
        let s = back + R / 2 - off;
        let n = R / 4;
        let burst: Vec<f32> = (0..n).map(|i| 0.1 * ((i as f32) * 0.2).sin() + 0.3).collect();
        core.handle(Event::Ptt { pos: s, on: true });
        core.handle(Event::Ptt { pos: s + n, on: false });
        for (k, c) in burst.chunks(CHUNK).enumerate() {
            core.handle(Event::Tx { pos: s + (k * CHUNK) as i64, x: c.to_vec() });
        }
        feed_rx(&mut core, p, 2.99, &mut seed);
        core.finish();
        let f = files(&d, format.ext());
        assert_eq!(f.len(), 1, "{f:?}");
        let (_, [rx, tx, ptt]) = read(&f[0]);
        let step = (RATE / rate) as i64;
        assert_eq!(rx.len() as i64, (2 + 60 + 3) * R / step);
        // the 60 s of silence, then the noise again
        let gap0 = (2 * R / step) as usize;
        let gap1 = (62 * R / step) as usize;
        assert!(rx[gap0 + 10..gap1 - 10].iter().all(|&v| v == 0));
        assert!(rx[gap1 + 10..gap1 + 100].iter().any(|&v| v != 0));
        let left_out = (300 - 60) * R;
        let at = |inp: i64| ((inp - left_out - 1000) as f64 / step as f64).ceil() as usize;
        assert_eq!(ptt.iter().position(|&v| v == PTT_HIGH), Some(at(s + off)));
        let b = first_over(&tx, 4000).unwrap() as i64;
        assert!((b - at(s + off) as i64).abs() <= 1, "burst at {b}, PTT ON at {}", at(s + off));
        std::fs::remove_dir_all(&d).ok();
    }
}

/// `FakeClock` whose answers move by up to 50 ms from call to call (a callback device's
/// clock estimates).
struct JitterClock {
    off: i64,
    calls: Mutex<usize>,
}

impl Clock for JitterClock {
    fn out_to_in(&self, w: i64) -> Option<i64> {
        const J: [i64; 8] = [0, -960, 1440, -240, 2400, 480, -1200, 2160];
        let mut k = self.calls.lock().unwrap();
        *k += 1;
        Some(w + self.off + J[*k % J.len()])
    }
    fn pos_at(&self, t: f64) -> i64 {
        ((t - T0) * RATE as f64).round() as i64
    }
    fn time_at(&self, pos: i64) -> f64 {
        T0 + pos as f64 / RATE as f64
    }
}

#[test]
fn a_burst_in_uneven_chunks_stays_contiguous_under_a_jittering_clock() {
    let d = dir("jitter");
    let off = 5_000;
    let mut core = Core::new(settings(&d, Mode::Run, Format::Wav, 48000),
                             Box::new(JitterClock { off, calls: Mutex::new(0) }), Box::new(FakeDisk::new()));
    let mut seed = 3;
    let mut p = feed_rx(&mut core, 0, 2.0, &mut seed);
    // 1.25 s of a tone that never passes through zero, in callback sizes of 2 to 22 ms
    let (s, n) = (100_000i64, 60_000usize);
    let burst: Vec<f32> = (0..n).map(|i| 0.3 + 0.2 * ((i as f32) * 0.05).sin()).collect();
    let sizes = [96usize, 1056, 192, 480, 240, 960, 144, 288];
    let mut k = 0;
    let mut i = 0;
    while k < n {
        let m = sizes[i % sizes.len()].min(n - k);
        core.handle(Event::Tx { pos: s + k as i64, x: burst[k..k + m].to_vec() });
        if k == 0 {
            // the engine sends a burst's edges once its first chunk is rendered
            core.handle(Event::Ptt { pos: s - 2400, on: true });
            core.handle(Event::Ptt { pos: s + n as i64 + 2160, on: false });
        }
        k += m;
        i += 1;
    }
    p = feed_rx(&mut core, p, 3.0, &mut seed);
    let _ = p;
    core.finish();
    let f = files(&d, "wav");
    let (_, [_, tx, ptt]) = read(&f[0]);
    let a = tx.iter().position(|&v| v != 0).unwrap();
    let b = tx.iter().rposition(|&v| v != 0).unwrap();
    assert_eq!(b + 1 - a, n, "the burst spans {} samples, written {n}", b + 1 - a);
    let want: Vec<i16> = burst.iter().map(|&v| verityrf_audio::record::to_i16(v as f64)).collect();
    assert!(tx[a..=b] == want[..], "the burst is not its samples in order");
    // placed by the clock at its first chunk (jitter at most 50 ms), PTT around it
    assert!(((a as i64) - (s + off)).abs() <= 2400, "burst at {a}");
    let on = ptt.iter().position(|&v| v == PTT_HIGH).unwrap();
    let off_at = ptt.iter().rposition(|&v| v == PTT_HIGH).unwrap();
    assert_eq!(a - on, 2400, "PTT ON {on}, burst {a}");
    assert_eq!(off_at + 1 - (b + 1), 2160, "PTT OFF {off_at}, burst end {b}");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn session_files_with_preroll_postroll_calls_and_sidecar() {
    let d = dir("session");
    let mut core = Core::new(settings(&d, Mode::Session, Format::Flac, 12000), Box::new(FakeClock { off: 0 }),
                             Box::new(FakeDisk::new()));
    let mut seed = 2;
    // 30 s idle: nothing written
    let mut p = feed_rx(&mut core, 0, 30.0, &mut seed);
    assert!(files(&d, "flac").is_empty());
    host(&mut core, p, ">", "CONNECT N1CALL N0CALL");
    p = feed_rx(&mut core, p, 3.0, &mut seed);
    host(&mut core, p, "<", "CONNECTED N1CALL N0CALL 2300");
    core.handle(Event::Line { t: T0 + p as f64 / RATE as f64, source: "activity", kind: "connect".into(),
                              text: "Connected to N0CALL".into() });
    host(&mut core, p, "<", "SN 12.5");
    p = feed_rx(&mut core, p, 4.0, &mut seed);
    host(&mut core, p, "<", "DISCONNECTED");
    let end = p;
    p = feed_rx(&mut core, p, 20.0, &mut seed);
    // a second link
    host(&mut core, p, "<", "PENDING");
    p = feed_rx(&mut core, p, 2.0, &mut seed);
    host(&mut core, p, "<", "CANCELPENDING");
    p = feed_rx(&mut core, p, 5.0, &mut seed);
    let _ = p;
    core.finish();
    let f = files(&d, "flac");
    assert_eq!(f.len(), 2, "{f:?}");
    let name = f[0].file_name().unwrap().to_str().unwrap();
    // 10 s of pre-roll before the CONNECT at 30 s: the file starts at 20 s
    assert_eq!(name, format!("verityrf-{}-N1CALL-N0CALL.flac", record::stamp(T0 + 20.0)));
    assert_eq!(f[1].file_name().unwrap().to_str().unwrap(), format!("verityrf-{}.flac", record::stamp(T0 + 47.0)));
    let (_, [rx, _, _]) = read(&f[0]);
    let secs = rx.len() as f64 / 12000.0;
    // 10 s before, 7 s of link, 2 s after
    assert!((secs - 19.0).abs() < 0.01, "{secs}");
    let _ = end;
    let side: serde_json::Value = serde_json::from_slice(&std::fs::read(f[0].with_extension("json")).unwrap()).unwrap();
    let text = side.to_string();
    assert!(!text.contains("tok-do-not-leak"));
    assert!(side["config"]["host"].get("status_token").is_none());
    assert_eq!(side["caller"], "N1CALL");
    assert_eq!(side["listener"], "N0CALL");
    assert_eq!(side["mode"], "session");
    let host: Vec<(String, String, f64)> = side["host"].as_array().unwrap().iter()
        .map(|l| (l["dir"].as_str().unwrap().to_string(), l["text"].as_str().unwrap().to_string(), l["s"].as_f64().unwrap()))
        .collect();
    assert_eq!(host.iter().map(|h| h.1.as_str()).collect::<Vec<_>>(),
               vec!["CONNECT N1CALL N0CALL", "CONNECTED N1CALL N0CALL 2300", "SN 12.5", "DISCONNECTED"]);
    assert!((host[0].2 - 10.0).abs() < 0.001 && (host[3].2 - 17.0).abs() < 0.001, "{host:?}");
    assert_eq!(side["activity"][0]["text"], "Connected to N0CALL");
    assert_eq!(side["activity"][0]["kind"], "connect");
    let levels = side["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 19);
    let rx_rms = levels[5][1].as_f64().unwrap();
    // white noise at -44.8 dBFS, a fifth of its band kept at 12 kHz
    assert!((-53.0..-50.0).contains(&rx_rms), "{rx_rms}");
    assert!(side["start_utc"].as_str().unwrap().ends_with('Z'));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn rotate_now_closes_the_file_and_lists_it() {
    let d = dir("rotate-now");
    let mut core = Core::new(settings(&d, Mode::Session, Format::Flac, 12000), Box::new(FakeClock { off: 0 }),
                             Box::new(FakeDisk::new()));
    let live = core.live();
    let mut seed = 3;
    let mut p = feed_rx(&mut core, 0, 12.0, &mut seed);
    // between links nothing is written: nothing to rotate
    assert!(core.rotate().unwrap_err().contains("between links"));
    assert!(live.writing().is_none());
    host(&mut core, p, "<", "CONNECTED N1CALL N0CALL 2300");
    p = feed_rx(&mut core, p, 3.0, &mut seed);
    let first = live.writing().expect("a link's file");
    let closed = core.rotate().unwrap();
    // the link's calls name the closed part and carry over to the next
    assert_eq!(closed, format!("{}-N1CALL-N0CALL.flac", first.trim_end_matches(".flac")));
    assert!(d.join(&closed).is_file() && d.join(closed.replace(".flac", ".json")).is_file());
    let second = live.writing().expect("the next part");
    assert_ne!(second, first);
    p = feed_rx(&mut core, p, 2.0, &mut seed);
    host(&mut core, p, "<", "DISCONNECTED");
    let _ = feed_rx(&mut core, p, 5.0, &mut seed);
    assert!(live.writing().is_none());
    let l = record::list(&live);
    let names: Vec<&str> = l["files"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 2, "{l}");
    assert!(names[0] > names[1], "newest first: {names:?}");
    for f in l["files"].as_array().unwrap() {
        assert_eq!((f["caller"].as_str(), f["listener"].as_str()), (Some("N1CALL"), Some("N0CALL")), "{f}");
        assert!(f["json"].as_str().unwrap().ends_with(".json") && f["duration_s"].as_f64().unwrap() > 1.0, "{f}");
    }
    // a plain name only, of this recorder's
    assert_eq!(record::open_recording(&live, "../x.flac").err().unwrap().0, 400);
    assert_eq!(record::open_recording(&live, "verityrf-20000101-000000.flac").err().unwrap().0, 404);
    let o = record::open_recording(&live, &closed).unwrap();
    assert_eq!((o.ctype, o.writing), ("audio/flac", false));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn rotation_keeps_the_folder_under_the_cap() {
    let d = dir("rotate");
    // something older than this run's recordings, and a file that is not a recording
    std::fs::write(d.join("verityrf-20000101-000000.wav"), vec![0u8; 1 << 20]).unwrap();
    std::fs::write(d.join("notes.wav"), vec![0u8; 1 << 20]).unwrap();
    let mut s = settings(&d, Mode::Run, Format::Wav, 48000);
    s.max_bytes = 4 << 20;
    let mut core = Core::new(s, Box::new(FakeClock { off: 0 }), Box::new(FakeDisk::new()));
    let mut seed = 3;
    // 48 kHz x 3 x 16 bit = 288 kB/s: files of 1 MiB (a quarter of the cap) every ~3.6 s
    feed_rx(&mut core, 0, 40.0, &mut seed);
    core.finish();
    let wavs = files(&d, "wav");
    assert!(wavs.iter().any(|p| p.ends_with("notes.wav")));
    assert!(!wavs.iter().any(|p| p.ends_with("verityrf-20000101-000000.wav")), "the oldest was not removed");
    let total: u64 = std::fs::read_dir(&d).unwrap().flatten()
        .filter(|e| record::is_recording(e.file_name().to_str().unwrap(), "verityrf"))
        .map(|e| e.metadata().unwrap().len()).sum();
    assert!(total <= 4 << 20, "{total}");
    assert!(core.closed.len() >= 10, "{}", core.closed.len());
    // the newest files are kept, each with its sidecar, and they follow on without a gap
    let kept: Vec<&PathBuf> = core.closed.iter().filter(|p| p.exists()).collect();
    assert!(kept.len() >= 3);
    let mut pos = None;
    for p in &kept {
        assert!(p.with_extension("json").exists());
        let side: serde_json::Value = serde_json::from_slice(&std::fs::read(p.with_extension("json")).unwrap()).unwrap();
        let sp = side["stream_position"].as_i64().unwrap();
        if let Some(e) = pos {
            assert_eq!(sp, e, "a gap between rotated files");
        }
        pos = Some(sp + side["samples"].as_i64().unwrap());
    }
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn free_space_floor_stops_with_a_warning() {
    let d = dir("floor");
    let disk = FakeDisk::new();
    let mut s = settings(&d, Mode::Run, Format::Flac, 12000);
    s.min_free = 500 << 20;
    let mut core = Core::new(s.clone(), Box::new(FakeClock { off: 0 }), Box::new(disk.clone()));
    let mut seed = 4;
    let p = feed_rx(&mut core, 0, 12.0, &mut seed);
    assert!(core.current().is_some() && core.take_warnings().is_empty());
    disk.free.store(100 << 20, Ordering::SeqCst);
    feed_rx(&mut core, p, 12.0, &mut seed);
    assert!(core.stopped());
    let w = core.take_warnings();
    assert_eq!(w.len(), 1);
    assert!(w[0].starts_with("Recording stopped: 100 MB free on") && w[0].contains("log.record_min_free_mb = 500"), "{w:?}");
    // what was written stays readable
    let f = files(&d, "flac");
    assert_eq!(f.len(), 1);
    let (_, [rx, _, _]) = read(&f[0]);
    assert!(rx.len() > 12 * 12000);
    // nothing more is written
    let before = std::fs::metadata(&f[0]).unwrap().len();
    feed_rx(&mut core, p + 12 * R, 10.0, &mut seed);
    core.finish();
    assert_eq!(std::fs::metadata(&f[0]).unwrap().len(), before);
    assert!(core.take_warnings().is_empty());
    // under the floor at the start: not started
    let d2 = dir("floor2");
    let mut s2 = s;
    s2.dir = d2.clone();
    let mut core = Core::new(s2, Box::new(FakeClock { off: 0 }), Box::new(disk));
    feed_rx(&mut core, 0, 1.0, &mut seed);
    assert!(core.stopped());
    assert!(core.take_warnings()[0].starts_with("Recording not started: 100 MB free"));
    assert!(files(&d2, "flac").is_empty());
    std::fs::remove_dir_all(&d).ok();
    std::fs::remove_dir_all(&d2).ok();
}

#[test]
fn a_full_disk_stops_recording_not_the_modem() {
    let d = dir("full");
    let disk = FakeDisk::new();
    disk.budget.store(300_000, Ordering::SeqCst);
    let mut core = Core::new(settings(&d, Mode::Run, Format::Wav, 12000), Box::new(FakeClock { off: 0 }),
                             Box::new(disk));
    let mut seed = 5;
    feed_rx(&mut core, 0, 20.0, &mut seed);
    assert!(core.stopped());
    let w = core.take_warnings();
    assert!(w.len() == 1 && w[0].starts_with("Recording stopped: writing") && w[0].contains("No space left"), "{w:?}");
    core.finish();
    assert!(files(&d, "wav").len() == 1);
    std::fs::remove_dir_all(&d).ok();
}

/// A loopback in this process: the output writer's audio fed back as the input at the moment
/// it plays (no device queue), the recorder on both. The received copy of a burst lands on
/// the transmitted one; the burst and its PTT edges on the samples `play` placed them.
#[test]
fn loopback_recording_lines_up() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("loopback");
    let input = Arc::new(Input::link());
    let shared = OutputShared::new(0.0, CHUNK, Some(input.clone()));
    let inp = input.clone();
    let _w = spawn_clock_writer(shared.clone(), Some(Box::new(move |x: &[f32]| inp.feed(x))));
    assert!(shared.wait_started(2.0));
    let hub = verityrf_host::hub::Hub::new(verityrf_host::Host::new(), None);
    let rec = record::Recorder::start(settings(&d, Mode::Run, Format::Flac, 12000), input.clone(),
                                      shared.clone(), &hub);
    let out = Output::new(shared.clone(), None);
    std::thread::sleep(std::time::Duration::from_millis(500));
    let n = R / 4;
    let burst: Vec<f32> = (0..n).map(|i| 0.4 * ((i as f32) * 0.13).sin()).collect();
    let (s, e) = out.play(burst, None, 0.0, |_| {});
    std::thread::sleep(std::time::Duration::from_millis(800));
    let p_s = shared.input_pos(s, &input).unwrap();
    rec.stop();
    let f = files(&d, "flac");
    assert_eq!(f.len(), 1);
    let side: serde_json::Value = serde_json::from_slice(&std::fs::read(f[0].with_extension("json")).unwrap()).unwrap();
    let start = side["stream_position"].as_i64().unwrap();
    let (_, [rx, tx, ptt]) = read(&f[0]);
    let at = |inp: i64| ((inp - start) as f64 / 4.0).ceil() as i64;
    assert_eq!(ptt.iter().position(|&v| v == PTT_HIGH).map(|v| v as i64), Some(at(p_s)));
    let off_at = at(p_s + (e - s) + (PTT_OFF_LAG * RATE as f64) as i64);
    assert_eq!(ptt.iter().rposition(|&v| v == PTT_HIGH).map(|v| v as i64), Some(off_at - 1));
    let t_on = first_over(&tx, 2000).unwrap() as i64;
    assert!((t_on - at(p_s)).abs() <= 2, "tx {t_on} vs {}", at(p_s));
    let r_on = first_over(&rx, 2000).unwrap() as i64;
    // the input's clock is the earliest arrival of 256-sample writes: within a write
    eprintln!("loopback: rx onset {r_on}, tx onset {t_on} ({:+.2} ms)", (r_on - t_on) as f64 / 12.0);
    assert!((r_on - t_on).abs() <= 64 + 2, "rx {r_on} vs tx {t_on}");
    assert_eq!(side["dropped_events"], 0);
    std::fs::remove_dir_all(&d).ok();
}

static SERIAL: Mutex<()> = Mutex::new(());

/// PulseAudio null-sink loopback with the recorder on (VERITYRF_TEST_SINK=<sink>, loaded by the
/// caller): bursts land where asked to 5 ms, play whole (no underrun, no glitch on the monitor),
/// none late, nothing dropped; in the recording each burst is on channel 2 at its PTT ON edge
/// and comes back on channel 1 the measured output latency later.
#[cfg(all(feature = "pulse", target_os = "linux"))]
#[test]
fn pulse_loopback_with_recording() {
    use verityrf_audio::output::TLENGTH_MS;
    use verityrf_audio::{now, pulse};
    let Ok(sink) = std::env::var("VERITYRF_TEST_SINK") else {
        eprintln!("VERITYRF_TEST_SINK not set: skipped");
        return;
    };
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("pulse");
    let input = Arc::new(Input::new(0.02, 4.0));
    pulse::start_input(Some(&format!("{sink}.monitor")), input.clone()).unwrap();
    assert!(input.wait(R, 3.0));
    let (sh, _h) = pulse::start_output(Some(&sink), TLENGTH_MS, CHUNK, Some(70), Some(input.clone())).unwrap();
    let hub = verityrf_host::hub::Hub::new(verityrf_host::Host::new(), None);
    let rec = record::Recorder::start(settings(&d, Mode::Run, Format::Flac, 12000), input.clone(), sh.clone(), &hub);
    let out = Output::new(sh.clone(), None).with_monitor(input.clone());
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let mut worst = 0f64;
    let mut placed = Vec::new();
    for k in 0..12 {
        let n = ((0.3 + 0.1 * k as f64) * RATE as f64) as usize;
        let audio: Vec<f32> = (0..n).map(|i| 0.3 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / RATE as f32).sin()).collect();
        let t_ref = now();
        let (s, e) = out.play(audio, Some(t_ref), 0.15, |_| {});
        assert_eq!(e - s, n as i64);
        if k >= 2 {
            worst = worst.max((out.on_air(s) - (t_ref + 0.15)).abs());
        }
        placed.push((sh.input_pos(s, &input).unwrap(), n as i64));
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    std::thread::sleep(std::time::Duration::from_millis(600));
    let extra = out.extra();
    rec.stop();
    eprintln!("worst asked-vs-landed {worst:.4} s, late {}, glitches {:?}, extra {extra:.4} s, dropped {}",
              out.late(), out.glitches(), rec.dropped());
    assert!(worst < 0.005, "asked vs landed {worst}");
    assert_eq!(out.late(), 0);
    assert!(out.glitches().is_empty());
    assert_eq!(rec.dropped(), 0);
    let f = files(&d, "flac");
    assert_eq!(f.len(), 1);
    let side: serde_json::Value = serde_json::from_slice(&std::fs::read(f[0].with_extension("json")).unwrap()).unwrap();
    let start = side["stream_position"].as_i64().unwrap();
    let (_, [rx, tx, ptt]) = read(&f[0]);
    let at = |p: i64| ((p - start) as f64 / 4.0).ceil() as usize;
    for (k, &(p, n)) in placed.iter().enumerate() {
        let i = at(p);
        assert_eq!(ptt[i], PTT_HIGH, "burst {k}: PTT at its start");
        assert!(i == 0 || ptt[i - 1] == 0, "burst {k}: PTT before its start");
        let t_on = i + first_over(&tx[i..], 2000).unwrap();
        assert!(t_on - i <= 3, "burst {k}: tx at {t_on}, PTT ON at {i}");
        let r_on = i.saturating_sub(600) + first_over(&rx[i.saturating_sub(600)..], 2000).unwrap();
        let lag = (r_on as f64 - t_on as f64) / 12000.0;
        // the loopback's own latency beyond the stream clock (`extra`), within 2 ms
        assert!((lag - extra).abs() < 0.002, "burst {k}: rx {lag:.4} s after tx, extra {extra:.4}");
        // played whole: as long on channel 1 as written (to a sample at 12 kHz, ±2)
        let r_last = r_on + rx[r_on..r_on + n as usize / 4 + 50].iter().rposition(|v| v.abs() > 2000).unwrap();
        let len = (r_last - r_on + 1) as i64;
        assert!((len - n / 4).abs() <= 2, "burst {k}: {len} samples back, {} sent", n / 4);
    }
    std::fs::remove_dir_all(&d).ok();
}
