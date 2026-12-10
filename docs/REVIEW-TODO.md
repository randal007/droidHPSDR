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

# Remote section 1 (server/): left from the review of the trim (5f93739..b35fecf), 2026-12-10

Written down, not fixed (CLAUDE.md "Reviews have an end"):

1. **radio_core.c radio_sending()** A socket that can't be opened counts as "busy": at a start the log wrongly blames
   another program, and at a stop after a stall the server holds back its own stop. Needs the server out of file
   descriptors.
2. **radio_core.c droid_radio_stop()** A network outage over 3 s while running looks like "another program took the
   radio" (no packets, the radio says it is sending: still to us). The stop is held back and the retries say "in use"
   until the radio's watchdog lapses between the 60 s questions: about 2 minutes, as the crash test showed. Heals itself.
3. The "radio address changed" message is the app's wording; the server can't reach it (it reads radio_ip once).
4. **server/main.c** From the review of 9bc06b8: a start or stop that hangs can only be ended with kill -9 (Ctrl-C waits
   for the stop by design); `waiting` is the inherited mask, so a server started with SIGINT/SIGTERM already blocked
   never takes them; Ctrl-C during the first-run FFT plans throws the planning away.
