# fldigi-hell: fldigi's Hellschreiber fonts (third-party code, kept as it came)

**Don't edit these files.** They are a copy; droidHPSDR's own code around them is `android/native/apps/text/hell*.c`.

- **From:** fldigi 4.2.13, commit e7c3ab37, `src/feld/Feld*.cxx`, `src/feld/feldfonts.cxx`, `src/include/fontdef.h`, copied 2026-12-25.
  By Dave Freese W1HKJ and the fldigi developers, after gmfsk by Tomi Manninen OH2BNS.
- **What:** the 15 fonts Hell stations send with, 95 characters each, 14 rows. Not compiled as they are: `tools/hell/fonts.py` makes
  `android/native/apps/text/hell_fonts.h` out of them.
- **Not taken:** the modem itself (`feld.cxx`): ours is written afresh (`hell_rx.c`, `hell_tx.c`), and checked against it by
  `tools/hell/build.sh fldigi`. The RSID coder in `hell_tx.c` follows fldigi's `rsid.cxx`.
- **Licence:** GPL-3.0-or-later (each file's header).
- **To update:** copy the same files again, change the commit above, run `tools/hell/fonts.py` and `tools/hell/build.sh`.
