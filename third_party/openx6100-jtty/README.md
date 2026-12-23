# openx6100-jtty: JTTY's coder and receiver (third-party code, kept as it came)

**Don't edit these files.** They are a copy; droidHPSDR's own code around them is `android/native/apps/jtty/`.

- **From:** OpenX6100, https://github.com/OpenX6100/x6100_gui, `src/jtty/` at **3ec2a9eb** (2026-12-13), copied 2026-12-23.
  Written for the X6100 by Kris SP2KMO from the description of the protocol in WSJT-X 3.2 and later (its files say: no WSJT-X code used).
- **What:** `jtty_source`, `jtty_pack` (text to pieces and back), `jtty_fec` (the error correction), `jtty_proto` (frames), `jtty_demod`,
  `jtty_rx` (the receiver). `jtty_mod` is only used by the test: ours makes the sound as it goes out, and must make the same.
- **Left out:** `jtty_tx.c` needs the X6100's audio: ours is `apps/jtty/jtty_app.c`. `jtty_log.c` and `dialog_jtty.c`: `JttyText.kt`, `Jtty.kt`,
  `JttyScreen.kt`.
- **Calls that go elsewhere:** `jtty_rx.c` is compiled with `jtty_demod_search`, `jtty_demod_try` and `jtty_demod_ghost` renamed to
  `jtty_hear_...`: `apps/jtty/jtty_hear.c` stands between the two, for static, made-up messages and weak stations beside strong ones
  (its header says what was measured). All three builds do it: the phone's, the host test's and `tools/jtty/build.sh`.
- **Licence:** GPL-3.0-or-later (each file's header).
- **To update:** copy the same files again, change the commit above, run `tools/jtty/build.sh` (`OX=1` for the engine without ours) and
  the host test `jtty`.
