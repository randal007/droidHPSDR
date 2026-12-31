// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/**
 * Everything the screens ask of the radio core (remote section 2a, docs/REMOTE-PLAN.md).
 * Two versions: [Native], the phone's own engine (Direct), and the remote one, which talks to
 * droidhpsdr-server (section 2b). What each call does: the comments in Native.kt.
 * Phone-only calls (drawing, peaks, wisdom, the demo, the mic device, HL2 reboot/DHCP/MAC) stay on Native.
 */
interface Engine {
    fun start(
        freq: Long, mode: Int, lnaDb: Double, codec: Boolean,
        sampleRate: Int, pixels: Int, fps: Int, ip: String?, propsDir: String,
    ): String
    fun stop()
    fun setFrequency(hz: Long)
    fun setMode(mode: Int)
    fun setFilter(low: Int, high: Int)
    fun setVolumeDb(db: Double)
    fun setLnaDb(db: Double)
    fun setPhoneAudio(on: Boolean)
    fun setZoom(zoom: Int)
    fun setDisplay(fps: Int, window: Int, detector: Int, fftSize: Int)
    fun setRowDelayMs(ms: Int)
    fun status(out: DoubleArray)
    fun filterPreset(index: Int)       // 0..9 presets, 10 Var1, 11 Var2
    fun band(band: Int)                // same band again = next band-stack entry
    fun bandstack(entry: Int)
    fun vfoOp(op: Int)                 // 0 A>B, 1 B>A, 2 A<>B
    fun rit(on: Boolean, hz: Long)
    fun ctun(on: Boolean)
    fun lock(on: Boolean)
    fun step(hz: Int)
    fun agc(agc: Int)                  // 0 Off, 1 Long, 2 Slow, 3 Medium, 4 Fast
    fun memory(store: Boolean, slot: Int)
    fun save()                         // write deskHPSDR's props file
    fun dspSet(field: Int, value: Double)
    fun dspGet(out: DoubleArray): Int
    fun txSet(field: Int, value: Double)
    fun txGet(out: DoubleArray): Int
    fun psDisp(out: FloatArray): Int
    fun filters(mode: Int): String     // title|low|high
    fun bands(): String                // title|fmin|fmax (index = band number)
    fun bandstackEntries(band: Int): String   // first line current; freq|mode|filter
    fun memories(): String             // freq|mode
    fun hl2Set(field: Int, value: Double)
    fun catSet(field: Int, value: Double)
    fun catGet(out: DoubleArray)
    fun tciSet(field: Int, value: Double)
    fun tciGet(out: DoubleArray)
    fun spotsTake(): String
    fun xvtrSet(slot: Int, title: String, min: Long, max: Long, lo: Long, error: Long, gain: Int, disablePa: Boolean, paCal: Double): Boolean
    fun xvtrGet(): String
    fun ocSet(field: Int, band: Int, value: Int)
    fun ocGet(): String
    fun midiSet(field: Int, value: Double)
    fun midiOpen(slot: Int)
    fun midiGone(slot: Int)
    fun midiBytes(slot: Int, msg: ByteArray, offset: Int, count: Int, nanos: Long)   // when it came (System.nanoTime()'s clock)
    fun midiRefused(): Int
    fun midiAssign(v: IntArray): Boolean
    fun midiDelete(event: Int, channel: Int, note: Int)
    fun midiClear()
    fun midiList(): String             // 19 numbers|name
    fun midiActions(): String          // action|types|transmits|name
    fun midiLearn(on: Boolean)
    fun midiLearned(out: IntArray)
    fun bandRxAnt(band: Int): Int
    fun setBandRxAnt(band: Int, ant: Int)
    fun ritStep(hz: Int)
    fun channels60m(): String
    fun hl2Info(): String              // the radio's IO board, Pico, LPF, gateware
    // the apps (docs/APPS-PLAN.md): FT8's decoder and the shared audio waterfall
    fun ft8On(on: Boolean)
    fun ft8Settings(depth: Int, fmin: Int, fmax: Int, rxHz: Int, mycall: String, hiscall: String, hisgrid: String)
    fun ft8Take(): String              // new decodes, a line each: n \t slot hhmmss \t snr \t dt \t Hz \t text \t ap \t mode (a QSO sent again: without the mode)
    fun ft8Cmd(cmd: String)            // the FT8 transmitter (apps/ft8/ft8_tx.h): its parts between tabs
    fun ft8TxState(): String           // what it does, tabs between (Ft8Tx.State)
    fun radeCmd(cmd: String)           // RADE (apps/rade/rade_mode.h)
    fun radeState(): String
    fun finderOn(on: Boolean)          // the mode finder (apps/finder/finder_app.h)
    fun finderList(): String
    fun ft8Status(): String            // on,slots,last count,last ms,level dB,muted
    fun js8On(on: Boolean)
    fun js8Cmd(cmd: String)            // the JS8 app (apps/js8/js8_app.cpp, command()): words between tabs
    fun js8Take(): String              // its events since the last call, a line each (js8_app.cpp's list)
    fun wsprOn(on: Boolean)
    fun wsprCmd(cmd: String)           // the WSPR app (apps/wspr/wspr_tx.c, droid_wspr_cmd): words between tabs
    fun wsprTake(): String             // its events since the last call, a line each (wspr_app.h's list)
    fun appOn(id: String?, on: Boolean) // the newer apps (apps/common/apps.h): one open at a time; null, false: closes it
    fun appCmd(id: String, cmd: String)
    fun appTake(id: String): String
    fun awfTake(): ByteArray           // new audio waterfall rows: each 8 bytes time (LE double; negative = WSPR's narrow ones) + 512 levels
}

/** Which engine the screens use. Direct (Native) until the Remote page switches it (section 2c). */
object Engines {
    @Volatile var current: Engine = Native
}

/** The engine in use: call this, not Native, for anything that talks to the radio. */
val engine: Engine get() = Engines.current
