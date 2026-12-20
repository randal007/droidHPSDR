# ft8-qmx: the FT8 decoder (third-party code, kept as it came)

**Don't edit these files.** They are a copy, so an update is a plain copy again; droidHPSDR's own code that uses
them is `android/native/apps/ft8/` (the interface `ft8_decode.h`), and `tools/ft8/` (tests, timing).

- **From:** https://github.com/SteffenLav/qmx-panadapter at **84a6b27** ("Release notes: credit Peter WK8S"),
  copied 2026-12-20.
- **What:** `main/ft8_wsjtx.c`, `ft8_wsjtx.h`, `ft8_wsjtx_tables.h`: WSJT-X 3.2.1's FT8 decoder (lib/ft8_decode.f90
  and lib/ft8/) ported to C routine by routine (K1JT, K9AN, G4WJS, DG2YCB et al.; port by the qmx-panadapter
  project). `components/ft8_lib/`: their copy of Kārlis Goba's ft8_lib (message packing, LDPC, OSD, kiss_fft), with
  their additions (JS8 codec files, unused for now). `test/ft8_wsjtx_harness.c`: their test program, for reference.
- **Licences:** qmx-panadapter and the WSJT-X port: GPL-3 (`LICENSE`); ft8_lib: MIT
  (`components/ft8_lib/LICENSE`); kiss_fft: BSD (its headers). All fit droidHPSDR's GPL v3.
- **Build:** compile `main/ft8_wsjtx.c` with `-DFT8_DECODER_WSJTX` (without it the file is empty: the qmx firmware
  leaves it out), plus ft8_lib's `ft8/{message,text,constants,crc,encode,ldpc,osd,js8_tables}.c` and
  `fft/kiss_fft{,r}.c`. It keeps ~9 MB of static buffers and isn't reentrant.
- **Why this one:** the bake-off of 2026-12-19 (docs/APPS-PLAN.md, "FT8: which decoder"): it decodes like WSJT-X
  itself (4736 against WSJT-X's 4733 messages in a real hour of 20 m), where our OpenX6100 engine found about half.
- **Checked here 2026-12-20:** through `ft8_decode.h` it gives the same 586 messages as their harness on 40 real
  slots; time a slot (Deep): 2.2 s on the PC, **2.0 s on the S26** (Normal: 1.0 s).
- **To update:** copy the same files from a newer qmx-panadapter commit over these, change the commit above, run
  `tools/ft8/build.sh` and compare with the last results.
