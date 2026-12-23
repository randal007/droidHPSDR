# openx6100-text: PSK31's, RTTY's and Olivia's coders (third-party code, kept as it came)

**Don't edit these files.** They are a copy; droidHPSDR's own code around them is `android/native/apps/text/`.

- **From:** OpenX6100, https://github.com/OpenX6100/x6100_gui, `src/` at **3ec2a9eb** (2026-12-13), copied 2026-12-23.
  Written for the X6100 by Kris SP2KMO; Olivia's coder written afresh from SP9VRC's description of the format (its header says what it was checked with).
- **What:** `psk_rx`, `psk_tx.h`, `psk_spec` (PSK31), `digi_txq` (what's waiting to be sent), `rtty_afc` (finding an RTTY station),
  `olivia`, `olivia_demod`, `olivia_mod`, `olivia_resamp` (Olivia's coder and tones).
- **Left out:** `olivia_rx`: it stopped searching once it had found something, in the 8 and 16 tone modes often noise, and then missed
  25-90 % of the overs; ours is `apps/text/olivia_sync.c`. `rtty.c` needs liquid-dsp and the X6100's audio: ours is `apps/text/rtty_mode.c`.
  `digi_qso`, `digi_next`, `digi_text`, `digi_log` and the screens: `TextQso.kt`, `TextApp.kt`, `TextScreen.kt`, the same rules.
- **Stand-ins:** the copies include the X6100's `audio.h`, `dsp.h` and liquid's header: small ones are in `apps/text/standin/`, seen by
  these files only (deskHPSDR has an `audio.h` of its own).
- **Licence:** LGPL-2.1-or-later, the four `olivia*` files GPL-3.0-or-later (each file's header).
- **To update:** copy the same files again, change the commit above, run `tools/text/build.sh` and the host test `text`.
