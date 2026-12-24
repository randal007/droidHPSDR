# deepcw-engine: DeepCW's "narrow" network (third-party, kept as it came)

**Don't edit these files.** droidHPSDR's own code around them is `android/native/apps/cwread/` (`cw_net.c` runs the network in plain C; none of
the project's code is used).

- **From:** DeepCW by e04, https://github.com/e04/deepcw-engine at **a0ec8524a6594ce563fe20bfad0f62eaf938e523** (2026-12-13), copied 2026-12-23.
  The model is version 2, last changed in c18fce55 (2026-10-24); the licence has been MIT since 79104fbe (2026-10-26), before that it was AGPL-3.0.
  At the commit above both are there side by side: `LICENSE` (MIT) and this very file.
- **What:** `model_narrow.onnx` (199,331 weights, a Conformer that reads a 25 Hz wide strip of spectrogram,
  sha256 fc80c4baec72d756af1dbce9b70357a731b0b1a6b8306815bcfc61b6403c46e5), `model_narrow.onnx.json` (its measures), `LICENSE`.
- **Left out:** the larger `model.onnx` (no better behind our tone follower, 13 times the size) and the examples. How the pieces are blended is
  written afresh after `examples/python/decode_morse.py`.
- **Licence:** MIT, Copyright (c) 2026 e04.
- **To update:** copy the file again (the same layers and names, or `cw_net_get()` gives nothing), change this text, run `tools/cwread/build.sh`.
