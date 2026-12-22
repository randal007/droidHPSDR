# openx6100-map: the world map (third-party code, kept as it came)

**Don't edit these files.** They are a copy; droidHPSDR's own code that uses them is `android/native/apps/common/map/`
(the interface, `world_map.h`) and `WorldMap.kt` / `MapGl.kt` (the drawing, on the GPU: OpenX6100's own `map_render` isn't needed), shared by every app with a map.

- **From:** OpenX6100, https://github.com/OpenX6100/x6100_gui, `src/js8/` at **23bfdcf6** (main, 2026-12-05), copied
  2026-12-21. Written for the X6100's JS8 map by Randal Warren VE7NHW.
- **What:** `geo` (locators, Web Mercator, great circles, fitting a view), `callsign_place` (where
  a callsign without a grid is, from the country file), `strutil.hpp`. No LVGL in any of it.
  `callsign_place.cpp` wants `base_callsign()` from OpenX6100's `classify.hpp`: droidHPSDR's stand-in for that header is
  `android/native/apps/common/map/classify.hpp`.
- **Licence:** LGPL-2.1-or-later (each file's header, `LICENSE`): fits droidHPSDR's GPL v3.
- **Its data** (`android/app/src/main/assets/map/`):
  - `js8_map.bin` (land, lakes, borders, state lines; MapGl.kt reads it): made from Natural Earth v5.1.2 by OpenX6100's `tools/map_data/make_map_data.py`. Natural Earth is
    public domain (https://www.naturalearthdata.com/).
  - `cty.dat`: AD1C's country file, Big CTY edition, VER20260915, https://www.country-files.com/, MIT
    (`cty-LICENSE.txt`). A newer one can be copied over it.
- **To update:** copy the same files again, change the commit above, run `tools/map/build.sh`.
