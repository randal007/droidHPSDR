# The Apps box: the plan

**Randal, 2026-12-06:** an Apps box in the menu for built-in apps: the ones
from the OpenX6100 project, with improved looks and made to handle nicely on
the phone. **State: the box is built (e92797fb + e27e488e, installed 2026-12-19 23:55): ☰ → Apps (A1), A2's
groups with a SOON badge on every app not built yet (AP4, Randal 2026-12-19; pictures apps-round2), My station
(callsign shared with Spots, grid), the web page card (name + address, opens in the app). The app screens
(A5 FT8, A6 JS8, A7 SSTV) aren't picked yet. Next: FT8 on the qmx port.** When it starts is Randal's call (it fits after M8 and before M10).

## Next

Randal agreed to this on 2026-12-06 ("solid plan"), to continue later. Wait
until XVTR is committed: it changes Screen.kt, Native.kt and jni_bridge.c too.

1. Build the Apps button in the menu (A1) and the box (A2): the 16 cards,
   the ones not built yet greyed out, and "My station" (callsign and grid,
   once for all apps).
2. Prove the audio path ("How" below).
3. Pictures: several different FT8 screens (A5 was a first idea); Randal picks.
4. FT8 receive only, checked against WSJT-X on the same signals.

## APRS (2026-12-29): the radio and modem for APRSdroid; built, tried with APRSdroid 2.0 RC1.1 on the virtual phone, installed 2026-12-29

