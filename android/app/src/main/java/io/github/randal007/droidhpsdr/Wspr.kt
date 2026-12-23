// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import kotlinx.coroutines.flow.MutableStateFlow
import java.io.File
import java.io.IOException
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * WSPR (docs/APPS-PLAN.md): OpenX6100's WSPR app redrawn for the phone. Who hears whom, two minutes at a time: the list and
 * the map of what's heard, a beacon with your call in one slot of every few, WSPRnet, and who heard you. The decoder and
 * the beacon are in the native core (apps/wspr), on the phone in Direct, on the server in Remote; this side has the
 * settings, WSPRnet (WsprNet.kt) and what's on the screen (WsprScreen.kt). Opening WSPR sends nothing: the beacon is off
 * then, whatever it was. Main thread.
 */
internal object Wspr {
    enum class View(val label: String) { LIST("List"), MAP("Map"), SPLIT("Split") }

    /** What's kept on the phone. every: the beacon sends in one slot of this many, once it's on; report: the dBm it says it
     *  has, -1 = the radio's own; upload: what's heard goes to WSPRnet. */
    data class Opts(val hz: Int = 1500, val mw: Int = 200, val report: Int = -1, val every: Int = 5, val upload: Boolean = false, val miles: Boolean = false)
    val EVERY = listOf(10 to "1 in 10", 5 to "1 in 5", 3 to "1 in 3", 2 to "1 in 2", 1 to "every one")

    /** The beacon, as the core has it. period: 0 = off; slot: the one it sends in next, or now. */
    data class Beacon(val period: Int = 0, val sending: Boolean = false, val slot: Long = 0, val mw: Double = 0.0, val dbm: Int = 0, val why: Int = 0, val stops: Int = 0, val text: String = "")

    val opts = MutableStateFlow(Opts())
    val view = MutableStateFlow(View.LIST)
    val beacon = MutableStateFlow(Beacon())
    val note = MutableStateFlow("" to 0L)
    /** What was heard, the newest first; and the slots that have ended. */
    val spots = ArrayList<WsprSpot>()
    val slots = ArrayList<WsprSlot>()
    /** Goes up when they changed: what the screen follows. */
    val version = mutableIntStateOf(0)
    val map = WorldMapState()
    var muted by mutableStateOf(false)
        private set
    /** Seconds of this slot that weren't heard. */
    var missed by mutableStateOf(0)
        private set
    /** The clock seems this far off, s. */
    var clock by mutableStateOf<Double?>(null)
        private set
    data class Net(val state: WsprNet.State = WsprNet.State.OK, val sent: Int = 0, val waiting: Int = 0)
    var net by mutableStateOf(Net())
        private set
    /** Who heard you in the last hour, on this band. null: not asked yet. */
    var hearers by mutableStateOf<List<HeardYou>?>(null)
        private set
    var hearersFailed by mutableStateOf(false)
        private set

    private const val LIST = 1000
    private const val VERSION = "droidHPSDR"
    private var prefs: SharedPreferences? = null
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private var station: List<Any> = emptyList()           // the beacon's settings, as last sent
    private var first = true                               // the core's first word since it was switched on
    private var isOpen = false
    private var asked = "" to 0L                           // wspr.live: for whom and which band, and when
    private var files: File? = null
    private val disk = Executors.newSingleThreadExecutor { Thread(it, "wspr-file").apply { isDaemon = true } }
    private val web = WsprNet({ Spots.connector(it, 80)() }, { s, n, w -> main.post { net = Net(s, n, w) } }, { c, mhz, l ->
        main.post { if (asked.first == "$c|$mhz") { hearersFailed = l == null; if (l != null) hearers = l } } })

    fun me() = Spots.call.value.trim().uppercase()
    fun grid() = Station.grid.value.trim()

    fun init(ctx: Context) {
        val p = ctx.getSharedPreferences("wspr", Context.MODE_PRIVATE)
        prefs = p
        files = File(ctx.filesDir, "wspr")
        val d = Opts()
        opts.value = tidy(Opts(p.getInt("hz", d.hz), p.getInt("mw", d.mw), p.getInt("report", d.report), p.getInt("every", d.every), p.getBoolean("upload", d.upload), p.getBoolean("miles", d.miles)))
        view.value = View.entries.firstOrNull { it.name == p.getString("view", null) } ?: View.LIST
    }

    private fun tidy(o: Opts) = o.copy(hz = (o.hz / 5.0).roundToInt().times(5).coerceIn(1405, 1595), mw = o.mw.takeIf { it in WsprText.POWERS } ?: 200,
        report = o.report.takeIf { it in WsprText.REPORTS } ?: -1, every = o.every.takeIf { e -> EVERY.any { it.first == e } } ?: 5)

    fun set(o: Opts) {
        val v = tidy(o)
        val was = opts.value
        if (v == was) return
        opts.value = v
        prefs?.edit()?.putInt("hz", v.hz)?.putInt("mw", v.mw)?.putInt("report", v.report)?.putInt("every", v.every)?.putBoolean("upload", v.upload)?.putBoolean("miles", v.miles)?.apply()
        if (was.upload && !v.upload) { web.drop(); net = Net(sent = net.sent) }
        if (isOpen) mine()
        if (beacon.value.period > 0 && v.every != was.every) cmd("tx", v.every)
    }
    fun setView(v: View) { view.value = v; prefs?.edit()?.putString("view", v.name)?.apply() }

    private fun cmd(vararg p: Any) = engine.wsprCmd(p.joinToString("\t"))
    fun say(t: String) { note.value = t to System.currentTimeMillis() }

