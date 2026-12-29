// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import kotlinx.coroutines.flow.MutableStateFlow
import java.io.File
import kotlin.math.abs

/**
 * JS8 (docs/APPS-PLAN.md): OpenX6100's JS8 app (VE7NHW's, src/dialog_js8.c) redrawn for the phone as a chat, picture A6.
 * The modem, the messages, the stations, AUTO, heartbeats, the inbox and the transmitter are in the native core
 * (apps/js8), on the phone in Direct, on the server in Remote; this side has what you picked, the settings, the alerts
 * and what's on the screen (Js8Screen.kt, Js8Boxes.kt, Js8Map.kt). Opening JS8 sends nothing, and AUTO, heartbeats and
 * auto CQ are off then, whatever they were. Main thread.
 */
internal object Js8 {
    class Freq(val name: String, val hz: Long)
    /** JS8Call's frequencies, and GhostNet's (s2underground/GhostNet 1.5). */
    val FREQS = listOf(Freq("160 m", 1_842_000), Freq("80 m", 3_578_000), Freq("40 m", 7_078_000), Freq("30 m", 10_130_000), Freq("20 m", 14_078_000),
        Freq("17 m", 18_104_000), Freq("15 m", 21_078_000), Freq("12 m", 24_922_000), Freq("10 m", 28_078_000), Freq("6 m", 50_318_000), Freq("CB", 27_245_000))
    val GHOSTNET = listOf(Freq("80 m", 3_575_000), Freq("40 m", 7_107_000), Freq("20 m", 14_107_000))
    val KEEP = listOf(15 to "15 min", 30 to "30 min", 60 to "1 hour", 120 to "2 hours", 360 to "6 hours", 0 to "always")
    val MSG_KEEP = listOf(0 to "all", 15 to "15 min", 30 to "30 min", 60 to "1 hour", 120 to "2 hours")
    const val BEEP = 1; const val TO_ME = 2; const val INBOX = 4; const val CQS = 8; const val NEW = 16

    enum class View(val label: String) { CHAT("Chat"), MAP("Map"), SPLIT("Split") }
    enum class Sort(val label: String) { TIME("Newest"), HEARD_ME("Hears me"), SNR("Strongest"), DISTANCE("Farthest"), QSO("Talked to") }

    /** What's kept on the phone. hold: your frequency stays when you pick a station. msgKeep: minutes, 0 = all. */
    data class Opts(
        val speed: Int = 0, val hz: Int = 1500, val hold: Boolean = false, val allSpeeds: Boolean = true, val ultra: Boolean = false, val marks: Boolean = false,
        val timeAuto: Boolean = true, val hbMin: Int = 30, val cqMin: Int = 1, val relay: Boolean = true, val keep: Int = 60, val msgKeep: Int = 0, val miles: Boolean = false,
        val info: String = "", val status: String = STATUS, val groups: String = "", val alerts: Int = BEEP or TO_ME or INBOX, val words: String = "",
        val askLog: Boolean = true, val pota: String = "", val sota: String = "", val at: Int = 0, val op: String = "",
        val spotMode: String = "DATA", val spotNote: String = "", val spotHz: Long = 0, val spotTyped: Boolean = false,
    )
    const val STATUS = "IDLE <MYIDLE> VERSION <MYVERSION>"

    val opts = MutableStateFlow(Opts())
    val view = MutableStateFlow(View.CHAT)
    val sort = MutableStateFlow(Sort.TIME)
    val show = MutableStateFlow(Js8Text.Show.ALL)
    val saved = MutableStateFlow(listOf("TNX 73 GL"))
    /** The chat that's open: a station, a group, "" = everything. */
    val chat = MutableStateFlow("")
    val book = Js8Book()
    /** Goes up when the book changed: what the screen follows. */
    val version = mutableIntStateOf(0)
    val drafts = mutableStateMapOf<String, TextFieldValue>()
    val seenAt = mutableStateMapOf<String, Long>()          // a chat was last looked at, JS8's clock
    val note = MutableStateFlow("" to 0L)
    /** What a typed message will be: frames, seconds, how others see it (or what's wrong). */
    data class Preview(val seq: Int = 0, val ok: Boolean = false, val frames: Int = 0, val seconds: Double = 0.0, val text: String = "")
    var preview by mutableStateOf(Preview())
    /** A QSO ended: log it? */
    var logAsk by mutableStateOf<String?>(null)
    var logData by mutableStateOf<Js8LogData?>(null)
    /** Calls to you, for the map: when (this phone's clock). */
    val called = HashMap<String, Long>()
    var historyCount by mutableStateOf<Int?>(null)
    /** The history's stations in the list too. */
    var ever by mutableStateOf(false)
        private set
    @Volatile var isOpen = false
        private set
    private var prefs: SharedPreferences? = null
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private var station: List<String> = emptyList()         // your call and grid, as last sent
    private val alerted = HashSet<Int>()
    private var seq = 0
    private class AprsSent(val id: String, val to: String, val dest: String) { var answered = false }
    private val aprsSent = ArrayDeque<AprsSent>()
    private var aprsId = 0

