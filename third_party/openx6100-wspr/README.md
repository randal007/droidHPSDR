# openx6100-wspr: WSPR's coder and decoder (third-party code, kept as it came)

**Don't edit these files.** They are a copy; droidHPSDR's own code around them is `android/native/apps/wspr/`.

- **From:** OpenX6100, https://github.com/OpenX6100/x6100_gui, `src/` at **23bfdcf6** (main, 2026-12-05), copied 2026-12-23.
  Written for the X6100 by Kris SP2KMO from the published description of WSPR (Andy Talbot G4JNT, "The WSPR Coding Process").
- **What:** `wspr_encode` (a message to its 162 symbols), `wspr_demod` (12 kHz sound to 375 Hz baseband, every signal in the
  200 Hz window found and decoded), `wspr_fano` (the error correction, and a check that throws out false decodes), and `wsprd/`:
  four files of WSJT-X 2.7.0 that turn decoded bits into a message, all three types (its own README says from where).
- **Left out:** `wspr_worker` (its slot clock is ours: `apps/wspr/wspr_app.c`), `wspr_mod` and `wspr_app` (`apps/wspr/wspr_tx.c`:
  keying goes through transmit.c), `wspr_spec` (the apps' shared waterfall), `wspr_net` (`WsprNet.kt`, the same rules),
  `wspr_map` and `dialog_wspr` (`Wspr*.kt`).
- **Licence:** GPL-3.0-or-later (each file's header), as droidHPSDR (`COPYING` at the top of the repository).
- **To update:** copy the same files again, change the commit above, run `tools/wspr/build.sh` and the host test `wspr`.
