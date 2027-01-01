# droidHPSDR — working context

Read this before touching code. It records decisions already made and the
reasoning behind them, so they don't get re-litigated or accidentally undone.

## What this is

An Android SDR transceiver front end for OpenHPSDR Protocol 1/2, forked from
deskHPSDR (DL1BZ), which forked piHPSDR (DL1YCF). GPLv3.

Target hardware is a Hermes Lite 2 with the HL2+ companion board. Everything
else is secondary.

## Hardware actually in hand

Assume these are available for testing; don't write speculative abstractions for
hardware that isn't here.

- **Hermes Lite 2** with **HL2+ companion board installed** (AK4951 codec, mic
  jack with PTT, phones, local speaker, CW sidetone). Requires the custom
  gateware, not stock HL2 gateware.
- **Samsung Galaxy S26 Ultra, not rooted** (replaced the S24 Ultra the
  September notes were written for). Ample CPU and GPU headroom for WDSP and a
  fancy display. No root means no `ifconfig` and no `CAP_NET_ADMIN` — network
  interfaces can only be configured through One UI's settings, never
  programmatically. Wired link: a USB-C Ethernet adapter straight to the radio.
- **HL2 IO board (N2ADR), installed. A must-have**, not an extra (Randal,
  2026-11-23). deskHPSDR already drives it over I2C address 0x1D in
  `old_protocol.c` (detection, band/antenna, TUNE_IOB, AH-4); reuse that.
- Both boards must work together: HL2+ codec and IO board at once.

## Restart 2026-11-23 — what changed since September

Randal picked the project back up (in September only docs and
`tools/m0-probe` existed). The same day M1 was finished; see
docs/ROADMAP.md. New requirements from that restart:

- S26 Ultra replaces S24 Ultra (above).
- IO board and HL2+ are both required (above).
- **Look:** the spectrum and 3D waterfall should look like the X6100 JS8
  project's 3D spectrum (OpenX6100 PR #344, `~/Work/x6100/wt-spectrum-3d/src/spectrum.c`,
  mock-ups `~/Pictures/x6100-spectrum-3d-mockups`, picked look = "3" coloured by
  strength), but GPU-drawn and fancier, since the phone can afford it. Also
  deskHPSDR's own 3D waterfall (`src/waterfall.c`, our colour-theme patches on
  `randal007/deskhpsdr` branch display-features).
- **UI stack decided (Randal, 2026-11-23): Kotlin + Jetpack Compose** for
  controls, menus and settings, plus a native GPU surface (GLES 3 or Vulkan,
  drawn from C++) for the spectrum and 3D waterfall. Replaces the September
  ImGui choice: it looks like a desktop tool. Port the X6100 3D spectrum's
  *look* (colours, perspective, drift), not its code (that one is CPU-drawn).
- Heiko Amft DL1BZ (deskHPSDR author, has a private iOS/macOS port) advised:
  build WDSP for the target first; everything else is network code + UI around
  it; Warren Pratt's WDSP API doc is the reference. He swapped FFTW for Apple
  vDSP; on Android FFTW cross-compiles, so no swap is needed.
- upstream deskHPSDR has moved on (2026-11-16, IO board I2C hardening, Pico
  detection, codec fixes). The fork's `src/` is still identical to upstream as
  of 2026-09-07, so rebasing onto current upstream before Box 2 is free.

SDR++ Brown already connects to this radio from this phone, so the transport
path is known-good. It does **not** use the HL2+ codec, which is the gap this
project exists to fill.

## Non-negotiable design decisions

### 0. droidHPSDR is a phone UI for deskHPSDR, and matches it

Randal, 2026-12-06: droidHPSDR is "just a UI" for deskHPSDR's protocol code and
WDSP. **When deskHPSDR updates, we update to match**: take every upstream
commit in order, not only the interesting ones, so that

    git fetch upstream && git diff --stat HEAD upstream/master -- src wdsp-2.11 wdsp-2.20

prints nothing. Don't patch `src/` or `wdsp-2.*/` ourselves unless we really
need to, and ask Randal first. A bug found in upstream code is reported to
Randal (they can pass it to DL1BZ) and reaches us when upstream fixes it.

**WDSP: the version deskHPSDR's Makefile builds** (`WDSP_DIR`; 2.20 since 2026-12-15, ours since 2026-12-19:
build-deps.sh `WDSP_DIR`, CMakeLists.txt's include, tools/host-test/build.sh). Randal wants the latest.
After taking updates: a WDSP change needs `android/deps/build-deps.sh wdsp`
(the app build only links the prebuilt library), and a new upstream UI call
that fails to link gets a stand-in in `android/native/headless/stubs.c`.

### 1. Audio goes through the radio first

Mic and speaker audio ride inside the Protocol 1 frames — mic samples up in the
EP6 stream, demodulated audio down in the EP2 stream, to and from the AK4951 on
the companion board.

**Changed by Randal 2026-11-24: phone audio as well.** The HL2+ speaker stays
the main path and always plays. A PHONE switch also plays the receiver on the
phone (and so on Bluetooth headphones). It is deskHPSDR's own "local audio":
upstream `src/buffered_audio.c` compiled unchanged, with
`android/native/app/audio_aaudio.c` as its backend on Android's built-in
AAudio. Still no Oboe or other audio library (the one exception: libopus
for remote sound, below). "Phone only" (HL2+ speaker
muted) is not built: there is no clean upstream way to mute only the
AK4951 speaker; ask before adding one.

**Microphone, changed by Randal 2026-11-25 (M7):** a setting picks the
HL2+ mic jack or the phone's mic (built-in or Bluetooth). The phone mic
is upstream's own local microphone (`transmitter->local_microphone`,
buffered_audio.c's mic ring) with an AAudio input stream in
`audio_aaudio.c`; still no audio library. On the HL2+ the "Line In" bit
is the ATU enable, not an audio input (docs/M7-INVENTORY.md).

### 2. WDSP stays

PureSignal, the noise reduction suite, the TX audio chain and the filter set all
live in WDSP. Replacing the DSP means losing them. WDSP + FFTW3 cross-compile
for arm64 with the NDK.

PureSignal is a primary reason for choosing this base over alternatives. Do not
propose swapping the DSP layer.

### 3. `core/` contains no UI types

