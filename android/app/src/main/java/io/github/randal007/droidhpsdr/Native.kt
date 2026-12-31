// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/** The one bridge into the native core (android/native/app/jni_bridge.c): the phone's own engine (Direct),
 *  plus what only ever runs on the phone (drawing, peaks, wisdom, the demo, the mic device, HL2 reboot/DHCP/MAC). */
object Native : Engine {
    init {
        System.loadLibrary("droidhpsdr")
    }

    /** WDSP's FFT wisdom; slow the first time. Returns 1 when it had to build it. */
    external fun wisdom(dir: String): Int
    external fun wisdomStatus(): String

    /** Discovery and stream start. Returns "" when streaming, else the reason. */
    override external fun start(
        freq: Long, mode: Int, lnaDb: Double, codec: Boolean,
        sampleRate: Int, pixels: Int, fps: Int, ip: String?, propsDir: String,
    ): String

    override external fun stop()
    override external fun setFrequency(hz: Long)
    override external fun setMode(mode: Int)
    override external fun setFilter(low: Int, high: Int)
    override external fun setVolumeDb(db: Double)
    override external fun setLnaDb(db: Double)
    /** Also play the receiver on the phone (deskHPSDR's local audio); the HL2+ speaker keeps playing. */
    override external fun setPhoneAudio(on: Boolean)
    /** Upstream's spectrum zoom, 1..16 (more detail when pinched in). */
    override external fun setZoom(zoom: Int)
    /** Rows per second, FFT window (Screen menu order), detector (0 Peak, 1 Average, 2 Rosenfell, 3 Sample),
     *  FFT size (Screen menu: 0 Auto, 16384 .. 262144). */
    override external fun setDisplay(fps: Int, window: Int, detector: Int, fftSize: Int)
    /** How old a spectrum row's data is, so rows drawn while tuning land at the right frequency. */
    override external fun setRowDelayMs(ms: Int)

    /** See jni_bridge.c FN(status) for the order; STATUS_N values. */
    override external fun status(out: DoubleArray)

    // M4: deskHPSDR's own vfo.c / store.c calls (radio_core.c)
    override external fun filterPreset(index: Int)       // 0..9 presets, 10 Var1, 11 Var2
    override external fun band(band: Int)                // same band again = next band-stack entry
    override external fun bandstack(entry: Int)
    override external fun vfoOp(op: Int)                 // 0 A>B, 1 B>A, 2 A<>B
    override external fun rit(on: Boolean, hz: Long)
    override external fun ctun(on: Boolean)
    override external fun lock(on: Boolean)
    override external fun step(hz: Int)
    override external fun agc(agc: Int)                  // 0 Off, 1 Long, 2 Slow, 3 Medium, 4 Fast
    override external fun memory(store: Boolean, slot: Int)
    /** The Recorder: 24 kHz mono, what the phone hears in either engine. */
    external fun recOn(on: Boolean)
    external fun recTake(to: ShortArray): Int
    external fun recGain(g: Float)
    /** A recording plays: the live sound is silent, here and on the HL2+ (Direct). */
    external fun recPlay(on: Boolean)
    override external fun save()                         // write deskHPSDR's props file

    // M5: receive DSP fields, numbered as in dsp.c (Dsp in Radio.kt)
    override external fun dspSet(field: Int, value: Double)
    override external fun dspGet(out: DoubleArray): Int

    // M7: transmit fields, numbered as in droid_app.h TX_* / TXS_* (Tx in Transmit.kt)
    override external fun txSet(field: Int, value: Double)
    override external fun txGet(out: DoubleArray): Int
    /** The phone mic's AAudio device id (0 = default) and whether it is a Bluetooth headset. */
    external fun micRoute(device: Int, bluetooth: Boolean)
    /** M7 step 4: PureSignal's AmpView data (puresignal.c, Ps.D_* offsets); returns the floats written, 0 if none. */
    override external fun psDisp(out: FloatArray): Int
    /** PureSignal only over USB Ethernet (netcheck.c): before each start, which link, and where netcheck.log goes. */
    external fun setPsLink(ethernet: Boolean, dir: String)
    /** The link check for the PureSignal drawer, [NetCheck] fields. */
    external fun netCheck(out: DoubleArray)
    /** "New check": the summary starts again. */
    external fun netCheckReset()
    /** The USB Ethernet went away: the link check counts a dropout until data comes again. */
    external fun netCheckLinkLost()
    /** The user's Stop: a pending dropout is forgotten (a later start isn't one). */
    external fun netCheckForget()
    /** Test switch: the thread that reads the radio's stream at a higher priority (netcheck.c). */
    external fun setNetBoost(on: Boolean)

