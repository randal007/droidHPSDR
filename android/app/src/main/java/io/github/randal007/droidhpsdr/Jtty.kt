// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.flow.MutableStateFlow
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * JTTY (docs/APPS-PLAN.md), OpenX6100's app redrawn for the phone: whole messages from many stations at once, for contests. The modem is
 * in the native core (apps/jtty, its commands and lines in jtty_app.h), on the phone in Direct, on the server in Remote; who's
 * who, the keys and numbers are JttyText.kt's, the log is the one for all apps. Opening it sends nothing. Main thread.
 */
internal object Jtty {
    val qso = JttyQso()
    /** Something changed: the screen follows. */
    val version = mutableIntStateOf(0)
    val note = MutableStateFlow("" to 0L)
    val small = MutableStateFlow(false)
    /** 0 no, 1 asked for, 2 on the air. */
    var tx by mutableIntStateOf(0)
        private set
    var muted by mutableStateOf(false)
        private set
    private var prefs: SharedPreferences? = null
    private var isOpen = false
    private var count = 0
    private var watts = 0.0                        // the most it gave in the last over
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    fun init(ctx: Context) {
        val p = ctx.getSharedPreferences("jtty", Context.MODE_PRIVATE)
        prefs = p
        qso.setSerial(p.getInt("serial", 1))
        qso.hz = p.getInt("hz", 1500)
        small.value = p.getBoolean("small", false)
        qso.onLog = ::log
        qso.onLost = { say("$it isn't logged: that didn't go out (QSO → Log it)") }
    }
    private fun save() { prefs?.edit()?.putInt("serial", qso.serial)?.putInt("hz", qso.hz)?.apply() }
    fun setSmall(v: Boolean) { small.value = v; prefs?.edit()?.putBoolean("small", v)?.apply() }

    fun say(t: String) { note.value = t to System.currentTimeMillis() }
    private fun changed() { version.intValue++ }

    fun open() {
        if (isOpen) return
        isOpen = true
        qso.me = Spots.call.value.trim().uppercase()
        begin()
        // back to where you were on that band. No few kHz of leeway instead: FT8 is that close to it on 80 and 160 m
        AppRadio.open(near = 20, own = "jtty") { JttyText.BANDS.map { (_, f) -> if (Adif.band(f) == Adif.band(qso.dial)) qso.dial else f } }
    }
    private fun begin() { tx = 0; dial = 0L; engine.appOn(ID, true) }
    fun close() {
        if (!isOpen) return
        isOpen = false
        engine.appOn(ID, false)
        qso.lost()
        qso.deaf()
        tx = 0
        AppTx.ask = null
        save()
        AppRadio.close()
    }
    /** Remote connected or gone (any thread). */
    fun engineChanged() {
        if (engine !== Native) Native.appOn(null, false)
        main.post { if (isOpen) { AppTx.ask = null; qso.lost(); qso.deaf(); changed(); begin() } }
    }

    private var dial = 0L                          // the last the core was told; qso.dial: the one its messages are from
    /** Several times a second while it's open. */
    fun poll() {
        AppRadio.setUp()
        qso.me = Spots.call.value.trim().uppercase()
        if (tx == 2) watts = maxOf(watts, Tx.v.value[Tx.FWD])
        val f = Radio.freq.value
        if (AppRadio.live() && abs(f - dial) > 5) { dial = f; engine.appCmd(ID, "forget\t$f") }      // its answer moves the list: older messages still come before that
        for (l in engine.appTake(ID).split('\n')) if (l.isNotEmpty()) line(l.split('\t'))
    }

    private fun line(f: List<String>) {
        fun s(i: Int) = f.getOrElse(i) { "" }
        fun n(i: Int) = s(i).toDoubleOrNull() ?: 0.0
        when (f[0]) {
            "m" -> {
                val r = JttyRow(s(1), n(2).toLong(), n(3).roundToInt(), n(4).roundToInt(), s(8).trim(), done = s(7) == "1", gap = s(6) == "1")
                if (r.text.isNotEmpty()) qso.heard(r)
            }
            "f" -> f.getOrNull(1)?.toLongOrNull()?.let { qso.at(it); save() }
            "t" -> {
                qso.state(s(1), s(2).firstOrNull() ?: 'n', n(4).toInt(), n(5).toInt(), s(6))
                when (s(2)) { "f" -> say("Not sent: too many are waiting already"); "c" -> say("Not sent: a callsign that doesn't fit JTTY's keys"); "e" -> say("Nothing to send") }
                save()
            }
            "e" -> n(1).toInt().let { why ->
                if (why != 20) { say(if (why == 32) "Not sent: something else is transmitting" else AppTx.why(why, qso.hz, "JTTY")); qso.lost() }
            }
            "s" -> { tx = n(1).toInt(); muted = s(2) == "1"; if (tx != 0) qso.deaf() else watts = 0.0 }
        }
        changed()
    }

    // ---- what you do