    fun me() = Spots.call.value.trim().uppercase()
    /** Your grid in capitals, as JS8 sends it. */
    fun grid() = Station.grid.value.trim().uppercase()
    fun now() = System.currentTimeMillis() + book.clock
    fun band() = Adif.band(Radio.freq.value)

    fun init(ctx: Context) {
        val p = ctx.getSharedPreferences("js8", Context.MODE_PRIVATE)
        prefs = p
        Native.js8Dir(File(ctx.filesDir, "js8").path)
        val d = Opts()
        opts.value = Opts(
            p.getInt("speed", d.speed).coerceIn(0, 4), p.getInt("hz", d.hz), p.getBoolean("hold", d.hold), p.getBoolean("allSpeeds", d.allSpeeds), p.getBoolean("ultra", d.ultra),
            p.getBoolean("marks", d.marks), p.getBoolean("timeAuto", d.timeAuto), p.getInt("hbMin", d.hbMin), p.getInt("cqMin", d.cqMin), p.getBoolean("relay", d.relay),
            p.getInt("keep", d.keep), p.getInt("msgKeep", d.msgKeep), p.getBoolean("miles", d.miles), p.getString("info", d.info)!!, p.getString("status", d.status)!!,
            p.getString("groups", d.groups)!!, p.getInt("alerts", d.alerts), p.getString("words", d.words)!!, p.getBoolean("askLog", d.askLog),
            p.getString("pota", d.pota)!!, p.getString("sota", d.sota)!!, p.getInt("at", d.at), p.getString("op", d.op)!!,
            p.getString("spotMode", d.spotMode)!!, p.getString("spotNote", d.spotNote)!!, p.getLong("spotHz", d.spotHz), p.getBoolean("spotTyped", d.spotTyped))
        p.getLong("custom", 0).let { if (it > 0) { OwnFreqs.add("js8", it); p.edit().remove("custom").apply() } }      // it had one of its own before
        view.value = View.entries.firstOrNull { it.name == p.getString("view", null) } ?: View.CHAT
        show.value = Js8Text.Show.entries.firstOrNull { it.name == p.getString("show", null) } ?: Js8Text.Show.ALL
        sort.value = Sort.entries.firstOrNull { it.name == p.getString("sort", null) } ?: Sort.TIME
        p.getString("saved", null)?.let { saved.value = it.split('\n').filter(String::isNotBlank) }
    }

    /** The settings as they were kept, and to the core the ones that changed. */
    fun set(o: Opts) {
        val was = opts.value
        val top = 3000 - Js8Text.SPEEDS[o.speed].width
        val v = o.copy(hz = o.hz.coerceIn(500, top), hbMin = o.hbMin.coerceIn(5, 30), cqMin = o.cqMin.coerceIn(1, 30))
        if (v == was) return
        if (v.speed != was.speed && book.sending.state != 0) { say("Not while sending: Stop first"); return }
        opts.value = v
        prefs?.edit()?.apply {
            putInt("speed", v.speed); putInt("hz", v.hz); putBoolean("hold", v.hold); putBoolean("allSpeeds", v.allSpeeds); putBoolean("ultra", v.ultra); putBoolean("marks", v.marks)
            putBoolean("timeAuto", v.timeAuto); putInt("hbMin", v.hbMin); putInt("cqMin", v.cqMin); putBoolean("relay", v.relay); putInt("keep", v.keep); putInt("msgKeep", v.msgKeep)
            putBoolean("miles", v.miles); putString("info", v.info); putString("status", v.status); putString("groups", v.groups); putInt("alerts", v.alerts); putString("words", v.words)
            putBoolean("askLog", v.askLog); putString("pota", v.pota); putString("sota", v.sota); putInt("at", v.at); putString("op", v.op)
            putString("spotMode", v.spotMode); putString("spotNote", v.spotNote); putLong("spotHz", v.spotHz); putBoolean("spotTyped", v.spotTyped)
        }?.apply()
        if (isOpen) { val a = core(was).toMap(); core(v).forEach { (k, x) -> if (a[k] != x) cmd("set", k, x) } }
    }

