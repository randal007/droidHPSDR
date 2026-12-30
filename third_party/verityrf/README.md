# verityrf: the modem for Winlink (third-party code, kept as it came)

**Don't edit these files.** They are a copy with a few small changes (below); droidHPSDR's own code around them is `android/native/apps/winlink/bridge/`.

- **From:** https://verityrf.com, `https://modem.verityrf.com/latest/verityrf-source.tar.gz`, version **0.1.28**, copied 2026-12-26
  (sha256 of the archive e8390d010ef9812feb0e29fcb36bb212b73aad8d3fbd53cd2dcbacd14fd812f1). Its makers don't say who they are; there is no repository.
- **What:** `vara-dsp` (signals), `verityrf-modem` (the protocol), `verityrf-host` (VARA's ports, readings), `verityrf-audio` (clocks, output, PTT),
  and what those need: `verityrf-fm`, `verityrf-web`, `verityrf-log`, `verityrf-hamlib-sys` (left out when building: `VERITYRF_NO_HAMLIB=1`).
- **Changed, one number:** `NOISE_STEADY_UP` in `verityrf-audio/src/input.rs`, 500 → 1500 (5 → 15 s). It says how long a level must be steady
  before it is taken for the band's noise, and VerityRF's own frames last up to 7.4 s: on a path of 15 dB and under, a frame was sooner or later
  taken for the noise, and from then on the modem didn't hear the other station (10 dB, no fading, eight links: 172 to 621 bit/s, with 1500 all
  728 to 773). Its tests pass with either. Look whether a newer version still has it; not reported to its makers yet.
- **Changed, the same for packets:** `steady_up` / `rising` / `risen()` in `input.rs`, 2026-12-29: that time can be set for an input. A packet without a link lasts up to
  32 s (an APRS position 18): taken for the noise, it was lost and so were the ones after it, more than half of all. The bridge sets 40 s for packets, links keep 15.
- **Changed, the busy detector:** `verityrf-modem/src/busy.rs` (`doubt`), 2026-12-27. It learns the noise's shape from everything that doesn't stand out, also from
  the other station's data signals during a link; the noise after the link then stood out for ever, so BUSY stayed on and Pat waited for a clear channel without end.
  Now a shape that alone keeps BUSY on for 2.7 s, against the plain test, is forgotten and learnt again; and since 2026-12-29 (a strong APRS packet did it too, with only
  a block now and then standing out) blocks 6 dB over the noise aren't learnt at all, and one 6 dB under it starts afresh (test `not_busy_for_ever_after_a_strong_packet`). Its own tests pass. Not reported to its makers yet.
- **Changed, packets can be taken back:** `take_back()`, `bcast_waits`, `bcast_drop` in `verityrf-host/src/engine.rs`, 2026-12-29: one that waited for a clear channel couldn't be dropped, and its thread stayed for ever when the engine was stopped meanwhile.
- **Changed, the wait for an answer has an end:** `UNNAMED` in `verityrf-host/src/hearing.rs`, 2026-12-29. Every sound over the onset level that it can't name made the
  wait 0.2 s longer, without end: on a noisy band the caller sent one call and never another (Randal on 40 m; seen in his log on 2026-12-27 as pauses of 2 to 9 s). Now
  (2026-12-30, `answer()`, `answer_begun()`) the caller does as VARA does wherever only a control burst can come (`reply` in `iface.rs`, set in `runner/caller.rs`): at the window's end it looks for the first tones of
  an answer (8 at least); one that has begun is heard out, else it goes on at once. Measured with nobody answering, swinging noise: VARA 2.65 s from call to call, always; the
  XARA versions 2.68; VerityRF as it comes 2.68 with 3 of 14 later (to 4.3); ours 2.68 now (3 to 5 before, `factor` in our bridge made it worse). Where a frame can come, 8 s more; a listener's wait for a control burst, 1 s. And `retuned()` in `input.rs` and `busy.rs`, called for the latter in `verityrf-host/src/modem_dsp.rs` (`retunes`): on another frequency the noise is learnt afresh; 20 m's quiet noise was kept on 40 m, 20 dB louder, for BUSY too. Host test `wlnoise`: before, one call in 26 s
  and no link in 6 of 6 runs; now (2026-12-30) 9 calls, 1.2 to 1.3 s between them, and a link. Not reported to its makers yet.
- **Left out:** the programs (`verityrf`, `verityrf-gui`, `vara-observer`, `linkproof`). `Cargo.toml` here is ours.
- **Licence:** GPL-3.0-or-later (`LICENSE`; each crate's `Cargo.toml`).
- **To update:** copy the same crates again, change the version above, run `tools/winlink/build.sh`.
