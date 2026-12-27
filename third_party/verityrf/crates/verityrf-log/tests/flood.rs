//! The logger in a process of its own with standard error on a file: a repeating error at full
//! speed comes out as a few lines, and a file past its cap is rotated with descriptor 2 moved to
//! the new file.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use verityrf_log::{file::rotated, Cap, Format, Init};

const CHILD: &str = "VERITYRF_LOG_TEST_CHILD";
const CAP: Cap = Cap { max_bytes: 64 << 10, keep: 2 };

/// Run this test binary's `child` with standard error on `err`, in `mode`; its standard output.
fn run_child(mode: &str, err: &Path) -> String {
    let f = std::fs::File::create(err).unwrap();
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child", "--nocapture", "--test-threads=1"])
        .env(CHILD, mode)
        .env_remove("RUST_LOG")
        .stdout(Stdio::piped())
        .stderr(Stdio::from(f))
        .output()
        .unwrap();
    assert!(out.status.success(), "{mode}: {:?}", out.status);
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("verityrf-log-flood-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn child() {
    let Ok(mode) = std::env::var(CHILD) else { return };
    verityrf_log::init(&Init { level: log::LevelFilter::Debug, rust_log: false, stderr_cap: CAP,
                               format: Format::Stamped });
    match mode.as_str() {
        "flood" => {
            // two seconds of one error as fast as it comes, its number changing
            let t0 = std::time::Instant::now();
            let mut n = 0u64;
            while t0.elapsed().as_secs_f64() < 2.0 {
                log::error!("input stream: POLLERR (sample {n})");
                n += 1;
            }
            log::warn!("done");
            println!("CALLS {n}");
        }
        "volume" => {
            // 2 MB of distinct debug lines (not limited), then a line written to descriptor 2
            for k in 0..20_000 {
                log::debug!("line {k:06} {}", "x".repeat(80));
            }
            eprintln!("written to descriptor 2 after the rotations");
            log::info!("last");
        }
        m => panic!("{m}"),
    }
}

#[test]
fn a_repeating_error_is_a_few_lines() {
    let d = dir("flood");
    let err = d.join("err.log");
    let out = run_child("flood", &err);
    let calls: u64 = out.split("CALLS ").nth(1).and_then(|s| s.split_whitespace().next()).unwrap().parse().unwrap();
    let text = std::fs::read_to_string(&err).unwrap();
    let errors = text.lines().filter(|l| l.contains("POLLERR")).count();
    println!("flood: {calls} errors logged in 2 s, {errors} lines out, {} bytes on standard error", text.len());
    assert!(calls > 10_000, "{calls}");
    assert_eq!(errors, 3, "{text}");
    assert!(text.contains("done"));
    assert!(text.len() < 2000, "{}", text.len());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn standard_error_on_a_file_is_rotated_at_its_cap() {
    let d = dir("volume");
    let err = d.join("err.log");
    run_child("volume", &err);
    let mut total = 0;
    for p in [err.clone(), rotated(&err, 1), rotated(&err, 2)] {
        let n = std::fs::metadata(&p).unwrap().len();
        assert!(n <= CAP.max_bytes + 200, "{}: {n}", p.display());
        total += n;
    }
    println!("volume: ~2 MB of lines, {total} bytes kept in 3 files (cap {} bytes each)", CAP.max_bytes);
    assert!(!rotated(&err, 3).exists());
    assert!(total <= CAP.bound(200).unwrap(), "{total}");
    // the newest file has the last lines, the eprintln! among them (descriptor 2 moved too)
    let last = std::fs::read_to_string(&err).unwrap();
    assert!(last.contains("written to descriptor 2 after the rotations"), "{last}");
    assert!(last.contains("last"));
    assert!(last.contains("line 019999"));
    let _ = std::fs::remove_dir_all(&d);
}
