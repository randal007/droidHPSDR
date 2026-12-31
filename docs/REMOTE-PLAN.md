# Remote operation: the plan (M10)

**Not started. Broken into sections 2026-12-08** (Randal: chunks, one at a
time, "so it's not overwhelming"). The work list is **"The sections"** below;
the rest is the background. Randal liked the idea on 2026-12-06 ("I like this
plan").

## The sections

In order. Each ends with something to see or try, and each is built, tested and
reviewed before the next. **After section 5 it is a finished remote receiver**:
a good place to stop for as long as we like. Nothing before section 7 can
transmit.

| # | Section | What Randal gets | Size |
|---|---|---|---|
| 1 | The server runs the radio | A program on the PC that runs the HL2 without a screen | Small |
| 2 | The link | The app and the server talk: tuning, modes, settings | **Large** |
| 3 | The waterfall | The bands on the phone, over home WiFi | Medium |
| 4 | The sound | Listening on the phone, over home WiFi | Medium |
| 5 | Away from home | The same on mobile data. **Remote receiver done** | Medium |
| 6 | Transmit safety | Nothing visible: proof that it can't get stuck on the air | Medium |
| 7 | Voice transmit | Talking, into a dummy load first | Medium |
| 8 | The server's settings page | The browser page and icon, starts by itself | Medium |
| 9 | CW | | Medium |
| 10 | Digital | FT8 and so on, Winlink (needs the Apps box first) | Large |
| 11 | A Pi | | Small |

### 1. The server runs the radio

**Built 2026-12-08, rebuilt 2026-12-10 after the first real-HL2 test**
(`server/`; how to use it: the comment at the top of `server/main.c`).

- On the real HL2 (2026-12-10, wired to the PC at 169.254.19.221): found it
  and the IO board, received 2 minutes at 384 kHz with no lost packets, tuned
  40 m and back, stopped cleanly, about 6 % of one core. Killed without a
  stop, the HL2 was free again within 2 s.
- **The first version's "is the radio busy?" check didn't work on the real
  HL2**: it answers "free" even while streaming (docs/HARDWARE.md). The
  server took the radio from deskHPSDR and then ended deskHPSDR's stream.
  That check, and the code built around it in seven review rounds, is gone;
  `radio_core.c` is unchanged from before section 1.
- Now: the server doesn't start while deskHPSDR runs on the PC (it looks for
  the process every 5 s). When the radio's data stops (deskHPSDR took it, or
  power or cable), it lets go without sending the radio a stop
  (`server/p1_wrap.c`) and doesn't take it back; "start" does (the phone
  connecting, from section 2). Can't be caught: the phone app connected
  straight to the HL2 when the server starts.
- On the simulator: an hour (2026-12-08: memory flat, ~5 % of a core);
  another program taking the radio (the server lets go, sends no stop, stays
  off); a stand-in "deskhpsdr" process (the server waits, starts after it
  closes); Ctrl-C, SIGTERM, SIGHUP end in a clean stop.
- On the real HL2 (2026-12-10, after the rebuild): deskHPSDR opened while
  the server ran; the server let go within 3 s without a stop, deskHPSDR kept
  streaming (Randal: "still working good"), the server stayed off.

- Make `tools/host-test`'s PC build a proper program, `droidhpsdr-server`: our
  native core without the screen parts, its own settings folder, a plain
  settings file (the page comes in section 8), clean start and stop.
- Receive only is fixed on until section 7.
- **Done when:** it runs the simulator for an hour, then the real HL2 (Randal:
  deskHPSDR closed), and the six host tests still pass.

### 2. The link

Laid out in steps 2026-12-13 (Randal: "layout the sections for this"). One at a time, each
tried before the next; **at most two review rounds per step, then talk to Randal**.

| Step | What | Randal tries |
|---|---|---|
| 2a | The screens talk to an `Engine`; `Native` is the Direct one | **Done**, reviewed in 2 rounds (round 1: 2 fixes; round 2: clean). Nothing to see: Direct as before |
| 2b1 | Server: a pairing key, listens on port 50100, checks the key both ways, one phone at a time | **Built 2026-12-13**, simulator tests pass. A PC test client: right key in, wrong key out, a second client told "in use" |
| 2b2 | Server sends: status 10 times a second, the lists (bands, filters, memories...) when they change, and the radio's state (running / deskHPSDR has it / can't find the HL2) | **Built.** The test client shows the real HL2's frequency and S-meter |
| 2b3 | Server takes commands: every `Engine` call by name; receive only enforced | **Built.** Tune and change band from the test client, heard on the HL2+ speaker |
| 2b4 | Phone: the remote `Engine` (connect, key, copy of status and lists, commands, no jumping back). **Built**; PC test of RemoteEngine.kt passes. Test setting: `adb shell am start -n io.github.randal007.droidhpsdr/.MainActivity --es remote "192.168.x.y:KEY"` | Tune the HL2 from the phone through the PC on home WiFi (HL2+ speaker; no waterfall or phone sound until 3 and 4). **Needs a firewall rule for port 50100 (sudo, Randal)** |
| 2b5 | Connecting changes nothing: in Remote the phone sends none of its own settings at start, reads the server's, Transmit enabled stays off. **Built** | Connect: the radio stays where the PC left it |
| 2c1 | The Remote page (B1) with B5's messages; type address and key. **Built** (RemotePage.kt) | Connect and disconnect from the page; deskHPSDR open on the PC = "deskHPSDR has the radio" |
| 2c2 | Pairing by code (B4): the server shows a QR code in its terminal (its page is section 8), the phone scans it with **Google's code scanner (Play services; Randal agreed 2026-12-13)**; typing stays for phones without it. **Built** (Scan.kt; `droidhpsdr-server --show-key` draws the code with the qrencode program) | Scan, connected |
| 2c3 | Two addresses (home, then Tailscale), B6's REMOTE block, B7's link lost and reconnect. **Built** | Pull the PC's network cable: the card, then it reconnects. Direct still works as before |

