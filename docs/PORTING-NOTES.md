# Porting notes — M1 Box 2 survey

Measured 2026-11-23 against upstream `9f49c21` (deskHPSDR, 2026-11-16, WDSP
2.11). Method, so it can be repeated after an upstream update: compile every
`src/*.c` on the desktop with the Makefile's defines (`-DAUDIO_RINGBUFFER
-DMINIAUDIO -Iminiaudio`, WebKit flags for `radio.c`), build a symbol → file
map from `nm --defined-only`, then read each file's `nm -u` against it.
105 of 111 files compile that way; the 6 that don't (`ozyio`, `tci`,
`rtmidi_midi`, `udplistener`, `bootldrsim`, `version`) are not needed.

## Headline

**The Protocol 1 code makes no GTK calls.** `old_protocol.c` (3579 lines)
uses three GLib functions (`g_thread_new`, `g_malloc_n`, `g_idle_add`) and
otherwise talks to the rest of the program through ~90 global radio settings
and a handful of sample hand-off functions. The HL2 IO board (I2C 0x1D, Pico
LPF detection, tuner) and the HL2+ AK4951 codec handling are both *inside*
`old_protocol.c`, so keeping that file unchanged brings both for free.

## GUI coupling per file

Calls into GTK/GDK/Cairo/WebKit, and distinct GLib functions used:

| File | Lines | GUI calls | GLib fns | M1 plan |
|---|---:|---:|---:|---|
| `old_protocol.c` | 3579 | 0 | 3 | **compile unchanged** |
| `old_discovery.c` | 683 | 0 | 7 | **compile unchanged** |
| `discovered.c` | 27 | 0 | 0 | **compile unchanged** |
| `message.c` | 118 | 0 | 3 | **compile unchanged** (`t_print` → logcat later) |
| `nw_toolset.c` | 185 | 0 | 0 | **compile unchanged** |
| `band.c` | 937 | 0 | 1 | **compile unchanged** |
| `mode.c` | 36 | 0 | 0 | **compile unchanged** |
| `filter.c` | 801 | 0 | 1 | **compile unchanged** |
| `iambic.c` | 626 | 0 | 1 | later (CW, M5) |
| `receiver.c` | 2630 | 10 | 16 | **compile unchanged + display stubs** |
| `transmitter.c` | 3099 | 56 | 17 | stub for M1; real one in M5 |
| `vfo.c` | 2994 | 32 | 3 | stub for M1 (`vfo[]` + 3 functions) |
| `radio.c` | 3711 | 56 | 29 | **replace for M1** with a headless state file |
| `discovery.c` | 797 | 52 | 9 | not needed (the discovery *dialog*) |
| `main.c` | 1158 | 57 | 21 | not needed (new headless main) |
| `buffered_audio.c` | 1373 | 0 | 11 | not needed (local PC audio; HL2+ path skips it) |
| `rigctl.c` | 6350 | 0 | 26 | later (CAT for digital-mode apps) |

## What `old_protocol.c` needs from other files

From `nm -u` against the symbol map:

- **radio.c** — ~90 globals: `device`, `radio`, `receiver[]`, `receivers`,
  `active_receiver`, `transmitter`, `adc[]`, `n_adc`, `filter_board`,
  `hl2_audio_codec`, `force_iob`, `enable_hl2_atu_gateware`, `hl2_cl1_input`,
  `duplex`, `tune`, the CW keyer settings, PA / Alex / Atlas settings, and
  functions `radio_is_transmitting`, `radio_ptt`, `radio_set_hardware_tx_inhibit`,
  `radio_start_auto_tune`, `sequence_error_add`, `apply_ppm_ll`.
- **receiver.c** — `rx_add_iq_samples`, `rx_add_div_iq_samples`, `rx_get_mode_dc_offset`.
- **transmitter.c** — `tx_add_mic_sample`, `tx_add_ps_iq_samples`.
- **vfo.c** — `vfo[]`, `vfo_get_tx_mode`, `vfo_get_tx_vfo`.
- **ext.c** — `ext_vfo_update`, `ext_mox_update` (only as `g_idle_add` targets).
- **main.c** — `fatal_error` (only as a `g_idle_add` target).
- small ones: `band_get_band` (band.c), `nw_settings` (nw_toolset.c),
  `keyer_event` (iambic.c), `tx_off_cancel` (tx_off.c), `tci_audio_tx_enabled`
  (tci_audio.c), `rigctl_debug` (rigctl.c), `t_print`/`t_perror` (message.c),
  `audio_get_next_mic_sample`/`audio_open_input`/`audio_reset_mic_buffer`
  (buffered_audio.c — only used when `transmitter->local_microphone` is set).

## Plan questions from M1-PLAN Box 2

1. **Which files does M1 need?** Compile unchanged: `old_protocol.c`,
   `old_discovery.c`, `discovered.c`, `message.c`, `nw_toolset.c`, `band.c`,
   `mode.c`, `filter.c`, `receiver.c`. New, droidHPSDR-only: a headless
   radio-state file (the ~90 globals with radio.c's defaults, plus the few
   radio functions), stubs for transmitter/vfo/ext/display/menu calls, and the
   headless `main`.
2. **The `g_idle_add` sites.** 12 in `old_protocol.c`; targets are
   `ext_vfo_update`, `ext_mox_update`, `fatal_error`. All are "tell the UI"
   notifications. The compat `g_idle_add` queues the callback onto our own
   event queue (logging stub in M1, the JNI bridge to the Compose UI later).
3. **GLib-without-GTK for Android?** Not needed. The headers use GTK, GDK and
   Cairo types only as pointers or struct members (`GtkWidget *`,
   `GdkPixbuf *`, `cairo_surface_t *`), and GLib as `GMutex`, `GThread` and a
   few helpers. A small compat header set (`android/compat/gtk/gtk.h`,
   `glib.h`, `gdk/gdk.h`) with opaque types and pthread-backed
   `g_mutex_*`/`g_thread_*` lets the unchanged upstream files compile. That
   is Box 3 option B, and it avoids adding GLib as a dependency.
   Every file in a build must see the same compat definitions, since `GMutex`
   is embedded by value in the RECEIVER/TRANSMITTER structs.
4. **Path from an EP6 frame to the S-meter.**
   `old_protocol.c` receive thread → `process_ozy_byte()` (line ~1898)
   unpacks I/Q → `rx_add_iq_samples()` (receiver.c:1677) fills
   `iq_input_buffer` → at `buffer_size` samples `rx_full_buffer()`
   (receiver.c:1609) runs noise blankers, `fexchange0()` and `Spectrum0()` →
   `rx_process_buffer()` (receiver.c:1502) hands the audio to
   `old_protocol_audio_samples()`. The S-meter is
   `rx_get_smeter()` (receiver.c:1909) = `GetRXAMeter(rx->id, RXA_S_AV)`
   (or `RXA_S_PK`), polled by the GUI. Headless main polls the same call.

## Upstream merges

Files compiled unchanged can take upstream fixes by cherry-pick with no
conflict risk from us. Everything droidHPSDR-specific lives outside `src/`
(compat headers, state file, stubs, main), so a `src/` cherry-pick only breaks
the build when upstream adds a new global or call that the stubs lack, which
the linker reports by name.

## Since M1: more upstream files compiled unchanged (M3, M4; 2026-11-24)

| File | Since | Why it matters | What the compat layer / stubs needed |
|---|---|---|---|
| `buffered_audio.c` | M3 | deskHPSDR's local audio (ring, latency control) for **phone audio** | backend `app/audio_aaudio.c` (AAudio) for `audio_backend.h`; `g_once_init_*`; radio.c's audio latency defaults |
| `vfo.c` | M4 | VFO A/B, band changes with band stacks, mode settings, RIT/XIT, CTUN, steps | no-op cairo in `compat/cairo.h`; GDK/GTK drawing-area and signal stand-ins; radio.c's `locked`, `sat_mode`, `vox_enabled`, ...; `radio_set_split()` copied (acts only with `can_transmit`) |
| `store.c` | M4 | memories M0-M9 | `ext_set_duplex` no-op |
| `property.c` | M4 | deskHPSDR's props file (`<MAC>.props`), so desktop profiles copy over | `GString` and `g_strdup_printf` in `compat/glib.h` |
| `appearance.c` | M4 | VFO-bar layout table vfo.c reads | nothing |

The display hooks (`rx_panadapter_update` etc.) and the audio stubs moved
out of `stubs.c` into `headless/display_null.c` and `headless/audio_null.c`,
so `m1-rx` keeps no-ops while the app links `app/display_bridge.c` and the
real audio engine. `discovery_resolve_target()` is copied from discovery.c
into `headless/net_target.c` (targeted discovery; a fallback for the app
sandbox that hides interfaces).

Not compiled, logic copied where needed: `noise_menu.c`'s per-mode update
(M5 plan), radio.c's save/restore order (`radio_core.c`), zoompan.c's
`set_zoom()` steps. Everything else upstream calls from these files is a
no-op in `stubs.c`, grouped by reason (transmit: RX only; TCI: M8; desktop
UI refreshes: Compose reads the state itself).

## M5/M6 (2026-11-25): more upstream logic copied in, and one linker wrap

| What | From | Where | Why |
|---|---|---|---|
| `n2adr_oc_settings()`, `_tx()`, `n2adr_hpf_enable` | radio_menu.c | `headless/n2adr.c` | the HL2 filter board's OC bits; radio.c calls it for every HL2, we never did (relays never switched) |
| `radio_set_alex_antennas()` | radio.c | `headless/stubs.c` (was a no-op) | band RX antenna (IO board RX input), applied by vfo.c on band changes |
| `apply_ppm_ll()` + `ppm_factor` | radio.c | `headless/stubs.c` (was a pass-through) | frequency calibration |
| `hl2_command()`, `hl2_eeprom()`, `hl2_write_checked()`, reboot packet | p2_programmer.c | `app/hl2.c` | HL2 setup over UDP 1025 (no static IP, no gateware flashing yet) |
| contest-free / beacon tables | rx_panadapter.c | `Screen.kt` (CONTEST_FREE, BEACON_AREAS) | Region 1 overlays |

Called from upstream, compiled: `radio_change_region()` and
`band_apply_iaru_region()` (band.c), `vfo_set_rit_step()` (vfo.c).

`old_protocol_audio_samples()` is wrapped at link time
(`-Wl,--wrap=old_protocol_audio_samples`): `app/playback.c` drops the HL2+
audio while an IQ recording plays and calls `__real_...` otherwise.

## M8 (2026-12-06/07): CAT, TCI, MIDI, OC, XVTR

Compiled unchanged since: `rigctl.c`, `cw_engine.c`, `tci.c`, `tci_audio.c`,
`rtty_engine.c`, `midi2.c`, `midi3.c`, `actions.c`. Where one of them (or an
older one) must do something else here, its calls are renamed for that file
only in `android/native/CMakeLists.txt` (`radio_mox_update=droid_cat_mox` in
rigctl.c), or a header is put in front of it with `-include` where a rename
can't do it:

| Header | In front of | What it does |
|---|---|---|
| `app/cat_recv.h` | rigctl.c | `recv()` (bionic's fortify makes it inline) |
| `headless/xvtr_band.h` | vfo.c | a frequency the radio can't tune on the new band doesn't change the band: past a transverter band's edge vfo.c would go to "GEN", with no LO and the HF power |
| `headless/xvtr_view.h` | old_protocol.c | a transmission that crosses into or out of a transverter band: the packets go on with the VFOs as they were until it is over (and 100 ms more) |

vfo.c's `set_drive()` is renamed to nothing (`droid_band_drive()`): the drive
kept per band is set by `xvtr.c` `droid_xvtr_drive()` when the **TX** VFO is on
the band, with the level for its PA calibration. `radio_calc_drive_level()` and
`radio_set_alex_antennas()` wait while such a transmission is ending.

Copied, with attribution: `midi_menu.c`'s save/restore (`app/midi_app.c`),
`oc_menu.c` (`app/oc.c`), `xvtr_menu.c`'s save and reset (`app/xvtr.c`).

**Spots (2026-12-07)** is the one M8 piece that doesn't compile deskHPSDR's files
(`dxcluster.c` is a GTK window; `rbn.c` looks its server up and reads it on GTK's
main loop). Our loop thread also runs PTT, CAT and the TX timeout: a name lookup
that takes seconds there would hold up a PTT release. So `SpotFeed.kt` has its own
threads, with deskHPSDR's rules (how long, which spot wins, what counts as the
same). It must also use a `Network` with the internet: the process is bound to the
radio's Ethernet, which has none. Its tests: `cd android; ./gradlew
spotTest` (JDK 21, ANDROID_HOME set, as in build-app.sh; no test library).