    private fun core(o: Opts) = listOf<Pair<String, Any>>(
        "info" to o.info, "status" to o.status, "version" to "DROIDHPSDR", "groups" to o.groups, "relay" to b(o.relay), "speed" to o.speed, "offset" to o.hz,
        "allspeeds" to b(o.allSpeeds), "ultra" to b(o.ultra), "marks" to b(o.marks), "timeauto" to b(o.timeAuto), "hbmin" to o.hbMin, "cqmin" to o.cqMin, "keep" to o.keep)
    private fun b(v: Boolean) = if (v) 1 else 0

    fun setView(v: View) { view.value = v; prefs?.edit()?.putString("view", v.name)?.apply() }
    fun setShow(v: Js8Text.Show) { show.value = v; prefs?.edit()?.putString("show", v.name)?.apply() }
    fun setSort(v: Sort) { sort.value = v; prefs?.edit()?.putString("sort", v.name)?.apply() }
    fun setSaved(l: List<String>) { saved.value = l.filter(String::isNotBlank).take(10); prefs?.edit()?.putString("saved", saved.value.joinToString("\n"))?.apply() }
    fun showEver(v: Boolean) { ever = v; cmd("ever", b(v)) }

    fun cmd(vararg p: Any) = engine.js8Cmd(p.joinToString("\t") { "$it".replace('\t', ' ').replace('\n', ' ') })
    fun say(t: String) { note.value = t to System.currentTimeMillis() }

    fun open() {
        if (isOpen) return
        isOpen = true
        start()
        // your own one is gone to only on a band where JS8 has none (60 m, 2 m)
        AppRadio.open(also = { GHOSTNET.map { it.hz } }, own = "js8") { FREQS.map { it.hz } }
    }

    private fun start() {
        station = emptyList()
        mine()
        core(opts.value).forEach { (k, v) -> cmd("set", k, v) }
        engine.js8On(true)
        cmd("ever", b(ever))
        cmd("select", chat.value.takeIf { !it.startsWith("@") } ?: "")
        cmd("snap")
    }

    /** My station (Apps → My station), when it's new. */
    private fun mine() {
        val v = listOf(me(), grid())
        if (v == station) return
        station = v
        cmd("set", "call", v[0])
        cmd("set", "grid", v[1])
    }

    fun close() {
        if (!isOpen) return
        isOpen = false
        forget()
        cmd("typing", 0)
        engine.js8On(false)                       // ends what's being sent, and AUTO, heartbeats, auto CQ
        AppTx.ask = null
        logAsk = null
        Ft8Heard.sync(false, 0, "")
        AppRadio.close()
    }

    /** Remote connected or gone (any thread): the other engine has its own messages. */
    fun engineChanged() {
        if (engine !== Native) Native.js8On(false)
        main.post {
            AppTx.ask = null
            forget()
            book.clear()
            alerted.clear()
            called.clear()
            mailSeen.clear()
            version.intValue++
            if (isOpen) start()
        }
    }

    /** What the core has to say (5 times a second while open). */
    fun poll() {
        AppRadio.setUp()
        mine()
        val t = engine.js8Take()
        val wall = System.currentTimeMillis()
        if (t.isNotEmpty()) {
            for (line in t.split('\n')) if (line.isNotEmpty()) {
                val f = line.split('\t')
                if (book.take(f, wall)) { if (f[0] == "m") heard(f[1].toIntOrNull() ?: 0) else if (f[0] == "b") mail(f) } else news(f)
            }
            version.intValue++
        }
        chat.value.let { c -> if (c.isNotEmpty()) (seenAt[c] ?: 0L).let { if (now() - it > 1500) seenAt[c] = now() } }
        Ft8Heard.sync(isOpen, band(), me(), "JS8")
    }

    // what was typed and is on its way: by its number, whose chat and the text, until the core says how it went
    private val onAir = HashMap<Int, Pair<String, String>>()
    private var sends = 0
    /** It didn't go out: it's still yours to send. */
    private fun giveBack(m: Pair<String, String>) { if (drafts[m.first]?.text.isNullOrEmpty()) drafts[m.first] = TextFieldValue(m.second, TextRange(m.second.length)) }
    /** Nobody will say any more how it went: back in the box if it was still waiting. */
    private fun forget() {
        if (book.sending.state != 2) onAir.values.forEach(::giveBack)
        onAir.clear()
    }

