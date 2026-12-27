//! A cpal input on an ALSA capture device whose callback is held up for 1.5 s: the device
//! overruns and reports POLLERR (which cpal does not recover from); the stream is closed and
//! opened again. Checked: the input is marked dead and then alive again, its stream position
//! keeps pace with the wall clock across the gap, real samples come again, a bounded number of
//! log lines, and next to no CPU while it waits or after.
//! Runs only with VERITYRF_TEST_ALSA=<capture device>, e.g. `plughw:CARD=Loopback,DEV=1` of
//! snd-aloop (the caller loads it).

#![cfg(all(feature = "cpal", target_os = "linux"))]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use verityrf_audio::{cpal_backend, now, Input, RATE};

static LINES: AtomicUsize = AtomicUsize::new(0);
static TEXT: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Count;
impl log::Log for Count {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        if r.target().starts_with("verityrf_audio") {
            LINES.fetch_add(1, Ordering::SeqCst);
            TEXT.lock().unwrap().push(format!("{} {}", r.level(), r.args()));
        }
    }
    fn flush(&self) {}
}

/// CPU seconds of this process.
fn cpu() -> f64 {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    let tv = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 * 1e-6;
    tv(u.ru_utime) + tv(u.ru_stime)
}

#[test]
fn overrun_is_recovered() {
    let Ok(dev) = std::env::var("VERITYRF_TEST_ALSA") else {
        eprintln!("VERITYRF_TEST_ALSA not set: skipped");
        return;
    };
    log::set_logger(&Count).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let input = Arc::new(Input::link());
    let stream = cpal_backend::start_input(Some(&dev), input.clone()).expect("open");
    assert!(input.wait(RATE as i64 / 2, 3.0), "no samples");
    let (t0, n0) = (now(), input.n());

    // alive as seen every 5 ms
    let flips = Arc::new(Mutex::new(Vec::<(f64, bool)>::new()));
    let done = Arc::new(AtomicBool::new(false));
    let (f2, d2, i2) = (flips.clone(), done.clone(), input.clone());
    let watch = thread::spawn(move || {
        let mut last = true;
        while !d2.load(Ordering::SeqCst) {
            let a = i2.alive();
            if a != last {
                f2.lock().unwrap().push((now(), a));
                last = a;
            }
            thread::sleep(Duration::from_millis(5));
        }
    });

    // the callback held up for 1.5 s: the device overruns
    {
        let _hold = input.lock();
        thread::sleep(Duration::from_millis(1500));
    }
    let deadline = now() + 10.0;
    while now() < deadline && !matches!(flips.lock().unwrap().last(), Some(&(_, true))) {
        thread::sleep(Duration::from_millis(50));
    }
    let f = flips.lock().unwrap().clone();
    assert!(f.len() >= 2 && !f[0].1 && f.last().unwrap().1, "alive flips {f:?}");
    eprintln!("dead {:.2} s", f.last().unwrap().0 - f[0].0);

    // after it: samples at the stream's rate, the position in step with the wall clock
    thread::sleep(Duration::from_millis(1000));
    let c0 = cpu();
    let (ta, na) = (now(), input.n());
    thread::sleep(Duration::from_secs(3));
    let (tb, nb) = (now(), input.n());
    let busy = (cpu() - c0) / (tb - ta);
    let rate = (nb - na) as f64 / (tb - ta);
    assert!((rate - RATE as f64).abs() < 0.05 * RATE as f64, "rate {rate}");
    let behind = (tb - t0) - (nb - n0) as f64 / RATE as f64;
    assert!(behind.abs() < 0.3, "the stream position is {behind:.3} s behind the wall clock");
    assert!(busy < 0.05, "cpu {:.1} %", busy * 100.0);
    assert!(input.alive());
    done.store(true, Ordering::SeqCst);
    watch.join().unwrap();
    drop(stream);

    let n = LINES.load(Ordering::SeqCst);
    let text = TEXT.lock().unwrap().clone();
    eprintln!("{n} log lines, cpu {:.2} %: {text:#?}", busy * 100.0);
    assert!((2..=8).contains(&n), "{text:#?}");
}