    fun open() {
        if (isOpen) return
        isOpen = true
        start()
        AppRadio.open(AppRadio.NARROW, 300) { WsprText.BANDS.map { it.hz } }
    }

    private fun start() {
        station = emptyList()
        first = true
        beacon.value = Beacon()
        engine.wsprOn(true)
        mine()
    }

    /** What the beacon sends, when it's new. */
    private fun mine() {
        val o = opts.value
        val v = listOf<Any>(me(), grid().take(4).uppercase(), o.hz, o.mw, o.report)
        if (v == station) return
        station = v
        cmd("set", *v.toTypedArray())
    }

    fun close() {
        if (!isOpen) return
        isOpen = false
        engine.wsprOn(false)                      // ends what's being sent, and the beacon
        beacon.value = Beacon()
        AppTx.ask = null
        AppRadio.close()
    }

    /** Remote connected or gone (any thread): what was heard stays, the beacon is off. */
    fun engineChanged() {
        if (engine !== Native) Native.wsprOn(false)
        main.post { AppTx.ask = null; if (isOpen) start() }
    }

    fun clear() {
        spots.clear(); slots.clear()
        map.picked = null
        clock = null
        version.intValue++
    }

    /** What the core has to say (5 times a second while open). */
    fun poll() {
        AppRadio.setUp()
        mine()
        var new = false
        for (line in engine.wsprTake().split('\n')) if (line.isNotEmpty()) {
            val f = line.split('\t')
            when (f[0]) {
                "s" -> WsprText.line(f)?.let { spots.add(0, it); new = true }
                "e" -> WsprText.end(f)?.let { ended(it); new = true }
                "r" -> { muted = f.getOrNull(1) == "1"; missed = f.getOrNull(2)?.toIntOrNull() ?: 0 }
                "t" -> tx(f)
            }
        }
        if (new) version.intValue++
        lookUp()
    }

    private fun tx(f: List<String>) {
        fun n(i: Int) = f.getOrNull(i)?.toIntOrNull() ?: 0
        val was = beacon.value
        val b = Beacon(n(1), n(2) == 1, f.getOrNull(3)?.toLongOrNull() ?: 0, f.getOrNull(4)?.toDoubleOrNull() ?: 0.0, n(5), n(6), n(7), f.getOrElse(8) { "" })
        beacon.value = b
        if (!first && b.stops != was.stops) say("Beacon off. " + (if (b.why == 26) "WSPR can only send a plain callsign and a grid" else AppTx.why(b.why, opts.value.hz, "WSPR")))
        first = false
    }

    private fun ended(e: WsprSlot) {
        slots.add(0, e)
        while (slots.size > 300) slots.removeAt(slots.size - 1)
        while (spots.size > LIST) spots.removeAt(spots.size - 1)
        val l = spots.filter { it.slot == e.slot && it.dial == e.dial }
        if (e.heard && l.isNotEmpty()) clock = WsprText.clockOff(l.map { it.dt })
        if (Radio.playback.value) return              // the demo's recording: not the band now
        if (l.isNotEmpty()) keep(l)
        val o = opts.value
        if (!o.upload) return
        val me = me()
        if (l.isNotEmpty()) l.forEach { s -> WsprText.report(s, me, grid(), VERSION)?.let(web::add) }
        // nothing heard: say we're listening, as WSJT-X does; not behind what still waits, it'd be out of date
        else if (e.heard && web.waiting() == 0) WsprText.listening(e.dial, o.hz, beacon.value.period.let { if (it > 0) 100 / it else 0 }, beacon.value.dbm, me, grid(), VERSION)?.let(web::add)
        web.send()
    }

    /** wspr_spots.txt, as wsprd keeps one. */
    val file get() = files?.let { File(it, "wspr_spots.txt") }
    private fun keep(l: List<WsprSpot>) {
        val f = file ?: return
        val t = l.sortedBy { it.hz }.joinToString("") { WsprText.fileLine(it) }
        disk.execute {
            try {
                f.parentFile?.mkdirs()
                if (f.length() > 2_000_000) f.renameTo(File(f.path + ".old"))
                f.appendText(t)
            } catch (e: IOException) { Log.e("droidHPSDR", "wspr_spots.txt: $e") }
        }
    }

    /** Who heard you: asked for every 5 minutes, and on another band at once. */
    private fun lookUp() {
        val me = me()
        val mhz = WsprText.mhz(Radio.freq.value)
        val key = "$me|$mhz"
        if (!Ft8Heard.on.value || !WsprText.callOk(me) || WsprText.bandName(Radio.freq.value).isEmpty()) { if (asked.first.isNotEmpty()) { asked = "" to 0L; hearers = null; hearersFailed = false }; return }
        val now = SystemClock.elapsedRealtime()
        if (key != asked.first) { hearers = null; hearersFailed = false } else if (now - asked.second < 5 * 60_000) return
        asked = key to now
        web.heard(me, mhz)
    }

    fun start(on: Boolean) {
        if (!on) { AppTx.ask = null; cmd("tx", 0); return }
        val w = WsprText.wrong(me(), grid())
        if (w.isNotEmpty()) { say(w); return }
        AppTx.ready(::say, "The beacon: ${WsprText.mw(beacon.value.mw)}") { mine(); cmd("tx", opts.value.every) }
    }

    fun tune(hz: Long) = Radio.tune(hz.toDouble(), exact = true)
    fun far(km: Double) = if (opts.value.miles) km(km * 0.621371).replace("km", "mi") else km(km)

    /** Off WSPR's own frequency, Hz; 0 = right on one. */
    fun off(freq: Long) = WsprText.BANDS.minOf { abs(it.hz - freq) }
}

internal val WsprC = Color(0xFF31C7D9)