    private fun news(f: List<String>) {
        fun s(i: Int) = f.getOrElse(i) { "" }
        when (f[0]) {
            "n" -> say(s(1))
            "x" -> {
                say(AppTx.why(s(1).toIntOrNull() ?: 0, opts.value.hz, "JS8"))
            }
            "y" -> onAir.remove(s(1).toIntOrNull())?.let { if (s(2) == "0") giveBack(it) }
            "p" -> if (s(1).toIntOrNull() == seq) preview = Preview(seq, s(2) == "1", s(3).toIntOrNull() ?: 0, s(4).toDoubleOrNull() ?: 0.0, s(5))
            "v" -> insert(s(2))
            "w" -> beep(3, always = true)              // whatever the alerts say (dialog_js8.c)
            "q" -> if (opts.value.askLog && s(1).isNotEmpty()) logAsk = s(1)
            "l" -> logData = Js8LogData(s(1), s(2), s(3).toLongOrNull() ?: now(), s(4).replace(".", ""), s(5).replace(".", ""), s(6).replace(".", ""), s(7) == "1")
            "hn" -> historyCount = s(1).toIntOrNull()
            "ar" -> receipt(s(1), s(2) == "1", s(3))
        }
    }

    // ---- alerts (dialog_js8.c, alert_check): once a message is whole
    private fun heard(id: Int) {
        val r = book.rows[id] ?: return
        if (r.partial || r.tx || r.id in alerted) return
        alerted.add(r.id)
        val ack = " HEARTBEAT SNR" in r.text
        if (r.toMe && !ack && now() - r.ms < 30_000) called[r.from] = SystemClock.elapsedRealtime()
        if (book.snapping || r.low) return
        val o = opts.value
        val w = Js8Text.alert(r.text, r.from, o.words)
        when {
            w.isNotEmpty() -> { say("Alert $w: ${r.text}"); beep(2) }
            o.alerts and TO_ME != 0 && r.toMe && !ack -> beep(1)
            o.alerts and CQS != 0 && r.cq -> beep(1)
            o.alerts and NEW != 0 && r.isNew && r.from.isNotEmpty() && !Ft8Log.isWorked(r.from) -> { say("New station: ${r.from}"); beep(1) }
        }
    }

    private val mailSeen = HashSet<Int>()
    private fun mail(f: List<String>) {
        val m = book.mail[f[1].toIntOrNull() ?: return] ?: return
        if (!mailSeen.add(m.id) || m.read || book.snapping) return
        say("Inbox: a message from ${m.from}")
        if (opts.value.alerts and INBOX != 0) beep(2)
    }

    private var beeped = 0L
    fun beep(n: Int, always: Boolean = false) {
        val t = SystemClock.elapsedRealtime()
        if (!always && (opts.value.alerts and BEEP == 0 || t - beeped < 3000 || book.sending.state == 2 || Tx.v.value[Tx.ON_AIR] != 0.0)) return   // not into an open mic
        beeped = t
        Native.phoneBeep(n)
    }

    // ---- the chats
    /** Opens a chat. Their frequency becomes yours, unless it's held (as desktop JS8Call). hz: the message tapped, 0 = none. */
    fun pick(c: String, hz: Int = 0) {
        chat.value = c
        seenAt[c] = now()
        val st = book.stations[c]
        cmd("select", if (c.startsWith("@")) "" else c)
        val f = if (hz > 0) hz else st?.hz ?: 0
        if (c.isNotEmpty() && !c.startsWith("@") && f > 0 && !opts.value.hold && book.sending.state == 0) set(opts.value.copy(hz = f))
        Js8Stations.map.picked = c.takeIf { it.isNotEmpty() && !it.startsWith("@") }
    }

    /** New messages in a chat since it was looked at: to you, and yours only. */
    fun unread(c: String) = (seenAt[c] ?: 0L).let { t -> book.rows.values.count { !it.tx && !it.info && it.from == c && it.toMe && !it.hb && !it.snrReport && it.ms > t } }

    fun draft(c: String = chat.value) = drafts[c] ?: TextFieldValue("")
    /** Into the box, the cursor at the end (or after [head]). */
    fun write(text: String, head: Int = text.length, c: String = chat.value) { drafts[c] = TextFieldValue(text, TextRange(head)) }
    private fun insert(t: String) {
        val d = draft()
        val a = d.text.take(d.selection.min)
        val gap = if (a.isNotEmpty() && !a.endsWith(' ')) " " else ""
        drafts[chat.value] = TextFieldValue(a + gap + t + d.text.drop(d.selection.max), TextRange((a + gap + t).length))
    }
    /** A saved message into the box, its macros filled in (they come back as "v"). */
    fun macro(t: String) = cmd("macro", 0, t)

