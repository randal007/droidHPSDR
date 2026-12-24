# openx6100-wefax: OpenX6100's weather chart decoder, its cleaning network and its station list (third-party code, kept as it came)

**Don't edit these files.** They are a copy; droidHPSDR's own code is `android/native/apps/wefax/`.

- **From:** OpenX6100, https://github.com/OpenX6100/x6100_gui, `src/wefax/` at **3ec2a9eb** (2026-12-13), copied 2026-12-23.
  Written for the X6100 by Hany El Imam.
- **What the app uses:** `wefax_pp` + `wefax_pp.bin` (1.2 MB): the network that cleans a finished chart (plain C, NEON on the phone), built
  into the program; `wefax_stations.txt`: the stations and their times (after weatherfax.com), made into the app's list
  (`android/app/src/main/assets/wefax/stations.txt`) by `tools/wefax/stations.py`, with NOAA's corrections.
- **What only the test uses:** `decoder`: the receiver ours is measured against (`tools/wefax/build.sh`). The app has a receiver of its
  own (`apps/wefax/wefax_rx.c`): this one is made for 120 lines and IOC 576, wants the start tone, and can't take a chart under way by itself.
- **Kept for reference:** `stations`: how its list is read (ours: `WefaxText.kt`).
- **Left out:** `dialog_wefax.c` (the X6100's screen; ours are `Wefax.kt`, `WefaxScreen.kt`).
- **Stand-ins:** `apps/wefax/standin/quiet.h`, put before each file, which takes the network from the program instead of a file and drops the messages.
- **Licence:** LGPL-2.1-or-later, (c) 2026 Hany El Imam, the network too (OpenX6100's NOTICE.md).
- **To update:** copy the same files again, change the commit above, run `tools/wefax/stations.py`, `tools/wefax/build.sh` and the host test `wefax`.