    // deskHPSDR's tables, one entry per line, fields split by '|'
    override external fun filters(mode: Int): String     // title|low|high
    override external fun bands(): String                // title|fmin|fmax (index = band number)
    override external fun bandstackEntries(band: Int): String   // first line current; freq|mode|filter
    override external fun memories(): String             // freq|mode

    /** The made-up 20 m band (demo.c), for the display without a radio. */
    /** Remote: a waterfall row from the server, drawn like the radio's own (display_bridge.c). */
    external fun rowsPush(db: FloatArray, width: Int, fmin: Double, hzpp: Double)
    /** Remote: a TX spectrum row from the server (relative dB, 0 = full drive), drawn like Direct's own */
    external fun txRowPush(db: FloatArray, width: Int, fmin: Double, hzpp: Double)
    /** Remote: the server is on the air (Tx.poll): the GPU view shows the TX spectrum, as in Direct */
    external fun setRemoteOnAir(on: Boolean)
    /** Remote section 4: the server's sound played on the phone (remote_sound.c), and its packets. */
    external fun remoteSound(on: Boolean)
    /** The least sound the phone holds back in Remote, ms (Remote.kt); 0 = automatic. */
    external fun remoteReserve(ms: Int)
    /** Remote: MON is on and goes to headphones, so the phone keeps playing while its mic is open (Tx.remoteMon). */
    external fun remoteMonitor(on: Boolean)
    external fun remoteSoundPacket(seq: Long, data: ByteArray, off: Int, len: Int)
    /** Remote section 7d: the phone's mic for remote voice (remote_mic.c): on (true = the mic opened; false =
     *  silence instead) or off; the next Opus packet into buf (its length, 0 = none yet, -1 = stopped). */
    external fun remoteMic(on: Boolean): Boolean
    /** link 8: the phone silent during an over with the HL2+ jack as the mic (remote_sound.c rs_mute). */
    external fun remoteMute(on: Boolean)
    external fun remoteMicNext(buf: ByteArray, timeoutMs: Int): Int
    external fun demoStart()
    external fun demoStop()
    external fun demoSetFrequency(hz: Long)
    external fun demoSetFps(fps: Int)
    /** The demo band from an IQ recording (playback.c): "" when playing, else why not. */
    external fun startPlayback(path: String, centreHz: Long, mode: Int, pixels: Int, fps: Int, propsDir: String): String

