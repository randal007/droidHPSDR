# droidHPSDR roadmap

**This is the status list.** One file, top to bottom: what's done, what's
next, what's waiting on whom. Session history lives in git and in
`docs/M1-PLAN.md` (milestone 1, finished).

## Now (in short)

*2026-12-31:* **the second release, 1.0-alpha2** (Randal: "Yes release it"), tag `v1.0-alpha2` (dec00cda), link 23: Winlink, APRS, Hell, a MIDI CW keyer through the server, FT8's full auto. Tried on the virtual phone: installed over 1.0-alpha1 with its settings kept, the package's server, all 18 apps, the demo band, the licences. SM0FPR told on issue 1.
**Not done: the app and the server of this version on Randal's own phone and radio** (still f2a71c9f, link 22, both; they have to go on together, as the test build: the release has another signature and can't go over it without losing the settings).
Host test `scroll` comes and goes while the PC is busy (its worst line of 6 s; the older code fails it too).

*2026-12-29:* **APRS for APRSdroid: built with its page (AR2 + AR6's details), tried with his APRSdroid 2.0 RC1.1 on the virtual phone, installed 2026-12-29 17:57** (APPS-PLAN.md "APRS"). Reviewed twice (4d94e3ee..63e3e81e: 10 findings, ..b11a2ae8: 6), all fixed; round 2's fixes are in the commit after b11a2ae8, reviewed with the missed ones. Link 22: app and server together. Next: on the air at 10.1482 or 7.0835, low drive first: is anybody heard, is a position read by another station (APRSdroid's Log shows both).
**Found in the lab, not fixed:** an app started again while the server is still stopping the radio for it (about 8 s) says it isn't connected and doesn't try again by itself; Start does it.
VerityRF's stuck BUSY is fixed with it, for Winlink too. The missed reviews since 12-19 are done (2026-12-27, three batches, 5 findings, fixed in e8487761, 33b97fe8, 7c47842a); those three fix commits, 4d94e3ee, aa090982 and 04499dba were reviewed on 2026-12-29 too (Randal: "do all the reviews that you missed"): 6 findings, all fixed in 358ca730. That one and the gateway's frequency (04499dba..a7c2a4fb) reviewed the same day: 8 findings, fixed in 7fc58af6, and round 2 on that: 6, fixed in 23198418. That and Winlink on a noisy band (7fc58af6..2e243c34): 8 findings, fixed in ba931ffe; round 2 on it: 8, fixed in the commit after it; the even calls (ba931ffe..0620fed3): 7, fixed in 9a851dfa; round 2 on it: 5, fixed in the commit after it; the CW keyer (9a851dfa..10b52005): 9, fixed in 96c11537; round 2 on it: 6, fixed in the commit after it; **the next review starts after 96c11537.**

**Next time, in this order (offload 2026-12-31):**
0. **This version on Randal's phone and PC, both together** (asked 2026-12-31, not answered: he offloaded; ask again, don't install without his yes). Build fresh, the last test build is older than the release: `server/build.sh`, `android/build-app.sh`; keep the installed server, its mail part and the app (the lab's `before-...`) first; the radio is off for a moment; the app mustn't be running the radio.
   Then, with him at the radio: receive, a short voice over and FT8 into the dummy load at low drive, and CW from a MIDI keyer if he has one (**ask**). The two keyer notes have to be set up on the server once.
   Waiting: SM0FPR's answer on issue 1 (the cable with a hub, and this version); Randal: is typed CW (REMOTE-PLAN 9 A) something he'd use, six pictures first.
   The release page says "no mail through a Winlink gateway yet" and "nobody known to have heard the APRS packets": he hasn't confirmed either; correct the page if he says otherwise.
   The next review starts after 96c11537: dec00cda (round 2's fixes) hasn't been reviewed.
1. **APRS on the S26 and on the air.** Installed 2026-12-29 (link 22): the app 3561adea by Randal from the PC's download at 17:56, the server 3561adea at 17:57 (the way back: the lab's `before-3561adea`, server and mail part, with the app 14b3afee). It starts, connects, and **APRSdroid works with it on the S26 (Randal: "aprsdroid is working with 127.0.0.1:8001 I made a few transmissions")**: the server's log has two packets sent on 7.0835 (18:16 and 18:18, about 6 s each, drive 7, the HL2 gave 0.2 W), none heard in some 9 minutes there. **Open: is anybody heard, does anybody read ours** (more drive, 10.1482 too).
   APRS Connect looked at and left out (Randal, 2026-12-29: its radio connections are only in the paid version). The page's button is "TX enable", its help "APRS app settings", his words. **On the phone since 2026-12-29 19:51: the app 358ca730** (by Randal, from the PC's download; adb doesn't get in: pairing needs the code and the address with its port); the server stays 3561adea, nothing of it changed since.
   **Winlink: a gateway picked is a gateway tuned to** (Randal, 2026-12-29: "I pick a gateway, it doesn't change the frequency I'm on ... I want to be able to tune before"): the radio moves at the tap, and to the last gateway when Winlink opens (before: only when the call began). App only.
2. **Winlink's paused calls: found and fixed 2026-12-29, not on the air yet** (Randal 12-27: "it would stop the pings and then start randomly"; 12-29, VE7RUR on 7.1045: one call each time, then nothing for 8 and 14 s). After a call the modem waits for an answer, and every sound over its
   noise level that it can't name made that 0.2 s longer, without end; and it still had 20 m's noise level on 40 m. Now (2026-12-30, after Randal's "I don't think we match VARA") it calls as evenly as the real VARA, 2.68 s, whatever the noise (APPS-PLAN "As VARA on a noisy band"), and the noise is learnt afresh on another frequency (third_party/verityrf/README.md; host test `wlnoise`, a simulated noisy 40 m: before, one call and no link in 6 of 6 runs; now it calls on and links).
   With it "Ignore BUSY" beside the lamp (Randal: "a bypass on the busy band block"), until Winlink closes; the lamp no longer lights for our own call. **App and server both, with the even calls: f2a71c9f installed 2026-12-30** (server 06:27, app on the S26 06:28, checksums compared; the way back: the lab's `before-f2a71c9f` holds the server f9db6cab). **Open:** on the air; gateways weaker than the noise (-4 dB): VARA links, ours doesn't; Randal is to choose: improve VerityRF's hearing, or look at XARA again.
   APRS waits for a clear channel too and has no such button: ask Randal whether he needs one.
   Also not checked on the S26 yet: Winlink's writing page and ☰ → Digital drive react to a finger (fixed 2026-12-27).
3. **With Randal at the radio:** PTT and TX lamps together (in the lab they are); a real gateway, first in Remote, then in Direct; Gateways → Update: radio with a real answer from Winlink.
4. **GitHub issue #1** (dSudden, 2026-12-26, tablet, Direct over WiFi, 192 kHz): keying by MIDI (PTT on note 18, CW on note 17) gave "buffer underrun" after a few seconds and the relays buzzed; asked for a TX buffer setting. Read in the code: in CW the HL2 is asked to keep 12 ms, his WiFi pauses 12-50. Randal, 2026-12-29: the HL2 over WiFi isn't to be relied on, cable or server; "let's fix the issue" all the same: 40 ms in CW over WiFi (1a38efad, `app/tx_buffer.c`, host test `cwbuf`), no setting. Answered the same day. **Open: a radio test (CW over WiFi, Direct), and his word whether it helps;** he can only get it with the next release. CW by MIDI has its own timing now, in Direct too (5, below): he was told on 2026-12-31, with 1.0-alpha2.
5. **CW in Remote:** a MIDI keyer on the phone, through the server (REMOTE-PLAN 9 B), **built and released 2026-12-31, link 23: app and server together; not installed on Randal's phone and PC, not on the air.** Next: Randal's yes to install, then a real keyer into the dummy load at low drive. In Remote the server has its own list of MIDI controls: PTT (CW Keyer) and CW Key (Keyer) have to be set up there once. A (typed CW) waits for his word: six pictures first.

*2026-12-27, **installed 13:41** (server 8ae1cf1c, app 14b3afee at 13:48, link 21; starts, connects over Remote, receives, no crash; the way back: b4e92213 or a27199c5, both kept in the lab):* **Winlink has its pages: WL1 (the mail) and WL22 (the link).** Looked at on the virtual phone with a simulated station: mail and pictures both ways, being called, no answer,
Disconnect, Abort, the server restarted in the middle, the mail part killed. VerityRF in our core (4723e3ba) and Pat beside it: messages with attachments both ways with real VARA, on the PC, nothing on the air; 10 kB there and 5 kB
back in under two minutes on a good path. Two flaws in what we took over were found and fixed. APPS-PLAN.md "Winlink". Reviewed twice (ae865d41..e4f985f4: 10 findings, all fixed; ..9930bb70: 9, the five that matter fixed, one label too, three small ones in REVIEW-TODO.md 32); link version 20, so the app and the server go
together. The server's package has the mail part and its licences. The mail part runs on the S26 (started by hand with the app's rights; the app itself starts it only in Direct). Android warned at the first start that it isn't made for 16 KB pages: harmless on the S26 (4 KB), fixed in tools/winlink/build.sh. **The gateways' list by radio, built the same day** (Randal: "In winlink express it does it for you and updates the list"): Gateways → Update: radio puts a request for the catalogue's PUB_VARA
into the outbox, the answer goes into the list by itself (`WlList` in WinlinkText.kt). Nobody has written down how Winlink lays that list out: any layout is read and checked against the list the phone has, and not used when it doesn't fit. Seen in the lab with today's real
list in a made-up layout: 9.6 kB on the air, 1:35 on a good path. **Open: a real answer from Winlink; if the app says it can't read it, look at that message's text.** Reviewed twice (c202f03f..9255a64c), link version 21. **First try by Randal, 2026-12-27:** see "Next time". Next: a real gateway with Randal at the radio, first in Remote, then in Direct.
Host tests: all pass but one that comes and goes, `ps` "no data" (the simulator doesn't always send again after being frozen; 3 of 5 passed).

*2026-12-26, midday:* **FT8 and the bars on the waterfall** (Randal: "The full auto button overrides the TX enable button ... it has to wait for the TX enable button before it starts"; "the blue bar, it doesn't work properly"; "the TX bar should follow the contact"; TX hold
and even/odd settings; the same for Hell's bar). Auto only selects full auto (amber), Enable TX starts it (red), TX on stops it and leaves it selected; Call and CQ by hand never start it. **Bars you can drag**, one gesture in `AudioWaterfall.kt` for all the apps
(before, there was only a tap and a long press); the keyboard modes' bar no longer jumps back (the core's next lines told the old place). TX follows the contact, stays (Hold TX) or finds a clear spot; the blue bar follows the contact, as WSJT-X's.
Hold TX and Even / Odd in the bottom row. New: full auto in one half only (WSJT-Z's lock), "Also who has just finished" (its "Treat 73's as CQ"). The server has one small change (RTTY, Hell: a bar dragged right after a tap stays where it was dropped); the link is the same. Reviewed twice (a75a610e..b81b8c81), 9 and 8 findings, all fixed; round 2's fixes are in the commit after it: **the next review starts after that one.** All host tests pass. **Installed 2026-12-26 12:49** (app and server 713525af): the app starts, no crash. **On the air the same day (Randal): Hunt for 30 minutes, a few contacts, "seems to work pretty good".** Settings and List / Map / Split are cut off on his S26: its screen is 832 dp wide, the virtual phone's was 891 (try `wm density 600` there). Six pictures (tools/mockups/layouts30.js, FB1-FB6), the decode count goes; "I like both FB1 and FB2": built as one (below). Seen on the virtual phone with answering stations. **Not in here, from the comparison
with WSJT-X and WSJT-Z, for Randal to choose:** DXpedition mode (Hound), whom to answer first after a CQ and the "Who to call" limits for them too, skipping the grid, a sound or buzz when someone calls you or a new country shows, new grids and "new on this band", contests.

*2026-12-26, afternoon, **installed 14:23** (app and server a27199c5, link 19; starts, connects over Remote, receives, no crash; the way back: 713525af, both kept in the lab):* **Full power in Olivia, the ALC shown, FT8's buttons** (Randal: "FT8 and I'll get 40 watts out ... the same drive level, when I do Olivia, I only get 10 to 15"). Measured (tools/text): Olivia's peaks were at -2.4 dB and its average 6.1 dB
under a steady tone: 9.8 W where FT8 gives 40. WDSP's ALC only turns down (MaxGain 0 dB, upstream's), so nothing made up for it. Now `olivia_level.c` limits the peaks by 4 dB and filters, three times over: average -1.1 dB (31 W), the same peak as FT8, over 40 Hz beside it under -50 dB, reading at the noise limit
the same within 1 % of the letters (32/1000 at -14.5 dB: 6.1 -> 7.3 % wrong). The others were right already, by peak: PSK31 -1.1 dB, RTTY, FM / MSK Hell and all the steady ones 0; Feld-Hell averages -7.8 dB because it is mostly off, C/MT -12. `AirLine` (Transmit.kt): W, SWR and ALC in every app's red line. FT8: List / Map / Split with icons,
never pushed off (the rest scrolls), CQ only over the list, the blue tag opens the bands. Also fixed: RTTY's Snap ended when the receiver started afresh (since 713525af). **Radio test, into the dummy load, the drive where FT8 gives 40 W, not touched in between; note the amplifier's meter (average) and the ALC in the red line:**
1. FT8 CQ (40 W). 2. RTTY (40). 3. Olivia 32/1000 (about 30; a peak meter: 40). 4. PSK31 (25-31). 5. FM Hell 105 (38), then Feld-Hell (about 7, peaks 38). ALC -0.4 to -0.6 dB each time. Much less than that in one mode only: tell Claude which.
**Power by hand, as VARA has it** (Randal: "choose to use the ALC code, but we can also choose to use the drive level instead, and then have an easy way for us to change the drive level"): six pictures, tools/mockups/layouts31.js PL1-PL6; **picked PL6, with "tune" as the button's name and the way in from the top bar ("the transmit bar is only available when you're transmitting"); built the same afternoon, link 19:**
`AppDrive.kt` (the Drive button in every sending app but WSPR, the box), `TX_APP_DRIVE` / `TX_APP_TUNE` in transmit.c: the mode's own drive counts only while that app's over or its TUNE goes out, the radio's own is never touched, 0 there stays nothing. **All modes on one page, ☰ → Digital drive** (Randal: "access all the drive levels in one page"; six pictures, tools/mockups/layouts32.js, picked DL4; under AGC, because the menu must never scroll). TUNE is a carrier where the app sends (on the dial from the page), 10 s at most, no IO board tuner. **Radio test: By hand on one mode, TUNE into the dummy load, then FT8 at its old power.**
**Exit in the menu, and the notification comes back** (Randal: "it doesn't show it in my notifications, so I can't close it"; Android 14 and later let a running app's notification be swiped away, and the menu's Close only closed the menu): Exit stops the radio and closes the app, "Close" is now "Close menu". Reviewed twice (713525af..7ab4d4a3: 6 findings; ..d3986e33: 7, one serious: a TUNE tapped as an over began left the radio keyed with the microphone open), all fixed; **the next review starts after the commit "Review round 2 of the drive".** This TUNE stops at SWR 3 after half a second, the radio's own goes on.

*2026-12-26:* **Hell (Hellschreiber), a new app, built** (Randal: "do a ton of research on it ... add all the features that you need"; picked HE1 of six pictures: like the PSK31 page). 16 submodes, sends, receives, reads callsigns; engine ours, checked against
fldigi's way of doing it; the mode finder opens it. Seen on the virtual phone in Remote with made-up stations (Feld-Hell, FM 105; an answer and typed text sent). No change of the link's number, but the server must be the new one. Left out: GL-Hell, PC-Hell, CP-16.
Reviewed twice (a8ecceff..970dd58b), all findings fixed; the fixes of round 2 are in the commit after it. All host tests pass, `tools/hell/build.sh` 120/120. A whole contact with the log (73, "Logged") made on the virtual phone. The Apps box got lower cards, so nine fit.
**Installed 2026-12-26 10:41** (app and server a75a610e; also the FT8 Auto button): the app starts, no crash. **Open: a radio test. The next review starts after the commit that says "round 2".**

*2026-12-25, after the release, not installed yet:* **FT8 late start** (Randal: "let's just copy how they did 75%"): a tapped station is called at once up to 11.25 s into the slot (FT4 5 s, FT2 0.7 s as before), its first over only, also in the
middle of another over; CQ and automatic answers keep 3 s. Measured with WSJT-X's decoder: a first call begun at 7 s is read, at 9 s seldom, at 11 s never (ft8_tx.c's header). Host tests ft8 39/39, ft8qso 9/9, `--qso` 80/80. Radio test open.
**FT8 settings page and full auto, built 2026-12-25** (Randal: "a settings menu ... full auto on for CQ and, or just hunting for other stations", as WSJT-Z; picked FA1): Call CQ, Hunt, Both; Wait for it; the button "Auto" became
"Full auto" and "follow the answers" moved into the page. It runs on the phone (`Ft8Auto.kt` decides, no Android in it; `Ft8Full.kt` does it and has the page), the core got `keep` and the calls until it gives up. Tried on the virtual phone in Remote with
stations that answer (tools/ft8/robot.c). WSJT-Z's band changes left out on purpose. **Installed 2026-12-25 19:21** (app + server 3825dbcb, link 18): starts, connects over Remote, receives, no crash. **The button, changed the same evening** (Randal: "should work for any full auto settings ... they should light up"): a tap starts and stops the kind chosen last ("Auto: CQ / Hunt / Both", red while it runs), a hold changes the kind, the page only chooses. Reviewed (3825dbcb..164d84fb), 3 important findings fixed: a tap just after it ended by itself doesn't start it again, Halt works with the list of kinds open, the button always names the kind that runs. Round 2: 3 more, fixed. Not installed yet (Randal said yes 2026-12-25; the phone's wireless debugging was off).
**On the air (Randal, 2026-12-25):** about half a dozen FT8 contacts made, RADE received; RADE transmit and sending with the other apps not yet. README, manual, web page and release page say so (the release's PDFs don't yet). **Open: a radio test, in Remote and in Direct.** Review round 1 (aa9c1968..526c4ea8): 7 findings, all in full auto, all fixed (PTT/TUNE while it only listens, the choice waits for the whole slot, ...). Round 2 (526c4ea8..d1c6d629): 5 important, all fixed (the core says which slot it decoded, the phone's clock had it wrong in FT4 and with clocks apart; ...).

*2026-12-25:* **the first public release, 1.0-alpha1** (Randal: "the first alpha release of this program"), tag `v1.0-alpha1`: the signed app, the Linux server's package, the manual (docs/MANUAL.md), the guide (docs/GUIDE.md), a README for
visitors, CHANGELOG.md, the web page (branch `gh-pages`). How it's made: CLAUDE.md "Making a release". On the virtual phone the release app starts fresh, shows the demo band, connects to a server and opens all 15 apps; the server's package was
installed on Ubuntu 22.04, Debian 13 and Fedora 43. **Not done: the release app on a real phone** (Randal's has the test build, with another signature: the release can't go over it without losing its settings).
Not reviewed: d1c6d629..3825dbcb and the commit after a8ecceff, both round 2's fixes (a round 3 only if Randal wants it). **For Randal to decide:** leaving the app lets go of PTT only; TUNE, Two Tone, VOX and FT8's Auto go on until stopped or timed out (read in the code): is that what he wants? Google's code scanner isn't free
software: keep it? **Found while writing the manual, not fixed:** labels cut off ("Contest-free (Region 1)", "Split off on band change", the text beside "Transmit enabled"); a band's list shows the old mode right after going to USB; the AF slider says
"HL2+ speaker" also when the sound is on the phone; the server's settings page is blank while the first start plans the FFTs (up to 10 minutes); no way to type the pairing key instead of scanning it; `./gradlew check` fails on 19 old lint errors.
*2026-12-25:* **the S-meter read 14 dB (a bit over 2 S units) too low, since the first version; fixed, installed 09:44 (app and server).** On the radio: 14.3608 MHz -113 dBm before, -100 after. Randal noticed it ("abnormally low"). `rx_gain_calibration` was 0; deskHPSDR sets 14 for the HL2 in start_radio(), which we
don't run (another stand-in that hid real behaviour). Changes every dBm the app shows, CAT and TCI too, and AGC Automatic's gain by 14 dB.
*2026-12-25, found while filming the new demo video, fixed, installed 09:44:* "Clear the text" in PSK31, RTTY and Olivia crashed the app at the next letter; NAVTEX crashed while every station known on a frequency had its turn.
*2026-12-24, new, Randal's idea:* **read a whole CW band at once: possible, waits on his pick of B1 to B6** (`~/Pictures/droidhpsdr-mockups/cw-band-round1`, sent to him; Claude's pick: B1 callsigns on the main waterfall, B2 a
lane per station as its own page). A prototype on the PC (our own `cw_find.c` / `cw_read.c` many times side by side; `~/.cache/droidhpsdr-cw/band`, README there, not in the repository): 100 made-up stations in 192 kHz: all found, 88 % of
their own callsigns right after 90 s, 1.3 % of the letters wrong, 57 % of one PC core. The phone (estimate only): about 40 to 60 stations in Direct, everything in Remote; the link's number goes up. Voice costs it a lot of processor, so it
should stay in the CW part of the band. Not tried: a live radio, the phone, tuning while it runs.
*2026-12-24, new, Randal's idea:* **the mode finder: built, link 16 (app and server go together).** His words: "detect digital mode or type of mode" in the background while looking around the spectrum, tap = go to that
mode, lined up. **His pick: M3** (names under the frequencies; since 17:50 bubbles on the waterfall right under the band bar, he didn't want the black strip; a colour for each mode, grey for a mode we can't open, pale with a "?" for a guess; `tools/mockups/mode-finder.py`). Switch: ☰ → Spots → "Find
digital modes", **off by default**. It searches everything received (receiver.c's `tci_rx_iq_block`; in Remote on the server). What matters is the mode's name; the callsign only when it comes for free. Modes the app doesn't
have are named too (Randal: "like, for example, Hell"); the guide is PSK Reporter's list (2026-12-24: FT8 2.9 M, FT4 88 k, WSPR 87 k, CW 13 k, JS8 12 k, VarAC 3.2 k, FreeDV 408, FST4W 391, FT2 259, RTTY 83, PSK31 81,
JTTY 54, MSK144 38, Q65 33, packet 27, JT65 25, Opera 20, SSTV 7, Olivia, ROS, Contestia a few). It names FT8, FT4, FT2, JS8 (not its slow speed), WSPR, PSK31 / 63 / 125, RTTY, CW, JTTY, SSTV, RADE V1 and V2,
VARA (any of its control frames, 500 or 2300 Hz; 2750 reads as 2300), Hell, MFSK8 / 16, Olivia and DominoEX, and whatever sends an RSID (fldigi's list: THOR, Contestia, MT63 ...; it keeps the name while something is
heard there). **On recordings of real signals:** VARA in weak ones too, RADE V1 and V2, and on the 20 m phone band of the demo recording a true SSTV station (Scottie 2) and nothing else in 150 s; two made-up hours of noise,
carriers and Morse: nothing. Real speech did look like Olivia and DominoEX now and then: those two must be heard twice. Weak spots: Morse in deep fading; Olivia 64/2000 in fading. 384 kHz with 40 signals takes 43 % of one
core of this PC. All made-up bands and recordings so far: **the real band is next.**
**New looks (Randal, 2026-12-24, his picks 1, 4 and 6 of six):** Midnight Gold, Sunset and Night Signal, each as a 3D look and as waterfall colours, instead of the X6100's; whoever had the X6100's gets Night Signal. Chosen from two drop-down lists (Display, Look). All the apps' waterfalls have the main waterfall's colours now. Themes.kt has the names and colours, gl_render.c the same ones (`themeTest` compares them); new ones go at the end. Seen on the virtual phone.
**Band bar (Randal, 2026-12-24):** sections the IARU plans call "All modes" say so instead of SSB (FT8 on 40 m, 7.074, is in one); Region 2 checked against its plan of September 2020, FM repeaters on 10 and 6 m say FM. Region 1's 6 m not checked. A spot without a mode up to 3 kHz above an FT8 or FT4 dial there is taken as digital.
**LOG chip (Randal, 2026-12-24: "so we can log SSB"):** in the bottom row after BAND and SPOTS: a tap opens a new contact with the time, frequency, mode and 59 filled in (LogScreen.kt `Entry`), a hold the whole log. While the call is typed it says when it was worked before (`Adif.before`). Seen on the virtual phone.
**Installed 2026-12-24 21:06** (app only, 5b56b907: the new looks): starts, connects over Remote, receives, no crash.
**Installed 2026-12-24 20:09** (app only, 86649d92: band bar, LOG chip, worked before): starts, connects over Remote, receives, no crash.
**Installed 2026-12-24 19:37** (app + server a9d18799, **link 17**; before it 123999b3 at 17:35): starts, connects over Remote, receives, no crash.  **Next:** scrolling in SSB and CW (any click? REVIEW-TODO.md 30), FT8 with your own signal in the waterfall, AmpView in Remote; and Randal's look on a live band.
**Code review:** rounds 1 and 2 of the first part (`259f1a06..ef271457`), rounds 1 and 2 of the new modes (up to `9b9df0ce`), everything important fixed (REVIEW-TODO.md 29). Not reviewed: `ef271457..09744747` (the first part's last fixes) and the commit after `9b9df0ce`.
**Then, his first look (2026-12-24 evening):** the black strip gone, names as bubbles on the waterfall; in a crowd they go into rows (4 at most), the top one first, like the spots.
**The smear while scrolling, once more** (Randal: "think really hard"): it was the radio's centre moving inside the samples of a row, not the row's label. Now the centre stays still while tuning (CLAUDE.md, "While tuning the
radio's centre stays still"). Measured on a carrier while scrolling a screen a second, 384 kHz: worst row 5.4 kHz wide before, 188 Hz now, as at rest. With the whole received band on the screen the leading edge fills a moment late: there is nothing
beyond it. **To check on the radio:** scrolling in SSB and CW (sound too), step buttons, pinching, a CAT or MIDI knob.
Review round 1 of it: everything important fixed (knob and CAT steps, CTUN by CAT and MIDI, memories, the manual notch, which now stays on its carrier while tuning), the rest in REVIEW-TODO.md 30.
**Digital apps, the same evening (Randal):** FT8, FT4 and FT2 lists in JS8's letters (14.5, half bold, the signal coloured by strength); the clear waterfall strip 80 dp in JS8 and FT8 (AudioWaterfall.kt STRIP); **your own signal runs down the
waterfall while transmitting**, in every app that sends (app_tx.c `show()`: the very samples that go out, drawn 40 dB over the noise heard before).
"CQ only" beside Log keeps only the CQs in Band activity (what's sent to you stays in Your frequency). Review round 2 (of 627c8156) is fixed: the notch follows RIT, mode and a program's first step, the Andromeda knob's
big steps, the order of CTUN and its frequency for the TX thread. **AmpView in Remote is whole** (Randal: fewer dots than in Direct): all 4096 samples and 512 correction points instead of 256 each, up to 4 a second instead of 1, rarer by itself on a slow link (server/ps_frame.c, link 17).
One review over these, round 2's fixes and "CQ only" (Randal agreed): fixed, all installed 19:37; to see on the radio: AmpView in Remote with PureSignal on.
**Next:** later packet, Q65, JT65, MSK144, NAVTEX, DSC, WeFax.

*2026-12-24, afternoon:* **RADE V1 and V2, FreeDV's digital voice, are in the mode sheet** (Randal: "you select RADE, and the bandwidth also changes"): V1 700-2300 Hz, V2
1000-2000 Hz with the callsign in it, always upper sideband; a line on the main screen says found or not, SNR, how far off, who, and how loud the microphone is. V2 is what FreeDV 3 uses; V1 is for
FreeDV 2.4. Left out: V1's callsign, FreeDV Reporter (ask Randal). **What a mode can't use is greyed with the reason** (`ByMode.kt`). **JS8 and FT8 / FT4 / FT2 are see-through (45 %, his J1c; be3721eb on the phone still has 30 %) over
the waterfall.** The speech processor no longer touches the apps' signals. An SSTV picture that broke off in its first eighth isn't kept. **LINK_PROTO 15: app and server go together.** Tested on the
PC and the virtual phone, both ways through the simulated radio; **not on the air.** Code review rounds 1 and 2 (`897e7ce5..c5a6172b`) done, everything important fixed; round 2's fixes (the commit after it) are not reviewed. All 28 host tests pass.
**Next:** the radio test: a RADE V2 station (14.236 MHz), its sound in Direct and Remote, the phone's load, then an over at low drive.
**Watch for:** once, while the preview video was made in Remote, the automatic levels stayed much too bright after pinching back out to the full width, until the app restarted. Tried again on every span
with the SPAN button: always right. If it comes back: which bandwidth, and what was touched before it.

*2026-12-23, late:* **Randal wants every app built, one after the other** ("don't stop until you're done"; SWR scan last: research its safety and report,
he decides). Built, reviewed twice, seen on the virtual phone: **PSK31, RTTY, Olivia, SSTV, JTTY, WeFax, NAVTEX, DSC, Log, Channels, Recorder, FT4 and FT2 in the
FT8 app, CW reader** (APPS-PLAN.md). All 26 host tests pass (2026-12-24). The Apps box has a Back button at its top (Randal couldn't get out of it). Also from him that day: any frequency can be typed in FT8, JS8, PSK31, RTTY, Olivia, JTTY and SSTV (`OwnFreqs.kt`; it stays in the box), CB in FT8 (27.265) and JS8 (27.245), deskHPSDR's band check refuses transmit there unless "Transmit out of band" is on (☰ → TX); JS8's list has OpenX6100's Show (All, No heartbeats, CQ, Hears me, For me) and a compact station list. The SWR scan is left out (Randal, 2026-12-24). Also from him that day: the log goes to QRZ.com at the press of a button, with the logbook's API key (`Qrz.kt`; tried only against made-up answers, the first real upload is his), and JS8's decode marks are JS8Call's brackets. Next: Randal's radio tests. How: docs/BUILDING-AN-APP.md.
**On the phone and the PC: be3721eb (2026-12-24, 14:17; Randal's yes), link 15:** starts, connects over Remote, receives, no crash. The versions before are kept in `~/.cache/droidhpsdr-lab/before-be3721eb` (app and server). Nothing of the new apps has been on the air:
Randal's radio test of each, at low drive, is next after the install. Code reviews: round 2 done up to `6ff53d1f` and of the NAVTEX, DSC and WeFax fixes; round 2's own fixes (`6ff53d1f`, `e5d66df0`) are not reviewed.

*2026-12-23, evening:* **"Auto att. on voice" is improved** (Randal: "Let's review puresignal and our auto att on voice"; its own file now,
`app/ps_voice_att.c`, which says how it decides). Found in the server's log of 12-19: Two Tone at drive 4-8, then voice at 22-24 is 5-7 dB
stronger, so the ADC overloaded and TX ATT climbed in blind 6 dB steps, each dropping the correction. Now TX ATT moves with the drive
at once, a stray overload flag is ignored, small steps keep the correction, and the once-a-second TX log line has the feedback, TX ATT,
correcting or not, and the overloads. Code review rounds 1 and 2 of `f40ee5a6..HEAD` done, everything important fixed (REVIEW-TODO.md 27, 28);
round 2's fixes (the last commit) are not reviewed. Tested on the PC with WDSP's real PureSignal, a made-up voice and amplifier (`tools/ps/build.sh`, 23 checks); **not on the
radio**. **The TX meter's scale choice is gone** (Randal: it should show what the radio really puts out): always 0-8 W, the HL2's
own reading (7.0 W reported on 20 m in TUNE, 12-19). **Next:** install with the three apps below (ask Randal), then **radio test: Two Tone at
drive 5, then talk at 24; stay on the air and move the drive; then read the log** (`journalctl --user -u droidhpsdr-server | grep -E "PS auto|TX MOX"`).

*2026-12-23, later:* **WSPR is built** (OpenX6100's WSPR app; APPS-PLAN.md "WSPR"): decoder, beacon, WSPRnet, who heard you, on
the shared map and waterfall. Tested on the PC and the virtual phone with a simulated band; **not on the S26, not on the air
yet**. LINK_PROTO 12: app and server go together. **Code review of FT8, JS8 and WSPR
together done, rounds 1 and 2 of `5a0098ed..HEAD`**, everything important fixed (one small one: REVIEW-TODO.md 26); round 2's fixes (the last
commit) are not reviewed. **Next:** install app and server (ask Randal), then his radio test of all three: FT8 transmit, JS8, WSPR, the waterfall.

*2026-12-23:* **JS8 is built** (all of OpenX6100's JS8 app, as a chat; APPS-PLAN.md "JS8"), and **the apps share one smooth
waterfall**, FT8 too. Tested on the PC and the virtual phone with a simulated band; **not on the S26, not on the air yet**. LINK_PROTO 11: app and server go
together. Code review rounds 1 and 2 of `633f2aaf..HEAD` done, all findings fixed; round 2's fixes (the last commit) are not reviewed. **Next:** install (ask Randal), then his radio test: decoding,
CQ, a chat, AUTO and heartbeats, inbox, APRS, the map, the waterfall in both apps; FT8 transmit's own radio test is still open.

*2026-12-21, late night:* **FT8 is complete: transmit, auto sequence, the log** (Randal: "Finish the app transmit and all the
features we want"; APPS-PLAN.md "FT8 transmit"). Built and tested on the PC: whole QSOs both ways through the simulated radio
against stations that answer (`tools/ft8/robot.c`), also with the real app on the virtual phone. Code review rounds 1 and 2 of `63506acb..HEAD` done, all
findings fixed; round 2's fixes (the last commit) are not reviewed. **App on the S26 and server on the PC
installed 2026-12-21, 20:21** (LINK_PROTO 10: they go together); starts, connects over Remote, no crash. **Next:** Randal's radio
test of FT8 transmit, a dummy load or low drive first; his view of the TX box and the Log. The host test `ps` misses its "no data ... then shows the dropout" check about 1 run in 3, before
this work too: it samples too soon after the freeze.

*2026-12-21, night:* **FT8 step B (Map G2, Split G7) built with the eye-candy map Randal picked** (WM1's look, WM6's
angle: tilt with two fingers, 3D button, Layers box with heat map and "Who hears me" from PSK Reporter; APPS-PLAN.md).
Tried on a virtual phone (`tools/emulator`), **not on the S26 yet**. Code review rounds 1 and 2 of `5a0098ed..HEAD` done, all findings fixed; round 2's fixes and
the softer glow in a crowd (the last commit) are not reviewed. **Next:** install (ask
Randal; wireless debugging), he checks the gestures, speed and warmth; then FT8 transmit.

*Offload 2026-12-21.* Branch `m3-app`, pushed, tree clean. **FT8 screen step A (G1 list, receive only) built and
installed 2026-12-21** (Randal asked): server on the PC (user service restarted) and app 5a0098ed on the phone (adb over
wireless debugging; the app starts, no crash). **LINK_PROTO 9**: server and app go together. Commits 687209e5 (step A),
09a9c0ae / c3c4479a / 5a0098ed (review rounds 1, 2 and 3; Randal asked for round 3; its fixes made the restore simpler:
set up only once `Radio.liveStatus` reaches 10 real status lines, a pending restore waits until its own engine's radio is
live, every Remote connection gets the last 45 s of decodes again). Host tests all pass (remote 61 with the FT8 checks;
PS 22/23 once in the parallel run, 23/23 alone: a timing flake). **Round 3's fixes are not reviewed: next review starts
after `5a0098ed`.** **Waiting on Randal:** try FT8 on the radio (☰ → Apps → FT8, Direct and Remote): USB-D + NB off
while open, decodes each slot, tap the waterfall for RX, band list, everything put back on close. **Next (Claude):**
step B, the shared map (port OpenX6100's map_render/geo/callsign_place + js8_map.bin + cty.dat: tell Randal about these
data files before adding them) for G2 Map and G7 Split; then FT8 transmit. Remote Control can't send pictures any more
this session (SendUserFile gone): save mock-ups to `~/Pictures/droidhpsdr-mockups/` and name them.

*2026-12-20, 00:xx:* **HL2+ jack as the mic in Remote again** (Randal: the phone as a cordless control head beside
the radio, with a hand mic): 3bd6d545..d4e95ca9, LINK_PROTO 8; the phone's packets carry only the PTT, the server
sends the radio's mic; the pick is sent at connect and kept over radio restarts; the phone is silent during those
overs; reviews 1-2 fixed. Host tests voice 24, remote 55, txsafe 35. **Installed 2026-12-20 08:39** (server + app f743f314, link 8;
the app starts, no crash; the phone connected; the HL2 wasn't on the wire then: no carrier on the USB adapter). Radio test next. The HL2+ speaker in Remote was already there (Remote page: Shack speaker). The hand mic's own PTT should
key through ext_mox_update as in Direct: code-read, not tried.

*Offload 2026-12-19.* Branch `m3-app`, pushed, tree clean; `master` is still at M1. **Installed 2026-12-19 20:29 (Randal
asked): the app on the phone (f33bcd5e, adb over wireless debugging) and the server on the PC (same commit,
LINK_PROTO 6; not started: the launcher icon starts it).** That build died at launch (Report.kt's MAC regex `[:-]`,
which Android's ICU reads as `[:name:]`); fixed and reinstalled the same evening, checked that it starts. Bug reports then went in as a plain issue's text
(GitHub dropped two form boxes); Randal: "working well now". **On the phone since 22:13: 7c235304** (attaching the log
optional, review rounds 1-2 fixed; round 3 not started). Everything below marked "not on the phone yet" is on it
now, waiting for his checks.

- **Built today, host tests all pass, installed 2026-12-19 (not checked on the radio yet). App and server together (LINK_PROTO 6):**
  `android/build-app.sh install`, then `server/build.sh` + `server/install.sh` and restart the user service
  `droidhpsdr-server`. Ask Randal first (the phone needs wireless debugging on; adb wasn't connected today).
  - **DroidHPSDR with a capital D** on the launcher and everywhere the app shows its name (Randal). The package id,
    logs and docs unchanged. **The PC server too** ("DroidHPSDR server": page, tray, launcher; Randal 2026-12-19); the
    launcher entry changes when `server/install.sh` runs again.
  - **Remote: what can't work there is greyed, with an amber line saying why** (Randal's list, picture I1 of
    `~/Pictures/droidhpsdr-mockups/remote-greyed-round1`, `tools/mockups/layouts21.js`): HL2+ jack and Mic Boost,
    VOX (chip shows —, a tap says why), Mute RX when TX, Stereo/Left/Right, the CW keyer but Pitch and the zero beat
    (CW chip shows —), PureSignal but Two Tone and Noise, HL2 setup. `inRemote()` / `NotInRemote()` in Dsp.kt.
  - **Remote: the SDR Device sheet shows the server's HL2 settings** (read back: the `hl2set` list, hl2.c
    `droid_hl2_settings`) and saves nothing over the phone's Direct ones; the server keeps the sheet's changes in
    server.conf (`hl2_*`, the codec in `codec`), written a second after the last change.
  - **deskHPSDR taken to 70ad1f52 (2026-12-18), and WDSP 2.20**, as deskHPSDR builds since 2026-12-15 (Randal: always
    the latest). Our build uses `wdsp-2.20/` (build-deps.sh, CMakeLists.txt, host tests); `wdsp-2.11/` stays in the
    tree as upstream keeps it. compat/glib.h got `g_strcmp0` (the TCI fix). **Needs a receive and transmit check on
    the radio:** NR/NR2/NR3/NR4/NNR, the TX chain, PureSignal (a WDSP version change touches all of it).
  - Menu: **"Minimize"** instead of deskHPSDR's "Iconify" (Randal).
  - **No smear while tuning, by itself** (Randal: the smear was really annoying): a row's age is worked out from the
    analyzer's real FFT size (display_bridge.c `row_age_us`, SetAnalyzer wrapped), not a fixed 90 ms; the frequency
    history holds 1024 changes. The SDR Device test slider is a trim around it (0 = auto), sent at every Remote
    connect. **To check on the phone:** drag-tune at zoom 1 and zoomed in, 48 and 192 kHz, FFT size Auto and 64k;
    a signal should stay a straight line. If it leans, the trim says by how much (then fix the 10 ms guess).
  - **Report bug / idea** (Randal 2026-12-19, way A, pictures RP2 + RP3 in `~/Pictures/droidhpsdr-mockups/report-round1`,
    `tools/mockups/layouts22.js`): ☰ menu, bottom row next to About. Report.kt fills in GitHub's new-issue form
    (`.github/ISSUE_TEMPLATE/bug.yml`, `feature.yml`; Issues switched on 2026-12-19); a bug report saves the whole log
    in Downloads (attach with the paperclip) and puts its end into the form. Logs: the app's (logcat, own lines only),
    netcheck.log, the last crash (our own handler for Kotlin traces), in Remote the server's (logcap.c, link call
    `serverLog`). Addresses, MACs, Tailscale names, the key taken out (`Report.clean`). **To check on the phone:** send
    one test bug report from the phone (then close the issue), with and without Remote; read the file for leftovers.
    Every session now starts with `gh issue list -R randal007/droidHPSDR` (CLAUDE.md).
  - **WDSP library check:** build-deps.sh stamps which WDSP built libwdsp.a, CMake refuses another (REVIEW-TODO 23's third, Randal).
- **Code review: the report feature (99443278..0258beeb) had round 1 (3 fixed in daf6e28e: logcap's thread and
  signals, an over-long GitHub link, crash traces); round 2 of daf6e28e: 2 findings (an absurdly long title; the log's end lost when the text is cut), fixed in the
  commit after 7bff4ebc (Randal: round 2's findings get fixed at once). Round 3 not started: Randal decides. Next
  review starts after `daf6e28e`.** Before that:
  next one started after `65df3d96` (Randal asked for a round over everything since the round-1
  fixes, 2026-12-19: 3 findings, none possible in his setup: REVIEW-TODO 23). Before that: next one started after `e8d1fd6e`. Round 1 (d6274a2d..ca02d445): 3 fixed (HL2 settings never saved
  on the server; a Direct switch mid-poll; the wall clock). Round 2 (..40140ef0): 2 fixed in 15e311ce (server.conf
  written every slider step; a second codec key), **not reviewed: no third round without Randal**, who asked only that
  they be fixed. Not reviewed either: the WDSP 2.20 build switch and Minimize (52d07f71, e8d1fd6e).
- **Randal's decisions today:**
  - **PureSignal in Remote: built 2026-12-19 (9d4da0ef + review fixes d1f0faec, 6c4b7da6/3c99967a), installed
    23:01 (app + server, LINK_PROTO 7); radio-tested OK 2026-12-19 23:25-23:34 on 20 m into the amp at full power
    (Randal: "seems correct and just fine"; Correcting shown; 0 lost packets; mic 0 concealed).** First overs: feedback
    305 at TX ATT -17 dB, ~1100 ADC overloads until Auto att. on voice moved it to -11 then -9 dB (feedback 158); few
    after that. Tip: start 20 m near -9 dB or run Two Tone first. The server allows PS when discovery found the HL2 on
    a wired interface (sysfs: Ethernet type, not WiFi/tun/TAP; REVIEW-TODO 25 for what it doesn't look into) and
    says so in its log ("PureSignal: allowed/locked"); its "net" LINK_OK tells the phone's drawer; AmpView comes by
    psDisp about once a second (256 points; whole since 2026-12-24, link 17). Randal's HL2: USB Ethernet adapter on the PC = wired. Radio test, as
    M7 step 4. Review rounds 1-2 done; round 3 skipped (Randal asked; radio test first, then nothing to fix).
  - **In Remote every setting tied to the server shows the server's value; what can't work there is greyed.** No
    "copy my settings to the server" button. **Found not coupled yet:** the CAT and TCI sheets (they show and save the
    phone's own; the server's start sends none of them, so the server's CAT/TCI are off whatever the sheet says):
    **Randal hasn't decided** (phone apps might reach the server's CAT/TCI over the VPN directly). **MIDI: leave as it
    is** (the controllers are on the phone, Bluetooth MIDI). The Tuning delay test setting: explained to Randal,
    waiting on him. Tuning, mode, filter, volume, LNA and step done in Remote are saved as Direct's starting values
    too (not asked about yet).
  - The XPA125B's output and SWR can't reach the app (no way in the hardware): dropped for now.
  - Next: the Apps page and FT8 on the qmx port (Randal, 2026-12-19; PS in Remote done). Apps box built and
    installed; the FT8 decoder in the app decodes on the air as well as WSJT-X's jt9 (2026-12-20, APPS-PLAN.md);
    the FT8 screen's step A (G1 list, receive only) built and installed 2026-12-21; step B (shared map: G2, G7) next.
  - **Later (Randal, 2026-12-20): a thorough PureSignal test and tune-up.** How Auto attenuate settles (deskHPSDR's
    Two Tone timer and our "on voice" one; the overload steps; a drive change between Two Tone and voice made it hunt
    on 2026-12-19), how well the correction does (AmpView, the TX shoulders with MON, Two Tone IMD), and anything else
    PureSignal could do better. WDSP's calcc and deskHPSDR's src/ stay as upstream has them: what we can change is our
    own code (ps_voice_att.c, improved 2026-12-23, see "Now") and the settings deskHPSDR offers (Ints/Spi, delays, Set Pk, tolerance).

*Offload 2026-12-15 (night).* Branch `m3-app`, pushed, tree clean; `master` is still at M1.

- **Remote operation (M10)**, `docs/REMOTE-PLAN.md` (11 sections; started 2026-12-08 at Randal's request):
  - **1-4 work on the real radio** (server, link and pairing, waterfall, sound over home WiFi).
  - **On the air remotely, 2026-12-15 (REMOTE-PLAN 7g):** voice through the amp at full power over home WiFi "looks to
    work great", no relay chatter; then over Tailscale walking away from the PC "worked GREAT" (drive down on purpose:
    Randal won't run full power where he can't see the amp). Tailscale was relayed then (New York, then Seattle ~70 ms).
    **Since 20:10 it goes direct on 5G** (REMOTE-PLAN 5). One Remote
    session ran 20:40-22:38, receive only, without a reconnect (direct 5G whenever it was looked at). **Next: a short low-drive over on 5G**, then read the server log. The poor New York
    stretch made the phone hang up and reconnect (its 3 s watchdog): **suggested, not decided:** wait longer while
    receiving, with a "link stalled" note.
  - **Installed 2026-12-15 22:45 (d6274a2d), none of it tried yet.** The server needed no update. New in it:
    - **Reserve** for Remote's sound (REMOTE-PLAN 4e): ☰ RX → Audio, Remote only, off at first, 200 ms. To try on 5G.
    - **The speaker is silent while the phone's mic is open** in Remote: the band's last 60-300 ms went into the mic at
      every press. To try: PTT with the speaker up.
    - **MON in Remote** plays only into headphones, else "MON needs headphones in Remote". Four review findings left as
      they are (REVIEW-TODO 22): whether to use MON there is Randal's to judge (2026-12-15). To try at low drive.
    - An old frequency no longer shows for a moment while tuning in Remote (REVIEW-TODO 21).
    - **The next review starts after d6274a2d.**
  - **5G, measured 20:42-20:47:** direct, 42 ms typical; 4 stalls in 5 minutes, up to 417 ms, all on the cell side.
    Separately 2-5 % of the packets coming in to the PC get lost beyond the home line; Randal asks for a rerun in the
    morning. The phone's sound counts for 20:40-22:38
    (before Reserve): 353585 packets, 35 lost (27 rebuilt, 8 concealed), **69 gaps**, the automatic buffer back down at
    its least, 60 ms: the stalls, not loss, made the gaps. Compare with Reserve on.
  - **Fixed from that test (installed 19:32; a WiFi session 19:33-19:37 with two short overs had no lost mic packets;
    Randal hasn't said yet how the screens looked):** the TX page in Remote shows the server's
    "Transmit enabled" (off at every connection: Randal's pick), and the TX spectrum shows in Remote (LINK_PROTO 4:
    phone and server go together; the server on this PC is updated).
  - Still to do in 5 and 7: WiFi to mobile and back, screen off, the drive; the new TX meter card on the air; BT mic,
    re-press, WiFi pull, kill -9 the server during TUNE; mobile data.
  - **8, the server's settings page: built.** 127.0.0.1:50101, launcher icon, tray icon (pinned on Randal's bar in
    `~/.config/omarchy/shell.json`). Installed on this PC with `server/install.sh` (systemd user service, running;
    "start by itself" off). **8d waits on Randal at the PC:** each setting, New key and pair again, STOP during TUNE,
    a tray click opening Brave.
  - **9 CW, 10 Digital (needs the Apps box first), 11 the Pi:** not started.
  - On this PC: `~/.config/droidhpsdr-server/server.conf` (radio_ip = 169.254.19.221), the server's own radio settings
    in `~/.local/share/droidhpsdr-server` (MIC GAIN, drive, TUNE drive set there, separate from Direct's). The HL2 is
    wired to the USB Ethernet adapter, NetworkManager profile `hermes-lite-2` (tied to the adapter's USB port).
- **Step buttons (M4, 2026-12-15):** O4 on the STEP chip + O14 capsules under the VFO box, built and installed, not
  tried yet (ROADMAP M4).
- **Spots:** the callsign and address fields take a tap on the whole 48 dp row now (Randal tapped "two minutes").
- **Randal's call next (my advice 2026-12-15):** a test day before section 9: the list below plus the remote ones above;
  then perhaps a tagged beta APK on GitHub to find MIDI and transverter testers. Also: something that shows the amp's
  real output and SWR, so full power remotely is comfortable.
- **Waiting, from before (unchanged since 2026-12-07):**
  1. **Radio checks** (below), receive first.
  2. **The Apps box**: pictures picked, start at `docs/APPS-PLAN.md` "Next".
  3. M7 **step 3b voice keyer** and **step 5**.
- **On the phone: e27e488e (app installed 2026-12-19 23:55: the Apps box; the server is still 3c99967a from 23:01, LINK_PROTO 7)** (was d6274a2d, 2026-12-15), over adb on WiFi (wireless debugging; it lasts until the phone restarts or switches it
  off). Everything below is in it.
- **Built since 2026-12-06, reviewed, none of it tried on the radio or the phone:**
  - **CAT** and **TCI** (pages Q1, Q2; sliders for TCI's audio: Randal). Each has its own "may transmit" switch, off at first.
  - **MIDI** (midi_app.c, Midi.kt; Q3, Q4), Bluetooth and USB. Randal has no controller: **a tester is wanted**.
  - **OC outputs** (oc.c, Oc.kt; R1, R2): shown only with the filter board; set with the new filter board "None".
  - **XVTR** (xvtr.c, Xvtr.kt; R3-R5): as deskHPSDR, transmit too, behind "never tested, at your own risk" (Randal's words).
    **A tester with a transverter is wanted.** How it keeps HF power out of a transverter: PORTING-NOTES "M8".
  - Transmit safety: a key or PTT held at the radio while the app isn't transmitting keeps the PA off until it lets go.
  - **Spots** (☰ → Spots, deskHPSDR's Extras; built 2026-12-07, the M8 section has its check list).
  - The drive kept per band follows the TX VFO only (deskHPSDR's changes it for VFO B too).
- **Host tests** (`tools/host-test/run.sh`, this PC, deskHPSDR's radio simulator), a few minutes. At 859ca503:
  TRAY 17, PAGE 44, VOICE 19, OC 28, PS 23 (its "no data" check fails now and then: REVIEW-TODO 13), REMOTE 48, TXSAFE 32,
  CAT 54, SOUND 10, MIDI 105, TCI 58, TX 38, XVTR 76, all passing. At cf1c8988 (2026-12-15): the same, TXSAFE 35 (3 new:
  the TX spectrum rows in Remote), PS 22/23 (the known "no data" one); the commits after it touch only the app.
- **Code review: next one starts after `e5303f3e`** (2026-12-15: the Remote fixes, two rounds, round 2's finding written
  down as REVIEW-TODO 20; the step buttons, three rounds with Randal's OK, the third's one-line fix unreviewed).
  Findings that can't happen in Randal's setup, or parked by the two-round rule, are in `docs/REVIEW-TODO.md` (1-20).
- **Radio checks waiting on Randal:** receive as before; the transmit lock (Transmit enabled off, PA on: the paddle must make
  no power); a held key after the TX timeout (no power until let go); PureSignal Auto att. "Also on voice"; the drive per
  band; CAT/TCI from a program with both transmit switches off (that "My network too" answers over WiFi while the app is
  bound to Ethernet, and TCI on 127.0.0.1); the Ant page (it showed no bands until 310eed0). Plus the M7 lists below.
- **Waiting on Randal:** which digital program to use with it (standard WSJT-X likely has no TCI); a CW drive limit, yes or no.
- **Upstream (as of 2026-12-15; since 2026-12-19: 70ad1f52 and WDSP 2.20, above):** src/ and wdsp-2.11/ match deskHPSDR 9dc01f6 (2026-12-13: double-click fix + RTTY sidetone taken, host tests pass, reviewed `0f90534..9acc7d0`: clean). deskHPSDR moved to git.bzsax.de (CLAUDE.md, git strategy). NR2 has the ring-buffer bug CFC had
  (emnr.c): left for DL1BZ, Randal's call. For DL1BZ too: vfo.c keeps the old band's drive level when a frequency is typed
  onto another band, and sets a band's drive for either VFO; worked around here (xvtr.c).
- **PureSignal works on the air.** The HL2+ paddle keys past the keyer bit; CW from it can't go below about 1 W (the radio
  makes the carrier).

*Offload 2026-11-27.* Branch `m3-app` (pushed) holds M3-M7 so far; `master` is still at M1.

- **M7 (transmit) in progress.** Step 1 (SSB voice, PTT, drive, TUNE) is
  on the air and works (2026-11-25). **Built, reviewed, not yet checked on
  the radio:** step 2 TX audio chain (820b539 + 71d3881), step 4
  PureSignal (44e150f + 1b87ff0; done before step 3 at Randal's request),
  step 3 CW (7de3d13 + 0249ff5). Each has its "radio check" list in the M7
  section below. Step 1 leftovers still to check: HL2+ jack mic and mic
  PTT, timeout, split/XIT, PA Save/Load, inhibit input.
- **Still to come in M7:** **step 3b voice keyer** (Randal said yes: inventory
  + pictures first), then step 5 (AM / FM / digital / test signals).
- **Feature count (2026-11-27,** page
  https://claude.ai/artifact/RjT8MD478BJFRKRedNaqcF, sorted by reading the
  code, not saved in FEATURES.md): 846 items, 33 ticked, 453 built and
  waiting for a radio check, 168 left to build (85 of them M8), 140 on the
  later list, 39 waiting for Randal's "not doing / keep", 13 headings.
- **Code review:** up to `0249ff5` every commit except the fix commits (found
  2026-12-06: see the top). Workflow (Randal): build → `/code-review` the new commits →
  fix → install (ask first if the app is in front or streaming).
- **Pictures:** `~/Pictures/droidhpsdr-mockups/m7-round1..4` (round 4 = CW
  C1-C6, picked C1 + C4).
- **Waiting on Randal:** the radio checks above; his own background
  pictures; gateware flashing from the phone (later); whether to delete the
  empty repo `randal007/DroidHPSDR-scaffold`; the 39 "decide" items.
- **Phone:** the test IQ recording `demo_14225000Hz.wav` in
  `Android/data/io.github.randal007.droidhpsdr/files/` (no licence: test
  only). adb over wireless debugging (it switches itself off; the phone's
  WiFi address changes: `adb mdns services`).
- One receiver; RX2 later. Nothing is "not doing" without Randal: non-HL2
  items go on a **later** list (2026-11-24).

## Goal

Every feature of deskHPSDR, on an Android phone, nothing left behind.
deskHPSDR is the right amount of radio: not too simple, not too complex.
droidHPSDR keeps that feature set and rethinks only *where things live*,
because the screen is a phone, not a 1280×600 desktop window.

`docs/FEATURES.md` lists every labelled control in deskHPSDR's 34 menus
plus all 233 actions (846 items), generated from the source. Each section
below owns part of it, and a section is only done when its part is ticked
or explicitly marked "not doing" by Randal.

## How each section is done (same steps every time)

1. **Inventory:** read the section's part of FEATURES.md and the upstream
   code behind it. Write down what each control really does on an HL2
   (some deskHPSDR controls only matter for ANAN/Orion boards).
2. **Mock-ups:** several genuinely different layouts as images, on the
   real phone screen size, for Randal to pick from. No code before a pick.
3. **Build:** upstream logic stays unchanged in `src/` wherever possible;
   droidHPSDR adds UI and glue in `android/`.
4. **Test on the radio**, on the phone, with Randal: the feature does what
   deskHPSDR does. Compare against deskHPSDR on the desktop where useful.
5. **Tick** FEATURES.md, update this file, commit, push.

One section per session where possible. Don't start the next section with
the previous one half-ticked.

## Phone UI principles

### Randal's requirements (2026-11-23, his words condensed)

- **Really user friendly.** He doesn't like any existing Android SDR app's
  UI; droidHPSDR should not look or feel like them.
- **Tune with your finger on the spectrum/waterfall:** scroll/drag it to
  tune, swipe (fling) to move further, **pinch to zoom**, **tap a signal to
  go to it**, hold a finger on the frequency and drag it.
- **Drag the filter bandwidth** directly on the spectrum (its edges).
- **No on-screen knob, dial or scroll wheel** for tuning.

### How the look gets decided (M3 step 1)

1. Study for ideas: deskHPSDR, AetherSDR (`randal007/AetherSDR`, Qt6
   FlexRadio app), the X6100 3D spectrum, and the Android SDR apps mainly
   as examples of what to avoid.
2. **10-20 generated pictures** of genuinely different full-screen layouts
   at the S26 Ultra's real size, landscape and portrait.
3. Randal picks favourites; tweak those pictures round by round until the
   rough look is settled. **No app UI code before that.**

### Draft ideas to test in the pictures

- **The spectrum and waterfall are the screen.** Controls live around and
  over them, not instead of them.
- **Landscape is the operating view** (S26 Ultra, 6.9", 3120×1440);
  portrait gets a usable layout too.
- **Three layers, like deskHPSDR's own:** an always-visible VFO/meter bar;
  a strip of the most-used controls (deskHPSDR's sliders + toolbar, user
  configurable like its toolbar); and the menus as sheets that slide over
  the waterfall, grouped the way deskHPSDR groups them so a deskHPSDR user
  finds things.
- Long-press a control for its settings. Big readable numbers, no flicker
  (Randal's X6100 preferences).
- **The look:** the X6100 3D spectrum (`~/Work/x6100/wt-spectrum-3d`,
  mock-ups in `~/Pictures/x6100-spectrum-3d-mockups`, "look 3" coloured by
  strength) and deskHPSDR's 3D waterfall with our colour themes and peak
  labels (`randal007/deskhpsdr` branch display-features), drawn on the GPU
  and smoother than either.
- **The radio keeps running when the screen is off or the app is in the
  background** (foreground service; see CLAUDE.md decision 4).

## Sections

### M3 — The app and the waterfall *(done 2026-11-24)*

The first thing that looks like droidHPSDR.

**Randal's picks and decisions (2026-11-23/24):**
- Layout 1 from round 1 (`~/Pictures/droidhpsdr-mockups/round1`), plus the
  X6100 band bar and segment alert (round 2, picture E for out of band).
- Keep **all four 3D looks as themes** (X6100 look 3, AetherSDR curtains,
  lit terrain, neon wire); more may come later.
- Filter edges limited per mode by deskHPSDR's widest presets; ESSB kept.
- **Phone audio as well as the HL2+** (CLAUDE.md decision 1 changed).
- 3D looks are **settings** (Display sheet, hold the 3D button); the button
  itself only switches 2D/3D.
- Peak labels: **S-units by default**; otherwise deskHPSDR's own settings
  and defaults. In general **every deskHPSDR setting is included** (the
  FEATURES.md rule), placed the phone's way.
- 2D was "a little fast": averaged over deskHPSDR's Av. Time (250 ms).

**Done and checked on the radio:**
- Android app (Gradle, Kotlin, Compose; native core as one JNI library),
  foreground service, Ethernet binding, targeted discovery to
  169.254.19.221, WDSP wisdom on first start.
- GPU 3D view and waterfall from upstream's own display timer
  (`rx_panadapter_update` hook), per-row frequency so tuning doesn't smear
  (WDSP display averaging off; the 3D view averages rows itself).
- Band bar + segment tag (X6100 `band_plan.c` tables), drag/fling/pinch/tap
  tuning, drag the filter edges, per-mode filter limits and memory.
- FT8 audio on the HL2+ speaker; IO board detected.

**Checked on the radio 2026-11-24 (Randal):** phone audio (sounds great),
audio keeps playing with the screen off, sharp zoom with real data and no
black, smooth motion, 2D view (averaged) and S-unit peak labels, hold the
frequency digits and drag, 192/384 kHz switching. FEATURES.md ticked.

**Built after the test, to check next time:** tap the frequency to type one
(deskHPSDR's VFO number pad; was not installed: adb dropped). Bluetooth
headphones and the WiFi path (type the radio's IP) not tried yet.

**Done when:** on the radio, the waterfall looks the way Randal picked from
the mock-ups, tunes by touch, and audio keeps playing with the screen off.

### M4 — Receive operating

Everything needed to *use* the receiver day to day.

**Inventory:** `docs/M4-INVENTORY.md` (proposed "not doing" lines wait for
Randal). **Pictures:** `~/Pictures/droidhpsdr-mockups/m4-round1` to `round7`.

**State 2026-11-24: built and running on the radio.** Upstream `vfo.c`,
`store.c`, `property.c`, `appearance.c` now compile unchanged, so tuning,
modes, filters, bands, band stacks, memories, A/B, RIT, CTUN, lock and AGC
modes all run deskHPSDR's own code, and settings live in deskHPSDR's props
file (`<MAC>.props` in the app's files). The VFO pill, VFO panel, band sheet
(stack + memories), filter presets, AGC chip and RIT-by-dragging are in.
Also: Ethernet unplug/replug recovers by itself, a watchdog restarts a
silent stream, tap the frequency to type one.

**Next session, in order:**
1. Radio test with Randal: replug the adapter; VFO panel (A>B, B>A, swap,
   RIT, RIT 0, CTUN, lock, step); RIT drag; band stack cycling (tap the
   band again); store/recall a memory; filter presets and Var1; AGC;
   keypad; close and reopen the app (props restored?). Tick FEATURES.md.
2. M4 leftovers: F, the AGC line on the 2D view (drag = AGC gain / hang
   threshold, as deskHPSDR draws it; `rx->agc_gain`, `agc_hang_threshold`,
   `rx_set_agc_gain`), AGC auto + offset; G, the analog meter option and
   peak/average (`smetermode`); the rest of the RX menu that matters on an
   HL2 (HL2 ADC auto gain, DIGU/DIGL/RTTY offsets, audio channel, test
   audio, RX audio network reserve for WiFi). Randal's answers on the
   "not doing" proposals in M4-INVENTORY.md.
3. Then M5.

**Randal's picks so far (2026-11-24):**
- VFO: the A+B mix. The top pill shows VFO A big and **VFO B small under
  it** (no "hold to swap" text; holding B swaps). Tapping the pill opens the
  full VFO panel (A/B, A>B, B>A, A<>B, split, RIT, RIT 0, CTUN, lock, step;
  round 2 picture 3).
- Indicators (RIT, split, lock, ...): a column **inside the pill, on the
  right**, making it wider, never taller; **only the ones that are on**,
  and none at all (narrow pill) when nothing is on. Nothing over the 3D
  view. Glass transparency **unchanged** (58 %, Randal: "it's perfect").
- Band sheet with the band's stack and memories M0-M9 (round 1, E).
- Keep F (drag the AGC line on the spectrum), G (analog meter option with
  peak/avg) and H (RIT by dragging the passband; TX-B marker for split).

- VFO A/B, split display, step, RIT, CTUN, lock, the VFO bar.
- Bands, band stacks, transverter bands later (M6), memories (Store).
- Modes and filters (presets, variable filters, shift/width).
- AGC (modes, hang threshold, auto AGC), AF and RF gain, LNA gain /
  attenuation for the HL2, S-meter (peak/average, Meter menu).
- Settings persistence: deskHPSDR's props file format, so a desktop
  profile can be copied over.
- FEATURES.md: VFO, Band, Bandstack, Mode, Filter, AGC, Meter, Store, RX.
- **Step buttons (Randal, 2026-12-15; pictures `~/Pictures/droidhpsdr-mockups/stepbtn-round1..2`, O1-O22):**
  picked **O4** (arrows on the STEP chip, always there) and **O14** (two short see-through capsules under the VFO box,
  each lined up with one of its edges; their own switch, ☰ → Screen → "Step arrows under the VFO", on by default).
  A step goes onto a round number of steps; held, it repeats (0.4 s, 120 ms, 50 ms after ~2 s). On the STEP chip
  (in the scrolling chip row) a tap steps on release, a swipe or sliding off steps nothing, a stepping hold stops the
  row scrolling; the capsules step on touch. StepButtons.kt. Reviews: three rounds (the third with Randal's OK), the
  third's one-line fix (sliding off cancels) unreviewed. Installed 2026-12-15, not tried yet. FEATURES "VFO Step -/+".

### M5 — Receive DSP *(done 2026-11-25, tag m5-done)*

**What:** deskHPSDR's Noise menu (NB/NB2, NR/NR2/NR3/NR4, NNR with its
models, ANF, SNB, MNF notches, NR position pre/post AGC, all the NR2/NR4/NB
fine settings and Defaults), squelch, CW audio peak filter, binaural, the
RX equalizer with its graph, and the remaining Display/FFT/Screen items.

**How (same steps as every section):**
1. Inventory `docs/M5-INVENTORY.md` from FEATURES.md (Noise, Equalizer,
   Display, FFT, Screen, Toolbar, Switch) and upstream: what each does on an
   HL2. Diversity and RX2 items are already "later".
2. Pictures first. Ideas to draw: the DSP drawer from round 1 (picture L5)
   on layout 1; NR mode as one segmented row with the per-mode settings
   behind a hold; the EQ as a graph you drag points on; squelch as a line on
   the spectrum like the AGC line. Randal picks.
3. Build on upstream: the settings are fields of `RECEIVER` applied by
   `rx_set_noise()`, `rx_set_anf()`, `rx_set_squelch()`,
   `rx_set_equalizer()`, `rx_set_af_binaural()`, `rx_set_cw_peak()`
   (receiver.c, compiled). deskHPSDR keeps them **per mode**: noise_menu.c's
   `update_noise_for_rx()` copies them into `mode_settings[mode]` and calls
   `copy_mode_settings()`; noise_menu.c itself is GTK, so copy that small
   function (with attribution) instead of compiling the dialog. The props
   file already saves them (rx_save_state, modesettings).
4. NNR's models are built into WDSP 2.11 (`nnr_model_*.c`): check the
   "no wdsp_nnr_3.bin" log line (built-in model in use) and the CPU cost on
   the phone.
5. Radio test (does NR2/NR4/NNR sound right on the HL2+ and the phone?),
   tick FEATURES.md.

**Picks and state (2026-11-24/25):** round 1 D1 Noise drawer, D5 notch
(double-tap; width handles added after Randal couldn't drag a narrow
notch's edge), D6 squelch line, D7 EQ graph, D8 settings pages, D9
editable bottom row. Round 2: E1 Levels tab, E3 averaging + peaks & hold,
E6 Screen page; info bar E8 (in the gaps beside the VFO pill; nothing moves
or gets smaller). E2 (dragging the dB scale) was built, then replaced by
the LEVELS chip's side panel (pick A, picture G1) as too hard to use. AGC
lines fade 3 s after a change. 2D background pictures (Thetis-style): 10
NASA photos, Display → Look. All built, none tried on the radio yet.

### M6 — Hardware: HL2, IO board, HL2+, PA *(done 2026-11-25, tag m6-done; gateware flashing later)*

**Started 2026-11-25 (Randal):** step 1 done, `docs/M6-INVENTORY.md`
(what each control does on an HL2, proposals, 7 questions for Randal).
Found and fixed on the way: the HL2 filter board's per-band OC bits were
never set (deskHPSDR's `n2adr_oc_settings()`, now `headless/n2adr.c`);
radio check: relays click on band changes. Picks B (settings) and E2 fix
B built the same day (see M6-INVENTORY.md); gateware flashing is a
separate step. M5 still waits for its radio tests and ticks.

**E2 replaced (Randal, 2026-11-25: too hard to use):** the dB scale on
the spectrum is gone; a LEVELS chip (added once to saved bottom rows) opens
a side panel on the right (pick A, picture G1, `tools/mockups/layouts9.js`)
that doesn't dim the screen: spectrum and waterfall Automatic / HIGH / LOW,
same settings as Display → Levels. AGC lines fade to a quarter 3 s after
their last change.

**2D background pictures (Randal, 2026-11-25, Thetis-style):** Display →
Look: None or one of 10 NASA pictures (public domain; aurora x4, city
lights x2, Webb Cosmic Cliffs, SDO Sun, DSN Goldstone, Earthrise; files
and credits in `android/app/src/main/assets/backgrounds/`, credit line in
About), with a strength slider (10-80 %, default 40). Drawn by the 2D
shader under the grid, fill and trace, cropped to cover. Code-generated
ones were tried and dropped (Randal). Not run on the phone yet.

**Demo band from an IQ recording (Randal, 2026-11-25):** ☰ → Discovery →
Demo band plays the first .wav in the app's folder on the phone
(`Android/data/io.github.randal007.droidhpsdr/files`) through deskHPSDR's
real receiver (`android/native/app/playback.c`, fed through
rx_add_iq_samples, looping, tuned inside the recording like CTUN, sound on
the phone; HL2+ audio diverted with `-Wl,--wrap=old_protocol_audio_samples`).
No .wav there: the old made-up band. Test file: RFSPACE's 20 m demo
recording (2004, 14.225 MHz, busy SSB), converted to 192 kHz by
`tools/iq_convert.py`, put on the phone by `tools/push-demo-iq.sh`. **It
has no licence: test only, never in git or the APK; remove before a
release.** A "choose IQ file" button waits for a picture. Not run yet.

The two must-haves get their full UI here (the protocol side already works).

- IO board: status, antenna selection, tuner (TUNE_IOB, AH-4), the Pico LPF
  controller status. Band outputs already switch (seen in M1).
- HL2+ codec: everything deskHPSDR offers for it; mic/line settings wait
  for M7.
- N2ADR filter board / OC outputs, PA settings and calibration, the HL2
  parts of the Radio and ANT menus, transverters.
- FEATURES.md: Radio, ANT, OC, PA, XVTR.

### M7 — Transmit *(Randal asked 2026-11-25: next, after the radio-test fixes)*

**Started 2026-11-25:** step 1 done, `docs/M7-INVENTORY.md` (what each
control does on an HL2, the build plan, 6 safety findings, 9 questions for
Randal). **His answers (same day):** hold-to-transmit PTT/MOX chip; mic
source setting HL2+ / phone / Bluetooth; VOX off at every start; TX
timeout, default 2 min; CW paddle with all deskHPSDR settings (keyboard
CW and digital-mode "apps" later); voice keyer yes; duplex no (PureSignal
instead). Setup: HL2 → XPA125B → antenna, no dummy load (Randal watches the
amp; low drive first). HL2+ mic researched (inventory). **Pictures round 1** (step 1):
M1-M8 in `~/Pictures/droidhpsdr-mockups/m7-round1` (`tools/mockups/layouts11.js`):
PTT chip, three TX views (A meter card grows, B big meter mid-screen,
C red frame + tall bars), drive/mic/TUNE panel, TX page, PA page,
warnings. **Randal picked A** (meter card becomes the TX meter); asked
how tune % is changed → M5b adds a TUNE DRIVE slider to the panel.
One button labelled just TUNE (Randal: no XPA125B on it); with the Pico
it also starts the XPA125B's tuner, as in deskHPSDR. Tune IOB not shown.
One **TX** chip (shows the drive %) opens the transmit panel, instead of
separate MIC / DRIVE / TUNE chips (Randal).
**Randal happy with round 1 (2026-11-25):** A, M1, M5b, M6, M7, M8 as
drawn. **Step 1 built the same day** (29424fb; code review of `059d3d1..29424fb`: 10 findings,
all fixed in eb55688; then 2063a1d (watchdog cut TUNE/PTT after 3 s: fixed; TX log;
PA default), reviewed `8499dca..2063a1d`, fixes eadad0b; then dd68587 (the TCI stub zeroed every mic sample: fixed; reviewed `5f6101c..dd68587`, clean);
then the leftovers 56b3109, reviewed `d92521c..56b3109`, fixes 4597c58;
**next review starts after 4597c58**;
installed on the phone 2026-11-25). Randal's PA was off (props saved 0): he turns it on himself: upstream transmitter.c /
tx_off.c / vox.c compiled unchanged, radio.c's TX functions in
`android/native/app/transmit.c`, PTT chip (hold, repeats every 250 ms,
back to RX after 1.5 s without one), TX chip + panel, TX and PA pages, TX
meter card (A), orange TX spectrum over the dimmed waterfall, phone /
Bluetooth mic (AAudio input), TX timeout, warnings. Not built yet: watt
meter calibration, PA Save/Import, XIT, TX antenna, external TX inhibit
input. **Not run on the radio yet.**

**On the air 2026-11-25 (Randal, HL2 → XPA125B → antenna, 40 m LSB, drive 20 %):**
TUNE works and stays on (after the watchdog fix), 3.2 W at tune drive 18 %.
Phone mic: after raising MIC GAIN, ALC peaks -0.7..-5 dB, HL2 fwd 0.1-0.17 W
(averaged meter, SSB). Bluetooth mic: ALC 0.0 dB, WDSP mic +1..+1.6 dB (a
little hot: one mic gain for all sources, as deskHPSDR). **Force-stopping the
app or pulling the Ethernet adapter while transmitting: the HL2 unkeys** (Randal).
Not done yet: the HL2+ jack mic (no mic at hand: skipped for now), the
timeout, the HL2+ mic PTT.
**Step 4 (PureSignal) before step 3, Randal 2026-11-26:** inventory in
docs/M7-INVENTORY.md "Step 4" (84927b2): the HL2 has no sampler; Randal's
sampler after the XPA125B feeds the IO board's PS input, PS already works
for him in Thetis and deskHPSDR. Pictures S1-S6 in
`~/Pictures/droidhpsdr-mockups/m7-round3`. **Randal picked S1 (drawer) and
S4 (AmpView as deskHPSDR)**; no sample-rate switch (Thetis now runs PS at
384 kHz on an HL2; deskHPSDR uses the receivers' rate). Built 2026-11-26:
`android/native/app/puresignal.c` (ps_menu.c's calibration timer and
callbacks, radio.c's feedback receivers and PS restore at start, the TX ATT
0 warning), `PureSignal.kt` (drawer, AmpView, settings page, warning), PS
chip (added once before TX), ☰ → PureSignal. droidHPSDR's own: Two Tone /
Noise are refused like the screen PTT and end with any way back to receive
(the TX timeout included). Code review `71d3881..44e150f`: 6 findings
(TUNE during Two Tone stopped TUNE and left the Pico's tuner start on;
Two Tone during TUNE left it on too; a stop during Two Tone queued a MOX
off for the next start; a late refusal was silent and the timeout hold
was skipped; the SetPk slider snapped back; the AmpView line didn't
update), all fixed in 1b87ff0. Not run on the radio yet.
**Step 3 (CW), 2026-11-27:** inventory in docs/M7-INVENTORY.md "Step 3"
(e3d614b): the keyer is the HL2+'s own (paddle in the KEY jack), armed by
one bit while in CWU/CWL; the radio keys itself and the app follows its PTT.
Pictures C1-C6 (`tools/mockups/layouts14.js`). **Randal picked C1 (CW
drawer) and C4 (sending view)**; screen PTT in CW as deskHPSDR (holds
transmit, the paddle sends); defaults 30 ms PTT delay / 500 ms hang; **no
amplifier named on screen** (others use other amps); voice keyer next as
step 3b. Built: `android/native/app/cw.c` (cw_menu.c's settings, radio.c's
props, zero beat with a result) and droidHPSDR's safety: the radio's keyer
is armed only while transmitting is allowed (Transmit enabled, demo, TX
inhibit, band), and the TX timeout disarms it until "Arm the keyer again".
`Cw.kt` (drawer, settings page, the TX meter card's CW row), CW chip (only
in CW modes, added once), ☰ → CW. Code review `1b87ff0..7de3d13`: 9
findings, checked by hand; 8 fixed in the next commit (a screen PTT let go
while the paddle sends left the radio keyed with the app in receive and no
timeout; the keyer stayed armed through a stop and, at the next start,
before Transmit enabled was known; the PADDLE label never showed; a TUNE
timeout re-armed the keyer; a zero beat survived a stop; a refused zero
beat said "no tone"; the timeout note could miss the CW part; the CW chip
migration could land after TX), the 9th (`active_receiver` NULL) guarded
anyway. Also fixed: the screen PTT held in CW now survives the radio's PTT
dropping after the hang time. All in 0249ff5; **next review starts after
`0249ff5`**. Pictures: `~/Pictures/droidhpsdr-mockups/m7-round4`.
Not run on the radio yet.

**Step 3 radio check (low drive first, Randal watching the amplifier):**
1. CWU, Transmit enabled **off**: the paddle must not key (watch the amp's
   PTT and the watt meter); CW chip shows 🔒.
2. Transmit enabled on: the paddle keys, sidetone on the HL2+ speaker /
   phones, the app switches to the TX meter with the CW row, PADDLE on the
   PTT chip, back to receive after the hang time.
3. Speed, Iambic A / B / Straight, weight, keys reversed, letter spacing,
   sidetone level and pitch: does the HL2+ follow each one?
4. Hang time and PTT delay change what the amp does (no hot switching).
5. Out of band: the paddle does nothing. TX timeout set to 1 min, hold a
   dash: the keyer goes off, message; "Arm the keyer again" brings it back.
6. Zero beat on a CW signal: moves onto it, says how far.
7. Screen PTT in CW: transmit without carrier, the paddle sends in it.

**Step 4 radio check (low drive first, Randal watching the XPA125B):**
1. PureSignal on (drawer): receive keeps running after the short restart;
   info bar: no lost packets at 384 kHz.
2. Two Tone, Auto att. on: TX ATT settles, feedback 140-165, Correcting;
   Two Tone off: back to receive.
3. Voice with PS on: Correcting stays on; MON shows the feedback on the
   TX spectrum, cleaner shoulders than with PS off.
4. AmpView: the curves fill in during Two Tone.
5. Transmit enabled off: Two Tone refused with the reason; TX timeout
   ends Two Tone.
6. Restart the app: PS comes back on (and the TX ATT 0 warning if 0 dB).

**PureSignal only over USB Ethernet (Randal, 2026-12-13)**, after Heiko Amft DL1BZ's advice: WiFi
hands packets over in bursts, not as a steady stream, and PS processed on the phone needs the steady
stream; he left PS out of his iOS app, having seen bursts even with a USB-C Ethernet adapter on the
iPhone ("either it works 100 % like deskHPSDR, or I leave it out"). Randal uses droidHPSDR tethered to
the HL2 anyway (a phone mount on the radio). Built on branch `ps-ethernet-only`:
- **The lock** (puresignal.c, netcheck.c): PS can only be switched on when RadioService started the radio
  over Ethernet (`Native.setPsLink`); locked by default, so WiFi, a recording and remote (the server
  never unlocks it) can't. Every way in is covered: the drawer, MIDI and CAT (actions.c and rigctl.c call
  `droid_ps_onoff`, a rename in CMakeLists.txt). A start off Ethernet switches PS off and keeps the wish
  (`droid_ps_held` in the props): the next Ethernet start brings it back. The drawer says why it's locked.
- **The link check** (netcheck.c, docs/HARDWARE.md "Is the link steady enough for PureSignal?"): every
  packet from the radio timed (biggest gap, burst depth, lost, the HL2's TX buffer while transmitting),
  a verdict each second, the PS drawer's "Link check" and `netcheck.log` in the app's folder.
- Host test `ps` (15 checks). **Radio check (Randal):**
  1. On USB Ethernet, receiving 5 minutes at 48k, then 384k: the drawer's link check says Steady;
     pull `netcheck.log` (`adb shell run-as io.github.randal007.droidhpsdr cat files/netcheck.log`).
  2. Two Tone with PS, low drive: the TX buffer never below about 30 ms, no under/overflows.
  3. On WiFi (HL2 on the LAN): PS can't be switched on, the drawer says why; the log shows WiFi's
     bursts for comparison (receive only).
  4. Thresholds (10 / 30 ms) are first guesses: adjust them from these logs.
- **Radio tests 2026-12-13 (docs/HARDWARE.md "Measured on the radio"):** on USB Ethernet at 384k nothing
  lost in any test; bunches 4-14 ms receiving (worst with the Bluetooth headset in music + call mode at once);
  transmitting with PS (Two Tone, ~0.13 W, six goes) the HL2's TX buffer full at 39-42 ms every second, no
  underflows, gaps under 3 ms. **Good enough for PS on this phone so far** (Randal's summary went to DL1BZ).
  Fixed from the tests: dropouts counted, the HL2's counter wrap (2^20), the TX buffer at key-down/up.
- **DL1BZ's answer (2026-12-14):** a burst is a timing problem (jitter), not packet loss, so check the packet timing.
  Randal's reply (drafted with Claude, sent by him): the link check already times every packet (biggest gap, burst
  depth) and reads the HL2's TX buffer while transmitting, besides counting losses; the numbers above. Whether PS
  actually corrects is the next PS test.
- **Built after the tests (Randal's asks, 2026-12-13), installed up to b97e3cc on the S26:**
  - **Test switch "radio thread priority"** (PS drawer, link check): the receive thread at nice -19; Android
    allows it. With it on: 5 min, gaps 4-6.6 ms. **Still to do: the same time with it off** (only 27 s so
    far, one 11 ms second); if "on" is calmer both turns, make it the default (then drop the switch).
  - **Offered on plug-in** (USB_DEVICE_ATTACHED, res/xml/usb_ethernet.xml): his ASIX AX88179A and common
    ASIX/Realtek adapters; "Always" opens the app, nothing more.
  - **Link line on the main screen** (Randal's pick "A" of 8 pictures, `~/Pictures/droidhpsdr-link-indicator`):
    "● ETH 4 ms" under the HL2's address, the TX buffer while transmitting, red on loss/dropout/no data/ran
    dry, held 10 s; WiFi with looser limits (30/100 ms); tap: the PS drawer, whose link check now shows on
    WiFi too. 3aa1dee, 1b86d1f, 63b097b: **not installed yet** (the app was in front at offload):
    `adb install -r android/app/build/outputs/apk/debug/app-debug.apk` once it isn't. This work is reviewed
    through 63b097b (the last review clean). Remote's version ("radio" and
    "server" dots, picture G) comes after remote section 2, with that session: needs the server to send its
    own check of the HL2 link.
- **Still to do (radio):** whether PS was correcting (feedback level, "Correcting"), a longer test at proper
  power, WiFi for comparison, the switch's "off" turn, the new link line on the radio.
- **The adapter restarts itself** (2026-12-13, phone log): three times in the first minute after plug-in
  (link down, 6 s later gone from USB and back), and twice mid-session (17:48, 18:35). Try another cable,
  and an RTL8153 adapter, to see whether it follows the adapter.
**Step 1 leftovers (Randal 2026-11-25):** built: the external TX inhibit
input switch (TX page, as deskHPSDR's radio menu), XIT (VFO panel, with
split now enabled), PA calibration Save / Load saved (band.c's own file in
the app folder). Later (no effect on an HL2, for other Protocol 1 radios):
watt meter calibration, TX antenna. Not run on the radio yet.

**Step 2 (TX audio chain), started 2026-11-26:** pictures round 1, N1-N6 in
`~/Pictures/droidhpsdr-mockups/m7-round2` (`tools/mockups/layouts12.js`):
N1 A drawer (like the Noise drawer), N2 B chain strip with live stage
levels while transmitting, N3 C tabs on the TX page; N4 CFC curves, N5 TX
EQ graph, N6 VOX + noise gate + monitor. Settings are per mode
(mode_settings, copy_mode_settings), as deskHPSDR's tx_menu.c. **Randal
picked A (the drawer) and N4-N6 as drawn (2026-11-26).** Built the same
day (820b539): `TxAudio.kt` (drawer, CFC / TX EQ / VOX-gate-monitor pages,
chips PROC, VOX, MON added once before TX; ☰ TX audio, VOX),
`transmit.c` tx_audio_apply() (tx_menu.c / equalizer_menu.c / vox_menu.c's
lines). VOX: off at every start, threshold and hang in the props file,
refused out of band (with a note), the timeout switches it off; switched
off while keyed it unkeys at once. Also fixed: vfo.c's update_noise() /
update_eq() after a mode change were empty stubs (the new mode's NR/NB/EQ
waited for a control to be touched); dsp.c has the real ones. Code review
`4597c58..820b539`: 8 findings (graph drag crash on unloaded points, silent
out-of-band VOX refusal, VOX chip flicker, wrong mode label with split,
graphs ate page scrolls, PROC/MON chips stale after stop, NULL guard,
this paragraph), all fixed in the next commit; next review: see step 4. Not run on the radio yet.

**Step 2 radio check (low drive, Randal watching the XPA125B):**
1. Drawer: processor on, LEVEL 5-10 dB: ALC/meter on voice peaks, does it
   sound right on the monitor (MON, Post)?
2. TX EQ: drag a point, hear it on the monitor; switch LSB → USB → LSB:
   the same curve (SSB modes share it); DIGU has its own.
3. CFC on with Post EQ: hear it on the monitor.
4. VOX page: the mic bar moves while talking (HL2+ jack and phone mic);
   drag the VOX marker above the background, VOX on: talk = TX, silence =
   back to RX after the hang; Transmit enabled off = no TX; TX timeout ends
   it and switches VOX off.
5. Noise gate: on, trigger above the room noise: gaps go quiet.
6. Restart the app: VOX is off, the rest kept.

**First on-air check (low drive, Randal watching the XPA125B):**
1. TX page: Transmit enabled off → PTT shows the lock and refuses.
2. On, drive ~10 %, 20 m SSB: hold PTT, speak into the HL2+ mic: meter
   card shows power/ALC/MIC, orange spectrum; release → receive.
3. HL2+ mic PTT keys and unkeys.
4. TUNE at 10 %: carrier, and does the XPA125B's tuner start (Pico
   register 7)?
5. Timeout: set 1 min, hold PTT past it.
6. Force-stop the app while transmitting at low drive; pull the Ethernet
   adapter while transmitting: what does the HL2 do? (unknown, M7-INVENTORY
   safety 3)
7. Phone mic and Bluetooth mic.

Strict order, each step tested before the next (on the antenna through
the XPA125B, low drive first, Randal watching: no dummy load, 2026-11-25):

1. SSB voice with the HL2+ mic (the M2 mic half: EP6 mic samples), drive,
   mic gain, TX filter, PTT from the screen and the HL2+ mic PTT, TUNE.
2. TX audio chain: compressor, CFC, leveler, TX EQ, VOX, monitor.
3. CW: HL2 internal keyer from the KEY jack (arms only in CW mode, see
   docs/HARDWARE.md), sidetone, CW engine / keyboard CW, voice keyer.
4. PureSignal (PS menu). Randal wants it (2026-11-24). Upstream runs PS at
   any Protocol 1 rate (`tx_ps_set_sample_rate`, 8:1 at 384 kHz). To test:
   does the HL2's link carry two RX plus two feedback DDCs at 384 kHz? If
   not, PS drops to 192 kHz (the menu's sample-rate setting).
5. AM, FM, digital modes; two-tone and the other test signals.

- FEATURES.md: TX, CW, VOX, PS, and the TX actions.

### M8 — Station integration

- CAT (rigctl server) so FT8CN and other apps on the phone, or a PC on the
  network, can control the radio; TCI.
- Running alongside digital-mode apps (see README "Wanted, but not solved").
- MIDI controllers over USB (Android MIDI), DX cluster, RBN spots, solar
  data and greyline, band-plan/regulations overlays, text-to-speech.
- **Extras = ☰ → Spots (built 2026-12-07, not on the phone yet):** deskHPSDR's DX
  cluster, spots on the spectrum and Reverse Beacon Network (`extras_menu.c`,
  `dxcluster.c`, `rbn.c`). **Randal's picks** (pictures U1-U10,
  `~/Pictures/droidhpsdr-mockups/spots-round1`): U2 tags on lines down to their
  signals, U6 a card about the call just tapped, U8 the page (list beside the
  settings, U10 the cluster's text window behind it), U9 a SPOTS chip with a list
  over the waterfall, and **a tap also sets the mode**. `SpotFeed.kt` (the engine,
  unit tests in `src/test`), `Spots.kt` (the screens), tci_app.c (a TCI program's
  spots). Why it isn't deskHPSDR's own rbn.c: PORTING-NOTES "M8".
  Its "User defined Window with Webaccess" becomes a **web page card in the Apps
  box** (`docs/APPS-PLAN.md`).
  **Check:** the callsign once (☰ → Spots → Callsign and addresses), then DX cluster
  and Reverse Beacon on, with the radio on Ethernet: "connected" over WiFi, and with
  WiFi off over mobile data; tap a CW call from SSB and back; a call on another
  band from the list; the calls in 2D and 3D; LOCK on = no tuning.
- FEATURES.md: Rigctl, MIDI, Extras, and the remaining actions.

### M9 — Finish

- Portrait and landscape polish, tablets and foldables.
- Battery and heat over a long session; WiFi path to a networked HL2.
- Bluetooth headset audio (listening first), local phone audio for plain
  HL2 users without the HL2+.
- Releases: signed APK on GitHub.

### Apps — the OpenX6100 apps, built in *(box picked, not started)*

An Apps box in the menu: FT8, JS8, SSTV, WeFax and the rest, redrawn for the
phone (Randal, 2026-12-06). Plan: `docs/APPS-PLAN.md`; pictures A1-A7 in
`~/Pictures/droidhpsdr-mockups/apps-round1`. **Randal picked A2 for the box;**
the app screens still need a pick before their code.

### M10 — Remote operation *(in progress: 1-4 work on the radio, 5-8 built and partly checked, 9-11 not started)*

The radio engine on a PC (later a Pi) beside the HL2; the phone gets audio,
spectrum rows and control over the internet. The waterfall stays. Randal
approved the plan 2026-12-06 and asked to start on 2026-12-08, in sections.
The plan, the sections and their state: `docs/REMOTE-PLAN.md`.

### Probably not on Android

Saturn/G2 internals, OZY USB radios, bootloader and FPGA programmers,
STEMlab, the simulators. Protocol 2 radios (ANAN etc.) come along with the
code but are untested without hardware. Each still gets a "not doing" line
in FEATURES.md so the decision is visible.

## Keeping the checklist

`tools/features/gen_features.py` regenerates the list from upstream. After
pulling a DL1BZ update: run it into a new file, diff against
`docs/FEATURES.md`, and carry new items across by hand (the real file holds
the ticks).
