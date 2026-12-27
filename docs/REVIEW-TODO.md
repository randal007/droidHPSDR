# Done 2026-12-06: findings from the review of the 12 missed fix commits (2026-12-06)

All 10 fixed. 1, 2, 3, 6 were confirmed with a simulated key (`tools/host-test/tx_test.py`). Line numbers are at cad34ea.

## Transmit (do these first)

1. **cw.c:158** After a TX timeout in a voice mode or TUNE, a stuck paddle keeps the HL2 at about 1 W with no timeout:
   droid_cw_timeout() returns before `cw_stuck = radio_ptt`, so the next poll switches the PA back on. Fix: set
   cw_stuck before the early return; only cw_timed_out is for CW.
2. **radio_core.c:495** A PTT, TUNE or Two Tone sent while the radio was stopping runs at the next start: cmds[] is never
   flushed. Up to 1.5 s of live mic (PTT), or a carrier until the timeout (TUNE). Fix: drop queued transmit commands at
   stop and before droid_tx_stopped(0).
3. **cw.c:136** A key already held when transmitting becomes allowed (Transmit enabled, tuned into a band, a restart) puts
   out power with no MOX and no timeout: the poll never looks at radio_ptt. Fix: radio_ptt 1 while the app isn't
   transmitting for more than a few rounds: PA and keyer off until it drops.