How this works since 2026-11-23: upstream files compile **unchanged** from
`src/` against the stand-in headers in `android/native/compat/` (opaque GTK
types, pthread-backed GLib locks/threads, `g_idle_add` → our own queue). No
GLib port, no `core/` move (see docs/PORTING-NOTES.md).

So the rule is: **no Compose, GL or JNI types in `src/` or `compat/`.** UI
code lives in the app (`android/app`, from M3) and talks to the radio core
through one JNI bridge. UI notifications from upstream (`g_idle_add` targets
like `ext_vfo_update`) reach the UI through that queue, never directly.

### 4. Radio threads are independent of rendering

Protocol, DSP and audio threads must keep running when the GL surface stops.
Backgrounding the app must not stall the radio, because running alongside
digital-mode apps is a goal. Do not drive DSP from the render loop, however
natural that looks from a GL render callback.

Needs a foreground service, a WiFi lock, and a battery-optimisation exemption.

### 5. Transport is abstracted

USB Ethernet and WiFi are both first-class behind one interface. Buffer depth is
a user setting, defaulting deeper on WiFi. Always allow entering the radio's IP
directly.

## Network setup

Two paths, deliberately different:

**WiFi (home LAN).** HL2 gets a DHCP lease from the router. Normal P1 discovery
broadcast to 255.255.255.255:1024. Bind to the WiFi interface explicitly —
with cellular up, the default route is not the one you want.

**USB Ethernet (direct).** No DHCP server on the link, so the HL2 times out and
falls back to APIPA at **169.254.19.221, netmask 255.255.0.0**. It is
consistently that address. Allow time after power-on — the DHCP attempt must
time out first.

The phone does **not** self-assign an IPv4 link-local address the way Windows
does, so eth0 must be given a static address by hand in One UI:
`169.254.1.1 / 255.255.0.0`. Android persists this per adapter, so it is a
one-time step.

**Verified on the S26 Ultra, 2026-11-23:**

- Static setup: Settings > Connections > More connection settings > Ethernet >
  Configure Ethernet device > Static IP. **Save stays greyed out until the
  Ethernet switch on that page is turned off**; set the address, save, switch
  Ethernet back on. eth0 then shows 169.254.1.1/16.
- m0-probe broadcast over eth0 finds the HL2 (169.254.19.221, MAC
  00:1c:c0:a2:13:dd, gateware 75.0). `ping -I eth0` 169.254.19.221: ~1.5 ms.
- **Unicast fails unless the socket is bound to the Ethernet *network*.**
  Android routes per network: an unbound socket uses the default network
  (WiFi), so `m0-probe -w` (bound only to the source address) and a plain
  `ping` get nothing back, while broadcasts happen to get through. The app
  must bind its sockets to the Ethernet `Network` (`Network.bindSocket()` in
  Kotlin, or `android_setsocknetwork()` from the NDK with the handle passed
  down over JNI). Binding to the local address is not enough on Android.
- adb over WiFi while the only USB-C port holds the adapter: with the phone
  on USB once, `adb tcpip 5555`, then `adb connect <phone-wifi-ip>:5555`
  (approve the prompt again). Lasts until the phone reboots.

Consequences for code:

- With no address on eth0 there is no route for 169.254.0.0/16 and every send
  fails with `ENETUNREACH`. **Scanning the link-local range is not a workaround
  for a missing local address** — the scan cannot leave the phone. Do not write
  one.
- On the wired path, skip discovery and target 169.254.19.221 directly.
- Do **not** program a fixed IP into the HL2 EEPROM. It disables DHCP, which
  breaks the WiFi path, and the EEPROM stores only an address — no netmask, no
  gateway.

## Fork and git strategy

This is a **fork of deskHPSDR's git history**, not a fresh repository. That
keeps blame intact, makes GPL attribution unambiguous, and allows cherry-picking
DL1BZ's ongoing HL2 fixes.

- `upstream` remote points at **`https://git.bzsax.de/dl1bz/deskhpsdr.git`**
  (DL1BZ's own Forgejo), with a pristine tracking branch that is never
  modified locally. deskHPSDR left GitHub on 2026-12-13 (his discussion #280;
  no reason given): `github.com/dl1bz/deskhpsdr` gets no more updates. Same
  history, so cherry-picks carry on as before. Reading and cloning need no
  login; his forum is https://forum.bzsax.de. Our repo is still a GitHub fork
  of the old one, which changes nothing for us.
- Bring upstream updates across by cherry-pick (`-x`, all of them, in order:
  decision 0), never by merging `master`.
- Do the `core/` and `ui/` restructure as explicit `git mv` commits so history
  follows the files. Restructure and edit in **separate** commits — a move plus
  a rewrite in one commit destroys the ability to follow either.
- **Never reformat upstream files.** A whitespace or style pass makes every
  future cherry-pick conflict. Match surrounding style even where it is not to
  taste.

## Repo layout

```
src/              upstream deskHPSDR, never edited (cherry-pick fixes in)
wdsp-2.20/        upstream WDSP, never edited (the one we build; wdsp-2.11/ kept as upstream keeps it)
android/
  deps/           build-deps.sh (FFTW, rnnoise, libspecbleach, WDSP), wdsp-smoke.c
  native/         CMakeLists.txt; compat/ (stand-in glib/gtk/gdk/cairo headers);
                  headless/ (radio_state.c, stubs.c, m1_main.c, display_null.c,
                  audio_null.c, net_target.c); run-m1.sh;
                  app/ (the app's native side: radio_core.c, display_bridge.c,
                  gl_render.c, audio_aaudio.c, demo.c, playback.c, hl2.c,
                  dsp.c, autogain.c, jni_bridge.c; M7: transmit.c, puresignal.c,
                  cw.c); headless/n2adr.c
  app/            the Android app: Gradle module, Kotlin + Compose
                  (Screen.kt, Radio.kt, RadioService.kt, SpectrumView.kt,
                  Dsp.kt, Display.kt, Hl2.kt, Meter.kt, Transmit.kt, TxAudio.kt,
                  PureSignal.kt, Cw.kt, ...); assets/backgrounds
                  (NASA pictures + CREDITS.md)
  build-app.sh    build (and `install`) the app
tools/m0-probe/   P1 discovery check
tools/features/   gen_features.py -> docs/FEATURES.md
tools/mockups/    the UI pictures (HTML/canvas; shoot.sh renders at 3120x1440)
tools/iq_convert.py, push-demo-iq.sh   the demo's IQ recording (convert, put on the phone)
tools/host-test/  the native side on this PC: build.sh, run.sh, the tests
server/           droidhpsdr-server, the remote server (main.c, build.sh)
docs/             MANUAL.md, GUIDE.md (for users; update them with the app), ROADMAP.md (status), RADIO-TEST.md (the test before M7),
                  FEATURES.md, PORTING-NOTES.md, HARDWARE.md,
                  M4-M7-INVENTORY.md, APPS-PLAN.md (the Apps box), BUILDING-AN-APP.md, REMOTE-PLAN.md
                  (remote operation), M1-PLAN.md (history)
build-android/    build output, ignored
```

The September plan to `git mv` upstream files into `core/` was dropped
(2026-11-23): upstream files compile unchanged from `src/`, and keeping
them there keeps DL1BZ cherry-picks conflict-free.

## Build targets

Decided; don't widen these without a reason.

- **arm64-v8a only.** One target device. No armeabi-v7a, no x86 emulator builds
  (`tools/emulator/run.sh`: a virtual phone that runs the arm64 app, for looking without the phone).
- **minSdk 31.** Avoids a long tail of compatibility paths.
- targetSdk must declare `foregroundServiceType` — required for the background
  operation in decision 4.
- Build host is a desktop with the Android NDK, not the phone.
- deskHPSDR builds with a Makefile plus `make.config.deskhpsdr`. Converting to
  CMake, and cross-compiling FFTW3, is a substantial piece of M1 in its own
  right — treat it as a named task, not incidental setup.

## Status, plan and features

- **Bug reports and feature requests come in as GitHub issues** (Randal, 2026-12-19): at the start of every
  session, after ROADMAP "Now", run `gh issue list -R randal007/droidHPSDR` and tell Randal what's new. The app's
  ☰ menu opens a plain issue with everything in its text under the forms' headings (GitHub dropped form boxes
  filled from a link, 2026-12-19); the forms in `.github/ISSUE_TEMPLATE/` are for the website. Issues are public, so
  the app takes addresses out of the log first. **An issue from the app has no label unless Randal filed it**
  (GitHub keeps `labels=` only for people who can triage): label it `bug` ("### What happened") or `enhancement`
  when you list them.
