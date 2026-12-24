# openx6100-dsc: what a ship's digital selective call says (third-party code, kept as it came)

**Don't edit these files.** They are a copy; droidHPSDR's DSC app is `android/native/apps/dsc/` (the receiver) and `DscText.kt`, `Dsc.kt`, `DscScreen.kt`.

- **From:** OpenX6100, https://github.com/OpenX6100/x6100_gui, `src/dsc/` at **3ec2a9eb** (2026-12-13), copied 2026-12-23. By Hany El Imam, 1KO125.
- **What:** `dsc_format` (a call's fields and what they mean), `dsc_mid.c` (the first digits of a ship's number → its country), `make_ships_db.py` (makes the
  ship database). Nothing here is compiled: `DscText.kt` is a Kotlin version of the first two, with these differences: the frequencies are the
  **called** station's (in an answer the answering station's own; ITU-R M.493-16, 8.3.2), category 106 (the automatic connection system) and a position without
  its "55" are known, teleprinter follow-up frequencies are gone (WRC-23).
- **Left out:** `dsc_decoder` (ours is `apps/dsc/dsc_rx.c`: 3 dB more sensitive, and this one never calls a distress acknowledgement or relay checked), `dsc_flags`
  (the phone's own flag letters), `dsc_ships` (`DscShips` in `DscText.kt`).
- **The ship database**, `android/app/src/main/assets/dsc/ships.bin`: OpenX6100's `rootfs/usr/share/x6100/dsc_ships.bin` as it came, 272,403 stations
  (number, name, call sign, type). From https://github.com/TheMurusTeam/dsc_db, GPL-3.0-or-later (Hany El Imam). Its sources, and what they ask to be said:
  - FCC Universal Licensing System, NOAA Marine Cadastre AIS: works of the United States government.
  - Wikidata: CC0.
  - "Historical AIS data taken from the Danish AIS system under the Danish Emergency Management Agency."
  - "Source: Fintraffic / digitraffic.fi, license CC 4.0 BY"
  - The ITU's coast station list, from SDRangel (Copyright (C) 2024 Jon Beniston, M7RCE, GPL-3.0).
- **Where coast stations are**, `android/app/src/main/assets/dsc/coast.txt`: made by `tools/dsc/coast_places.py` from the names in that list and
  GeoNames (https://www.geonames.org, CC BY 4.0), the rest by hand: the town, not the aerial.
- **Licence of the code here:** LGPL-2.1-or-later (each file's header).
- **To update:** copy the same files again, change the commit above, look at what changed against `DscText.kt`, run `./gradlew dscTest`.