Randal: "how hard or in what way could we connect to an android app aprsdroid", NA7Q's APRSdroid 2.0; "let's build it and the page". APRSdroid has the map, messages, groups and objects; we're its TNC.
- **On the phone** (`AprsTnc.kt`): KISS over TCP on 127.0.0.1:8001, this phone only. In APRSdroid: Connection protocol "TNC (KISS)", connection type "TCP/IP", server `127.0.0.1:8001`; not "VARA HF" (that one uses the phone's own sound).
  Its poll is a clock of its own, because the screen's stops while APRSdroid is in front. An empty frame every 30 s, or APRSdroid hangs up after 120 s of silence. `AprsText.kt`: KISS, AX.25 and what a packet says (`aprsTest`, 41).
- **In the core** (`apps/aprs/aprs_app.c`): packets as app lines, so Direct and Remote are the same and the PC needs no new port. Winlink's modem and `wl_radio.c`, started for packets: 500 Hz, no VARA ports. One packet at a time with the modem, up to 8 wait.
- **Never by itself:** sending is off each time it opens and after anything that stopped it or a changed connection; only packets from your own callsign go out (APRSdroid can relay others').
- Places: 10.1482 and 7.0835 USB. 10.1482 with the usual TX filter reaches past 10.150 and was refused: for a packet's over the filter is 1200-1800 Hz, then the user's again.
- Time on the air: a position with a few words 18 s, an ack 12 s, the longest message 32 s (own key limit 40 s). VARA's form sends `=` positions as `!`.
- **Three faults found by `tools/host-test/aprs_test.py`** (a station in the simulator, `STATION_KISS`), all in the copy of VerityRF, its README has them: BUSY for ever after a strong packet (Winlink had it too); a packet over 15 s taken for the noise, it and the next ones lost
  (15 of 45 heard, now 45; on the simulated radio 81 of 81 at 5 to 30 dB).
- **The page** (`AprsScreen.kt`, his pick AR2 "and details of AR6"): APRSdroid, modem, radio at the top, each says what's missing; the packets, ours too; the waterfall 1000-2000 Hz, ours orange; a tap on a packet shows all of it in the waterfall's place.
  Its card is under Log: a sixth row of TALK would need scrolling. The page must stay open, it goes on behind APRSdroid. "APRS app settings" has the steps, checked against RC1.1's own menus.
- **Seen in the lab (Remote):** APRSdroid connected, held back while sending was off, a position and an automatic receipt sent and read by the other station, a message with a map position received, all while APRSdroid was in front; connected again by itself after our app restarted, and still there after two quiet minutes.
  As it comes its position takes 20 s on the air; compressed and without a comment 12, without the altitude 6.
- **Open:** on the air. Only stations with VARA HF APRS hear it, not 300 or 1200 baud packet.

## Winlink (2026-12-27): VerityRF and Pat, with the pages WL1 and WL22; reviewed twice, installed 2026-12-27

Randal: "Let's look into xara", "I guess for this we will be using Pat as well", "Lets do verity then", and after the measurements: "Lets use verityRF". **Decided: VerityRF and Pat.**
**Pages picked:** WL1 for the mail (folders, list, message), **WL22 for the link**: two stations, you at the left in orange, the other at the right in
blue, the waterfall between them with every signal named beside it (DATA, ACK ...), the message's progress under it. `tools/mockups/layouts33.js` (WL1),
`layouts34.js` (WL22), `winlink-pictures.sh`. Randal wants all the readings VerityRF's own page has: PTT / BUSY / CONNECTED / TX / RX, the seven signal
lights, S/N (now, lowest, average, highest, a curve), the speed level each way, bytes sent, received, waiting and a second, spectrum, waterfall, noise
floor, input level, constellation, events; and ours: W, SWR, ALC, drive. A message comes packed: only its title and size are known until it's all there.
**Pat** (MIT, Go, v1.1.0) is used as a library in a program of our own, `apps/winlink/mail/main.go`: no web page, no open port; it talks to the modem over VARA's ports.

**The modem in our core (2026-12-26), built, not installed:** `third_party/verityrf` (Rust, GPL 3), our bridge to C `apps/winlink/bridge`, `wl_radio.c` (the radio's side;
its header says why it doesn't go the other apps' way) and `wl_app.c` (the app's commands: `may`, `width`, `abort`). Programs find it on VARA's ports, 8410 and 8411, on
that machine only. Its readings come as the app's lines (`v` how it is now, `l` each signal, `g` the points, `a` what happened: bridge/src/lib.rs). It hears the receiver's raw I and Q, before AGC and volume. **It sends nothing until `may 1`** (whoever asks
on the ports, or calls), and Transmit off, another frequency, PTT, SWR, the TX timeout or closing the app end the link; the app is told why.
Our answer starts 0.25 s after the other's last sound (0.1 to 0.12 s is VerityRF's own pause); links with real VARA held with twice 0.16 s more than none.
- **Tests:** `tools/winlink/build.sh test [ms block dB bytes]` (two of them, no radio), host test `winlink` (20: against a simulated HL2 with a station in it: a link, data both
  ways, what ends it). Rust needed: rustup, and `rustup target add aarch64-linux-android` for the phone. The app grows by 19 MB.
- **Two things made it better than VerityRF as it comes,** no change to what's sent: one number (third_party/verityrf/README.md: it took its own long frames for the
  band's noise and went deaf), and hearing only the signal's own width with a lower threshold (bridge/src/lib.rs, `factor`). Bits a second, 2300 Hz wide, with itself, eight links
  each now; the others two to four each, from the campaign below. Not the same test program, but the same noise and fading:

| Path | VerityRF as it comes | ours now | VARA | Skipwave |
|---|---|---|---|---|
| 10 dB, steady | 195, 1039 | 1335 to 1616 | 556, 1058 | 802, 959 |
| 3 dB, steady | 35, 163 | 414 to 464 | 265, 310 | 341, 352 |
| -4 dB, steady | no link | 2 of 8 linked, no data | 82, 107 | 112, 114 |
| -4 dB, steady, 500 Hz | no link | all linked, 4 of 8 carried 86 to 121 | 63 | 70 |
| 12 dB, moderate fading | 398 to 1112 | 783 to 993 | 360 to 800 | 406 to 964 |
| 10 dB, poor fading | 2 of 4 linked, 419, 482 | 540 to 730 | 98 to 374 | 462 to 635 |
| 4 dB, moderate fading | 1 of 3 linked, no data | 201 to 386 | 172 to 217 | 188 to 262 |

- **As VARA on a noisy band (2026-12-30; Randal: "Why does our VARA not feel like actual VARA?"):** he was right. The real VARA (bench, wine, virtual cables) calls every 2.65 s whatever the noise, 15 times, 40 s.
  Ours came 3 to 5 s apart in noise that swings and crackles: VerityRF hears out any loud sound first, and our `factor` 1.25 made nearly all of that noise a loud sound (tested with steady noise only).
  Now: `answer()` in hearing.rs (third_party/verityrf/README.md) and `factor` 1.45. With itself, four links each, bit/s at 1.25 / 1.45 / 1.7: 0 dB 121-197 / 16-102 / 0; 3 dB 393-482 / 360-482 / 357-455;
  6 dB 637-669 / 545-650 / 513-638; 10 dB 1076-1219 / 1166-1416 / 1278-1416; 4 dB moderate 246-278 / 150-272 / 136-182. 500 Hz wide, three each, 1.25 / 1.45: -4 dB 0, 84, 0 / 101-121; 0 dB 0, 117, 136 / 165-190; 5 dB 0, 382, 0 / 358-414. Packets (APRS) keep 1.25. The table above is from 1.25.
  Roughest noise (22,5,17): 1.25 links and carries nothing, 1.45 and 1.7 carry both ways.
  To a real VARA gateway, noise at our side, 16 calls each: 2 dB in the roughest noise 16 linked (middle 12 s; VARA 16, 8.4 s), 0 dB swinging 15 (9.2 s; VARA 16, 8.4 s), 0 dB steady 16 (8.5 s; VARA 16, 8.5 s; before 15 s).
- **Open: weaker than the noise.** At -4 dB (noise at our side only) VARA links with a VARA gateway 10 of 10, ours 0 of 10. An idea: `answer_begun` finds the answer's tones there easily (23 tones, noise about 0.01 a tone),
  but the rest of the link must hear as well. Another: `factor` by how much the noise swings. The scripts: the PC's `~/.cache/droidhpsdr-lab/vara-gaps` (gaps.py, catch.py, weak.sh).


**The mail part (2026-12-27), built, not installed.** A program beside the core (`droidhpsdr-mail` by the server, `libdroidmail.so` in the app; 16 MB): if it falls over, the link ends, not the radio.
`wl_mail.c` starts it with the first `mail` command and passes JSON lines both ways (all of them at the top of main.go; in pieces, because a phone's line is 8000 characters at most). **The mail lives on the phone:**
the program only holds what waits to go out and what has come in, until the phone says "got"; the phone gives the messages their numbers, so saying a thing twice does no harm, and a phone that comes back finds its link still going.
The Winlink password is only in memory, never in a file or a log.
- **With real VARA 4.9.0 (both ends with our Pat, simulated path, nothing on the air), 10 kB there and 5 kB back, all intact.** One run each:

| Path | Who calls | There after | Back after | Ended |
|---|---|---|---|---|
| 20 dB, steady | we | 62 s | 95 s | well, 110 s |
| 20 dB, steady | VARA | 61 s | 96 s | well, 110 s |
| 20 dB, steady, Pat's own way of filling the modem | we | 133 s | 202 s | well, 216 s |
| 10 dB, moderate fading | we | 175 s | 261 s | well, 285 s |
| 10 dB, poor fading | VARA | 150 s | 763 s | both messages there, the goodbye lost, 832 s |
| 3 dB, steady, 5 kB there | we | 114 s | 202 s | well, 221 s |
| 3 dB, steady, 5 kB there | VARA | 148 s | 216 s | well, 230 s |

- **VARA as a Winlink station takes an answer up to 0.53 s after its own last sound, and not at 0.8 s** (nothing tried between). Ours starts at about 0.27 s in this test. With P2P SESSION it waits 0.55 s longer. So a delay on the way to the air matters here.
- **Two things changed in what we took over:** Pat filled the modem so sparsely that most turns went out half empty (`third_party/pat-vara/README.md`), and VerityRF could say BUSY for ever after a link with a strong signal, so Pat never
  called again (`third_party/verityrf/README.md`; 40 dB: 3 of 3 links before, 0 of 3 after). Not reported to their makers yet: ask Randal first.
- **Tests:** host test `wlmail` (27: password in no file, wrong numbers refused, mail both ways over two simulated radios, both sides calling). The bench with real VARA is outside the repository (it holds a VARA licence).
- **On Android:** the source, built for the virtual phone's own processor, runs there. The phone's own build can't: the virtual phone crashes on any Go program for ARM, even one of three lines. **First to look at on the S26: does the app start it?**
- **Open:** the password goes from the phone to the server over the link, which is signed but not encrypted (Tailscale is); very weak signals (-4 dB); on the air: `OUT_LATE` in wl_radio.c (0.15 s
  to the air) is measured with the simulated radio only; the licences of the parts of Pat and VerityRF in the app's own Licences page (the server's package has them, `server/package.sh`).
- **The pages (2026-12-27):** Kotlin `WinlinkText.kt` (no Android in it: messages, JSON, the core's lines; `./gradlew winlinkTest`), `Winlink.kt` (the mail on the phone, a file each; the password locked with a key of the
  phone's own; the talk with the core), `WinlinkScreen.kt` (WL1 with Write, Gateways, another station, Settings), `WinlinkLink.kt` (WL22). Look at them: `SIMAPP=$PWD/build-android/winlink/stationsim STATION_HZ=14105000
  tools/emulator/lab.sh start`, then `tools/winlink/lab_station.py` in the lab's network (`call`: it calls us).
- **How it behaves:** opening sends nothing. A call allows transmitting until the link is over; Listen allows it until it's switched off or the app closes. Leaving the link's page keeps the link, closing Winlink ends it (it asks first).
  Disconnect while the other station sends waits until that message is over: the modem can't break in, Abort is the way to stop at once. Messages marked "station to station" never go into Winlink, the others only there.
- **Not seen yet:** a real gateway (never from a test), so Winlink's own questions (password, new account, big messages) are built but have never been seen.
- **Randal's to decide before a public release:** VARA's paid speeds (VerityRF always says it's registered).

**The modems against VARA HF 4.9.0**, before that: 230 links of 150 s over a simulated channel on the PC, nothing on the air; every byte that came was right. 2300 Hz, the 16
hard ones for each pair (noise of 3 and -4 dB in 3 kHz, good, moderate and poor fading): links that held and carried data, average bits a second:

| | with itself | calling VARA | called by VARA |
|---|---|---|---|
| VARA | 16 of 16, 323 | | |
| VerityRF 0.1.28 | 9 of 16, 266 | 6 of 16, 127 | 12 of 16, 181 |
| Skipwave 1.5.0 | 16 of 16, 412 | 16 of 16, 366 | 16 of 16, 313 |
| xara-streisand 0.2.0 | 16 of 16, 434 | 16 of 16, 379 | 16 of 16, 331 |

On a clean path all four are alike (4 600 to 5 300 bits a second). Six ran at a time, which cost VerityRF some: three of its failed calls to VARA held when run alone. With two at a
time it still didn't link on a poorly fading 10 dB path in two of three tries: that was the deafness above.

## Hellschreiber (2026-12-26): built, his pick HE1 (like the PSK31 page)

Randal: "make a digital app for hell ... do a ton of research ... all the features that you need to the UI", and: about six pictures first, as for
every new page from now on. **Pictures:** `tools/mockups/layouts29.js`, `hell-pictures.sh` (the paper in them is real, from the engine).
**Engine:** a fourth mode of the keyboard modes' frame (`text_app.c`, app id `hell`, so contact, macros, log and typing on come with it):
`hell_kinds.c` (16 submodes: Feld, FM 105/245, PSK 105/245, Duplo 245/490, Slow, MSK 31/63, Press, Hell-80, X5, X9, and the tone pictures S/MT and
C/MT), `hell_rx.c` (sound to grey), `hell_read.c` (reads the letters: a Viterbi search over fldigi's 15 fonts, two widths and every line-up),
`hell_tx.c`, `hell_mode.c` (its commands and lines are at the top). The paper goes to the screen as columns of 28 greys with where the sender's
columns begin, so it can be drawn twice, as the machines did, or lined up; the reader is only a help and for the log.
- **Reads without a mistake down to** (peak power against the noise in 2.5 kHz): MSK 31 -9 dB, Slow, FM and MSK 63 -6 dB, PSK -3 to -6 dB, Feld and Hell-80 0 dB,
  Press and Duplo 3 to 6 dB, X5 6 dB, X9 9 dB. Clocks 0.3 % off and 10 Hz mistuned don't matter. Noise, carriers and CW give no letters: signal
  must be over what the filter makes of noise, and text has an empty strip under it.
- **Against fldigi's code, both ways:** `tools/hell/build.sh fldigi`, all seven submodes it has. Our RSID is named by our mode finder.
- **Which tone is black:** fldigi's way (the lower) for all; the inventor's page has PSK-Hell's white as the turned phase, another source the
  opposite: that's what Reverse is for.
- **Left out:** GL-Hell and PC-Hell (start-stop, not on HF), CP-16 (the tone pictures show it).
- **Tests:** `tools/hell/build.sh` (98 checks), host test `hell` (27).
- **Next:** the pick, then `HellScreen.kt`; the mode finder should open it and name FM and PSK Hell; manual, guide, About.

## FT8: the decoder in the app (2026-12-20)

Randal: start with the qmx port, third-party code in its own folder (easy to update). **Done:** the decoder in
`third_party/ft8-qmx/` (untouched copy of qmx-panadapter 84a6b27, README there), droidHPSDR's interface
`android/native/apps/ft8/ft8_decode.h` (one slot in, each message once, the callsign table kept from slot to slot),
and `tools/ft8/` (`build.sh`, `ft8_wav`: decodes WAV files; `--phone` builds it for the S26). Same 586 messages as
qmx's own harness on 40 real slots. **Time a slot on the S26: 2.0 s at Deep, 1.0 s at Normal** (the PC: 2.2 s),
so the phone keeps up easily: WSJT-X shows the slot's decodes about 2-3 s after it ends too.
**The audio path (2026-12-20):** `android/native/apps/ft8/ft8_app.c`. receiver.c's hand-off to TCI is renamed in
receiver.c only (CMakeLists.txt, as for CAT/TCI) to `droid_rx_tap_on()` / `droid_rx_tap()`, which feed FT8 and pass
every block on to TCI unchanged: src/ untouched. The AF volume is taken back out (the decoder hardly cares about
level anyway: 1/30 to 30 times gave 133-136 of 134 messages); 48 to 12 kHz by a 63-tap FIR; slots by the wall clock
(:00/:15/:30/:45 UTC), decoded 0.3 s after each slot on their own thread; the decodes in a queue
(`droid_ft8_lines`). PC test `tools/ft8/build.sh --tap <wav>`: a real slot played through it in real time at 48 kHz
gave the same messages as the WAV decoded directly (same SNR, DT, frequency) plus one weak CQ. **The server can run
it now with no screen:** `ft8_test = 1` in server.conf (decodes into the server's log), or `ft8_test = <folder>`
(also each slot as a WAV, to check against WSJT-X's jt9 on the PC). **On the air 2026-12-20** (HL2 in Remote, 20 m,
38 slots, 10 min): ours 1201 decodes, jt9 `-8 -d 3` on the same slots 1048; 1042 in both, 6 only jt9's (weak), 159
only ours (149 of them a7, from the slot 30 s before, which jt9 run file by file can't do; their calls are heard in
other slots, so real). DT and frequency equal (DT within 0.01 s, frequency within 1 Hz). SNR: mean the same, but a
spread of 4 dB between the two; the saved WAV decoded offline gives our live SNR exactly, so it's the port's SNR
estimate, not the feed (third_party, left as is; a look later). 2-3 s a slot on the PC. Next: the FT8 screen pictures.

**FT8 screen (Randal, 2026-12-20).** Round 1 (F1-F10, `tools/mockups/layouts24.js`): leaning to F1 (WSJT-X's two lists)
or OpenX6100's FT8. Decided with it: while FT8 is open the mode goes to **USB-D (DIGU)** and the **noise filters go
off** (restored when it closes); the **GridTracker-style world map** of the OpenX6100 apps is one switch away (List /
Map / Split), and **the map code is shared with the other apps**, as the waterfall's is: port OpenX6100's own map
(x6100_gui `src/js8/map_render.cpp`, `geo.cpp`, `js8_map.cpp`, `tools/map_data/js8_map.bin`, LGPL-2.1+, no LVGL) into
the native core once, drawn for any app. Round 2 (G1-G8, `layouts25.js`, the map drawn by that code via
`tools/mockups/ft8-maps.py`): F1 and OpenX6100 variants with the switch. **Picked (2026-12-20): G1 for List, G2 for
Map, G7 for Split.** Step A built (receive only): `Ft8.kt` (G1: band activity, your frequency, tap the waterfall for
RX, the FT8 band list, USB-D + NB off while open, all put back on close), the shared audio waterfall
(`apps/common/audio_wf.c` + `AudioWaterfall.kt`), Direct and Remote (link 9: `ft8On`, `ft8Settings`; the server sends
`ft8`, `ft8s`, `awf`). Reviewed three rounds (09a9c0ae, c3c4479a, 5a0098ed), installed 2026-12-21, waiting for Randal's
radio check. The restore rule: FT8 sets the radio up only once its own status has come (`Radio.liveStatus` ≥ 10), keeps
what it found per engine, and puts it back on close when that engine's radio is live (else as soon as it is). Each
Remote connection is sent the last 45 s of decodes (the phone drops the ones it has). Next: step B, the shared map
(OpenX6100's code) for G2 and G7; then FT8 transmit.

**Step B built 2026-12-21, not reviewed, not installed:** List / Map / Split. OpenX6100's map code untouched in
`third_party/openx6100-map/`, our interface `android/native/apps/common/map/` (libdroidmap.so: C++, apart from the radio's
library), its data in `assets/map/` (js8_map.bin 1.0 MB, cty.dat 0.34 MB), the shared drawing `WorldMap.kt` (drag, pinch,
tap picks; World / Auto / Close), FT8's stations `Ft8Map.kt`, who sent a message `Ft8Text.kt`. Tests: `tools/map/build.sh`
(26/26), `./gradlew ft8Test`. "Worked" and your own QSO's red line come with the log and transmit.

**Eye candy for the map (Randal, 2026-12-21):** the map was made for the X6100's small processor; what can the S26 do?
Pictures WM1-WM18 in `~/Pictures/droidhpsdr-mockups/ft8-map-candy` (`tools/mockups/layouts26.js`, `map-candy.sh`; a WebGL
shader, so it ports to GLES). **He really likes WM1's look (the Earth now: NASA day and night, grey line) and WM6's angle
(the map laid back).** Round 2 puts the two together: WM13-WM17, film WM18 (flat to laid back). **Built 2026-12-21**
(Randal: "Yeah, let's do that"):
- **Fingers:** one moves the map; two zoom and move it; both up or down together tilt it (up = lay back). Tilting keeps
  World / Auto / Close; moving leaves them (tap one to go back). The **3D** button goes between flat and WM14's angle.
- **Layers** (a box on the map, all kept on the phone): **Who hears me** (PSK Reporter, off at first), **Heat map** (off),
  QSOs heard (on), Signal columns (off; only in 3D), Moving lights (on).
- **Who hears me:** PskFeed.kt, a small MQTT client for PSK Reporter's live feed (how it works: OpenX6100's
  psk_reporter.c), over a network that has the internet (Spots' chooser). Your call, your band, FT8, last 15 minutes, only
  what's reported from then on. Blue lines, brighter the better you're heard, dimmer when there are many; a blue ring on
  a station you hear too. Only connected while FT8 is open and it's on.
- **Drawing:** MapGl.kt (GLES 3), the sums in MapMath.kt (`./gradlew mapTest pskTest`), fingers and views in WorldMap.kt.
  OpenX6100's map_render is gone (the GPU draws js8_map.bin's borders itself). Pictures: 5.0 MB in the APK, about 125 MB
  of graphics memory while the map shows.
- **Tried on a virtual phone** (`tools/emulator`) with made-up stations and PSK Reporter's real feed. **Not on the S26
  yet: speed, warmth and battery there are not known** (Moving lights redraws 30 times a second; off = only on change).

## FT8: which decoder (bake-off 2026-12-19)

Randal asked to compare decoders before building FT8 (the Android apps FT8CN and FT8TW too). On the PC, against
WSJT-X's own jt9 (details and tools: `~/Work/ft8-bakeoff/NOTES.md`, kept off the repo):

| | WSJT-X jt9 | qmx-panadapter's C port of WSJT-X 3.2.1 (GPL-3) | our OpenX6100 engine (ft8_lib + 2nd pass) |
|---|---|---|---|
| weak signals, 520 sent (-26..-14 dB) | 57.3 % | 58.3 % | 44.2 % |
| crowded band, 420 sent | 95.0 % | 95.7 % | 87.6 % |
| real recordings (jt9 = 42) | 42 | 31 (contest exchanges not ported) | 36 |
| time a slot, PC | ~2 s | ~2.5 s | ~0.2 s |

Round 2 (same evening): one real hour of 20 m (CE3TSK's published 240 slots) and fading from WSJT-X's simulator.
On the real hour our OpenX6100 engine found **61 %** of jt9's 4081 messages, the qmx port 97 % (plus 118 jt9
didn't); with fading ours falls 3-4 dB behind (2 dB without). Adding WSJT-X's last step to ft8_lib's leftovers
doesn't close it (62 %). JTDX, JTDX_contest and Decodium still to measure.

Rounds 3-4 (same night; every decoder over each set in time order, as on air): on the real hour, WSJT-X 4733,
qmx port 4736, JTDX_contest "max decodes" 5685 (+20 %, no false decodes in any simulation, Fortran), Decodium
"deep" 5510 (+16 %; 2 dB better than WSJT-X on clean weak signals, ~1.5 dB worse in hard fading, a few false
decodes; its FT8 decoder is C++), ours 2501. Settings that find the most (JTDX_contest "pipeline", Decodium
"harvest") make false decodes. Full tables: `~/Work/ft8-bakeoff/NOTES.md`.

FT8CN's decoder is ft8_lib (2023, source no longer published), FT8TW's is closed, hamdigital-android's is plain
ft8_lib: none open is better than ours. The qmx port decodes like WSJT-X itself. **Not decided yet**; open: real
HL2 band recordings, its time on the S26, contest messages (our contest_msg.c).

## Why built in

It answers README's "Wanted, but not solved" (digital-mode apps alongside
droidHPSDR): Android has no virtual audio cable, but an app inside ours needs
none.

## The apps

From OpenX6100 (read in test package 11, 732502ea):

| Group | Apps |
|---|---|
| Talk | FT8 / FT4 / FT2, JS8, PSK31, RTTY, Olivia, JTTY, WSPR, SSTV |
| Listen | WeFax, NAVTEX, DSC, CW reader |
| Tools | Recorder, Channels, Log (one for all apps) |

**Plus a web page card** (Randal agreed 2026-12-06): deskHPSDR's Extras → "User
defined Window with Webaccess" goes here instead of Extras. The user sets its
name and address, e.g. the ATU-100 tuner's page.

Not carried over: Settings, WiFi, Bluetooth, GPS (the phone has them).
Callsign and QTH become one "My station" setting. XARA: not now (its paid
part can't go into a public APK). For remote operation see
REMOTE-PLAN.md, "Digital modes run on the server".

## How


**FT8 transmit and the log, built 2026-12-21** (Randal: "Finish the app transmit and all the features we want"; no pictures
were picked for the TX box and the log: his look at them is wanted):
- **Where:** the sequence `apps/ft8/ft8_qso.c` (which message is next: calling, CQ, the strongest caller, repeats, waiting
  while they work someone else, a Fox), the transmitter `ft8_tx.c` (tones, keying), both in the native core: on the phone in
  Direct, on the server in Remote (link 10: `ft8Cmd`, `ft8t`). The screen: `Ft8Tx.kt` (strip, TX box), `Ft8Log.kt`.
- **Keying** is `droid_mox_request` like PTT, so Transmit enabled, band edges, TX inhibit, TX timeout and Remote's link watch
  all apply. The tones go in where TCI's do (`droid_tci_mic`). MOX at the slot's start, tones at 0.50 s at the radio, MOX off
  when the last one is out. It stops by itself: no answer after 6 tries, the watchdog (6 min), PTT / TUNE / VOX, a frequency
  change, high SWR (when SWR protection is on), FT8 closed. It doesn't start outside USB-D, with RIT / XIT / split, or outside
  the TX filter; the strip says why.
- **Nothing goes out by opening it or by one tap:** a tap picks a station, Call (or a second tap) calls it; with Transmit off
  it asks.
- **Decoding in two halves** (12.1 s and 14.6 s into the slot, as WSJT-X), so the answer is ready when the next slot starts;
  later decodes still change the message in its first 3 s.
- **The log** is ADIF on the phone (`files/log.adi`), in Remote too, one for all the apps; a QSO logs itself; Export writes a
  copy. Worked stations: grey in the list and on the map. Your QSO: a red line.
- **FT4 and FT2** (2026-12-23): the switch at the top left. The decoder is WSJT-X's FT4 routine by routine in C (`apps/ft8/ft4_wsjtx.c`): the same
  1529 messages as WSJT-X's own jt9 on 240 slots off the air, signal reports and times too. FT2 is FT4 at twice the speed, so it goes through the same one: 1160 of
  1289 on 240 slots, one false. Slots 7.5 and 3.75 s, no halves; an over can begin up to 1.5 and 0.7 s late. The mode goes to the core as a command
  (`mode`, ft8_tx.h); changing it ends a QSO going on and goes to the mode's frequency on the band. In the log: MFSK / FT4, FT2.
- **Not in it:** contest exchanges and Fox / Hound as a mode, uploading spots; the log goes to QRZ.com by hand since 2026-12-24 (see Log, below).
- **Tests:** `tools/ft8/build.sh --qso`, host tests `ft8` and `ft8qso`, `ft4qso`, `ft2qso` (whole QSOs), `./gradlew ft8LogTest`.

**JS8, built 2026-12-22/23** (Randal: all the features of the OpenX6100 JS8 app, the same map and waterfall; "basically just
complete it, and then we'll test it"; no picture round, the chat is A6):
- **Engine:** OpenX6100's own JS8 engine and js8core, untouched, in `third_party/`; `apps/js8/` around them. On the phone in Direct,
  on the server in Remote (link 11). Inbox, held messages and history are kept where it runs.
- **Screen:** stations left, Everything or the chat with one station right; Chat / Map / Split. Frequencies (GhostNet and
  your own), speeds (Ultra too), Auto (AUTO, heartbeat, heartbeat answers, auto CQ), Inbox and held messages, APRS (grid, GPS,
  POTA / SOTA, SMS, email, Winlink, services), questions, saved messages, history, alerts, time sync, decode marks, log.
- **On the air:** nothing by itself until switched on, and all of it off again when JS8 closes. SWR over 3 for half a second switches
  the automatic senders off; deskHPSDR's SWR protection ends the message too, if it's on.
- **The waterfall** is one for all the apps now: 12.5 rows a second, moved along with every screen frame (60 a second on
  the virtual phone, FT8's was in steps).
- **Other layouts** (Randal, 2026-12-24, since the apps were built without pictures): J1-J6 in `~/Pictures/droidhpsdr-mockups/js8-round1` (`tools/mockups/layouts27.js`, `js8-pictures.sh`). **Picked J1** (today's, the stations as a table), with the waterfall running on behind everything, see-through as in OpenX6100: levels J1a-J1f in `js8-see-through`; **picked J1b, 30 %, built 2026-12-24** (`Js8Screen.kt`: the strip at the top is clear and takes the taps; `AudioWaterfall`'s `strip`; Everything and the groups are a row of buttons over the table).
- **The log** takes JS8 QSOs too (ADIF MODE MFSK, SUBMODE JS8), with name, comment, POTA / SOTA.

**WSPR, built 2026-12-23** (Randal: "let's start with WSPR as well now"; no picture round, it looks like FT8 and JS8):
- **Engine:** OpenX6100's coder and decoder (SP2KMO; the unpacking from WSJT-X), untouched, in `third_party/openx6100-wspr/`;
  `apps/wspr/` around them: `wspr_app.c` the two-minute slots, `wspr_tx.c` the beacon. Each decode is measured again there
  (strength, time, frequency): the engine alone read up to 4 dB low; now within 2 dB of WSJT-X's own wsprd on the same recording.
- **Screen:** List (with the shared waterfall, zoomed in on 1312-1688 Hz), Map, Split. The beacon off or in 1 slot of 10, 5, 3, 2 or every one,
  by chance within each group; frequency 1405-1595 Hz by tap or slider; bands; clear; export of `wspr_spots.txt`; km or miles.
- **Power:** 10 mW to 5 W, as the level of WSPR's own sound under the drive, which isn't touched (so nothing to put back); the
  drive is the most it can be. "The message says" is for an amplifier behind the radio.
- **Never by itself:** the beacon is off when WSPR opens and closes; PTT, another frequency, SWR over 3 for half a second, a stopped radio
  switch it off. A TX timeout under 113 s is refused at once with the reason (an over is 110.6 s).
- **WSPRnet** (off until switched on): spots after each slot, "listening" when there were none; kept for the next slot when it can't be
  reached. **Who hears me** asks wspr.live every 5 minutes; the switch is the one FT8 and JS8 have for PSK Reporter. The phone does both, in Remote too.
- **Tests:** `tools/wspr/build.sh` (also against wsprd), host test `wspr`, `./gradlew wsprTest` (a made-up WSPRnet: tests never report
  to the real one); `tools/wspr/build.sh --band` makes a radio simulator with a WSPR band.

**All the rest, from 2026-12-23** (Randal: "complete every single app one at a time ... all the features that we have for those apps in that program
should come here"; no pictures, SWR scan last and only researched). How they're built: BUILDING-AN-APP.md. LINK_PROTO 14 has one channel for all of them.

**PSK31, RTTY and Olivia, built 2026-12-23**, one screen for the three (`TextApp.kt`, `TextScreen.kt`), the contact shared, so changing mode keeps it:
- **Engine:** OpenX6100's PSK31 and Olivia coders, untouched (`third_party/openx6100-text/`); `apps/text/` around them. RTTY's receiver is ours
  (OpenX6100's needs liquid-dsp). Olivia's search for the signal is ours too: OpenX6100's stuck to noise in the 8 and 16 tone modes and
  then missed 25-90 % of the overs. Error rates in noise are in `tools/text/build.sh`: PSK31 perfect at -8 dB, RTTY at -2 dB, Olivia at -8 to -10 dB.
- **Screen:** the waterfall (a tap goes onto the signal), the text with callsigns to tap, the contact, Next and your macros, a line to type on that
  joins what's going out. Call, name, place, report and contest number come out of the text; the QSO logs itself when the 73 has gone out; the text can be
  kept in a file. RTTY: speeds, shifts, reverse, follow, letters after a space. Olivia: eight modes, reverse.
- **Not in it:** QPSK31 and PSK63 (not in OpenX6100 either).
- **Tests:** `tools/text/build.sh`, host test `text`, `./gradlew textTest`.

**SSTV, built 2026-12-23** (pictures sent and received; `Sstv.kt`, `SstvScreen.kt`):
- **Engine:** OpenX6100's decoder and its two noise cleaners, untouched (`third_party/openx6100-sstv/`, by Hany El Imam); `apps/sstv/` around them. Modes, both ways:
  Robot 8, 36, 72, Martin M1, M2, Scottie S1, S2, DX. Pictures start from their header, or are found when they're already under way (after 2-7 s, DX 13 s).
  Ours: the tuning error is measured and taken out before decoding (OpenX6100 measures it but doesn't use it: 60 Hz off costs 4-9 dB there), Robot 36 shows in colour as it comes,
  the sound that's sent (OpenX6100 can't send Scottie DX) and the FSK ID after it, MMSSTV's: who a picture is from, and your call after yours (a switch).
- **Screen:** the picture big at the left, line by line (a tap: the whole screen), the waterfall with sync, black and white marked, the last pictures. Sending is a page of its own that shows exactly
  what goes out: a photo from the phone, the camera or a received picture, moved and pinched under the words; the words (CQ, answer, report, 73 ..., your own) with your call and theirs filled in,
  20 colour sets, their picture small in the corner. LSB-D below 10 MHz, USB-D above, by the band; a tap changes it. Pictures are kept on the phone, as received and cleaned: share, save to the phone's gallery, delete.
- **By itself:** it receives and keeps pictures while it's open; it sends nothing. The QSO is logged when the 73 picture has gone out (a switch).
- **A mode longer than the TX timeout is greyed and refused** beforehand (Scottie DX is 4:30; ☰ → TX). A picture to send goes to the core in pieces with a checksum: nothing is keyed unless all of it is there.
- **Not in it:** modes OpenX6100 doesn't have (PD, Robot 12 and 24, Wraase, Pasokon ...): their names are shown when one is heard.
- **Tests:** `tools/sstv/build.sh` (pictures through noise, a slanted clock, off tune, from the middle; ten minutes of noise and other modes: none), host test `sstv`, `./gradlew sstvTest`.

**JTTY, built 2026-12-23** (WSJT-X's contest mode: short messages, many stations at once, at any time; `Jtty.kt`, `JttyScreen.kt`). A screen of its own and
not a fourth keyboard mode: there's no stream of text to follow but one line per message from everybody in 3 kHz, and the contact is numbers.
- **Engine:** OpenX6100's coder and receiver, untouched (`third_party/openx6100-jtty/`, by Kris SP2KMO); `apps/jtty/` around them. Reads whole messages down to -13 dB (94 of 100;
  -14 dB: half). Ours, in `jtty_hear.c`, against three things measured in it: a static crash every 2.5 s left 0 of 50 at -4 dB (now 50); made-up messages,
  in two hours 71 from static and 49 from carriers (now 0 and 1); and with ten stations at once 82 of 120 got through (now 114).
- **Screen:** the waterfall (a tap: where you send), the messages, one line each and growing as it comes (ours red, to you blue, CQ green, worked already grey), the contact, **Next**
  (what goes out now: CQ, your call, exchange, TU, AGN?), WSJT-X's F1-F8, and a line to type on (%M %H %E). A tap on a message picks whose it is, on a callsign that one.
- **By itself:** nothing is sent. Who answers you is picked when nobody is (your call in it, or near your own CQ where nobody else calls); a contact is logged, with both numbers, and the number goes up when the TU (or your number, if you had answered a CQ)
  has really gone out; a stopped one takes both back. OpenX6100 logs it when the button is pressed, and takes the first callsign for the sender's: in "W9XYZ TU CQ K1ABC CQ" that's the wrong one.
- **Not in it:** sending contacts to a logging program on the network (WSJT-X's UDP), a log file of its own (it's in the one log), RTTY-roundup and other
  exchanges than 599 and a number as keys (type them), calls with a stroke in the keys (JTTY's packing hasn't got them; typed text has).
- **Tests:** `tools/jtty/build.sh`, host test `jtty`, `./gradlew jttyTest`.

**RADE, built 2026-12-24** is not an app but two modes (`Rade.kt`, native `apps/rade/`; CLAUDE.md). The JS8 and FT8 screens are 45 % see-through over the waterfall (Randal's J1c; first J1b, 30 %).

**WeFax, built 2026-12-23** (weather charts by shortwave, receive only; `Wefax.kt`, `WefaxScreen.kt`):
- **Engine:** the receiver is ours (`apps/wefax/wefax_rx.c`). OpenX6100's (Hany El Imam) knows one speed and one size, needs the start tone, and took none of five recordings off the air by
  itself; it's the yardstick in our test now. From his app: the network that cleans a chart and the stations' list (`third_party/openx6100-wefax/`). Ours: 60, 90, 120 and 240 lines a minute, IOC 576 and 288 by
  the start tone, start by the tone or the phasing lines, **or in the middle of a chart** (after 14 s), up to 300 Hz off tune (measured and shown), the end by the stop tone or when the
  signal is gone. Two charts with a lost stop tone between are two charts.
- **Where the lines begin and how they lean are only two numbers beside a chart**: measured from the phasing lines, else from what stands upright in the picture, else what that station's last one had; changed by
  finger or by itself at any time, also years later, without loss.
- **Screen:** the chart big at the left, line by line; while there's none, what the station sends today with its times. Stations: 26 (80 frequencies), the nearest first (My station's grid), what's on now; a tap on a later
  chart tunes there in time while WeFax is open. The charts are kept as received and cleaned, named by the schedule: pinch, turn, negative, mirror, share, save to the phone's gallery (Pictures/WeFax). A list of your own can be brought in (OpenX6100's format).
- **The stations' list** is OpenX6100's (after weatherfax.com) with NOAA's corrections; `tools/wefax/stations.py` makes it and says what's uncertain. The US weather service proposed in June 2026 to end its shortwave charts.
- **Not in it:** a jump in the sound (a lost WiFi packet in Direct) moves the lines after it a little and isn't put right by itself.
- **Tests:** `tools/wefax/build.sh` (made-up charts through noise, fading, clocks, off tune, from the middle; 12 minutes each of noise, Morse, RTTY, speech, music, FT8: no chart), host test `wefax`, `./gradlew wefaxTest`.

**NAVTEX, built 2026-12-23** (sea warnings and weather in SITOR-B, receive only; `Navtex.kt`, `NavtexScreen.kt`):
- **Engine:** the receiver is ours (`apps/navtex/sitor_rx.c`); OpenX6100's (Hany El Imam) is the yardstick in its test. Ours finds a station up to 60 Hz off tune by its rhythm, follows its drift and clock, uses both
  times each character is sent, and says for each how sure it is. A carrier beside the station doesn't stop it. Text is kept in numbered pieces on the server, so a screen that was gone misses nothing and gets nothing twice.
- **Messages** (`NavtexText.kt`): from ZCZC to NNNN, by station (B1), kind (B2) and number; without a frame (HF) by their dates. One that comes again is put together with the first: what one hearing lost, the other
  fills in. Doubtful, lost, mended figures and positions are coloured. The last 500 are kept on the phone, search and rescue and kept texts longest; share, save all as text, delete. What shows: by kind and by station
  (A, B, D and L always); what's hidden is kept.
- **Text:** all that comes in, as it comes. **Map:** the stations of your area on this frequency, whose turn it is, which were heard today, and the places the messages name. **Timetable:** every station's times,
  the next one first, for your NAVAREA (by My station's grid) or another; a tap goes there.
- **Search:** over the frequencies you pick; it stays to the end of what a station sends and goes on, or stops there. It stops when you turn the dial.
- **The stations** (259 NAVTEX, 83 HF frequencies): after Alan Gale G4TMV's World NAVTEX Database (October 2026) and NBDP Database (2024), checked beside the ITU's list of 2017; western Canada (D Digby Island, H Amphitrite Point, both
  518 kHz only) beside the Canadian Coast Guard's Radio Aids 2026. Not checked off the air.
- **Not in it:** 518 and 490 kHz at the same time (it takes a second receiver); Japan's 424 and China's 486 kHz (other letters).
- **Tests:** `tools/navtex/build.sh` (`quick`; `OX=<OpenX6100's src/navtex>` its receiver beside ours), host test `navtex`, `./gradlew navtexTest`.

**CW reader, built 2026-12-24** (Morse to text, receive only; `CwReader.kt`, `CwReaderScreen.kt`):
- **Engine:** two open neural networks, DeepCW (e04, MIT) and Modern CW Decoder (SP9EPS, Apache 2.0), run by our own C code and merged: what both read alike is sure (white), the rest a guess (pale, never left out).
  133 passages off the air: 0.5 % of the letters wrong, guesses included (the sure ones alone: 1.6 %, some are missing then); 117 minutes of other recordings: 1.8 %; made-up stations, 6 in the 3 kHz: 0.1 %. Text comes about 3 s late.
- **Finds the stations itself**, up to eight in the 3 kHz, and follows drift and the dial. A tone is a station only once it has sent real letters: 30 minutes each of noise, speech, FT8, RTTY, carriers, crashes
  and mains buzz gave none. Two stations less than about 30 Hz apart are read as one. When it takes more than half a processor core it follows fewer.
- **Screen:** one station's text, large (four sizes), the others in a list. Auto follows whoever sends; a tap in the list or on the waterfall stays with one. A tap on a callsign opens the log, on a word (QTH, 5NN, <KN>) says
  what it means. Zero beat puts the dial on the station. Hear 3 kHz widens the receiver until the app is closed; without it nothing on the radio is changed. Text kept in a file: off until switched on.
- **A line on the main screen** over the spectrum: off until switched on.
- **Not in it:** sending; two stations' contact joined into one text. Not checked off the air, nor its load on the S26.
- **Tests:** `tools/cwread/build.sh` (`OX=1` OpenX6100's decoder instead), host test `cw`, `./gradlew cwTest`.

**DSC, built 2026-12-23** (ships' digital selective calls on MF and HF, receive only; `Dsc.kt`, `DscScreen.kt`):
- **Engine:** the receiver is ours (`apps/dsc/dsc_rx.c`), after ITU-R M.493-16. It finds a call by its known start, tries every shape a call can have and keeps what fits the sound and the error check best; a call is
  "checked" only when nothing else comes near. All of 200 calls right at -6 dB (in 2500 Hz), 96 of 100 at -7, half at -8; all right too with fading (at 10 dB), 70 Hz off tune, a wrong clock or a strong carrier beside it; OpenX6100's gave at most 80 of 100.
  Four hours of noise, Morse, RTTY and speech-like sound: no call. Every channel in the 3 kHz is read at the same time (8414.5 to 8416 kHz: four).
- **A call:** who calls whom (flag, country, ship or coast station, name), what about, frequencies, position, in one sentence as well; the call it answers or its answer; Listen on the voice frequency, and back. What's read in part shows
  with question marks and "in part". Repeats are one line. A distress call stays as a red line until it's tapped;
  a checked one about a ship not told of in the last hour also sounds on the phone: two soft notes, twice, under a second (Randal, 2026-12-23), never while transmitting or with VOX on.
- **Names:** OpenX6100's ship list comes with the app (272,403, `assets/dsc/ships.bin`, 7.6 MB; `third_party/openx6100-dsc/README.md` says how to make it anew); your own go first, one by one or from a file.
- **Scan:** the six distress channels, or any groups; it stays while a call comes in, and stops when you turn the dial. Filter and search. The newest 5000 calls are kept on the phone, distress and urgency for good; export as a table.
- **Map:** coast stations at their town (629 places, `assets/dsc/coast.txt`), ships where they said they were, a line between the two when both are known.
- **Not in it:** the QR code (a VesselFinder button instead); a ship database of your own as `ships.bin` (a file of names does it); VHF channel 70 (the HL2 doesn't get there).
- **Tests:** `tools/dsc/build.sh`, host test `dsc`, `./gradlew dscTest`. Not checked off the air.

**Log, Channels and Recorder, built 2026-12-23:**
- **Log** (`LogScreen.kt`, `Ft8Log.kt`): (also the LOG chip in the main screen's bottom row: tap = a new contact, hold = the log) the log every app writes, as its own card: search, correct, add by hand, bring in and give out ADIF (fields we don't
  know are kept), the map. The same screen opens from inside the apps, without the map.
  **QRZ.com** (Randal, 2026-12-24; `Qrz.kt`): Log → QRZ: the logbook's API key (kept in `noBackupFilesDir`, never logged), "Check it" (ACTION=STATUS), and one button that sends what isn't there yet, one contact in a request. The mark is ADIF's own `QRZCOM_QSO_UPLOAD_STATUS` in the log: Y there, M corrected since (goes again with OPTION=REPLACE). CB isn't sent. QRZ's own page of the API refuses programs: the requests are as Wavelog sends them; the answers' other words (REASON, STATUS's fields) are from memory and not checked against the real service. Tests: ft8LogTest. Never test against the real one with Randal's key.
- **Channels** (`Channels.kt`): OpenX6100's list, as long as you like: name, frequency, mode, and here the filter and AGC too. A tap tunes and closes; the
  handle on the left moves one; search, sort. The X6100's `channels.json` goes in and out. deskHPSDR's own M0-M9 stay in the Band sheet.
- **Recorder** (`Recorder.kt`, native `app/recorder.c`): the receiver's sound as .m4a, 24 kHz, 48 kbit/s (22 MB an hour), without the AF volume; goes on under other
  apps and with the screen off. In Remote it records what the phone gets, so PHONE has to be on. An .aac while it records, so a crash loses nothing.
  Play (the live sound is silent meanwhile), jump about, rename, share (`Share.kt`), save a copy, delete. **Not in it:** the X6100 can play a recording on its speaker; here it plays on the phone only.

**SWR scan: left out, its card is gone (Randal, 2026-12-24).** Researched 2026-12-23 (they're wary of it for the radio's sake, and "we might just delete that app"):
- **What it is:** a carrier stepped across the band into whatever is connected: 50 steps, round and round while it runs. OpenX6100 does it at 5 W and leaves the stepping to the
  X6100's own firmware, which was built for it. The HL2 has nothing like it: we would step the frequency while transmitting.
- **The risk is real but not measured by anyone:** in the HL2 group (Aug 2025) one owner's HL2, fine with 7 W, "smelled burnt" after a mismatch while
  tuning a loop and gave 1.8 W afterwards; what broke isn't in the thread. Nobody, the designer included, gives a safe power or time into a bad SWR, and neither the
  protocol nor the wiki documents a shutdown for SWR or heat in the radio itself: deskHPSDR's SWR protection in software is all there is.
- **An amplifier or tuner after the radio** makes it worse: the amplifier makes far more than the scan's power out of it, and an automatic tuner starts moving its relays
  under power. The app can't see whether one is in line.
- **At a power that is surely gentle (0.3 W or less) the HL2's own meter is weak:** reports in the group have 1.6 shown where a real analyser says 1.07, at 5.7 W;
  low power makes it coarser. So a safe scan would draw a doubtful curve.
- **The HL2's VNA mode** (Quisk's quisk_vna) does it properly, but needs a return loss bridge between radio and antenna, not only the antenna cable.
- **Recommendation: leave it out and take the card away.** For one frequency TUNE shows the SWR already; for a curve a NanoVNA (or the like) is
  safer and far more exact. If they want it anyway: 0.3 W at most, inside the band, 21 steps of 0.1 s with a pause between, stopped at the first
  reading over 5, only after a "no amplifier, tuner in bypass" question, and a radio test into a dummy load first.

- **The engines (decoders, encoders) come over, the screens are new.** SSTV,
  WeFax, NAVTEX, JTTY, WSPR's decoder and the CW reader have no LVGL in their
  engine folders; DSC, FT8 and JS8 have it in two or three files. The X6100
  screens (LVGL, 5", knobs) become Compose screens.
- **Engines in the native core**, not in Kotlin: in remote mode (M10) they
  then run on the server, on clean audio instead of Opus.
- **Audio, to prove first:** deskHPSDR's TCI audio path looks like the way in
  and out without editing `src/` (`tci_audio_rx_block()` from receiver.c, the
  TX side in tci_audio.c; a linker wrap as for `old_protocol_audio_samples`).
  Check: not affected by the volume; NR off while a digital app is open.
- **Transmit:** nothing transmits when an app opens. Every app goes through
  transmit.c like PTT: Transmit enabled, band limits, TX timeout. SWR scan
  sweeps a carrier into whatever is connected, the amplifier included: last.
- **JS8 behaves like desktop JS8Call-improved** (the X6100 project's rule).
- **Licences:** the app and engine files checked are LGPL-2.1-or-later or
  GPL-3 (a few have no header: check each when it's taken). Fine in a GPLv3
  app; keep headers and credit the authors (R1CBU, R2RFE, SP2KMO, Hany El
  Imam / the Murus team, VE7NHW, K1JT and the WSJT team, JS8Call) in About.

## Suggested order

1. The Apps box, My station, and the audio path, with **FT8 receiving only**
   (easy to check against WSJT-X on the same signals).
2. FT8 transmit, the log. **Built 2026-12-21.**
3. JS8. **Built 2026-12-23.** WSPR too (Randal, ahead of the rest).
4. SSTV and WeFax (the phone's screen shows these off).
5. The rest, one at a time; SWR scan last.

Each one: pictures, build, code review, radio test.

## Pictures, round 1

`~/Pictures/droidhpsdr-mockups/apps-round1`, source `tools/mockups/layouts16.js`.

- A1 the menu with an Apps button
- The box, three ways: **A2 cards in groups (picked)**, A3 like a phone's home screen,
  A4 a row that slides up over the waterfall
- Examples: A5 FT8, A6 JS8 as a chat, A7 SSTV
