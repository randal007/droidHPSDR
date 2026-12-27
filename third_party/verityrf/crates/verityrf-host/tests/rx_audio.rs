//! The received audio over the status port's WebSocket (`/audio`): a tone on the input comes
//! out as 16 kHz 16-bit samples at its level, in step with the input.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK, RATE};
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::hub::Hub;
use verityrf_host::rx_audio;
use verityrf_host::status;
use verityrf_host::stub::{StubDsp, StubLinks, StubMonitor};
use verityrf_host::Host;
use verityrf_web::ws::{self, Message};

#[test]
fn a_tone_on_the_input_is_heard() {
    let hub = Hub::new(Host::new(), None);
    let input = Arc::new(Input::link());
    {
        let inp = input.clone();
        thread::spawn(move || {
            let t0 = now();
            let mut k = 0u64;
            loop {
                k += 1;
                sleep_until(t0 + k as f64 * BLOCK as f64 / RATE as f64);
                let x: Vec<f32> = (0..BLOCK)
                    .map(|i| {
                        let n = (k as usize - 1) * BLOCK + i;
                        (0.5 * (2.0 * std::f64::consts::PI * 1000.0 * n as f64 / RATE as f64).sin()) as f32
                    })
                    .collect();
                inp.feed(&x);
            }
        });
    }
    let sh = OutputShared::new(0.04, CHUNK, Some(input.clone()));
    spawn_clock_writer(sh.clone(), None);
    assert!(sh.wait_started(2.0));
    let out = Arc::new(Output::new(sh, None));
    let engine: Arc<dyn HostEngine> = {
        let e = Engine::new(hub.clone(), input, out, EngineConfig::default(), Box::new(StubDsp::default()),
                            Box::new(StubMonitor::default()), Box::new(StubLinks));
        e.start();
        e
    };
    let opts = status::StatusOptions { bind: "127.0.0.1".into(), ..Default::default() };
    let srv = status::serve(&opts, hub, engine).unwrap();
    let t = ws::Target::parse(&srv.addr().to_string()).unwrap();
    let (_w, mut rd) = ws::connect(&t, "/audio", Duration::from_secs(2)).unwrap();
    let start = Instant::now();
    let mut samples: Vec<i16> = Vec::new();
    let mut messages = 0;
    while samples.len() < rx_audio::RATE as usize * 2 {
        assert!(start.elapsed() < Duration::from_secs(10), "{} samples in 10 s", samples.len());
        match rd.next() {
            Ok(Message::Binary(b)) => {
                assert_eq!(b.len() % 2, 0);
                samples.extend(b.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])));
                messages += 1;
            }
            Ok(Message::Close(c)) => panic!("closed {c:?}"),
            Ok(_) => {}
            Err(e) => panic!("{e}"),
        }
    }
    let secs = start.elapsed().as_secs_f64();
    // about real time: 2 s of audio in about 2 s, about 20 messages a second
    assert!((1.5..3.5).contains(&secs), "{secs} s");
    assert!(messages >= 25, "{messages} messages");
    let tail = &samples[samples.len() / 2..];
    let rms = (tail.iter().map(|&s| (s as f64 / i16::MAX as f64).powi(2)).sum::<f64>() / tail.len() as f64).sqrt();
    assert!((0.33..0.38).contains(&rms), "rms {rms}");
    // a 1 kHz tone at 16 kHz: about 2000 zero crossings a second
    let zc = tail.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count() as f64 / (tail.len() as f64 / rx_audio::RATE as f64);
    assert!((1900.0..2100.0).contains(&zc), "{zc} crossings/s");
}