    // M6: the HL2's settings (field: droid_app.h HL2_*), IO board status "iob|pico|lpf|gateware",
    // and HL2 setup over UDP 1025 (blocking: call off the main thread; "" = done, else the error)
    override external fun hl2Set(field: Int, value: Double)
    // M8: CAT (droid_app.h CAT_*, CATS_*)
    override external fun catSet(field: Int, value: Double)
    override external fun catGet(out: DoubleArray)
    // M8: TCI (droid_app.h TCIF_*, TCIS_*)
    override external fun tciSet(field: Int, value: Double)
    override external fun tciGet(out: DoubleArray)
    /** The spots a TCI program sent since the last call: A, D or C|Hz|call a line (tci_app.c, Spots.kt). */
    override external fun spotsTake(): String
    // M8: transverter bands (xvtr.c, Xvtr.kt)
    override external fun xvtrSet(slot: Int, title: String, min: Long, max: Long, lo: Long, error: Long, gain: Int, disablePa: Boolean, paCal: Double): Boolean
    override external fun xvtrGet(): String
    // M8: the OC outputs (oc.c, Oc.kt)
    override external fun ocSet(field: Int, band: Int, value: Int)
    override external fun ocGet(): String
    // M8: MIDI (midi_app.c; Midi.kt): a controller's slot 0..3, what it sends, the assignments, learning
    override external fun midiSet(field: Int, value: Double)
    override external fun midiOpen(slot: Int)
    override external fun midiGone(slot: Int)
    override external fun midiBytes(slot: Int, msg: ByteArray, offset: Int, count: Int, nanos: Long)
    override external fun midiRefused(): Int
    override external fun midiAssign(v: IntArray): Boolean
    override external fun midiDelete(event: Int, channel: Int, note: Int)
    override external fun midiClear()
    override external fun midiList(): String             // 19 numbers|name
    override external fun midiActions(): String          // action|types|transmits|name
    override external fun midiLearn(on: Boolean)
    override external fun midiLearned(out: IntArray)
    /** ANT menu: a band's RX antenna (0 ANT1 .. 3 EXT1 ..), deskHPSDR's band numbers. */
    override external fun bandRxAnt(band: Int): Int
    override external fun setBandRxAnt(band: Int, ant: Int)
    override external fun ritStep(hz: Int)
    /** The 60 m channels of the chosen region: "freq:width;..." ("" for none). */
    override external fun channels60m(): String
    override external fun hl2Info(): String
    // the apps: FT8 (apps/ft8/ft8_app.h) and the audio waterfall (apps/common/audio_wf.h)
    override external fun ft8On(on: Boolean)
    override external fun ft8Settings(depth: Int, fmin: Int, fmax: Int, rxHz: Int, mycall: String, hiscall: String, hisgrid: String)
    override external fun ft8Take(): String
    override external fun ft8Status(): String
    override external fun radeCmd(cmd: String)
    override external fun radeState(): String
    override external fun finderOn(on: Boolean)
    override external fun finderList(): String
    override external fun ft8Cmd(cmd: String)
    override external fun ft8TxState(): String
    override external fun awfTake(): ByteArray
    // JS8 (apps/js8/js8_app.h). js8Dir: where its files go, once before the first js8On
    external fun js8Dir(dir: String)
    override external fun js8On(on: Boolean)
    private external fun js8Cmd(cmd: ByteArray)
    private external fun js8Events(): ByteArray
    override fun js8Cmd(cmd: String) = js8Cmd(cmd.toByteArray())
    override fun js8Take(): String = String(js8Events())
    // WSPR (apps/wspr/wspr_app.h)
    override external fun wsprOn(on: Boolean)
    private external fun wsprCmd(cmd: ByteArray)
    private external fun wsprEvents(): ByteArray
    override fun wsprCmd(cmd: String) = wsprCmd(cmd.toByteArray())
    override fun wsprTake(): String = String(wsprEvents())

    // the newer apps (apps/common/apps.h)
    external override fun appOn(id: String?, on: Boolean)
    private external fun appCmd(id: String, cmd: ByteArray)
    private external fun appEvents(id: String): ByteArray
    override fun appCmd(id: String, cmd: String) = appCmd(id, cmd.toByteArray())
    override fun appTake(id: String): String = String(appEvents(id))
    external fun hl2Reboot(): String
    external fun hl2Dhcp(): String
    external fun hl2Mac(a: Int, b: Int): String

    /** 1 to 3 beeps on the phone (phone_beep.c). */
    external fun phoneBeep(n: Int)
    /** The sidetone of a keyer on the phone, in Remote (cw_side.c). */
    external fun cwSideReady(hz: Int, level: Int)
    external fun cwSideKey(down: Boolean)
    external fun cwSideClose()

    // GL thread only
    external fun glInit()
    external fun glResize(w: Int, h: Int)
    external fun glDraw(
        lo: Double, hi: Double, split: Double, style: Int,
        floorDb: Float, rangeDb: Float, wfLo: Float, wfHi: Float,
        flat: Boolean, panLo: Float, panHi: Float, wfTheme: Int, depthRows: Int,
        peakHold: Boolean, holdS: Float, dropDbS: Float, avgRows: Int,
        avgMode: Int, gridDb: Float, preserve: Boolean, peakArgb: Int, bgAlpha: Float,
    )
    /** The 2D view's background picture: a texture made in the GL context (0 = none) and its size. */
    external fun glSetBackground(tex: Int, w: Int, h: Int)

    /** Peak labels the way deskHPSDR finds them: out = [f0, dB0, f1, dB1, ...]; returns how many. */
    external fun peaks(
        viewLo: Double, viewHi: Double, pbLo: Double, pbHi: Double, num: Int, divider: Int,
        hideNoise: Boolean, percentile: Double, out: DoubleArray,
    ): Int
}