- **`docs/ROADMAP.md` is the status list and the plan** (sections M3-M9,
  the steps every section follows, the phone UI principles). Read its
  "Now" first.
- **`docs/FEATURES.md`** is every deskHPSDR control and action (846 items),
  generated by `tools/features/gen_features.py`. Nothing gets dropped
  without a "not doing" line that Randal agreed to.
- `docs/M1-PLAN.md` is the finished milestone 1, kept as history.
- Randal works one section at a time and wants each nailed down before the
  next: mock-ups and his pick before UI code, a radio test before a tick.
- **After every build (Randal, 2026-11-25):** `/code-review high
  <last-reviewed>..HEAD`, check each finding by hand, fix, commit, then
  install. **The fixes get reviewed too:** the next review starts after the
  newest commit the last review *saw*, never after the fix commit (until
  2026-12-06 it did, and 12 fix commits went unreviewed). ROADMAP "Now" says
  where the next review starts. Ask before
  installing while the app is in front or the radio is streaming.
- **After every install, start the app and look for a crash** (2026-12-19:
  the bug-report build died at launch on a regex Android's ICU engine
  rejects but desktop Java accepts; no host test runs Kotlin):
  `adb shell monkey -p io.github.randal007.droidhpsdr -c
  android.intent.category.LAUNCHER 1`, wait, then `pidof` the package and
  `adb logcat -d -b crash`. In regexes, never start a set with `[:`
  (ICU reads `[:name:]`): write `[-:]`, `[\s:]`.
- **Reviews have an end (Randal, 2026-12-10)**, after remote section 1 went
  through seven rounds, each finding edge cases in the last round's fixes,
  and the code grew about 145 lines (95 of them later cut):
  - Fix only what is important **and** can happen with the real setup (one
    HL2, one phone, one PC, Randal's shack). Far-fetched cases (two HL2s,
    dozens of network interfaces, DNS down) go to `docs/REVIEW-TODO.md` with
    a line on why, not into the code.
  - A fix commit gets one review, of what the fix changed. **Two rounds at
    most (Randal, 2026-12-13): a third is never started without talking to
    him first.** **Round 2's important findings are fixed straight away
    (Randal, 2026-12-19: "after the second review automatically do the fix"),
    without asking**; then stop, tell him what round 2 found and fixed, and
    leave round 3 (a review of those fixes) for him to decide. Nits from a
    review of fixes are still only written down.
  - When a feature needs fix after fix, stop and simplify it.
  - **Try it on the real hardware before polishing it.** The server's "is
    the radio busy?" check went through seven review rounds on the
    simulator, then failed in the first real-HL2 test: the HL2 never says
    "busy" (docs/HARDWARE.md). One test on the radio would have saved the
    rounds. Code that leans on how the radio behaves gets a radio test first.
- **One receiver for now; RX2 later** (Randal, 2026-11-24): don't build or
  show RX2 until he asks. `receiver[1]` already exists in code because
  `old_protocol.c` reads it.
- **Transmit: Randal asked for M7 on 2026-11-25** (after the radio-test
  fixes). Until M7's steps build it, everything stays receive-only (the
  headless build is receive-only by construction, `headless/stubs.c`; keep
  that). M7 goes step by step, each tested before the next: on the antenna through the XPA125B, low drive first, Randal watching (no dummy load, his call 2026-11-25; ROADMAP M7).

## Building and running (today)

```
android/deps/build-deps.sh            # once: FFTW, rnnoise, libspecbleach, libwebsockets, libopus, WDSP -> build-android/arm64-v8a
ADB_SERIAL=<ip:port> android/build-app.sh install   # the app (Gradle builds the native part too)
# headless test, still works:
cmake -S android/native -B build-android/cmake -G Ninja \
  -DCMAKE_TOOLCHAIN_FILE=$HOME/Android/Sdk/ndk/27.3.13750724/build/cmake/android.toolchain.cmake \
  -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=31 -DCMAKE_BUILD_TYPE=Release
cmake --build build-android/cmake
ADB_SERIAL=<ip:port> android/native/run-m1.sh -f 7074000 -t 30
```

