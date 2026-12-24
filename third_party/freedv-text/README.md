# freedv-text: the callsign sent along with RADE V2 (third-party code, kept as it came)

**Don't edit these files.** They are a copy; droidHPSDR's own code around them is `android/native/apps/rade/`.

- **From:** FreeDV's freedv-backend, https://github.com/freedv/freedv-backend, `src/pipeline` and `src/util` at
  **43761e3** (2026-12-21), copied 2026-12-24. By Mooneer Salem.
- **What:** `rade_text` (up to 32 letters, one bit with every 40 ms of voice, repeated for as long as the over lasts),
  the error correction it uses (`ldpc_*`, `HRA_56_56`), and the two small headers they need.
- **Stand-in:** `ulog.h`, FreeDV's log: an empty one is in `android/native/apps/rade/standin/`.
- **Licence:** BSD 2-Clause (`LICENSE`, and each file's header).
- **To update:** copy the same files again, change the commit above, run the host test `rade`.

RADE itself (the modem and the voice coder, freedv/rade_c, BSD 2-Clause, with Opus, BSD 3-Clause) is not in this
repository: `android/deps/build-rade.sh` fetches it at a fixed version and builds it.
