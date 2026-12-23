# openx6100-js8: the JS8 app's engine (third-party code, kept as it came)

**Don't edit these files.** They are a copy; droidHPSDR's own code around them is `android/native/apps/js8/`.

- **From:** OpenX6100, https://github.com/OpenX6100/x6100_gui, `src/js8/` at **23bfdcf6** (main, 2026-12-05), copied
  2026-12-22. Written for the X6100 by Randal Warren VE7NHW; it behaves like desktop JS8Call-improved.
- **What:** receiver and time sync, messages put together from their frames, automatic replies and relay, inbox and held
  messages, stations, history, alerts, the QSO log's state, the transmitter's timing. No LVGL in any of it.
- **Left out:** `callsign_place` (it's in `third_party/openx6100-map/`), `js8_map`, `map_render`, `history.cpp/.hpp` (the X6100's
  own; `android/native/apps/js8/js8_store.cpp` has the functions of `js8_history.h`), `cpu_fence.cpp` (`js8_port.cpp`), `CMakeLists.txt`.
  Here but not compiled into the app: `js8_tx.cpp` (`js8_key.cpp` instead: keying goes through transmit.c), `testsignal.cpp` (tests).
- **The modem** is `third_party/js8core/` (JS8Call-improved's Android port, GPL v3; its `UPSTREAM.md` has the commit and
  the changes OpenX6100 made). It wants a little of Boost, which the NDK hasn't got: `android/native/apps/js8/standin/` has
  stand-ins, checked against Boost itself by `tools/js8/build.sh --standin`.
- **Licence:** each file's header: GPL-3.0-or-later or LGPL-2.1-or-later (`LICENSE`), both fit droidHPSDR's GPL v3.
- **To update:** copy the same files again (and js8core), change the commit above, run `tools/js8/build.sh`, its
  `--standin`, and the host test `js8`.
