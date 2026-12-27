# verityrf: the modem for Winlink (third-party code, kept as it came)

**Don't edit these files.** They are a copy with two small changes (below); droidHPSDR's own code around them is `android/native/apps/winlink/bridge/`.

- **From:** https://verityrf.com, `https://modem.verityrf.com/latest/verityrf-source.tar.gz`, version **0.1.28**, copied 2026-12-26
  (sha256 of the archive e8390d010ef9812feb0e29fcb36bb212b73aad8d3fbd53cd2dcbacd14fd812f1). Its makers don't say who they are; there is no repository.
- **What:** `vara-dsp` (signals), `verityrf-modem` (the protocol), `verityrf-host` (VARA's ports, readings), `verityrf-audio` (clocks, output, PTT),
  and what those need: `verityrf-fm`, `verityrf-web`, `verityrf-log`, `verityrf-hamlib-sys` (left out when building: `VERITYRF_NO_HAMLIB=1`).
- **Changed, one number:** `NOISE_STEADY_UP` in `verityrf-audio/src/input.rs`, 500 → 1500 (5 → 15 s). It says how long a level must be steady
  before it is taken for the band's noise, and VerityRF's own frames last up to 7.4 s: on a path of 15 dB and under, a frame was sooner or later
  taken for the noise, and from then on the modem didn't hear the other station (10 dB, no fading, eight links: 172 to 621 bit/s, with 1500 all
  728 to 773). Its tests pass with either. Look whether a newer version still has it; not reported to its makers yet.
- **Changed, the busy detector:** `verityrf-modem/src/busy.rs` (`doubt`), 2026-12-27. It learns the noise's shape from everything that doesn't stand out, also from
  the other station's data signals during a link; the noise after the link then stood out for ever, so BUSY stayed on and Pat waited for a clear channel without end.
  Now a shape that alone says "busy" for 2.7 s, against the plain test, is forgotten and learnt again. Its own tests pass. Not reported to its makers yet.
- **Left out:** the programs (`verityrf`, `verityrf-gui`, `vara-observer`, `linkproof`). `Cargo.toml` here is ours.
- **Licence:** GPL-3.0-or-later (`LICENSE`; each crate's `Cargo.toml`).
- **To update:** copy the same crates again, change the version above, run `tools/winlink/build.sh`.
