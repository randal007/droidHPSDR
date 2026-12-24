# modern-cw-decoder: SP9EPS's network v7 (third-party, kept as it came)

**Don't edit these files.** droidHPSDR's own code around them is `android/native/apps/cwread/` (`cw_net.c` runs the network in plain C; none of
the project's code is used).

- **From:** Modern CW Decoder by SP9EPS, https://github.com/SP9EPS/modern-cw-decoder at
  **d303196b1b9b40b378522d14868842ddd33250d831f25bcc2a269598e1851d43** (2026-12-20), out of `models/v7/modern-cw-model-v7.zip`
  (sha256 d9f2cfbf52e3998aa8181ef417f86cd66f5232eb0d27eef2d69c24c7c24fc1a9, `cw-v1-s-v7/`), copied 2026-12-23.
- **What:** `model.onnx` (569,051 weights, convolutions and two GRU layers over 23 numbers every 4 ms,
  sha256 9c4e62f12a460efc011bb547bcf648ce0df8dc8228e9d084c2bc079b5ecf22bb), `model.json`, `MODEL.md`, `LICENSE`, and `parity_feats.f32` /
  `parity_logits.f32`, the authors' own input and output to check a port with (`tools/cwread/net_test.c` does).
- **Left out:** the streaming variant (the same weights), version 6, the language models, `parity_key.f32`. How the 23 numbers are made is written
  afresh after its `tools/reference/dsp_ref.py`, with one change: the noise is never taken lower than 39 dB under the tone, or a strong
  station on a dead quiet band turns to garbage.
- **Licence:** Apache-2.0 for code and model (its README says so for both); the repository has no NOTICE file.
- **To update:** copy the files again (the same layers and names, or `cw_net_get()` gives nothing), change this text, run `tools/cwread/build.sh`.