    fun pick(r: JttyRow) { if (qso.sel == r.id) qso.pick(null) else qso.pick(r); changed() }
    /** A callsign tapped in a message. */
    fun pick(r: JttyRow, call: String) { qso.pick(r, call); changed() }
    /** Where you send: on the waterfall, or the slider. */
    fun place(hz: Int) {
        qso.hz = hz.coerceIn(200, 2690)
        if (qso.hz !in JttyText.LOW..JttyText.HIGH) say("Outside ${JttyText.LOW} to ${JttyText.HIGH} Hz: WSJT-X stations read you only when they click there")
        save(); changed()
    }
    fun setSerial(n: Int) { qso.setSerial(n); save(); changed() }
    fun work(c: String) { qso.work(c); changed() }
    fun setGot(t: String) { qso.setGot(t); changed() }
    fun clear() { qso.clear(); changed() }
    fun new() { qso.pick(null); changed() }
    fun tune(hz: Long) { if (tx != 0) say("Stop sending first") else Radio.tune(hz.toDouble(), exact = true) }
    /** Reply: onto their frequency, and their call to start with. */
    fun reply(): String { qso.onto(); save(); changed(); return if (qso.call.isEmpty()) "" else qso.call + " " }

    private fun go(plan: () -> JttyQso.Plan, cmd: (String, JttyQso.Plan) -> String, sent: () -> Unit = {}) {
        plan().let { if (it.text.isEmpty()) { say(it.no); return } }
        AppTx.ready(::say) {
            if (abs(Radio.freq.value - qso.dial) > 5) { say("Just tuned: once more"); return@ready }       // the frequencies in the list are the old dial's still
            val p = plan()                         // Transmit may have been asked about meanwhile
            if (!isOpen || p.text.isEmpty()) return@ready
            val tag = "${System.currentTimeMillis().toString(36)}-${count++}"
            engine.appCmd(ID, cmd(tag, p))
            qso.sending(tag, p)
            save(); changed()
            sent()
        }
    }
    fun send(key: Int) = go({ qso.plan(key) }, { tag, p -> "key\t$tag\t$key\t${p.hz}\t${qso.me}\t${p.call}\t${p.nr}" })
    /** sent: once it has really gone to the modem. */
    fun send(text: String, sent: () -> Unit) = go({
        val t = JttyText.expand(text, qso.me, qso.call, qso.serial).uppercase().replace(Regex("\\s+"), " ").trim()
        JttyQso.Plan(0, qso.call, qso.serial, qso.hz, t.take(JttyText.MAX).trim(), "Nothing to send")
    }, { tag, p -> "send\t$tag\t${p.hz}\t${p.text}" }, sent)
    fun stop() = engine.appCmd(ID, "stop")

    // ---- the log
    private var seen = -1
    private var worked: Map<String, Long> = emptyMap()
    /** Worked before in JTTY on this band, in the last three days (longer than any contest): a contest wants them once. */
    fun dupe(call: String): Boolean {
        val v = Ft8Log.version.intValue
        if (v != seen) { seen = v; worked = Ft8Log.list().filter { it.mode == "JTTY" }.groupBy { "${it.call}|${it.band}" }.mapValues { (_, l) -> l.maxOf { it.began } } }
        return call.isNotEmpty() && (worked["$call|${Adif.band(Radio.freq.value)}"] ?: 0) > System.currentTimeMillis() / 1000 - 72 * 3600
    }
    private fun log(e: JttyQso.Entry) {
        val now = System.currentTimeMillis() / 1000
        val began = e.began.coerceIn(now - 86_400, now)
        val nr = e.got.toIntOrNull()
        fun extra(n: String, v: String) = if (v.isEmpty()) "" else "<$n:${v.length}>$v "
        val old = Ft8Log.list().firstOrNull { it.call == e.call && it.began == began && it.band == Adif.band(e.hz) && it.mode == "JTTY" }
        val q = if (old != null) old.copy(stx = e.nr, srx = nr?.toString() ?: "", extra = extra("SRX_STRING", if (nr == null) e.got else "") + old.extra.replace(Regex("<SRX_STRING:\\d+>[^<]*"), ""))
        else Qso(e.call, "", "599", "599", began, now, e.hz, Adif.band(e.hz), "JTTY", qso.me, Station.grid.value,
            stx = e.nr, srx = nr?.toString() ?: "", extra = extra("SRX_STRING", if (nr == null) e.got else "") + extra("TX_PWR", if (watts >= 0.05) "%.1f".format(Locale.US, watts) else ""))
        if (!Ft8Log.add(q)) Ft8Log.again(q)
        say("Logged ${e.call}  ${if (e.nr > 0) JttyText.number(e.nr) else "-"} / ${e.got.ifEmpty { "-" }}")
    }
    /** After the field that was being typed in has given what's in it (it does when it loses the focus). */
    fun logSoon() { main.post { if (isOpen) logNow() } }
    private fun logNow() { if (!qso.logNow()) say("No station to log yet"); save(); changed() }

    private const val ID = "jtty"
}
