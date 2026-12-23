# openx6100-sstv: the SSTV receiver's engine and its noise cleaners (third-party code, kept as it came)

**Don't edit these files.** They are a copy; droidHPSDR's own code around them is `android/native/apps/sstv/`.

- **From:** OpenX6100, https://github.com/OpenX6100/x6100_gui, `src/sstv/` at **3ec2a9eb** (2026-12-13), copied 2026-12-23.
  Written for the X6100 by Hany El Imam. `sstv_dnn.bin` is `models/sstv_dnn_20x6.bin`, the neural cleaner's network (62 kB), by the
  same author (its training: github.com/TheMurusTeam/sstv-ml-denoiser).
- **What:** `decoder` (a whole picture from its sound: sync lines, slant, colours), `vis` (the header), `linesync` (which mode a picture
  under way is), `preview` (its lines as they come), `syncgrid` (are the old picture's lines still there), `sstv_denoise` (the classic cleaner
  and the noise measure), `sstv_dnn` (the neural one: plain C, NEON on the phone).
- **Left out:** `encoder.c` (needs libpng, makes the whole sound at once, no Scottie DX: ours is `apps/sstv/sstv_tx.c`), `autodetect.c`
  (`linesync` does it), `dialog_sstv*` (the X6100's screen and its receiver thread: ours are `apps/sstv/sstv_rx.c`, `Sstv.kt`,
  `SstvScreen.kt`; its templates, colours and rules are in `SstvText.kt`).
- **Stand-ins:** `apps/sstv/standin/`: `sndfile.h` (no libsndfile: the sound comes from memory) and `quiet.h`, put before each file, which
  takes the network from the program instead of a file and drops the messages.
- **Licence:** LGPL-2.1-or-later, (c) 2026 Hany El Imam, the network too (OpenX6100's NOTICE.md).
- **To update:** copy the same files again, change the commit above, run `tools/sstv/build.sh` and the host test `sstv`.
