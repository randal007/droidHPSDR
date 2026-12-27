//! A stand-in radio on a pseudo-terminal for trying the rig control screens without a radio:
//! an Icom IC-9700 (CI-V, Hamlib model 3081) or a Yaesu FT-897 (5-byte CAT, model 1023).
//!
//!   cargo run -p verityrf-audio --example fake_rig -- icom|yaesu LINK
//!
//! LINK becomes a symlink to the pty (the radio's CAT port for `rig.port`). While a file
//! LINK.mute exists the radio answers nothing (a radio switched off or a broken cable).
//! Runs until killed.

#[cfg(unix)]
fn main() {
    use verityrf_audio::hamlib::fake::{FakeRig, Kind};
    let args: Vec<String> = std::env::args().collect();
    let (Some(kind), Some(link)) = (args.get(1), args.get(2)) else {
        eprintln!("usage: fake_rig icom|yaesu LINK");
        std::process::exit(2);
    };
    let kind = if kind == "yaesu" { Kind::Yaesu5 } else { Kind::Icom };
    let fake = FakeRig::start(kind);
    {
        let mut r = fake.radio.lock().unwrap();
        r.freq = if kind == Kind::Icom { 145_850_060 } else { 14_105_000 };
        r.mode = if kind == Kind::Icom { 1 } else { 0x0A };
        r.data = kind == Kind::Icom;
    }
    let _ = std::fs::remove_file(link);
    std::os::unix::fs::symlink(&fake.path, link).expect("symlink");
    println!("{} on {} ({link})", if kind == Kind::Icom { "IC-9700" } else { "FT-897" }, fake.path);
    let mute = format!("{link}.mute");
    loop {
        let m = std::path::Path::new(&mute).exists();
        fake.radio.lock().unwrap().mute = m;
        fake.radio.lock().unwrap().rx.clear();
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

#[cfg(not(unix))]
fn main() {
    eprintln!("fake_rig: Unix only");
}