- 2a details: `Engine.kt` (59 radio calls), `Native` implements it unchanged (same 75 JNI methods,
  checked with javap), the screens call `engine.x()`. Phone-only calls stay on `Native`: drawing,
  peaks, wisdom, the demo, the mic device, HL2 reboot/MAC/DHCP. Starting the demo switches to Direct.
- 2c: **Randal picked B1 (2026-12-13)**: a Direct | Remote switch at the top of Discovery
  (`~/Pictures/droidhpsdr-mockups/remote-round2`, source `tools/mockups/layouts18.js`).
  **Kept, all three additions:** two addresses per server (home first, then Tailscale); pairing by
  scanning a code (B4), or typing; REMOTE · delay · which way in the main screen's top-right block
  (B6). B5's messages and B7's link-lost card as drawn.
- How the key check works: the server makes a random key once (shown as 16 letters); each side
  sends a random challenge and checks the other's HMAC-SHA256 of it, so the key never travels and
  a fake server is caught too. OpenSSL on the server (already linked for TCI), Android's own
  crypto on the phone: no new library.
- **State 2026-12-13: done, and it works on the real HL2 and the phone** (Randal: "it all worked"):
  scanning the server's QR code, Connect, tuning, band changes, the S-meter, the phone getting the link
  back by itself, the main screen's link line. Not tried yet: Tailscale away from home. All of 2 was
  built in one go (Randal: "work on all of 2 then review"), reviewed in two rounds, then the round 2
  fixes and the link line reviewed once each (Randal). Host test `remote`: 29 checks on the simulator
  + 19 for RemoteEngine.kt on the PC.
- **The link line in Remote (picture G, Randal 2026-12-13):** two dots where Direct shows the HL2's
  address. "radio": the PC's own link to the HL2, by the server's link check (netcheck.c, sent as the
  `net` line; wired limits). "server": the phone's link to the PC (ping round trip; status lines held
  up). Under them what's wrong, else REMOTE · shack PC · home WiFi or Tailscale. Only the server's
  round trip shows a number; showing the radio's too ("radio 1 ms") was offered: **Randal, "leave it
  for now"**. Known gaps, on purpose: the SDR Device sheet shows
  the phone's own HL2 settings in remote (the server has no read-back for them); no waterfall or phone
  sound until sections 3 and 4; the server listens on every address (firewall: below).
- **Firewall (Randal, sudo, once; added 2026-12-13):** `sudo ufw allow from 192.168.0.0/16 to any port 50100 proto tcp` and
  `sudo ufw allow in on tailscale0 to any port 50100 proto tcp`.
- **Done when:** the phone tunes the radio through the server, and Direct is unchanged.

### 3. The waterfall
- Rows compressed on the server, into `droid_rows_push()` on the phone. The
  three quality settings. 2D, 3D and every theme as now.
