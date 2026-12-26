# Building an app (☰ → Apps)

How the newer apps are made, so that a session or an agent with an empty head can do one. Read CLAUDE.md first ("The apps", Guardrails),
then this, then the app's lines in APPS-PLAN.md. The best example to copy from is PSK31 / RTTY / Olivia (2026-12-23).

**What Randal asked for (2026-12-23):** every feature the OpenX6100 app has, with our waterfall and, where it makes sense, our 3D map; looking
like the others (FT8, JS8, WSPR, PSK31); one app at a time, thoroughly; research what isn't clear. "If you think
there's a feature missing that we really should have, you can tell me at the end."
**Pictures first again (Randal, 2026-12-26, with Hellschreiber):** "I like to get back to doing that, where whenever you make a page, you can give me examples": every new page or screen
gets about six example pictures (`tools/mockups/`), and is built after their pick. The engine underneath needn't wait for it.

## Where things go

| What | Where |
|---|---|
| OpenX6100's engine files, **untouched** | `third_party/openx6100-<name>/` + README.md (from, commit, what, left out and why, licence, how to update: copy the form of `openx6100-text/README.md`) |
| Our native code around them | `android/native/apps/<name>/`; one `droid_app` (below), listed in `apps/common/apps_list.c` |
| Both builds | `android/native/CMakeLists.txt` and `tools/host-test/build.sh` (`server/build.sh` links from it) |
| Rules and text without Android in them | `<Name>Text.kt` or like it, with a JVM test in `android/app/src/test`, its task in `android/app/build.gradle.kts` (the `listOf(...)` and `check`) |
| State, settings, files | `<Name>.kt`: an `object` with `init(ctx)` (called in `Radio.kt`), `open()`, `close()`, `poll()`, `engineChanged()` (called in `Js8.kt` `appsEngineChanged()`) |
| The screen | `<Name>Screen.kt`; its card in `Apps.kt` (`built = true`, `AppsView`, the route, `tap`) |
| Tests | `tools/<name>/build.sh` (the engine alone: signals in noise), a host test `tools/host-test/<name>_test.py` in `run.sh`'s list, the JVM test |
| Credits | the About text in `Screen.kt` |

The source: `~/Work/x6100/wt-tp12/src` (OpenX6100 test package 12, commit 3ec2a9eb). **Read only: never change, stash or build anything in there.**

## The native side

- `apps/common/apps.h` has it all: an app is `{id, open, close, cmd, audio, tick, tx, tx_end}` on one thread of its own. `audio()` gets the
  receiver's sound, 12 kHz mono (before AF gain and AGC tricks matter; `fresh` = after a gap). `cmd()` gets the screen's words, tab-separated.
  `app_say("x\t...")` is a line to the screen. Say **everything** again that a phone needs when it opens in the middle (Remote reconnects).
- Sending: `app_send(lowest Hz, highest Hz, longest seconds)`, then `tx()` is asked for 48 kHz sound, peak under 1.0, until it gives
  fewer than asked. transmit.c does the rest: Transmit enabled, band edges, TX timeout, SWR, PTT. The end comes to `tx_end(why)` (20 = as it should).
  **Nothing is sent by opening an app, and nothing by itself unless the user switched exactly that on; all of it is off again on closing.**
- The apps' waterfall is fed by itself. A picture or a file goes through `app` lines too: a line to the server is at most 8000
  characters, so big things go in pieces.
- **In Remote the engine runs on the server.** Whatever is made there (pictures, text) must reach the phone as lines, and the phone keeps the files.
- No new libraries. OpenX6100 uses liquid-dsp in a few places: write that part ourselves (see `apps/text/rtty_mode.c`), and test it against noise.
- OpenX6100's own faults don't come along: measure an engine (error rate against noise, false decodes on ten minutes of noise) before trusting it.

## The screen

Copy the frame of `TextScreen.kt` or `WsprScreen.kt`: `TopBar` 44 dp (back, `AppIcon`, name, tags, what's wrong on the right), the waterfall
(`AudioWaterfall(AudioWaterfallState.shared, ...)`), the content, a 28 dp strip that says what's going on, a row of buttons; boxes with
`Page`, `Chips`, `Btn`, `SmallButton`, `Seg`, `Toggle`, `Setting`, `SpotField`, `Head`, `Note`; `AppAsk()` last; `LogBox` for the log.
- `AppRadio.open(filter, near) { the frequencies }` / `.setUp()` in `poll()` / `.close()`: USB-D, filter, NB off, and all put back on closing. Another
  mode or filter than USB-D 3.0k: look at how it's done there first, and extend it, don't go around it.
- Sending goes through `AppTx.ready(::say) { ... }` (asks when Transmit is off); reasons from `AppTx.why()`. The mode's own drive: a number in app_tx.h and `DriveApp`, `DriveTag` in the top bar, `DriveBox` before `AppAsk()`.
- `Ft8Log.add(Qso(...))` logs. `Station.grid / name / qth`, `Spots.call`: My station. `WorldMap.kt`: the map (see `WsprScreen.kt`).
- Landscape, S26 Ultra; `displayCutout` padding; the keyboard covers half. Big enough to tap, readable, no amplifier or tuner names.
- Words: short and plain, British dates and units as elsewhere; `Randal` doesn't program and neither do most users.
- Files the user wants out: `ActivityResultContracts.CreateDocument`, as `TextScreen.kt` does. Files on the phone: `filesDir`, written off the main thread.
- Regex: never start a set with `[:` (Android's engine refuses it at start-up).

## Building and testing

```
export JAVA_HOME=$(ls -d "$HOME"/.local/share/mise/installs/java/temurin-21* | tail -1)
server/build.sh                                  # the native side on this PC, with every app
(cd android && ./gradlew -q assembleDebug)       # the app; ./gradlew textTest etc. for the JVM tests
TESTS="text remote" tools/host-test/run.sh       # host tests; all of them: no TESTS
tools/apps/build.sh                              # build-android/apps/bandsim: a radio that plays any 48 kHz mono float file (tools/apps/mix.py mixes some)
tools/emulator/lab.sh                            # the whole thing on a virtual phone, in a network of its own; says how
```

**Look at every screen and box on the virtual phone** (`lab.sh app COLUMN ROW`, `lab.sh shot x.jpg`, taps with `lab.sh adb shell input tap X Y` in
3120 x 1440), with a real signal from the band simulator, and send once where the app sends.

**Never:** touch the installed server (`~/.local/bin/droidhpsdr-server`, the user service) or the real phone and radio; run the simulator or a
test server outside `lab.sh` / `unshare -rn`; send anything to a real outside service from a test; put Randal's call, addresses or
network in the code, docs or commits (tests use VE7XYZ, K1ABC); edit `src/` or `wdsp-*`; push.

## When it's done

`APPS-PLAN.md` gets a paragraph like the others (engine, screen, what it never does by itself, tests, what's left out and why),
`CLAUDE.md` "The apps" a line, ROADMAP "Now" only the state. Commit on `m3-app`.
