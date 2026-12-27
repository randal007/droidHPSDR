//! The FM transmitter against the FM test vectors (`fm_vectors/` of the test data directory,
//! `$VERITYRF_TESTDATA`; skipped without it): the levels table, the constellations, and the
//! 16-bit audio hashes of connect requests, data frames and control frames.

use serde_json::Value;
use sha2::{Digest, Sha256};
use verityrf_fm::control::Codebook;
use verityrf_fm::frame::payload_len;
use verityrf_fm::level::{Bandwidth, Record, RECORDS};
use verityrf_fm::modulator::{to_i16, Modulator};
use verityrf_fm::qam::constellation;

fn vectors(name: &str) -> Option<Value> {
    let Ok(base) = std::env::var("VERITYRF_TESTDATA") else {
        eprintln!("skipped: needs the FM test vectors (VERITYRF_TESTDATA is not set)");
        return None;
    };
    let p = format!("{base}/fm_vectors/{name}.json");
    match std::fs::read_to_string(&p) {
        Ok(s) => {
            let v: Value = serde_json::from_str(&s).unwrap();
            Some(v.get("content").cloned().unwrap_or(v))
        }
        Err(_) => {
            eprintln!("skipped: no FM test vectors at {p}");
            None
        }
    }
}

fn bw_of(v: &Value) -> Bandwidth {
    match v.as_str().unwrap() {
        "NARROW" => Bandwidth::Narrow,
        "WIDE" => Bandwidth::Wide,
        m => panic!("{m}"),
    }
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn u32s(v: &Value) -> Vec<u32> {
    v.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u32).collect()
}

fn check(id: &str, got: &[i16], want: &Value) {
    assert_eq!(got.len() as u64, want["n_samples"].as_u64().unwrap(), "{id}: length");
    let bytes: Vec<u8> = got.iter().flat_map(|v| v.to_le_bytes()).collect();
    let h: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if h != want["sha256_int16le"].as_str().unwrap() {
        let fp: Vec<i64> = want["fingerprint"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        let worst = got.iter().step_by(1009).zip(&fp).map(|(&a, &b)| (a as i64 - b).abs()).max().unwrap_or(0);
        panic!("{id}: audio differs (fingerprint off by up to {worst} LSB)");
    }
}

fn data_audio(case: &Value) -> Vec<i16> {
    let bw = bw_of(&case["mode"]);
    let r = Record::new(case["record"].as_u64().unwrap() as usize).unwrap();
    let key = case["key"].as_u64().unwrap() as u32;
    let frames: Vec<Vec<u8>> = case["frames_hex"].as_array().unwrap().iter().map(|f| hex(f.as_str().unwrap())).collect();
    let refs: Vec<&[u8]> = frames.iter().map(Vec::as_slice).collect();
    let draws = case.get("draws").map(u32s).unwrap_or_default();
    let lead = draws.len() / bw.params(r).nc();
    let mut it = draws.into_iter();
    let mut rand = |n: u32| {
        let v = it.next().expect("draws");
        assert!(v < n);
        v
    };
    to_i16(&Modulator::new(bw).transmission(r, key, &refs, lead, -5.0, &mut rand))
}

#[test]
fn levels_table() {
    let Some(doc) = vectors("fm/levels") else { return };
    let mut n = 0;
    for r in doc["records"].as_array().unwrap() {
        let bw = bw_of(&r["mode"]);
        let rec = Record::new(r["record"].as_u64().unwrap() as usize).unwrap();
        let p = bw.params(rec);
        let id = format!("{bw:?} {rec}");
        assert_eq!(p.frame_bytes() as u64, r["frame_bytes"].as_u64().unwrap(), "{id}");
        assert_eq!(p.spf() as u64, r["spf"].as_u64().unwrap(), "{id}");
        assert_eq!(p.frame_ticks() as u64, r["frame_ticks"].as_u64().unwrap(), "{id}");
        assert_eq!(payload_len(rec, p.frame_bytes(), false).unwrap() as u64, r["payload_direct"].as_u64().unwrap(), "{id}");
        if let Some(v) = r["payload_with_vias"].as_u64() {
            assert_eq!(payload_len(rec, p.frame_bytes(), true).unwrap() as u64, v, "{id}");
        }
        assert!((p.snr_thr_db as f64 - r["snr_threshold_db"].as_f64().unwrap()).abs() < 1e-6, "{id}");
        assert!((p.wide_penalty_db as f64 - r["wide_penalty_db"].as_f64().unwrap()).abs() < 1e-6, "{id}");
        if let Some(u) = r["decode_allow_ticks"].as_u64() {
            assert_eq!(p.decode_allow as u64, u, "{id}");
        }
        if let Some(b) = r["net_bitrate"].as_u64() {
            assert_eq!(p.net_bps().round_ties_even() as u64, b, "{id}");
        }
        n += 1;
    }
    assert_eq!(n, 2 * RECORDS);
}

#[test]
fn constellations() {
    let Some(doc) = vectors("fm_constellations") else { return };
    for (name, c) in doc["constellations"].as_object().unwrap() {
        let bps = c["bps"].as_u64().unwrap() as u32;
        let pts = c["points"].as_array().unwrap();
        let t = constellation(bps);
        assert_eq!(t.len(), pts.len(), "{name}");
        for (v, (p, z)) in pts.iter().zip(t).enumerate() {
            let (i, q) = (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
            let tol = if bps <= 2 { 1e-14 } else { 0.0 };
            assert!((z.re - i).abs() <= tol && (z.im - q).abs() <= tol, "{name} v {v}");
        }
    }
}

#[test]
fn vara_fm_data_transmissions() {
    let Some(v) = vectors("fm/fm_tx") else { return };
    let mut n = 0;
    for c in v["l4"].as_array().unwrap() {
        let id = format!("{} {} #{} rec {}", c["run"], c["dir"], c["idx"], c["record"]);
        check(&id, &data_audio(c), c);
        n += 1;
    }
    for c in v["levels"].as_array().unwrap() {
        let id = format!("{} rec {} lead {}", c["mode"], c["record"], c["lead"]);
        check(&id, &data_audio(c), c);
        n += 1;
    }
    assert_eq!(n, 99 + 39);
}

#[test]
fn vara_fm_control_frames() {
    let Some(v) = vectors("fm/fm_tx") else { return };
    for c in v["ctrl"].as_array().unwrap() {
        let cb = Codebook::for_link(c["upstream"].as_str().unwrap(), c["downstream"].as_str().unwrap());
        let (code, lead) = (c["code"].as_u64().unwrap() as u32, c["lead"].as_u64().unwrap() as usize);
        check(&format!("code {code} lead {lead}"), &to_i16(&cb.audio(code, lead, -5.0)), c);
    }
}