- **Done when:** the bands look right on home WiFi and dragging feels instant.
- **State 2026-12-13: done, and it works on the real HL2 and the phone on home WiFi** (Randal: "waterfall
  works, all three qualities look good"). Reviewed in two rounds (one fix, then a wording note). Not tried
  yet: Tailscale away (section 5).

Steps (laid out 2026-12-13, built and tested on the simulator one by one, one review of the whole section at the
end, two rounds at most, then Randal tries it):

| Step | What | Check |
|---|---|---|
| 3a | **Built** (3a-3c 2026-12-13, simulator). UDP beside the TCP link, on the same port number. After `welcome` the server sends a one-time token over TCP; the phone sends `hi <token>` by UDP every 2 s from its own socket, so it works through home routers and Tailscale (the phone opens the way). Rows go to wherever the last good `hi` came from | Host test: rows reach a PC client; a wrong token gets nothing |
| 3b | Server: each row the analyzer makes (already 2048 points a screen, 30 a second, zoomed by the phone's `setZoom`) is cut to the view plus half a screen each side, thinned to the quality's points (the highest point of each group kept, so no signal vanishes), 1 dB steps in a byte, each point minus its left neighbour, 1024 points a packet, each packet zlib'd on its own (a lost one loses only its piece). Packets stay under Tailscale's 1280 bytes | Host test: rows decode to the simulator's signals at the right frequencies; Mbit/s per quality |
| 3c | Phone: RemoteEngine reads them and hands each row to the phone's own `droid_rows_push()` (a new JNI call), so 2D, 3D, every theme, the peaks and the auto levels work unchanged | PC test of RemoteEngine; then the real radio: the bands look right |
| 3d | The quality setting: **Light** (1024 points a screen, 15 rows/s, 0.15 Mbit/s, ~70 MB an hour), **Medium** (1024, 30: 0.28, ~130 MB/h), **Full** (2048, 30: the same as Direct, 0.58, ~260 MB/h; measured zoomed in, two screens a row; the plan's 3120 is more than the phone draws even on a cable, and 2048 at 25 was hardly different from Full). **Randal picked J1 (2026-12-13): on the Remote page, under the connection** (pictures J1-J4, ~/Pictures/droidhpsdr-mockups/remote-round3). Built | His pick |

- zlib is the system's on the PC (already there for libwebsockets) and Android's own `java.util.zip` on the
  phone: no new library.
- The token keeps strangers' packets out of the phone's waterfall. Receive only: signing every UDP packet (the
  plan's "signed the same way") comes with section 6/7, before PTT rides in the sound packets.

### 4. The sound
- Opus; the server's audio backend; the phone's buffer. A switch for the shack
  speaker.
- **Done when:** an hour of listening on home WiFi without clicks or growing
  delay, also with made-up loss and delay (a test proxy on the PC).
- **State 2026-12-14: done, and it works on the real HL2 and the phone on home WiFi** (Randal: "audio seems
  to work great"; a few short gaps, the phone far from the WiFi router). The server's log shows that try at
  about 4 minutes, so the hour of listening is still to come, along with Tailscale (section 5). Reviewed in
  two rounds (three fixes, then one more, d677c177, by Randal's choice without a third round).
- Randal, 2026-12-13: libopus in the app and the server (Android's own decoder has no control over
  rebuilding lost packets); the shack speaker a switch on the Remote page, off by default, no pictures.

Steps (built 2026-12-13/14, tested on the simulator; then one review, then Randal's real test):

| Step | What | State |
|---|---|---|
| 4a | Server: `server/audio_net.c` is upstream's audio backend for the server: a thread pulls 20 ms from buffered_audio.c's ring every 20 ms (the ring evens out the radio's clock against the PC's), mono, Opus 32 kbit/s with in-band FEC, packet `'A', 1, seq u32, Opus` by UDP to where the rows go. `setPhoneAudio` (the PHONE chip) turns it on, put back by itself after a radio restart. About 15 MB an hour | Built. Simulator: 50 packets a second, no gaps; the 14.1 MHz carrier decodes as 1000 Hz in USB |
| 4b | Phone: `android/native/app/remote_sound.c`: each packet decoded as it comes; one lost rebuilt from the next one's FEC, more concealed; a ring that starts playing at 80 ms, grows 20 ms after a gap (300 ms at most), shrinks 10 ms after 30 s that never got below 40 ms (60 ms at least); 1 % faster or slower (interpolated) when it drifts 60 ms over or under half the target: the two clocks. AAudio, reopened on a new output (Bluetooth). PHONE in Remote is its own setting, on unless turned off | Built |
| 4c | Shack speaker: `droid_speaker_mute` in playback.c's wrap of `old_protocol_audio_samples` (zeros, still sent: they pace the packets to the radio). Silent while a phone is connected unless the Remote page's switch is on; back on when the phone goes | Built |
| 4e | **Reserve (Randal, 2026-12-15, for 5G's stalls):** ☰ RX → Audio, shown in Remote only, kept on the phone (Remote.kt `reserveOn`, `reserveMs`; off at first, 200 ms). On: 4b's buffer starts at that many ms (80-500) and never goes under it, still grows 20 ms a gap (to 300 ms, or the number if higher); a change while playing pauses the sound until it holds that much; 1 % slow from 40 ms under it, so the clocks' drift doesn't eat it. The phone's speaker is silent while its mic is open unless MON is on and the sound goes to headphones (`rs_mute`, `rs_monitor`, Tx.remoteMon: the server's TX monitor comes in the same sound, late by the link and the reserve; from the speaker it would go out on the air again, so then "MON needs headphones in Remote". A Bluetooth speaker can't be told from headphones), or the mic would hear what's held back: so "Mute RX when TX" off has no effect on the phone in Remote (Randal agreed, 2026-12-15). Off: automatic, as 4b. deskHPSDR's own "RX Audio Network Reserve" is for Protocol 2 only: it did nothing with the HL2, so Direct shows none. Measured on his 5G that evening: stalls to 417 ms now and then, 42 ms otherwise | **Built**, host test `sound` (9 checks); installed 2026-12-15 22:45, not tried yet. Without it, two hours on 5G gave 69 gaps |
| 4d | The test proxy, in simulated time: host test `sound` runs remote_sound.c on a made-up network for an hour, three times. Home WiFi (20 ms jitter, clocks 50 ppm apart either way): no gaps, no clicks, the delay settles at 60-100 ms. A bad link (60 ms jitter, 3 % lost, a 250 ms stall every 20 s, 200 ppm): 5208 packets rebuilt by FEC and 171 concealed, 33 short gaps an hour, the buffer at about 250 ms | Passes. Real radio over home WiFi: works (2026-12-14) |

### 5. Away from home
- Tailscale on the PC and the phone. First thing, before any code: is it direct
  or relayed on Randal's mobile data, and what is the delay? Mobile networks are
  often relayed, which is slower.
- WiFi to mobile and back without a restart; screen off; a bad link drops
  waterfall rows before sound.
- **Done when:** Randal drives around with it.
- **Randal, 2026-12-14: receive over Tailscale "worked great"** (the waterfall went to his phone's Tailscale
  address). Still to do: direct or relayed and the delay, WiFi to mobile and
  back, screen off, the drive.
- **2026-12-15: transmit over Tailscale through the amp "worked GREAT"** (40 m LSB, 18:23-18:25, Randal walking
  away from the PC; drive turned down on purpose, he won't run full power where he can't see the amp: longest over
  48 s, every mic packet played, 0 rebuilt or concealed). **Relayed, never direct**: Tailscale's New York relay first
  (pings 2-4.5 s settling to 175-285 ms; the phone gives up after 3 s without a word from the server, so it hung up
  and reconnected several times: the churn in the log), then Seattle (about 70 ms, "much faster").
- **Direct over mobile data since 2026-12-15 20:10:** on 5G the phone starts on
  the Seattle relay and goes direct within a few pings: mostly 37-74 ms, some spikes of 240-370 ms;
  Seattle was mostly 45-85 ms, so the gain is not depending on the relay it gets, more than speed. Check with
  `tailscale ping <the phone>` (WiFi must be off on the phone: at home it is always direct over the LAN).
  One Remote session ran 20:40-22:38, receive only, without a reconnect (direct 5G whenever it was looked at). Still to do: a short over.
- **Suggested, not decided:** let the phone wait longer than 3 s while
  receiving (say 8 s) with a "link stalled" note; transmit safety stays at the server's 1 s. Still to do: WiFi to
  mobile and back, screen off, the drive.

### 6. Transmit safety
- "What needs care" 1, for everything that can transmit; receive only, highest
  drive and time limit enforced by the server.
- All on the simulator: kill the app, cut the link, freeze the phone, lose the
  release, crash the server, two phones at once. Each must end in receive.
- **Done when:** every one of those is an automatic test.
- **State 2026-12-14: built and tested on the simulator** (Randal away from the radio, "let's start on section 6"):
  host test `txsafe`, 32 checks, the simulator's own PTT bit as the truth. Review round 1 (e6ac560d): two fixes,
  a silent link now refuses new keying up front (`droid_link_silent`, like Transmit enabled off) instead of
  starting it and cutting it 20 ms later, and the phone times its lines on a clock that doesn't step back. Round 2 (24fd005b): one fix, the first line back after a stall clears the
  silent flag itself (a TUNE in it was refused as "link lost"). No third round without Randal; nothing to try on the
  real radio until section 7 (the server stays receive only).
- **Randal, 2026-12-14:** a second without the phone = **just back to receive**, held until the PTT (or the CAT/TCI
  program) lets go, as after the TX timeout; "Transmit enabled" stays on. **Highest drive 100 %** (no cap) unless
  server.conf says otherwise. **TX time limit 2 minutes.**

| Step | What | Check (host test `txsafe`) |
|---|---|---|
| 6a | The phone sends `here` every 250 ms when it has sent nothing else (RemoteEngine.kt, link protocol 2). The server: anything on the air with nothing from the phone for a second (or no phone at all) goes back to receive, `droid_tx_off_hold(TXR_LINK)`: TUNE, PTT, Two Tone, VOX, CAT, TCI, MIDI, the radio's key, one check for all (link_tick, every 20 ms). The same phone connecting again (takeover) ends it too. The phone says why (Transmit.kt, reason 8) | Quiet phone during TUNE: receive in 1.1 s, told why, TUNE doesn't come back. Two Tone: the same. CAT program keying: receive in 0.9 s, its repeated `TX;` held until `RX;`. Frozen (SIGSTOP) holding PTT: receive in 1.0 s, the repeats after SIGCONT don't key it. Link cut (a proxy that passes nothing, both ends open): 1.1 s, then let go after 10 s. App killed: 0.15 s. Lost release: 1.4 s (the screen PTT's own check). Second phone: "busy", the first transmits on. Same phone again: receive in 0.15 s |
| 6b | server.conf: `receive_only` (1 unless set to 0), `max_drive` (%), `tx_time_limit` (s, 1-3600, default 120). Enforced in transmit.c whatever asks: the drive cap in `radio_calc_drive_level()` (TUNE drive too), the time limit over the TX page's timeout (its "off" becomes it; the phone is shown the limit) | Drive 100 and 50 go out alike with max_drive 50, 20 lower; the phone's "off" and 10 min show as the limit; TUNE ends after it |
| 6c | The server crashing: the real HL2 unkeys by itself when its host goes away (HARDWARE.md, 2026-11-25); the simulator doesn't, so the test checks the next start: receive, Transmit enabled off, TUNE off | kill -9 during TUNE, start again |

- Not tested on their own (the same one check covers them): VOX (needs a mic), TCI, MIDI, the HL2+ paddle at the
  shack. Two Tone is (PureSignal itself is locked in remote, its Two Tone isn't).
- **For the radio, with section 7 (dummy load):** kill -9 the server during TUNE: the HL2 unkeys. Then the same over
  mobile data: does a second without a line ever happen on a good mobile link (the check would end a transmission)?
- The app on the phone (d677c177) speaks link protocol 1: it needs this build before it connects again ("update
  the app").

### 7. Voice transmit
- Phone mic to the server; PTT inside the sound packets (below).
- **First:** sign every command after the handshake (a session key from the two nonces, a MAC per line),
  or put the link in TLS: today only the handshake proves the key (docs/REVIEW-TODO.md 11).
- **Done when:** dummy load at home, then over mobile data, then on the air.
- **Started 2026-12-14** (Randal away from the radio: "lets start on section 7"). **Randal's picks:** the mic goes
  to the server **only while PTT is held** (no VOX in remote); the server **unkeys 0.5 s** after the mic packets stop;
  mic quality: he asked whether 48 kbit/s helps 5 kHz ESSB. Measured (a voice-like test signal, 1/3-octave band
  levels 63 Hz-5 kHz, mean error): 32k as the receive sound 0.72 dB, 32k top 8 kHz music 0.64, 48k 0.54, **48k top
  8 kHz music 0.42** (95 % under 1.8 dB), 64k 0.39. Picked: 48 kbit/s, top 8 kHz, music mode (about 18 MB an hour
  of talking); by ear on the air decides.

| Step | What | State |
|---|---|---|
| 7a | Signed link: session key = HMAC-SHA256(key, "session " nonce_s " " nonce_c); every phone line ends with the first 16 bytes of HMAC(session, "<n> <line>"), n counting lines; the UDP hi is "hi <n> <sig>", n counting up. A mismatch lets the phone go; an old hi is dropped. Link protocol 3. REVIEW-TODO 11 and 12 | **Built**, host test `remote`: no signature, a replayed line, a changed line, a forged hi, a replayed hi |
| 7b | Phone mic to the server: 'M' packets by UDP, numbered and signed (server/mic_net.h); the jitter buffer is the phone's own receive one (remote_sound.c core, linked into the server), into upstream's mic ring by audio_net.c's input side, 20 ms every 20 ms. In remote the server's mic is always the phone's (TX_MIC_LOCAL at every start; the phone can't pick the HL2+ jack) | **Built** (server/mic_net.c) |
| 7c | PTT inside the mic packets: the first keys (the radio sends silence while the buffer fills to 80 ms); every packet counts as the PTT still held; the release keys off once what's buffered has gone out (+40 ms, then upstream's graceful MOX off); a re-press before that stays one over; 0.5 s without a packet: unkey. Section 6's 1 s check is behind it | **Built** |
| 7d | The phone: remote_mic.c (AAudio, the TX page's mic: built-in or Bluetooth; Opus 48 kbit/s, top 8 kHz, music mode, FEC; silence if the mic can't open, so PTT still keys) -> RemoteEngine.kt signs and sends while the PTT chip is held (in Remote `txSet(PTT)` drives the mic, no TCP PTT); 1.5 s without the screen's PTT repeat: lets go; then the queue and three "let go" packets | **Built**; PC test: RemoteEngine's packets taken by the server as PTT and release |
| 7e | Simulator tests (host test `voice`, 16): keyed 0.04 s after the first packet; the 1 kHz tone on the WDSP mic meter (-10 dB); release 0.35 s after the last packet, all 153 packets played, no gap; no release: receive after 0.6 s; 60 ms jitter + 3 % lost: one over (47 rebuilt by FEC, 11 concealed, 1 gap); re-press: one over; replayed / wrong / no signature: nothing; Transmit enabled off: refused, told why; the TCP lines stop while the mic still comes: section 6 ends it in 1.1 s; hung up mid-over: receive | **Passes** |
| review | Round 1 (a2e76f2a..74aa2a92): 8 findings, 7 fixed (a failed mic start spun; a quick re-press could cut the new over; the first packets thrown away by the buffer's reset; the tail cut when the buffer wasn't playing at the release; no mic permission asked in Remote, silence keyed without a word; a Bluetooth mic lost mid-over not reopened; a stale Bluetooth route), 1 written down (REVIEW-TODO 14). Host test `voice` 19. Round 2 (cab0993e): 3 fixed (a mic thread that died kept PTT dead; a slow Bluetooth mic reopened every 0.2 s, now 1 s for the first frame; granting the permission at the PTT chip didn't apply the TX page's mic route). No third round without Randal | |
| 7f | Randal: dummy load at home (and kill -9 the server during TUNE: the HL2 unkeys), mobile data, on the air | **First try 2026-12-14 17:51-17:54 (40 m LSB)**: the phone's PTT keyed the radio every time and let go every time; its voice reached WDSP (mic -13..-25 dB, ALC -13..-35 dB, no lost or concealed packets); "receive only" from the page refused and then allowed keying as it should. **But no RF to speak of** (HL2 fwd 0.00-0.02 W at drive 50-90; TUNE 0.05 W): the server has its own radio settings file, with MIC GAIN 0 dB (the phone's own: +10 dB, raised in M7's on-air test for the same reason) and TUNE drive 2 % (M7's 3.2 W was at 18 %). **Second try 19:05: works** after raising MIC GAIN in Remote (the server keeps its own, separate from Direct's: set it once): ALC peaks about 0 dB, WDSP mic -5..+7 dB, HL2 fwd 0.3-0.7 W at drive 42. The phone's meters had looked like plenty at -20 dB (bars evenly by dB): Randal picked meter card D (pictures `~/Pictures/droidhpsdr-mockups/txmeter-round1`, `tools/mockups/txmeter.html`, A close second): ALC -20..0 dB (LOW/OK/FULL) and MIC -30..+10 dB (LOW/OK/HOT) with grey/green/red zones, the ALC's target (-10..0) outlined, a "Mic low" box in place of the MIC row when nothing in a voice transmission has reached -10 dB ALC after 2 s (the first peak there clears it until unkeyed; not in TUNE or Two Tone/Noise), and the meter card moved clear of the camera hole (60416792; review round 1: 5 fixed; round 2: 2 findings, "Mic low" simplified to that rule in ef10f105, no third round: Randal). **Installed 2026-12-15, not seen on the air yet.** Still to do: look at the new meter card on the next transmission, the dummy-load list (BT mic, re-press, WiFi pull, kill -9 during TUNE), mobile data, on the air |
| 7g | Randal's first on-air remote transmit, 2026-12-15 | **On the air over home WiFi through the amp at full power: "looks to work great"**, no relay chatter (40 m LSB, 18:13-18:20, 14 overs, every mic packet played, HL2 out up to 0.48 W at drive 23 into the amp, ALC peaks 0 dB); then over Tailscale (section 5). His findings, fixed the same evening (cf1c8988, reviews to 2dc9ea86, REVIEW-TODO 20): **the TX page showed the phone's saved "Transmit enabled" (on) while the server's is off at every connection** (Randal: keep it off at every connect): in Remote the page now shows the server's switch; **no TX spectrum in Remote**: the server sends the transmitter's spectrum rows while on the air ('T' packets, rows.c, LINK_PROTO 4) and the phone draws them as in Direct (host test txsafe 35). Installed 2026-12-15 19:32, not yet seen on the air. The server log's "TX phone mic: 0 frames/s" in Remote is Direct's mic counter: noise, not a fault |

### 8. The server's settings page

Randal's pick (2026-12-14): **D** from `~/Pictures/droidhpsdr-mockups/remote-round4` (source
`tools/mockups/server2.html?v=D`, on the air `?v=Dt`): state, STOP TRANSMIT, the phone and the HL2 down the left
with "What happened" under them; Safety, Connect a phone, Addresses, Radio and computer in four cards on the right.

| Step | What | State |
|---|---|---|
| 8a | The page: `server/web.c` serves it on **127.0.0.1 only**, port = the phone's port + 1 (50101). A token written into the page goes with every request, and the Host header must be localhost (another web page in the browser can't use it); it can't be framed. The left side live (polled twice a second): the radio's state and frequency, ON AIR with the time, the phone (name, home or Tailscale, delay from the kernel's TCP estimate, data rate, since), the HL2 (address, IO board, the link check), What happened. STOP TRANSMIT: back to receive now, and Transmit enabled off (the phone has to switch it on again). Host test `page` | **Built** 2026-12-14 (page 22/22; the screenshot on the simulator matches D) |
| 8b | The settings from the page, saved into server.conf (other lines and comments kept): receive only, highest drive, longest transmission; the QR code (qrencode) and key; New key (the phone connected is let go); the addresses. The shack speaker stays the phone's setting (its Remote page switch, sent at every connect): the page only shows it, so the two never disagree | **Built** 2026-12-14 (page 34/34). A lower highest drive applies to what is on the air at once (droid_tx_cap_changed); receive only switched on ends what is on the air |
| 8c | The computer: start by itself (a systemd user service, the switch enables or disables it), stay awake while a phone is connected (systemd-inhibit), an icon in the app launcher that opens the page | **Built** 2026-12-14 (page 42/42, with a stand-in systemd-inhibit). `server/install.sh` (this user only, no root; `--remove` undoes it) puts the program, the service, the icon and its script (`droidhpsdr-server-open`: starts the service if needed, waits for the page, opens it) in place. Start by itself = the service's link in default.target.wants (from the next login). Stay awake: `systemd-inhibit --what=sleep:idle ... cat` on a pipe from the server, so kill -9 lets go too. Not run on Randal's PC yet |
| review | 8a round 1 (3344fbb5..6209635f): 2 fixed (the stop reason, STOP retries), 2 written down (REVIEW-TODO 15, 16). 8b+8c round 1 with 8a's fixes (..6eab976d): 4 fixed (**the page's 16 connections overflowed main.c's pollfd array**, from 8a's fix; an unreadable server.conf could be replaced by one line; a key twice in server.conf undid the page's change at restart; a failed request froze a slider). Round 3 on 9b4fb1e3 (Randal asked, 2026-12-14): nothing found. Section 8 done short of 8d | |
| 8e | The server in the bar (Randal, 2026-12-14): while it runs, a tray icon (StatusNotifierItem, which Omarchy's `omarchy.tray` shows; pinned so it sits on the bar, not in the drawer); left click or its one menu item "Open the settings page" opens the page. Inside the server with libsystemd's sd-bus (**Randal agreed to the dependency, 2026-12-14**): the icon is there exactly while the server runs. No session bus (a Pi without a screen, the tests' sandbox): no icon, nothing else changes. The launcher: install.sh's "DroidHPSDR server" (capital D since 2026-12-19) (typing "droidhpsdr server" finds it) starts the server and opens the page | **Built** 2026-12-14: `server/tray.c` (StatusNotifierItem + com.canonical.dbusmenu). Host test `tray` 13/13 (a private bus, a stand-in tray); on this PC's real session the Omarchy tray registered it. Pinning: by its Id `droidhpsdr-server` (the tray's pin button, or `shell.json` omarchy.tray `pinned`). Review round 1: 6 fixed: the page opens through the desktop portal (OpenURI), so the browser isn't the server's child (it sat in the service's cgroup, with our blocked signals, sockets and old environment); no portal: xdg-open started clean; the icon registers once the loop can answer (not before the first start's FFT plans); the host tests keep off the real session bus (they had put brief icons on Randal's bar). The tray test's bus has its own config: the stock one started this desktop's real portal and a file chooser (closed). Round 2: the portal shows an "Open with" chooser here and reports failure only later, so it's dropped: the desktop's environment from the user's systemd at each click, then `systemd-run --user --scope xdg-open` from a clean child (plain xdg-open without a user systemd). Tray 17. Round 3 (Randal asked, ce0f71d3..f06b0176): 3 findings, none possible in Randal's setup (his user systemd has the desktop's environment and the bus address; with only that environment `systemd-run --user --scope` works, checked): REVIEW-TODO 17-19 |
| 8d | Randal at the PC: open the page, change each setting, New key and pair again, STOP during a TUNE on the dummy load | |

### 9. CW

Planned 2026-12-29 (Randal: "put that together as a plan for when we start work on that"). **B is built (2026-12-31, link 23)**, tried with the simulator only; **A isn't started** (its six pictures first).

**A. Typed CW** (in Direct too)
1. Six pictures of the page first, Randal picks: the text, speed, saved messages (CQ, 73, his call), Stop, the log.
2. The core sends: upstream's `cw_engine.c` is built in already (CAT and TCI use it) and counts its dits in samples on the machine that has the radio, so the network can't disturb them. New: a command for text, speed and stop, and what has been sent so far for the page; owner of the over as in the apps (`app_tx.c`), so PTT, TUNE and the TX timeout stop it.
3. Phone gone: the server stops after what it does for the other apps, not after the whole text.
4. Tests: a host test that reads the sent signal back (the dits' lengths; stop in the middle; the phone gone in the middle), the page on the virtual phone, then Randal: dummy load, low drive.

**B. A MIDI keyer on the phone, through the server** (built)
1. **The phone** (`CwKey.kt`) reads the keyer's PTT and key notes itself, by the server's list of controls, and sends them with the time Android's MIDI gave them: signed UDP 'K' packets (`server/key_net.h`), each with the last 12 events, at once, again 8 ms later, and every 20 ms while it keys. The raw bytes still go over TCP for the other controls; the server passes over the CW notes in them.
2. **The server** (`key_net.c`) plays them a fixed time after they were made: 60 ms at least, 400 at most, as uneven as the link is plus 15 ms, changed only in a pause. A press that comes too late moves itself and what follows, up to those 400 ms; what is older isn't sent any more. After such a hold-up the delay stays long for 10 s. In a pause it gets shorter by a quarter of the pause at most, so words don't run together. PTT down goes out at once.
3. **The key itself** (`android/native/app/cw_play.c`, Direct too, there 10 ms late) is set per transmitted sample, on a clock that counts those samples: `tx_add_mic_sample()` comes through it by a linker wrap. Set from another thread, upstream's `cw_key_down` lost a release or a dit now and then on a busy PC.
4. **The sidetone** (`cw_side.c`): the phone's own AAudio stream, pitch and level from the CW page. The server's, late, isn't sent.
5. **A key can't stay down:** nothing heard for 40 ms past what is known: key up; 0.5 s: back to receive; that over doesn't start again by itself when the link comes back, a new press of PTT does (the packets count them).
6. Host test `cwnet` (measures the signal to the radio, `ep2_tap.c`): the lengths within 0.3 ms with 2-40 ms of WiFi and 10 % lost, and with 40-160 ms of mobile data and 5 % lost. The way it was before: up to 32 ms off on WiFi, and 22 of 32 key-downs with 10 % lost. `cwKeyTest` is the phone's side. The phone's code with its sidetone ran on the virtual phone (2026-12-31, a made-up keyer): 40 of 40 presses, none moved.

**Open:** a real keyer on a real phone (dummy load, low drive), at home and on mobile data; how quick the S26's sidetone is.
**Open for Randal:** would he use A; has he a MIDI keyer for B.

### 10 and 11
- **10:** "Digital modes run on the server" below.
- **11:** compile for the Pi; check its CPU with PureSignal and noise reduction.

## Decided (Randal, 2026-12-08)

1. **Certificate:** Randal will have it ("don't worry about it"). (Canada's RIC-3,
   issue 5, 4.5: remote control of a fixed station needs the Advanced
   qualification.)
2. **The PC stays on** while away; the server keeps it awake.
3. **No phone connected:** the server lets go of the HL2 (so deskHPSDR can use
   it) and takes it again when a phone connects. If deskHPSDR has it, the phone
   says so and never takes it.
4. **Shack speaker:** silent while remote.
5. **One phone at a time;** a second one is told it's in use.

## How the link works

- **Two connections:** TCP for settings (nothing lost, in order), UDP for sound,
  waterfall and "still there" (late is worse than lost). Every UDP packet fits
  Tailscale's 1280 bytes; a wide waterfall row goes in parts that stand alone.
- **The key never travels:** the server sends a random challenge, the phone
  answers with its HMAC. Phone to server UDP is signed the same way, so nobody on
  the WiFi can key the radio. Standard library calls, not our own crypto.
- **Connecting changes nothing on the radio.** Today every start pushes the
  phone's frequency, volume, HL2 and transmit settings (RadioService.kt). Remote
  must read the server's instead, and Transmit enabled starts off.
- **Lists from a copy on the phone.** The screen asks for bands, filters and
  memories while it draws; it can't wait for the internet. The server sends them
  at connect and when they change.
- **No jumping back.** A tuned frequency must not be overwritten by an older
  report still on its way (now a fixed 400 ms wait). Reports carry the number of
  the last command done; the phone ignores older ones.
- **PTT travels in the sound packets**, not beside them, so the first and last
  words aren't cut; packets stop = receive.
- **Sound out:** a 20 ms clock on the server pulls from upstream's
  `audio_render_local_output()`, which already evens out the radio's clock.
  **Sound in:** upstream's mic ring aims for only 8 ms, so the internet buffer is
  ours, in front of it.
- **Where things run in remote:** spots, peaks and drawing on the phone; CAT
  and TCI on the server; MIDI controllers on the phone, their messages
  sent over. HL2 reboot / MAC / DHCP: not from remote. **PureSignal: not in
  remote** (Randal, 2026-12-13, after DL1BZ's advice; see ROADMAP M7 step 4): the
  server never unlocks it (netcheck.c), and the phone's drawer says so. **Changed 2026-12-19:** in Remote when the
  server's own link to the HL2 is Ethernet (below, "The idea"); not built yet.
- **Android:** the service says "media playback" (and microphone) instead of
  "connected device", and doesn't bind to Ethernet.

## The idea

Don't send IQ over the internet. Run the radio engine (deskHPSDR's protocol
code + WDSP) on a computer beside the radio, and send the phone only audio,
spectrum rows and control.

    HL2 --wire-- PC: droidhpsdr-server --internet-- phone: droidHPSDR
                 radio engine + WDSP                screen, touch, audio

The computer is **Randal's PC for now** (no Pi yet); later the same program
compiled for a Pi.

| | Internet traffic | Per hour |
|---|---|---|
| Plain P1 over a VPN, 1 receiver, 192k | ~16 Mbit/s | 7 GB |
| Plain P1 over a VPN, 1 receiver, 48k | ~6.4 Mbit/s | 2.9 GB |
| P1 with PureSignal (4 receivers), 192k | ~46 Mbit/s | 21 GB |
| **Engine beside the radio** | **~0.15 Mbit/s** | **70 MB** |

P1 rows: calculated, both directions added (to the radio it is always 3.2).
Last row: an estimate, the "Light" spectrum below + Opus at 32 kbit/s +
packet overhead. DL1BZ: lossless IQ compression saves only about 20 %.

PureSignal could work remotely this way (its feedback never leaves the server). Randal decided 2026-12-13:
**no PureSignal in remote**, only over the phone's USB Ethernet link; **changed 2026-12-19: PureSignal in Remote
when the server's own link to the HL2 is Ethernet** (the phone's link carries no IQ). Not built yet: the server
unlocks PS on a wired link, sends the PS status and AmpView to the phone, the drawer shows the server's link check;
a radio test first. Until then the drawer is greyed in Remote but for Two Tone and Noise.

## Packaging

- **The phone app stays one app.** Discovery gets **Direct** (as today) and
  **Remote** (the server's address + a key, typed once). Same radio screens.
  Pictures of the Remote page before building it.
- **droidhpsdr-server:** one program running in the background, with a small
  settings page (below); mostly the app's native code compiled for Linux.
  Same repo.
- **Tailscale (or WireGuard)** on the PC and the phone for encryption and
  away-from-home access; not needed on the home WiFi. No crypto of our own.
- **Opus** for the audio. Randal, 2026-12-06: the library may be added if
  needed (an agreed exception to "no audio libraries"). Uncompressed is
  about 0.8 Mbit/s.
- Radio settings (props file) live on the server, display settings on the
  phone. App and server versions must match: checked when connecting.
- Only one program can use the HL2: deskHPSDR closed while the server runs.

## The server's settings page

Randal's idea, 2026-12-06 ("maybe"): a little GUI on the server with a few
settings, such as receive only and the Tailscale address or key. Randal loved
this outline (same day); still pictures first.
First picture (2026-12-07, not picked yet): `~/Pictures/droidhpsdr-mockups/remote-round1/V1`,
source `tools/mockups/server.html`.

- **A page in the browser**, opened from an icon, not a desktop window: the
  same page then works on a Pi without a screen. The server already needs
  libwebsockets (TCI), which can serve it. It answers **only on the server
  itself**, so a lost phone can't change what's allowed. (Reaching it on a
  Pi without a screen: to be decided.)
- **Safety:** Receive only (on at first; enforced by the server, whatever
  the phone asks), highest drive, TX time limit, a STOP TRANSMIT button.
  The "phone still there?" check is not a setting: always on.
- **Connect a phone:** the home and Tailscale addresses, the port, our own
  pairing key with "New key" (locks out the old phone), a QR code. Tailscale's
  own login stays in Tailscale; we never store it.
- **Radio:** the HL2 found or its IP, start / stop, mute the shack speaker.
- **Computer:** start by itself, stay awake while a phone is connected.
- **Status:** phone connected, delay, data rate, buffer level, on the air.

Everything else (bands, filters, power, waterfall quality) stays on the phone.

## The waterfall stays

2D and 3D, all themes: the server sends rows of numbers, the phone's GPU
draws them as now. A quality setting. Spectrum data alone:

| Quality | Points, rows/s | Rate |
|---|---|---|
| Light | 1024, 15 | 0.07 Mbit/s |
| Medium | 2048, 25 | 0.24 Mbit/s |
| Full phone width | 3120, 30 | 0.44 Mbit/s |

Measured 2026-12-06 on the 20 m test recording (192k, 16384-point FFT, 1 dB
steps in one byte, each point minus its left neighbour, one running zlib
stream flushed per row). Packets can get lost, so the real thing must
compress each row on its own or restart the stream now and then: per-row
zlib measured 0.09 / 0.29 / 0.53.

- Tuning: the picture moves under the finger at once (rows carry their
  frequency); new spectrum and sound follow.
- Zoom: stretch at once, sharpen when the finer rows arrive.
- Bad link: drop spectrum rows first, keep the audio.

## Digital modes run on the server

**Randal, 2026-12-08:** think about this before building the client/server.
The internet's delay and buffering hurt digital programs, so they run on the
server, in the background, and the phone looks perfectly normal. Details get
worked out when we get there; only that idea is decided.

- **Built-in apps (FT8, JS8...):** already planned so (APPS-PLAN.md "How").
  The phone sends what to do and gets decodes and messages back; the audio
  never crosses the internet.
- **Winlink = VerityRF + Pat** (Randal, 2026-12-26; before: XARA). VerityRF is
  built into the engine, so it runs on the server in Remote and on the phone in
  Direct (APPS-PLAN.md "Winlink"); Pat runs beside it. The modem needs the delay
  low: it is part of the core, and nothing of it crosses the internet.

Ideas, not decided:

- Whether Pat can also run on the phone (Direct): built in (2026-12-27), runs on the virtual phone's Android, not tried on the S26.

Open questions:

- **The phone drops out during a digital session.** The 1 s check below would
  kill a good link. Suggested: about 10 s, then disconnect and stop
  transmitting; the TX time limit and STOP TRANSMIT still apply.

## Where it plugs into our code

- `tools/host-test/run.sh` already builds the native core on Linux without
  a phone and runs it against `src/hpsdrsim.c`: the server's starting point.
- Spectrum: every receive row goes through `droid_rows_push()`
  (display_bridge.c). Remote rows call it on the phone; the renderer stays.
- Audio: upstream's `audio_backend.h`. The server gets a network backend
  where the app has `audio_aaudio.c`.
- Control: about 70 `external fun` calls in Kotlin's `Native`. They become
  one interface with two versions, local (JNI) and network.
- No edits to `src/` (CLAUDE.md decision 0).

## What needs care

1. **Transmit safety, before any remote transmit.** Today the HL2 unkeys
   when the phone vanishes (tested 2026-11-25). With the server in between
   it won't: the server keeps feeding it. Everything that transmits (PTT,
   TUNE, Two Tone, Noise, VOX, CW, CAT, TCI, MIDI) needs a "phone still
   there?" check of about 1 s on the server. Today only the screen PTT has
   one (1.5 s, transmit.c); the rest only has the TX timeout.
2. **Buffers.** The HL2's TX FIFO holds about 75 ms (a measurement in
   old_protocol.c's comments) and deskHPSDR asks for 40 ms, so the server
   feeds the HL2 over a wire. The internet ring buffers hold the audio, on
   the phone (receive) and the server (mic): start at 60-100 ms and adjust
   by fill level; not too big (DL1BZ's advice too). The two ends' 48 kHz
   clocks drift apart: buffered_audio.c already corrects for that. Expected
   delay, estimated: 150-200 ms.
3. **Sequence numbers on audio packets**, so a lost one can be concealed.
4. **Android networks:** the app binds its sockets to Ethernet; the remote
   connection must not (default network / VPN).
5. **At the radio:** the HL2+ paddle and mic jack stay there. Phone mic for
   voice; CW needs timed key events, its own step. The HL2+ speaker needs a
   mute: the `old_protocol_audio_samples` linker wrap can probably do it.

## Looked at and not used (2026-12-06)

- **A P1/P2 tunnel:** still carries the IQ. DL1BZ's own p2tunnel isn't
  public and is for P2; the HL2 is P1.
- **piHPSDR's client/server** (dl1ycf/pihpsdr, 90fa61d): the same idea as
  ours and worth reading: TCP control, UDP media, Opus, zlib spectrum rows.
  But its remote checks run all through the program (over 200
  `radio_is_remote`), DL1BZ took it out of deskHPSDR, and it would mean
  editing `src/`. No encryption (password check only). From reading the
  code, not tested: its audio packets have no sequence numbers, and a
  client that vanishes silently is only noticed after a 30 s timeout.
- **hl2_relay** (hotpaw2): buffers P1, same bandwidth.
- **Rigflow** (dbourgoyne, Rust, MIT): DSP on the server; no Android client.