4. **Transmit.kt:197** Drive, tune drive, PA off, timeout, SWR protection changed while stopped can be undone at the next
   start (Radio's poll overwrites them before Tx.apply() sends them): the old drive, maybe 100 %. Fix: keep the pending
   values themselves.
5. **transmit.c:781** After a timeout and a restart, Two Tone, Noise and MIDI PTT can be refused ("let go of PTT") until
   the PTT chip is tapped. Fix: clear timed_out at a stop or start.
6. **puresignal.c:302** Two Tone or Noise cancelled at once (with TUNE, or a controller leaving) can leave the live mic on
   the air until the timeout: the queued MOX on still runs. Fix: ext_mox_update() drops it when the generator is off.

## The rest

7. **SpectrumView.kt:56** Crash (GL thread) when background pictures are switched quickly: the bitmap is recycled while in
   use. Fix: AtomicReference.getAndSet.
8. **Display.kt:507** Background thumbnails stay numbers if the page is closed while they load. Fix: reset `started`.
9. **Radio.kt:552** Demo off and on (or the radio) while a recording opens: the old one can stop the new one. Fix: a number
   per native start.
10. **transmit.c:1208** A failed PA calibration Save loses the old file. Fix: rename it aside first.


# To do: left from the XVTR reviews (2026-12-07), all rare

From the review of 9ab5b2b..b1936e9, by reading only. For whoever tests with a transverter.

1. **transmit.c radio_get_tx_inhibit()** A program's TX sent within 100 ms of a change into or out of a transverter band is
   refused and not tried again ("RX;FA00144200000;TX;"): that transmission is lost.
2. **tci.c / droid_tci_drive()** In those 100 ms a TCI program that may not transmit can make the HF drive the transverter
   band's stored one (tci.c saves the current drive even when ours refused it).
3. **xvtr.c droid_xvtr_drive()** With the drive per band, the other VFO changing band changes the *tune* drive shown until the
   next transmission (vfo.c writes it directly; right again by the time it transmits).
   Found again 2026-12-07 (review d67adc1..959cdbf), by reading: a tune drive of **0 %** doesn't come back, TUNE then sends 1 %.
4. **cw.c / transmit.c inhibit_reason()** The wrong reason is shown while a held key keeps the radio on the old band.
5. Changing band during VOX switches VOX off, and says so. On purpose: it would key again on the new band mid-word.

# Remote section 1 (server/): written down, not fixed (2026-12-10)

From the reviews of 9bc06b8 (the busy-check items before it went with the check itself):

1. **server/main.c** A start or stop that hangs can only be ended with kill -9 (Ctrl-C waits for the stop by design).
2. **server/main.c** `waiting` is the inherited signal mask: a server started with SIGINT/SIGTERM already blocked never
   takes them.
3. **server/main.c** Ctrl-C during the first-run FFT plans throws the planning away.

From the review of the rebuild (9bc06b8..e80d991), about uses that aren't real yet:

4. **server/main.c** After lost data the server stays off until "start" (by design: don't fight back). Run as a service
   with no terminal, nothing can say "start" until section 2, where the phone connecting does.
5. **server/main.c** Its own SIGHUP handler overrides `nohup`: closing the ssh session stops it. Section 8 plans
   autostart, not nohup.
6. **server/main.c** With no radio_ip and a start that keeps failing, each 5 s retry's broadcast discovery sends every
   P1 radio on the LAN a stop. Randal's settings file has radio_ip.
7. **server/main.c** deskhpsdr_running() only knows a process called exactly "deskhpsdr" on this computer (not
   another name, not another PC, not the phone app).


## The PureSignal link check (netcheck.c, review round 2 of dcfcc6e, 2026-12-13)

Two rounds done (round 1: 3 fixes in dcfcc6e; round 2: this one). **Randal: fix it (2026-12-13), after a
real 33 s dropout on the radio didn't show. Fixed** (dropouts, see docs/HARDWARE.md); a third review round
was his call. Round 3 (of 355e774) found 4 more edge cases in that fix: **Randal: simplify and try it on the
radio instead of a fourth round** (813335f: the TX buffer counted 200 ms after key-down, a pending dropout
forgotten on Stop, link change and "New check"). It worked on the radio; the later commits (key-up drain,
test switch, plug-in, link line) each had their one review.

8. **netcheck.c** A dropout that ends with the stream starting again (sequence 0, or a jump of 100000+)
   counts as a restart: no lost packets, no gap, the second stays "good (restarted)". On the phone the
   watchdog restarts a stream that has been silent 1.5-3 s, so a real dropout always ends that way.
   Suggested fix: a pause of more than 1 s before a restart counts as a bad second ("outage"); PS on/off
   and sample-rate restarts pause only about 0.1-0.2 s.

From the review of remote section 2 (cab1a70..0532e257), round 1, written down instead of fixed:

9. **RemoteEngine.kt** `xvtrSet()` and `midiAssign()` wait up to 2 s for the server's answer on the screen's thread
   (the XVTR and MIDI sheets' Save). On home WiFi or Tailscale the answer takes milliseconds; the 2 s only happens
   on a link that is already dying, and stays under Android's 5 s "not responding".
10. **server/link.c** Two connection slots; one that hasn't said hello keeps its slot 5 s, and a third is closed at
   once. Something on the LAN holding the spare slot could keep the phone from relinking. Nothing in the shack
   does that; the server listens only where the firewall lets it (home LAN, Tailscale).
11. **Done 2026-12-14 (remote 7a):** every phone line is signed with a session key over its number. Was: **server/link.c** Only the handshake proves the key: commands after it carry no signature, so someone who can
    inject into the TCP stream on the LAN could send commands. Receive only for now; **settle it before section 7
    (transmit)** (REMOTE-PLAN.md section 7 says so).
12. **Done 2026-12-14 (remote 7a):** the hi is signed over a number counting up (no token). Was: **server/link.c** The waterfall's UDP token travels in plain text over TCP: someone who reads it could send a
    `hi` from a forged address and point about 30 rows a second at it for as long as they keep sending (each
    `hi` moves the rows; the phone's own every 2 s only wins them back for a moment), blanking the phone's waterfall.
    Goes with item 11, before section 7: bind `hi` to the session (an HMAC over a counter). Review of remote
    section 3, 2026-12-13.
13. **tools/host-test/ps_test.py** (not a code finding) "the main screen's line says "no data" during it, then
    shows the dropout" fails about every other run, alone too, also on c882b12a before the sound work
    (2026-12-14): 2 s after the simulator is let go, `rstall` is still 1 (its own comment: after the freeze
    the simulator floods its backlog and may stop sending). Wait longer or retry there.
    2026-12-14: failed 4 runs in a row, the same also on 21f71429 (before sections 6 and 7): not those.

# Remote section 7 (voice), review of a2e76f2a..74aa2a92 (2026-12-14): written down, not fixed

14. **server/link.c mic_in** drops a mic packet whose number isn't newer than the last one taken, so a packet
    overtaken by the next one is lost (the review suggested a replay window). Not changed: the jitter buffer
    (remote_sound.c) decodes each packet as it comes, so a late one would be dropped there anyway; and the packet
    that overtook it already rebuilt it from its in-band FEC (Opus' own copy), not concealment. A window only helps
    with a buffer that decodes at play time. Revisit if remote voice sounds rough on a reordering link (Tailscale
    relayed).

# Remote section 8a (the settings page), review of 3344fbb5..6209635f (2026-12-14): written down, not fixed

15. **server/main.c** `port = 65535` in server.conf makes the page's port 65536 (htons wraps to 0, a random port).
    Not fixed: the port is 50100 in Randal's setup. Fix if it ever matters: limit `port` to 65534.
16. **server/web.c** (a nit) the token is compared with strcmp (not constant time), and `/qr.svg?t=` puts it in a URL
    that a cross-origin `<img>` can probe without a preflight. 128 random bits can't be guessed that way; if it
    matters: CRYPTO_memcmp, and fetch the QR code with the X-Token header as a blob.

# Remote section 8e (the tray icon), review round 3 of f06b0176 (2026-12-14, Randal asked): written down, not fixed

Randal's user systemd has WAYLAND_DISPLAY, DISPLAY, XDG_CURRENT_DESKTOP, XDG_RUNTIME_DIR and DBUS_SESSION_BUS_ADDRESS
(uwsm puts them there), and `env -i <that> systemd-run --user --scope --quiet --collect true` exits 0: none of these
can happen in his setup.

17. **server/tray.c** open_page clears the environment and keeps only the user systemd's: a desktop that doesn't
    import its display variables there (a compositor started without uwsm, startx) gets no browser even when the
    server's own environment had them. If it matters: start from our environment and lay the manager's over it.
18. **server/tray.c** systemd-run can start and then fail to make the scope (the server started from an ssh login:
    "Failed to add PIDs to scope"); the fallback runs only when exec fails, so the click does nothing. If it matters:
    make the scope over sd-bus (StartTransientUnit with the grandchild's pid) and exec xdg-open either way.
19. **server/tray.c** session_env() is a blocking sd-bus call inside the click's callback, on the main loop (link
    watchdog, STOP): a hung user systemd would stall it up to sd-bus's 25 s. A click while the user manager hangs is
    needed. If it matters: Properties.Get with sd_bus_call_method_async, or a 1 s method timeout on that bus.
20. **Transmit.kt** `Tx.poll` calls `remoteOnAir()` outside `engineLock` with the poll's engine: switching Remote to
    Direct during a remote transmission, at the instant a poll has read the server's ON_AIR, can leave
    `Native.setRemoteOnAir(true)` set after `engineChanged(false)` cleared it (round 2 of the 2026-12-15 fixes, no
    third round: Randal's rule). Only the drawing reads it, and the next Direct run's first poll clears it (50 ms).
    If it matters: do the `remoteOnAir` step under `engineLock`, only while `engine === e`.
21. **Fixed 2026-12-15:** host test `remote`, "no jumping back while the server catches up", failed now and then under
    load. A real race in RemoteEngine.kt: the status reader set `ack` before the new values, and status() read them
    in the wrong order, so an old frequency could show for one poll.
22. **MON in Remote** (Transmit.kt `remoteMon`, `onHeadphones`), the review of d6274a2d; Randal 2026-12-15: install as it
    is, the user can tell when to leave MON off. What they mean on the air: the phone's speaker feeding its open mic.
    - The check asks where media goes, not where our stream plays (Samsung's "Separate app sound" could differ; not
      tried). If it matters: AAudioStream_getDeviceId in remote_sound.c, an unknown device counts as the speaker.
    - Android 12 / 12L: any connected headset counts, also when the speaker plays. The same fix.
    - A USB speaker counts as headphones (TYPE_USB_DEVICE), as a Bluetooth one does.
    - The MON note can replace "The phone's mic couldn't open" (both are Tx.note).
23. **Review of 40140ef0..65df3d96 (2026-12-19, the round Randal asked for):** three findings, none possible in
    Randal's setup, written down instead of fixed:
    - **server/main.c** an `hl2_codec = ...` line in server.conf now stops the server ("unknown setting"): only the
      40140ef0 build wrote it, and that build never ran outside the host tests (the installed server is from
      2026-12-15; Randal's server.conf has no such line). If an outside user ever ran that build: read `hl2_codec`
      as an old name for `codec`.
    - **setRowDelayMs** now carries a trim, not the age, under the same name and LINK_PROTO 5: an old server with
      the new phone (or the reverse) would get the wrong meaning. LINK_PROTO 5 was never installed before the trim
      change, so every proto-5 phone and server already have it; a proto-4 server refuses the new phone.
    - **The WDSP library's freshness** goes by file times only (tools/host-test/build.sh; CMake never checks which
      WDSP built build-deps.sh's libwdsp.a): a 2.11 library built after the 2.20 files arrived would be kept. Checked
      2026-12-19: both libraries (host and arm64) hold 2.20's objects and no 2.11-only one. If it bites: a stamp file
      with the WDSP folder's name next to libwdsp.a, rebuilt when it differs.
24. **Fixed 2026-12-19 (Randal: round 2's findings get fixed straight away).** Report.kt `url()`, the review of
    daf6e28e (round 2 of the report feature):
    - A title of thousands of characters (pasted) still makes a link GitHub refuses: the cutting loop only runs on
      `what`/`steps`, and `title.take(200)` only applies inside it. If it bites: limit the title field to 200 in the UI.
    - When the person's text is cut, the link carries no log lines at all (the loop rebuilds with an empty tail), while
      the next screen says the end of the log is in the report; with Downloads also failing, no log reaches the issue.
      If it bites: after cutting, add back as many tail lines as fit, and say so on the RP6 screen.

## 25. The server's "wired link" check for PureSignal in Remote (review of 7c235304..9d4da0ef, 2026-12-19)

`iface_wired()` (server/main.c) looks only at the interface deskHPSDR's discovery found the HL2 on, once per
server process: Ethernet type, not WiFi, not a tunnel or TAP device (fixed in the same round). Not looked into, as
none of it is in the real setup (the HL2 on a USB Ethernet adapter on the shack PC): a bridge with a WiFi port
in it, veth, an HL2 reached through a router or a WiFi bridge further on, the kernel routing the stream over
another interface than discovery's, and the cable pulled with the PC carrying on over WiFi (discovery runs once a
process). If any of these ever matters: decide from `ip route get` at each start and look inside bridges.

## 26. JS8's three-beep warning while another beep plays (review of the FT8 / JS8 / WSPR fixes, 2026-12-23)

`droid_phone_beep()` drops a request while it is playing one (half a second for one beep), the idle warning's three beeps
too. The warning is on the screen as well. If it bites: keep the highest number asked for and play it afterwards.

## 27. TX ATT after a restart with "drive per band" off (review of Auto att. on voice, 2026-12-23)

The drive that belongs to a band's saved TX ATT is kept in memory only (`ps_voice_att.c`, `ref[]`). After a restart the drive of now
counts as the right one. With drive per band on (Randal's setting) both are saved together; with it off, the first
over on a band last set at another drive can overload for a second, until the measurement puts it right. If it bites: save the drive with ps_tx_att.

## 28. OneShot: Two Tone switched off between its reset and its resume (same review, round 2, 2026-12-23)

`ps_calibration_timer` (deskHPSDR's) then leaves PureSignal stopped until Restart. `droid_ps_poll()` repairs that, but not with OneShot: there
a resume would replace a held correction. A 100 ms moment, and OneShot isn't used with Auto att. on voice.

## 29. The mode finder: a VARA or SSTV station in a gap between two FT8 or JS8 stations (review, round 2, 2026-12-24)

Stations of FT8, FT4 or JS8 up to 1000 Hz apart are one group, and nothing else is looked for between its lowest and highest one. A
VARA link standing in such a gap isn't named. Their usual places are kHz apart (VarAC calls on 14.105, JS8 is on 14.078), so it can wait.
If it bites: skip a wide signal only when the group's stations were heard between its own edges.

## 30. Tuning with the radio's centre held still (review, round 1, 2026-12-24)

- **To listen for on the radio:** when the centre jumps (rare: the screen ran out of received spectrum; pinching out; another band),
  WDSP's shift changes at once but the radio's samples follow up to 45 ms later: a short blip of another frequency is possible. If it
  is heard: change the shift that much later, or mute for it (radio_core.c `hold_centre`).
- CAT's `ZZCN;` (is CTUN on?) answers 1 while the centre is held, though the user has it off; setting it works.
- AmpView in Remote on a slow link (about 1 Mbit/s): each picture holds up the status lines for its 0.4 s, and the main screen's
  "server" line counts that as hold-ups. The dots stay whole; if it bothers: a smaller frame when the last one took long.
- Host test `ps`, "the main screen's line says "no data" during it, then shows the dropout": fails about 3 times in 10, with the
  version of before (123999b3) as with this one (ten runs each, 2026-12-24). It checks 2 s after the simulator was frozen, and the
  simulator is sometimes not sending again by then (suspected, not proven). Not a sign of a new fault by itself.

## 31. The LOG chip and the contact box (review, round 2, 2026-12-24)

- A log that can't be written while an app is open: the warning is drawn under the app's screen and gone after 8 s (Log itself shows it).
- Back (the edge swipe) still closes the contact box with what was typed; a tap beside it no longer does.
- AmpView in Remote: a dot whose x is nearly 0 (below 1/65534 of the largest) lands in the corner; it is at the graph's bottom edge anyway.

## 32. Winlink (review, round 2, 2026-12-27)

- A station that called us and faded out: the link's list and the log say "Done" and then "the link was lost" (Pat tells why after the end).
- Call, Disconnect and call another station, all within 0.6 s: the first call's timer can refuse the second ("Not called: the dial moved"),
  or send it before the radio has settled. A call's number, looked at in the timer, would mend it (`Winlink.kt`, `call`).
- A VerityRF CQ heard while idle leaves its S/N and speed: the next link shows them until its first real frame (`bridge/src/lib.rs`, `fresh`).
- The gateways' list by radio: when the one from the internet arrives during a link, the question by radio stays in the outbox and is still sent; the note
  "A list came by radio, but the app couldn't read it" stays until the next update, also when that message is gone.