Toolchain (installed 2026-11-24, user space): JDK 21 via mise
(`java@temurin-21`, build-app.sh finds it; system Java 27 is too new for
AGP), Gradle wrapper 9.9.2, Android SDK in ~/Android/Sdk with
`platforms;android-37.2` (Compose 1.13 needs compileSdk 37.1+),
`build-tools;37.0.0`, `cmake;4.1.2`, NDK 27.3.

**Making a release** (first one: 1.0-alpha1, 2026-12-25):
1. The version: `android/app/build.gradle.kts` (versionName, versionCode one higher), `server/main.c` SERVER_VERSION, CHANGELOG.md, README.md, the PDFs' names.
2. Commit first: both builds carry the commit, "+" means uncommitted changes.
3. `android/build-release.sh` (signed; the key is on Randal's PC only, never in the repository, never printed: **every later version needs the same key**), `server/package.sh` (in a container, Ubuntu 22.04's libraries; `JOBS=4`),
   `tools/manual/make-pdf.sh`. Everything lands in `build-android/release/`, with checksums.
4. Try that APK on the virtual phone (uninstall there first): a fresh start, the demo band, a server, every app, About → Licences, no crash. The release build can't be opened with `run-as`: use the lab's root.
   Install the previous release first and the new one over it: the settings must stay. The package's server: copy it and `droidhpsdr-mail` over those in `build-android/host-test/` before `lab.sh start` (its first start measures for 10 minutes), `server/build.sh` afterwards.
   The virtual phone then has the release's signature: uninstall before the next `lab.sh install` (since 2026-12-31 it has 1.0-alpha2 on it).
   The page's text: `build-android/release/notes-<version>.md` (the template is 1.0-alpha2's, on GitHub too).
5. Tag, push, `gh release create --prerelease`. The web page is the branch `gh-pages` (a minute until it shows). `master` is what visitors see: fast-forward it to `m3-app` with every release.

**Traps (each cost time once):**
- **Android 17 local network permission.** Without `ACCESS_LOCAL_NETWORK`
  (requested at first start) every send to the HL2 fails with EPERM, while
  `m1-rx` as the shell user works. The app asks before starting the radio.
- **An app cannot broadcast-discover**: Android hides interface details, so
  upstream's discovery skips eth0. The wired path uses targeted discovery
  to 169.254.19.221 (headless/net_target.c); on WiFi the user types the IP.
- **old_protocol_init() runs once per process** (upstream says so). A
  restart only does old_protocol_run(); radio_core.c moves the protocol's
  UDP socket to a new Android network with dup2 (adapter replugged).
- **adb**: wireless debugging (pair with the code, `adb mdns services` for
  the ports); it switches itself off, and the phone's WiFi address changes.
  If `adb connect` fails while the port is open, the phone forgot the PC:
  Randal opens "Pair device with pairing code", `adb mdns services` shows the
  `_adb-tls-pairing` port, `adb pair <ip:port> <code>` (2026-12-13).
- **Replug takes ~20 s and that is the HL2**, not the app: when its link
  comes back it looks for a DHCP server first, as at power-on (log
  2026-11-25: the app restarted within 1 s, data came 19 s later). After a
  replug the watchdog retries every 1.5 s and the screen says so.
- **A band that sounds dead may be dead**: check with another radio before
  debugging (40 m on 2026-11-25 was).
- **While tuning the radio's centre stays still** (radio_core.c "hold", Randal 2026-12-24: the smear while scrolling): a row is
  40-340 ms of samples, and a centre that moves inside them draws every signal out (measured: 188 Hz became 5.4 kHz; no label
  puts that right). CTUN is on underneath, the user sees it off (`droid_holding()`); the centre jumps only when the screen would
  run out of data, and a row with a jump in it isn't shown (the one before it again). So `vfo[0].frequency` is the radio's
  centre, **the dial is `ctun ? ctun_frequency : frequency`** as in upstream. Check: `TESTS=scroll tools/host-test/run.sh`.
- **WDSP display averaging is off** on purpose (it smeared the 3D view when
  tuning); the renderer averages rows itself (2D Av. Time setting).
- **Linker wrap**: `-Wl,--wrap=old_protocol_audio_samples` (CMakeLists.txt)
  sends receiver.c's HL2+ audio through playback.c without editing upstream;
  the same trick works for any upstream call that needs intercepting.
- **A MIDI CW keyer's key is set in one place only:** `cw_play.c`, once per
  transmitted sample (`-Wl,--wrap=tx_add_mic_sample`), in Direct and on the
  server. Never set `cw_key_down` from another thread for it: releases got
  lost. Presses come with their time from midi_app.c (Direct) or
  server/key_net.c (Remote; phone side CwKey.kt, sidetone cw_side.c). Host
  tests `cwnet`, `midi`.
- **The HL2+'s CW keyer keys the radio (and the amplifier) by itself**,
  without asking the app, whenever the "CW" bit (`cw_keyer_internal`, sent
  by old_protocol.c in CW modes) is set. Only `cw.c`'s `droid_cw_poll()`
  may set it, and only while a PTT would be allowed (Transmit enabled, no
  demo, no inhibit, in band, not timed out); `droid_tx_off_now()` clears
  it. Never set it anywhere else (docs/M7-INVENTORY.md "Step 3").
- **Stubs that hid real behaviour** (found 2026-11-25): `n2adr_oc_settings()`
  (filter board never switched), `radio_set_alex_antennas()` (RX antenna per
  band never applied), `apply_ppm_ll()` (calibration did nothing). Now real
  copies. When a feature "does nothing", check stubs.c first.
- **`ext_mox_update()` is the radio's own PTT only** (the HL2+ mic PTT and
  the paddle). Whatever else asks to transmit goes through
  `droid_mox_request()`; upstream callers are renamed in CMakeLists.txt.
- **A transmission that crosses into or out of a transverter band isn't sent
  to the radio until it's over**: old_protocol.c sees the VFOs through
  `headless/xvtr_view.h`. "The radio doesn't follow the VFO" can be that (a
  key or PTT held at the radio keeps it there).
