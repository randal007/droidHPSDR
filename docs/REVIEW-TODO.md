# To do: findings from the review of the 12 missed fix commits (2026-12-06)

Randal: after the next part (XVTR). From reading the code only: check each by hand before fixing. Then review the
fixes, then install. Line numbers are at cad34ea.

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