    fun ask(text: String) {
        seq++
        if (text.isBlank()) { preview = Preview(seq); return }
        cmd("preview", seq, Js8Text.air(chat.value, text))
    }

    private fun ready(go: () -> Unit) = AppTx.ready(::say, go = go)

    /** Sends what's typed. False: it isn't right yet, and why is on the screen. */
    fun send() {
        val c = chat.value
        val t = draft(c).text.trim()
        if (t.isEmpty()) return
        go(Js8Text.air(c, t)) { id -> onAir[id] = c to t; drafts.remove(c) }
    }

    /** Sends a text as it is; done: once it's on its way to the core. */
    fun go(text: String, done: (Int) -> Unit = {}) {
        val p = Aprs.prepare(text) { aprsId = if (aprsId == 0) (System.currentTimeMillis() / 1000 % 90).toInt() + 1 else aprsId % 99 + 1; aprsId }
        if (p.error.isNotEmpty()) { say(p.error); return }
        ready {
            if (p.id.isNotEmpty()) { aprsSent.addLast(AprsSent(p.id, p.to, p.dest)); if (aprsSent.size > 16) aprsSent.removeFirst() }
            if (p.pota.isNotEmpty()) set(opts.value.copy(pota = p.pota))
            if (p.sota.isNotEmpty()) set(opts.value.copy(sota = p.sota))
            val id = ++sends
            done(id)
            cmd("send", p.text, id)
        }
    }

    private fun receipt(id: String, no: Boolean, from: String) {
        val what = if (no) "rejected by the gateway" else "delivered"
        val s = aprsSent.lastOrNull { it.id.equals(id, true) }
        if (s == null) { say("APRS: message {$id} $what (receipt from $from)"); return }
        if (s.answered) return
        s.answered = true
        say("${Aprs.kind(s.to)} {$id} to ${s.dest} $what")
    }

    fun query(q: Int, call: String) = ready { cmd("query", q, call) }
    fun cq() = ready { cmd("cq") }
    fun heartbeat() = ready { cmd("heartbeat") }
    fun autoCq(v: Boolean) = if (v) ready { cmd("autocq", 1) } else cmd("autocq", 0)
    fun auto(v: Boolean) = if (v) ready { cmd("auto", 1) } else cmd("auto", 0)
    fun autoHb(v: Boolean) = if (v) ready { cmd("hb", 1) } else cmd("hb", 0)
    fun hbAck(v: Boolean) = if (v) ready { cmd("hback", 1) } else cmd("hback", 0)
    fun offer(o: Js8Offer) = ready { cmd("offer", o.id) }
    fun stop() { AppTx.ask = null; cmd("stop") }

    private var touched = 0L
    /** Somebody is at the phone: AUTO's idle time starts again. */
    fun touch() { val t = SystemClock.elapsedRealtime(); if (t - touched > 5000) { touched = t; cmd("user") } }

    /** km or miles, as you like them. */
    fun far(km: Double) = if (opts.value.miles) km(km * 0.621371).replace("km", "mi") else km(km)

    /** Another frequency: its own stations and messages; the core sees it move by itself. */
    fun tune(hz: Long) { Radio.tune(hz.toDouble(), exact = true) }
    fun freqName(f: Long): String = (FREQS.firstOrNull { abs(it.hz - f) < 500 }?.name) ?: (GHOSTNET.firstOrNull { abs(it.hz - f) < 500 }?.let { "GhostNet ${it.name}" })
        ?: Adif.bandName(f)
}

/** Remote connected or gone (Remote.kt, any thread). */
internal fun appsEngineChanged() {
    Ft8.engineChanged()
    Js8.engineChanged()
    Wspr.engineChanged()
    Digi.engineChanged()
    Sstv.engineChanged()
    Jtty.engineChanged()
    Wefax.engineChanged()
    Navtex.engineChanged()
    Dsc.engineChanged()
    CwReader.engineChanged()
    Winlink.engineChanged()
    AprsTnc.engineChanged()
    android.os.Handler(android.os.Looper.getMainLooper()).post { AudioWaterfallState.shared.clear(); AudioWaterfallState.long.clear(); AudioWaterfallState.wspr.clear(); AudioWaterfallState.link.clear(); AppRadio.engineChanged() }
}

internal val Js8C = Color(0xFF22C98A)