- **PureSignal only over USB Ethernet (Randal, 2026-12-13, DL1BZ's advice):**
  `netcheck.c` holds the lock (locked unless RadioService started the radio on
  Ethernet; the server never unlocks it) and times every packet from the radio
  through `-Wl,--wrap=recvfrom,--wrap=__recvfrom_chk`. Anything new that
  switches PS on must go through `droid_ps_onoff()` / `ps_may_start()`
  (upstream callers are renamed in CMakeLists.txt). docs/HARDWARE.md. The same check feeds the main
  screen's link line (Display.kt `LinkLine`, NC_R_* = the last 10 s, Ethernet and WiFi) and the PS
  drawer's link check; `netcheck.log` is in the app's folder (`adb shell run-as io.github.randal007.droidhpsdr
  cat files/netcheck.log`). The HL2's packet counter wraps at 2^20: not a restart.
- The Gradle build is Debug: it keeps code the release build drops, so a
  missing upstream symbol may only show there (vfo.c's VFO bar did).
- **A button inside the bottom chip row must not act on touch-down**: the row scrolls sideways, so a swipe that
  starts on it would act (found 2026-12-15 on the STEP chip's arrows). StepButtons.kt `stepPress(inScroll = true)`:
  act on release, nothing on a swipe or a slide off, a hold that is already repeating keeps the row still. Outside
  the row (the capsules under the VFO box) act on touch, so a tap that drifts off a small button still counts.
- **Demo band**: `adb shell am start -n io.github.randal007.droidhpsdr/.MainActivity --ez demo true`
  (or ☰ → Discovery → Demo band). With a .wav in the app's folder
  (`tools/push-demo-iq.sh` puts the test one there) it plays that IQ
  recording through deskHPSDR's real receiver (`playback.c`; tuning inside
  it like CTUN, sound on the phone, I/Q swapped: WAV recorders' convention
  is mirrored against the HL2's); without one, a made-up band (display only).
  A recording snapshots and restores deskHPSDR's VFO/filter/per-mode state:
  nothing from the demo may reach the radio's props. Don't launch it while Randal is using
  the phone: it restarts the app on his screen.
- **`adb shell input tap` isn't a finger**: it has no movement, a finger always has a little. A page whose content sat inside a Box that consumes every touch worked in the lab and was dead on the S26 (2026-12-27). Try a new page also with
  `input swipe x y x+3 y+3 120`, and type with the keyboard's own keys (`input text` goes round the keyboard). The touch-blocking Box is an empty one behind the content, never round it.
- **Before a picture of Randal's phone** see what's in front (`dumpsys activity activities | grep topResumed`): only our app, and only when it stays in front.
- Screenshots: `adb exec-out screencap -p`; screen video:
  `adb shell screenrecord --time-limit 40 /sdcard/Download/x.mp4`.
  Randal on Remote Control: send pictures with SendUserFile as JPEG.

**PureSignal's Auto att. on voice** is ours: `app/ps_voice_att.c`; after a change run `tools/ps/build.sh` (WDSP's real PureSignal, a made-up voice and
amplifier, 40 s; `frame`: only AmpView's packing for Remote). `ps_calibration_timer` (Two Tone / Noise) stays deskHPSDR's copy.

**Test without a phone or radio:** `tools/host-test/run.sh` builds the native
side on this PC against deskHPSDR's simulator and runs CAT, TCI, MIDI, OC, TX,
XVTR, PS, the remote server (remote, sound) and its transmit safety (txsafe) at once (about 2 minutes; `TESTS="tx xvtr"` picks, `JOBS=1` shows
everything). Run it after
any change under `android/native/`. `tools/host-test/build.sh` does the
compiling (its file lists: a new app or upstream .c file goes there); `run.sh`
and the remote server's `server/build.sh` link from it.
Never start the same host test twice at once, nor build while one runs: they share `build-android/host-test/t/<test>` and
the programs (2026-12-31: 28 key-downs for 14). `scroll` fails now and then on a busy PC, `ps` "no data" by itself: compare
with an older commit in a worktree before blaming a change.

**The remote server** (`server/`, docs/REMOTE-PLAN.md): `server/build.sh`
makes `build-android/host-test/droidhpsdr-server`, the native core plus
`server/main.c` and `server/link.c` (the phone's connection: its protocol is
the comment at the top of link.c), for this PC. Try it on the simulator inside
`unshare -rn` as the host tests do: outside it, the simulator answers discovery
on the LAN. `--show-key` prints the pairing key and the QR code the phone scans;
`tools/remote-client.py` is a PC test client. Host test `remote` runs both the
server and the phone's `RemoteEngine.kt` (on the PC JVM) against the simulator.
**Transmit safety (remote section 6):** the server ends anything on the air after a second without a line from
the phone (RemoteEngine.kt sends `here` every 250 ms), held until the PTT lets go; server.conf `receive_only`
(default on), `max_drive`, `tx_time_limit` (default 120 s) hold in transmit.c whatever asks. A change to what the
phone and server send bumps LINK_PROTO (link.h), RemoteEngine.PROTO and tools/remote-client.py's PROTO together
(23 since 2026-12-31: a MIDI CW keyer's presses, 'K' packets, server/key_net.h; 22: APRS, `aprs`, and its drive; 21: the age of Winlink's gateway list; 20: Winlink, `wl`, and its drive; 19: a digital mode's own drive and TUNE, `TX_APP_DRIVE` / `TX_APP_TUNE`; 18: FT8's full auto, `keep`, `never` and the calls until it gives up; 17: PureSignal's AmpView whole, `psDisp`, server/ps_frame.c; 16: the mode finder, `finderOn` / `finder`; 15: RADE's line in the status; 14: FT4 and FT2, the mode in FT8's lines and status; 13: every newer app through one channel, `appOn` / `appCmd` / `app`; 12: the WSPR app, `wsprOn` / `wsprCmd` / `wspr`, and its narrow waterfall rows, their times negative; 11: the JS8 app, `js8On` / `js8Cmd` / `js8`; 10: the FT8 transmitter, `ft8Cmd` / `ft8t`; 9: the FT8 app's decodes and audio waterfall (8: the HL2+ jack as the mic in Remote; 7: the `hl2set` list, `serverLog`, `psDisp` for PureSignal in Remote)). Host test `txsafe`.
**Remote's transmit switch and TX spectrum (2026-12-15):** the server switches "Transmit enabled" off at every start
and the phone must not send its own saved one (Randal: off at every connect); in Remote the TX page shows the server's
value (`Tx.enabled` follows it in `Tx.poll`, never saved; `Tx.engineChanged()` on connect / back to Direct). While on
the air the server sends the transmitter's spectrum rows as 'T' packets (rows.c), the phone stores them with
`droid_tx_row_push()` and draws them while `droid_tx_remote_on_air()` (set from Tx.poll) says so: **drawing only, never
use it for transmit safety** (that is `droid_tx_on_air()`, the phone's own).
**Signed link (7a):** every phone line and UDP packet is signed with a per-connection session key over a number
that only counts up (link.c's header); a test that sends raw lines must sign them (remote-client.py does).
**Remote voice (7b-7d):** in Remote, `txSet(PTT)` doesn't go over TCP: RemoteEngine sends the phone's mic
(remote_mic.c) as signed UDP packets carrying the PTT, and server/mic_net.c keys from them (its jitter buffer is
remote_sound.c's core, linked into the server). Host test `voice`.
**Remote's sound and the open mic (2026-12-15):** the phone plays silence while its mic is open (`rs_mute`, set in
jni_bridge.c `remoteMic`), except MON into headphones (`rs_monitor`). Keep it: the buffer holds up to 500 ms of band
sound (the Reserve setting), and a speaker next to an open mic puts that on the air. deskHPSDR's own "RX Audio Network
Reserve" only acts with Protocol 2 radios, so never with the HL2.
**The settings page (section 8):** `server/web.c` serves `server/page.html` (built into the program with .incbin)
on 127.0.0.1:<port+1> (50101) only, inside the main loop; every request but the page carries the token written into
the page (X-Token), and the Host header must be 127.0.0.1 or localhost. "What happened" is `web_event()`. Host test
`page`. The txsafe test's proxy is on 50111 (50101 is the page's). Start by itself and stay awake: `server/computer.c`;
`server/install.sh` installs the program, a systemd user service and the launcher icon for this user (`--remove`).
The tray icon (8e): `server/tray.c`, sd-bus from libsystemd (the server's one extra library, Randal agreed
2026-12-14; a Pi needs libsystemd-dev to build); no session bus = no icon. Host test `tray` (its own dbus-daemon).
**Two traps found 2026-12-14:** (1) the server has its **own radio settings** (`~/.local/share/droidhpsdr-server/<MAC>.props`), not the phone's Direct ones: "keys but no RF" was its MIC GAIN 0 dB and TUNE drive 2 %; look there before suspecting the TX path. (2) Upstream's `hl2_pico_is_present()` and `hl2_iob_is_present()` queue a VFO update (`g_idle_add`) on **every call**, and glib_compat's source table (1024) is emptied only by radio_core.c's loop, so it fills while the radio is stopped ("source table full, callback dropped"): call them from the loop only (hl2.c `droid_hl2_poll`), read `hl2_pico_present` / the cached flag elsewhere. The page test checks for it.

**What Remote shows (Randal, 2026-12-19):** every setting tied to the server shows the server's value (read back,
never saved over the phone's Direct ones: `Tx.enabled`, the SDR Device sheet via `Hl2.pollRemote`, the IARU region);
what can't work in Remote is greyed with an amber line under it saying why (picture I1: `inRemote()` and
`NotInRemote()` in Dsp.kt; `Seg(off = ...)` greys single choices). The server keeps the SDR Device sheet's changes in
server.conf (`server_hl2_keep`, a second after the last change). Not coupled yet: CAT, TCI, the
tuning delay (ROADMAP "Now").
**The phone's two engines (remote section 2a):** the screens call `engine.x()`
(Engine.kt), never `Native.x()`, for anything that talks to the radio:
`Native` is Direct, `RemoteEngine` is the server. Only phone-only calls stay
on `Native` (drawing, peaks, wisdom, the demo, the mic device, HL2
reboot/DHCP/MAC). A new radio call goes into `Engine`, `Native`,
`RemoteEngine` and link.c's `run()` table. Remote's settings and connection:
Remote.kt; its page: RemotePage.kt; the scanner: Scan.kt (Google's code
scanner, agreed 2026-12-13). `jni_bridge.c` and link.c share
`engine_text.c` for the status and lists.

How the native build works and why: `docs/PORTING-NOTES.md`. Hardware
(HL2+ codec, IO board): `docs/HARDWARE.md`.

## Closing a session ("offload")

Randal's word for it is **offload** (or "closing down the session"). Do
every step, then report. Nothing may live only in this conversation.

1. **Running work:** background jobs and test runs started this session
   finished or stopped; nothing left streaming from the phone
   (`adb shell pidof m1-rx` empty). What can't finish now goes into
   ROADMAP.md as a "Next" with the exact command.
2. **docs/ROADMAP.md:** rewrite "Now (in short)"; update every section
   touched (state, Randal's decisions and picks, what waits on whom).
   "Decided: not doing" for anything he dropped.
3. **docs/FEATURES.md:** tick what was finished *and* checked on the
   radio; "not doing: why" lines for agreed drops.
4. **Other docs:** README.md (status, building), CLAUDE.md (anything a
   new session must know: traps, commands, decisions), PORTING-NOTES.md /
   HARDWARE.md when code or hardware findings changed.
5. **GitHub:** everything committed and pushed to randal007/droidHPSDR,
   `git status` clean. Say which branch is current.
6. **The phone and radio:** what's installed on the phone, how it was
   reached (adb over WiFi lasts until the phone restarts), anything
   changed in phone settings.
7. **Claude's memory** (on this PC): new lessons or preferences of
   Randal's; keep the droidhpsdr-project memory's index line current. No
   copy of the status (that's ROADMAP.md).
8. **Report to Randal** in plain words: what was done, what's waiting
   and on whom, and anything he has to do himself.

## The apps (☰ → Apps; docs/APPS-PLAN.md)

- **Shared by every app, so a new one uses them:** native `apps/common/`: `app_tap` (received audio), `app_tx` (the sound
  into the transmitter and keying, through `droid_mox_request`), `audio_wf` (waterfall rows), `map/`. Kotlin: `AppRadio.kt` (USB-D, 3.0k,
  NB off and the app's frequency while it's open, all put back after; "Transmit is off" question), `AppDrive.kt` (each mode's own
  drive: `DriveTag` in the top bar, `DriveBox` before `AppAsk()`, a number in `DriveApp` = app_tx.h's; ☰ → Digital drive), `AudioWaterfall.kt`,
  `WorldMap.kt`, `Ft8Log.kt` (one log).
- **A new app: read docs/BUILDING-AN-APP.md first** (where things go, the native frame `apps/common/apps.h`, the lab, the nevers).
- **Log, Channels, Recorder:** Kotlin only (`LogScreen.kt`, `Channels.kt`, `Recorder.kt`) but for `app/recorder.c`, fed by app_tap.c (Direct) and remote_sound.c (Remote).
- **PSK31, RTTY, Olivia:** native `apps/text/` (commands and lines: `text_app.h`), Kotlin `TextQso.kt` (no Android in it), `TextApp.kt`, `TextScreen.kt`. Tests:
  `tools/text/build.sh`, host test `text`, `./gradlew textTest`.
- **Hell:** native `apps/text/hell*.c` (commands and lines: `hell_mode.c`'s head), a kind of the keyboard modes with paper for text: Kotlin `HellText.kt` (no Android in it: columns, line ends, kinds, settings), `HellScreen.kt`. Tests:
  `tools/hell/build.sh` (`fldigi`: against fldigi's way), host test `hell`, `./gradlew hellTest`; a band to look at: `hell_test make` + `APPBAND_HZ` (tools/apps/band.c).
- **APRS** (the radio for APRSdroid): Kotlin `AprsText.kt` (no Android in it), `AprsTnc.kt` (a KISS TNC on 127.0.0.1:8001 of the phone; goes on behind APRSdroid), `AprsScreen.kt`; `./gradlew aprsTest`. JS8's own APRS messages are another thing (`Aprs` in Js8Text.kt).
  Native `apps/aprs/aprs_app.c`, through Winlink's modem and `wl_radio.c` started for packets. Host test `aprs`; the station: stationsim with `STATION_KISS`.
- **Winlink:** Kotlin `WinlinkText.kt` (no Android in it), `Winlink.kt` (the mail lives on the phone), `WinlinkScreen.kt`, `WinlinkLink.kt`; `./gradlew winlinkTest`; the other station in the lab: `tools/winlink/lab_station.py`. Native `apps/winlink/` (`wl_radio.h` how it hears and keys, `wl_app.c` commands and lines, `bridge/` Rust to C), `third_party/verityrf`. Needs Rust.
  The mail is Pat, as a program of its own (`mail/main.go`, Go: what it's told and says is at its top; `wl_mail.c` runs it; `third_party/pat-vara`): `droidhpsdr-mail` beside the server, `libdroidmail.so` in the app. No open port; the mail lives on the phone.
  Tests: `tools/winlink/build.sh test`, host tests `winlink`, `wlmail`, `wlnoise` (a simulated noisy 40 m). Never through live Winlink stations from a test.
- **SSTV:** native `apps/sstv/` (commands and lines: `sstv_app.h`; `sstv_rx.c` the receiver, `sstv_tx.c` the sound sent, `sstv_work.c` the finished picture), Kotlin `SstvText.kt` (no Android in it),
  `Sstv.kt`, `SstvScreen.kt`. The only app that may send in LSB-D (`droid_app.lsb`). Tests: `tools/sstv/build.sh`, host test `sstv`, `./gradlew sstvTest`.
- **JTTY:** native `apps/jtty/` (commands and lines: `jtty_app.h`; `jtty_hear.c` what the receiver lacked, put between `jtty_rx.c` and `jtty_demod.c` by renaming calls in all
  three builds), Kotlin `JttyText.kt` (no Android in it: who's who, Next, numbers), `Jtty.kt`, `JttyScreen.kt`. Tests: `tools/jtty/build.sh` (`quick`; `OX=1` the engine as it came),
  host test `jtty`, `./gradlew jttyTest`.
- **WeFax:** native `apps/wefax/` (commands and lines: `wefax_app.h`; `wefax_rx.c` the receiver, ours; `wefax_image.c` a chart straightened and cleaned, also for the phone through `wefax_jni.c`), Kotlin `WefaxText.kt` (no
  Android in it), `Wefax.kt`, `WefaxScreen.kt`; the stations' list is made by `tools/wefax/stations.py`. It never transmits. Tests: `tools/wefax/build.sh` (`quick`), host test `wefax`, `./gradlew wefaxTest`.
- **NAVTEX:** native `apps/navtex/` (commands and lines: `navtex_app.h`; `sitor_rx.c` the receiver, ours), Kotlin `NavtexText.kt` (no Android in it: messages, repeats, positions, stations, the search), `NavtexStations.kt` (the
  list), `Navtex.kt`, `NavtexScreen.kt`. It never transmits. Tests: `tools/navtex/build.sh` (`quick`), host test `navtex`, `./gradlew navtexTest`.
- **CW reader:** native `apps/cwread/` (commands and lines: `cw_app.h`; `cw_find.c` finds the stations, `cw_read.c` reads one, `cw_net.c` runs the two networks from `third_party/deepcw-engine` and
  `third_party/modern-cw-decoder`), Kotlin `CwText.kt` (no Android in it: the lines, who sends, what a word means), `CwReader.kt`, `CwReaderScreen.kt` (also the line on the main screen). It never transmits and
  rests while the radio does. Tests: `tools/cwread/build.sh` (`several`, `nothing`), host test `cw`, `./gradlew cwTest`; a band with Morse for the lab: `tools/cwread/cw_make.py`.
- **DSC:** native `apps/dsc/` (commands and lines: `dsc_app.h`; `dsc_rx.c` the receiver, ours), Kotlin `DscText.kt` (no Android in it: what a call says, channels, the scan, the ship list), `Dsc.kt`, `DscScreen.kt`; `tools/dsc/coast_places.py`
  makes the coast stations' places. It never transmits. Tests: `tools/dsc/build.sh`, host test `dsc`, `./gradlew dscTest`.
- **FT8, FT4, FT2:** native `apps/ft8/` (`ft8_app.c` receiver, `ft8_tx.c` transmitter and commands, `ft8_qso.c` who says what; `ft8_decode.c`'s table `ft8d_modes` has every mode's times and tones;
  `ft4_wsjtx.c` the FT4 decoder, which **includes** third_party's `ft8_wsjtx.c`: compile only the one), Kotlin `Ft8*.kt` (`Ft8Text.kt`, `Ft8LogText.kt` have no Android in them). Tests: `tools/ft8/build.sh --qso`,
  host tests `ft8`, `ft8qso`, `ft4qso`, `ft2qso`, `./gradlew ft8Test ft8LogTest ft8AutoTest`. **Full auto** (after WSJT-Z): `Ft8Auto.kt` decides, no Android in it, `Ft8Full.kt` does it and has the settings page; the phone runs it, in Remote too, and the
  core's watchdog ends it when the phone's `keep` stops coming. The Auto button only selects it (`Ft8Full.on`); `Ft8Tx.enable()` starts it (Randal, 2026-12-26). Look at it: the lab with `robotsim` (`tools/ft8/build.sh --robot`) as the simulator.
- **JS8:** native `apps/js8/` (`js8_app.cpp` the app on its own thread, its events listed at its top; `js8_key.cpp` the
  transmitter), Kotlin `Js8*.kt` (`Js8Text.kt` has no Android in it). Everything automatic is off when it opens.
- **RADE V1 and V2 (FreeDV's digital voice) are modes, not an app** (Randal, 2026-12-24): `droid_set_mode(21 / 22)`, native `apps/rade/` (`rade_mode.h` says how it hangs in
  deskHPSDR: USB-D with a filter of its own, receiver.c's `fexchange0` renamed), Kotlin `Rade.kt`. deskHPSDR only ever sees USB-D; which entry of a band's list, memory or channel is in RADE is ours to
  remember. Always upper sideband. The engine is built by `android/deps/build-rade.sh`, not in the repository. Tests: `tools/rade/build.sh`, host test `rade`. **Never report to FreeDV Reporter from a test.**
- **The mode finder** (names the digital modes in everything received; ☰ → Spots → "Find digital modes", off by default): native `apps/finder/` (`finder.h` says how it works, `finder_wide.c` the modes as wide as a voice, WSPR and RSID, `finder_app.c` the
  thread; an RSID, a sync or a spacing it can prove, never a guess from the frequency), Kotlin `FinderText.kt` (no Android in it: which app, which dial), `Finder.kt` (the names on the waterfall, under the band bar). **The HL2's samples are Q first**: finder_app.c swaps
  them. Tests: `tools/finder/build.sh` (`quick`), host test `finder` (needs the radio simulator at 192 kHz); after a change also run it over real recordings: the demo's 20 m phone band (`build-android/iq/`) must give SSTV and nothing else (`tools/finder/rec.c`), `./gradlew finderTest`; `--band` makes a whole band of I/Q for `tools/emulator/lab.sh start FILE.iq`.
- **What a mode can't use is greyed, with the reason in words** (Randal, 2026-12-24: "so people aren't wondering why"): the reasons are in `ByMode.kt`, shown by `WhyNot()`, `Chip(off=)`. A new control that does
  nothing in some mode goes in there.
- **The speech processing (processor, CESSB, CFC, EQ, leveler, phase rotator) is kept out of the apps' and RADE's signals** by transmit.c's `speech_out_of_it()`: deskHPSDR leaves it on in USB-D.
- **WSPR:** native `apps/wspr/` (`wspr_app.h` lists its events), Kotlin `Wspr*.kt` (`WsprText.kt`, `WsprNet.kt` have no Android in them).
  Tests: `tools/wspr/build.sh`, host test `wspr`, `./gradlew wsprTest`. **Never test uploads against the real WSPRnet or with Randal's call.**
- **Tests:** `tools/js8/build.sh` (the engine, 6 min), host test `js8` (keying, on the simulated radio), `./gradlew js8Test`;
  `tools/js8/build.sh --band` makes a radio simulator with a JS8 band to look at the app with.

## Borrowed code

- **SDR++ / SDR++ Brown** (GPLv3) — Android bootstrap and the GL texture-scroll
  waterfall. Take the renderer, not the UI layout.
- **The apps' engines** are untouched copies in `third_party/`, each with a README (where from, what, how to update; `verityrf` and `pat-vara` have a few small changes, named there):
  `ft8-qmx` (FT8), `js8core` + `openx6100-js8` (JS8), `openx6100-wspr` (WSPR), `openx6100-text` (PSK31, Olivia, RTTY's station finder), `openx6100-sstv` (SSTV), `openx6100-wefax` (WeFax's cleaning network, station list), `openx6100-dsc` (what a DSC call says, country numbers, the ship list's script), `openx6100-map` (the map), `freedv-text` (the callsign in RADE V2). RADE's own code (freedv/rade_c, BSD) and its Opus are fetched by `build-rade.sh`.
- **SDRoxide** (GPLv3) — only for keyboard modes with no clean upstream library
  (Olivia, THOR, FSQ).
- **AGPL-3.0 code and weights may be used** (Randal, 2026-12-23; the September ban on `sdroxide-deepcw` is lifted). GPLv3 section 13
  allows the mix. What it asks: that part stays AGPL, its notices stay, and whoever uses the program over a network must be offered
  the source: the link to this public repository in About and on the server's settings page. Prefer GPL / MIT when one is as good.
- **Quisk** — reference for IO board I2C over the HPSDR protocol. Commands must
  be spaced so they don't disrupt normal protocol traffic.

## Guardrails

- **This repository is public.** No addresses of Randal's network, phone or Tailscale, and nothing about his router in
  the docs, code or commit messages (found by review 2026-12-15); those go into Claude's memory on his PC.
- Don't refactor beyond the task at hand.
- Don't add dependencies without asking. Every one has to cross-compile.
- Don't reformat upstream files (see git strategy).
- Don't write network interface configuration code — it needs root.
- Phone audio only through upstream's local-audio path and AAudio (decision 1); no audio libraries,
  except libopus for remote sound (Randal, 2026-12-06 and 12-13; `android/deps/build-deps.sh opus`).
  In Remote the sound is `server/audio_net.c` (the server's audio backend) → UDP →
  `android/native/app/remote_sound.c` (jitter buffer, AAudio); the server mutes the HL2+ speaker while a
  phone is connected (`droid_speaker_mute`, playback.c) unless the Remote page's switch says otherwise.
- Preserve per-file GPL copyright headers when moving or copying code.
- Don't edit `vendor/` — patch via build scripts.

## Known unknowns

Answered 2026-11-23: GLib isn't needed (compat headers); the HL2+ speaker
path works with deskHPSDR's code unchanged (FT8 heard); One UI does take a
static Ethernet address (switch Ethernet off to save, see Network setup).

Still open:
- Heat and battery over a long session with the display running (WDSP itself
  is light: plain USB 53x real time on one core).
- Whether running alongside digital-mode apps is achievable without root
  (README, "Wanted, but not solved").
