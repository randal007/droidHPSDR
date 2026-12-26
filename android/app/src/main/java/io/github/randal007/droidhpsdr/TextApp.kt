// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import kotlinx.coroutines.flow.MutableStateFlow
import java.io.File
import java.io.IOException
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import java.util.concurrent.Executors
import kotlin.math.abs

/**
 * The keyboard modes (docs/APPS-PLAN.md): PSK31, RTTY and Olivia, OpenX6100's apps redrawn for the phone, and Hell (its paper: HellText.kt, HellScreen.kt); one screen (TextScreen.kt), since
 * only the modem differs. The modems are in the native core (apps/text, its commands and lines in text_app.h), on the phone in
 * Direct, on the server in Remote; this side has the text, the contact and macros (TextQso.kt), the log and the settings.
 * Opening one sends nothing. Main thread.
 */
internal class TextMode(val kind: TextKind) {
    /** What's kept: hz: the signal's middle, squelch in dB (0 = off); RTTY's and Olivia's own. */
    data class Opts(val hz: Int = 1000, val sql: Int = 4, val rate: Double = 45.45, val shift: Int = 170, val reverse: Boolean = false, val afc: Boolean = false, val usos: Boolean = true, val olivia: String = "32/1000", val hell: HellOpts = HellOpts())
    /** tx: 0 no, 1 asked for, 2 on the air; level: dB over the noise; lock: Olivia has a station, -1 = a mode without. */
    data class State(val tx: Int = 0, val hz: Int = 0, val level: Int = 0, val open: Boolean = false, val quality: Int = 0, val lock: Int = -1, val error: Double = 0.0, val waiting: Int = 0, val muted: Boolean = false)
    /** A line of the text; sent: ours. */
    class Line(val text: String, val sent: Boolean)

    val opts = MutableStateFlow(Opts(hz = if (kind == TextKind.OLIVIA) 1500 else 1000, sql = if (kind == TextKind.OLIVIA || kind == TextKind.HELL) 0 else 4))
    var state by mutableStateOf(State())
        private set
    val macros = MutableStateFlow(kind.macros)
    /** The text, the newest last; the last one may still be growing. */
    val lines = ArrayList<Line>()
    val version = mutableIntStateOf(0)
    val next = TextNext()
    /** Hell's: what you look at instead of the text. */
    val paper = HellPaper()
    private val signs = HellSigns()

    private var prefs: SharedPreferences? = null

    fun init(ctx: Context) {
        val p = ctx.getSharedPreferences("text_${kind.id}", Context.MODE_PRIVATE)
        prefs = p
        val d = opts.value
        opts.value = Opts(p.getInt("hz", d.hz), p.getInt("sql", d.sql), p.getString("rate", null)?.toDoubleOrNull() ?: d.rate, p.getInt("shift", d.shift), p.getBoolean("reverse", false), p.getBoolean("afc", false),
            p.getBoolean("usos", true), p.getString("olivia", d.olivia) ?: d.olivia, HellOpts.read(p.getString("hell", "") ?: ""))
        p.getString("macros", null)?.let { t -> macros.value = t.split('\n').mapNotNull { l -> l.split('\t').takeIf { it.size == 2 }?.let { TextMacro(it[0], it[1].replace("\\n", "\n")) } } }
    }

    fun setMacros(l: List<TextMacro>) {
        fun one(t: String) = t.replace('\t', ' ')
        macros.value = l.map { TextMacro(one(it.name).replace('\n', ' ').trim().take(23), one(it.text).trim().take(300)) }.take(16)
        prefs?.edit()?.putString("macros", macros.value.joinToString("\n") { "${it.name}\t${it.text.replace("\n", "\\n")}" })?.apply()
    }

    private fun cmd(vararg p: Any) = engine.appCmd(kind.id, p.joinToString("\t"))

    fun set(o: Opts) {
        val was = opts.value
        if (o == was) return
        if (o.hz != was.hz) movedAt = android.os.SystemClock.elapsedRealtime()
        opts.value = o
        save(mine(o))
        tell(was)
    }
    private fun save(o: Opts) {
        prefs?.edit()?.putInt("hz", o.hz)?.putInt("sql", o.sql)?.putString("rate", "${o.rate}")?.putInt("shift", o.shift)?.putBoolean("reverse", o.reverse)?.putBoolean("afc", o.afc)?.putBoolean("usos", o.usos)?.putString("olivia", o.olivia)?.putString("hell", o.hell.write())?.apply()
    }
    /** Before it opens: where the mode finder heard a signal, and how it's sent. */
    fun aim(o: Opts) { if (Digi.open === this) return set(o); own = opts.value; aimed = o; opts.value = o }
    private var own: Opts? = null                  // the user's, while the finder's are in use
    private var aimed: Opts? = null
    /** How a station somebody else chose was sent isn't how the user sends: theirs again, but for what they changed since. */
    private fun mine(o: Opts): Opts {
        val a = aimed ?: return o
        val w = own ?: return o
        return o.copy(rate = if (o.rate == a.rate) w.rate else o.rate, shift = if (o.shift == a.shift) w.shift else o.shift,
            reverse = if (o.reverse == a.reverse) w.reverse else o.reverse, olivia = if (o.olivia == a.olivia) w.olivia else o.olivia,
            hell = if (o.hell.kind == a.hell.kind) o.hell.copy(kind = w.hell.kind, bw = if (o.hell.bw == a.hell.bw) w.hell.bw else o.hell.bw, reverse = if (o.hell.reverse == a.hell.reverse) w.hell.reverse else o.hell.reverse) else o.hell)
    }
    private fun unaim() { opts.value = mine(opts.value); own = null; aimed = null; save(opts.value) }
    /** The core gets what's new; was null: all of it. */
    private fun tell(was: Opts?) {
        val o = opts.value
        if (o.rate != was?.rate) cmd("set", "rate", o.rate)
        if (o.shift != was?.shift) cmd("set", "shift", o.shift)
        if (o.reverse != was?.reverse) cmd("set", "reverse", if (o.reverse) 1 else 0)
        if (o.afc != was?.afc) cmd("set", "afc", if (o.afc) 1 else 0)
        if (o.usos != was?.usos) cmd("set", "usos", if (o.usos) 1 else 0)
        if (o.olivia != was?.olivia) cmd("set", "mode", o.olivia)
        if (kind == TextKind.HELL) tellHell(o.hell, was?.hell)
        if (o.sql != was?.sql) cmd("sql", o.sql)
        if (o.hz != was?.hz) cmd("hz", o.hz)
    }

    private fun tellHell(h: HellOpts, was: HellOpts?) {
        fun on(b: Boolean) = if (b) 1 else 0
        if (h.kind != was?.kind) cmd("set", "kind", h.kind)
        if (h.kind != was?.kind || h.bw != was.bw) cmd("set", "bw", h.bw)
        if (h.reverse != was?.reverse) cmd("set", "rev", on(h.reverse))
        if (h.agc != was?.agc) cmd("set", "agc", h.agc)
        if (h.trim != was?.trim) cmd("set", "trim", h.trim)
        if (h.font != was?.font) cmd("set", "font", h.font)
        if (h.wide != was?.wide) cmd("set", "wide", h.wide)
        if (h.edge != was?.edge) cmd("set", "edge", 2 - h.edge)        // the core: 2 = hard
        if (h.dots != was?.dots) cmd("set", "dots", on(h.dots))
        if (h.idle != was?.idle) cmd("set", "idle", on(h.idle))
        if (h.id != was?.id) cmd("set", "id", on(h.id))
    }
    /** What a text looks like in every font: into [paper]'s looks. */
    fun look(t: String) = cmd("set", "look", t.filter { it in ' '..'~' }.take(14))

    fun begin() {
        state = State(hz = opts.value.hz)
        movedAt = android.os.SystemClock.elapsedRealtime()
        paper.restart()
        signs.forget()
        engine.appOn(kind.id, true)
        tell(null)
    }
    fun end() {
        engine.appOn(kind.id, false)
        state = State()
        unaim()
    }

    /** A tap on the waterfall: onto the signal there, where the mode can tell (PSK31, RTTY). */
    fun tap(hz: Int) {
        if (state.tx != 0) { Digi.say("Stop sending first"); return }
        if (kind == TextKind.PSK) { movedAt = android.os.SystemClock.elapsedRealtime(); opts.value = opts.value.copy(hz = hz); cmd("hz", hz, "snap") } else { set(opts.value.copy(hz = hz)); if (kind == TextKind.RTTY || (kind == TextKind.HELL && HellKinds.of(opts.value.hell.kind).group != HellKinds.MORE)) snap() }
    }
    private var movedAt = 0L
        set(v) { field = v; if (v != 0L) told = false }
    private var told = false                       // the core has said where it is since then
    /** The bar dragged there: exactly there, no looking for a signal. */
    fun place(hz: Int) { if (state.tx != 0) Digi.say("Stop sending first") else set(opts.value.copy(hz = hz)) }
    fun resync() { if (state.tx != 0) Digi.say("Stop sending first") else cmd("resync") }
    fun snap() { if (state.tx != 0) Digi.say("Stop sending first") else cmd("set", "snap", 1) }
    fun hold(on: Boolean) = cmd("hold", if (on) 1 else 0)
    fun stop() = cmd("stop")
    private var sentAt = 0L
    fun send(t: String) {
        val now = android.os.SystemClock.elapsedRealtime()
        if (state.tx == 0 && now - sentAt > 3000) signs.free()       // nothing on its way
        sentAt = now
        val s = if (kind != TextKind.HELL) t else signs.encode(t) { i, c -> cmd("set", "glyph", "$i:" + hellSign(c).joinToString(",") { it.toString(16) }) }
        cmd("send", s.replace("\\", "\\\\").replace("\n", "\\n"))
    }

    // ---- the text
    fun clear() { endLine(); lines.clear(); paper.clear(); version.intValue++ }      // the line that grows ends too: the next letter starts a new one
    private var open: StringBuilder? = null        // the last line, while it grows
    private var openSent = false
    private fun add(t: String, sent: Boolean) {
        if (sent != openSent) endLine()
        openSent = sent
        for (c in t) {
            if (c == '\n') { endLine(); continue }
            val b = open ?: StringBuilder().also { open = it; lines.add(Line("", sent)) }
            b.append(c)
            lines[lines.size - 1] = Line(b.toString(), sent)
            if (b.length >= 400) endLine()
        }
        while (lines.size > 600) lines.removeAt(0)
        version.intValue++
    }
    private fun endLine() { open = null }

    /** The core's lines. */
    fun poll() {
        for (l in engine.appTake(kind.id).split('\n')) if (l.isNotEmpty()) {
            val f = l.split('\t')
            fun n(i: Int) = f.getOrNull(i)?.toIntOrNull() ?: 0
            when (f[0]) {
                "r" -> { val t = plain(f.getOrElse(1) { "" }); add(t, false); Digi.received(t) }
                "o" -> { val t = signs.out(plain(f.getOrElse(1) { "" })); add(t, true); Digi.sent(t) }
                "q" -> { if (f.getOrNull(1) == "snap" && n(2) > 0) { movedAt = 0; told = true; state = state.copy(hz = n(2)) }; Digi.say(when (f.getOrNull(1)) { "full" -> "Not sent: too much is waiting already"; "snap" -> "On the station at ${n(2)} Hz"; "nosnap" -> "No station found near here"; else -> continue }) }
                "e" -> { endLine(); Digi.ended(n(1)) }
                "m", "b", "p", "a", "t", "k", "l" -> if (kind == TextKind.HELL && paper.take(f)) version.intValue++
                "s" -> {
                    state = State(n(1), n(2), n(3), n(4) == 1, n(5), n(6), f.getOrNull(7)?.toDoubleOrNull() ?: 0.0, n(8), n(9) == 1)
                    told = true
                }
            }
        }
        // the core moves it too: onto a signal, and after one that drifts
        // (just moved here: its next lines still tell the old place, and the bar would jump back and forth)
        if (told && state.hz > 0 && state.hz != opts.value.hz && android.os.SystemClock.elapsedRealtime() - movedAt > 1200) opts.value = opts.value.copy(hz = state.hz)
    }
    private fun plain(t: String): String {
        val b = StringBuilder()
        var i = 0
        while (i < t.length) { if (t[i] == '\\' && i + 1 < t.length) { i++; b.append(if (t[i] == 'n') '\n' else t[i]) } else b.append(t[i]); i++ }
        return b.toString()
    }
}

/** What the keyboard modes share: the contact, the log, the saved text, what's open. */
internal object Digi {
    val modes = TextKind.entries.associateWith { TextMode(it) }
    val qso = TextQso()
    /** The contact changed: the screen follows. */
    val changed = mutableIntStateOf(0)
    val note = MutableStateFlow("" to 0L)
    val autoLog = MutableStateFlow(true)
    val saveText = MutableStateFlow(false)
    val pickUp = MutableStateFlow(true)
    var open: TextMode? = null
        private set
    private var prefs: SharedPreferences? = null
    private var files: File? = null
    private var pending: Qso? = null               // logged once its 73 has gone out
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    fun init(ctx: Context) {
        val p = ctx.getSharedPreferences("text", Context.MODE_PRIVATE)
        prefs = p
        files = File(ctx.filesDir, "text")
        modes.values.forEach { it.init(ctx) }
        autoLog.value = p.getBoolean("autoLog", true)
        saveText.value = p.getBoolean("saveText", false)
        pickUp.value = p.getBoolean("pickUp", true)
        qso.pickUp = pickUp.value
        qso.loadSerial(p.getInt("serial", 1))
        qso.onNews = { if (System.currentTimeMillis() - note.value.second > 4000) say(it) }     // never over why something wasn't sent
    }
    fun setAutoLog(v: Boolean) { autoLog.value = v; prefs?.edit()?.putBoolean("autoLog", v)?.apply() }
    fun setSaveText(v: Boolean) { saveText.value = v; header = true; prefs?.edit()?.putBoolean("saveText", v)?.apply() }
    fun setPickUp(v: Boolean) { pickUp.value = v; qso.pickUp = v; prefs?.edit()?.putBoolean("pickUp", v)?.apply() }

    fun say(t: String) { note.value = t to System.currentTimeMillis() }

    fun open(m: TextMode) {
        if (open === m) return
        open?.let { it.end(); flush(it) }
        open = m
        header = true
        m.begin()
        AppRadio.open(near = if (m.kind == TextKind.RTTY) 20_000 else 3000, own = m.kind.name) { m.kind.bands(Radio.region.value).map { it.second } }
    }
    fun close(m: TextMode) {
        if (open !== m) return
        open = null
        m.end()
        drop(true)
        AppTx.ask = null
        AppRadio.close()
        flush(m)
    }
    /** Remote connected or gone (any thread). */
    fun engineChanged() {
        if (engine !== Native) Native.appOn(null, false)
        main.post { AppTx.ask = null; drop(true); open?.begin() }      // what was going out has ended, and nobody will say so
    }

    /** Five times a second while open. */
    fun poll() {
        AppRadio.setUp()
        qso.me = Spots.call.value.trim().uppercase()
        open?.poll()
        val f = Radio.freq.value
        if (f != dial) { if (abs(f - dial) > 500) header = true; dial = f }
        if (System.currentTimeMillis() - flushed > 10_000) open?.let { flush(it) }
    }
    private var dial = 0L

    fun received(t: String) { qso.feed(t); changed.intValue++; file(t, false) }
    fun sent(t: String) = file(t, true)

    /** A callsign tapped in the text. */
    fun work(call: String) { qso.setDx(call); say("Working $call"); changed.intValue++ }

    // ---- sending
    /** The macro as it would go out, and the token that has nothing in it. */
    fun fill(m: TextMacro) = qso.fill(m.text, Station.name.value, Station.qth.value, Station.grid.value, modes.getValue(TextKind.HELL).opts.value.hell.club)
    private fun hint(token: String) = when (token) {
        "<MYCALL>", "<MYNAME>", "<MYQTH>", "<MYLOC>" -> "$token is empty: Apps → My station"
        "<CALL>" -> "No station yet: tap its call in the text, or QSO"
        else -> "$token is empty: QSO"
    }
    fun send(m: TextMacro) {
        val mode = open ?: return
        val (t, empty) = fill(m)
        if (empty != null) { say(hint(empty)); return }
        if (mode.next.isCq(m)) { if (qso.logged || qso.dx.isEmpty()) qso.clear() }
        go(t) {
            qso.sending(m.text)
            mode.next.sent(m.name, qso.dx)
            if (m.name.trim() == "73" && qso.dx.isNotEmpty() && !qso.logged && autoLog.value) pending = record()
            changed.intValue++
        }
    }
    /** sent: once it has really gone to the modem. */
    fun send(t: String, sent: () -> Unit) { if (t.isNotBlank()) go(t.trimEnd(), sent) }
    private fun go(t: String, then: () -> Unit) {
        val mode = open ?: return
        AppTx.ready(::say) {
            if (open === mode) { mode.send(if (mode.state.tx != 0) "$t\n" else "\n$t\n"); then() }
        }
    }
    fun stop() { open?.stop(); drop(true) }

    /** An over has ended: as it should, or why. */
    fun ended(why: Int) {
        if (why != 20) say(if (why == 32) "Not sent: something else is transmitting" else AppTx.why(why, open?.opts?.value?.hz ?: 0, open?.kind?.title ?: ""))
        val q = pending
        if (q != null && why == 20) { pending = null; if (!(qso.logged && qso.dx == q.call)) log(q.copy(ended = System.currentTimeMillis() / 1000)) } else drop(true)
        endLine()
    }
    private fun drop(say: Boolean) { val q = pending ?: return; pending = null; if (say) say("${q.call} isn't logged: the 73 didn't go out (QSO → Log it)") }

    // ---- the log
    fun waiting(call: String) = pending?.call == call
    private fun record(): Qso {
        val now = System.currentTimeMillis() / 1000
        val m = open!!
        val hz = Radio.freq.value + m.opts.value.hz
        return Qso(qso.dx, "", qso.rstSent, qso.rstRcvd, qso.began.coerceIn(now - 86_400, now), now, hz, Adif.band(hz), m.kind.mode, qso.me, Station.grid.value, name = qso.name, qth = qso.qth,
            sub = when (m.kind) { TextKind.OLIVIA -> "OLIVIA ${m.opts.value.olivia}"; TextKind.HELL -> HellKinds.of(m.opts.value.hell.kind).sub; else -> "" }, stx = qso.serialSent, srx = qso.serialRcvd)
    }
    fun logNow() {
        if (open == null) return
        if (qso.dx.isEmpty()) { say("No station to log yet"); return }
        pending = null
        log(record())
    }
    private fun log(q: Qso) {
        val new = Ft8Log.log(q)
        if (qso.dx == q.call) qso.setLogged()
        qso.serialUsed(q.stx)
        saveSerial()
        say("${if (new) "Logged" else "Changed in the log:"} ${q.call}  ${q.sent}${if (q.stx > 0) " %03d".format(q.stx) else ""} / ${q.rcvd} ${q.srx}  ${q.name}".trim())
        changed.intValue++
    }
    fun saveSerial() { prefs?.edit()?.putInt("serial", qso.serialNext)?.apply() }

    // ---- the text, kept in a file per mode (off unless you want it), as OpenX6100's: "--- date time UTC  PSK31  14.071 MHz ---", ours with "TX: "
    private var header = true
    private var atStart = true
    private var ours = false
    private val out = StringBuilder()
    private var flushed = 0L
    private val disk = Executors.newSingleThreadExecutor { Thread(it, "text-file").apply { isDaemon = true } }
    private val WHEN = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm:ss", Locale.US)
    fun file(k: TextKind) = files?.let { File(it, "${k.id}.txt") }

    private fun endLine() { if (saveText.value && !atStart) { out.append('\n'); atStart = true } }
    private fun file(t: String, sent: Boolean) {
        val m = open ?: return
        if (!saveText.value) return
        if (header) {
            endLine()
            header = false
            out.append("\n--- ${WHEN.format(Instant.now().atZone(ZoneOffset.UTC))} UTC  ${m.kind.title}  ${"%.3f".format(Locale.US, Radio.freq.value / 1e6)} MHz ---\n")
        }
        if (sent != ours) { endLine(); ours = sent }
        for (c in t) {
            if (c == '\n') { endLine(); continue }
            if (atStart && sent) out.append("TX: ")
            atStart = false
            out.append(c)
        }
    }
    private fun flush(m: TextMode) {
        flushed = System.currentTimeMillis()
        val f = file(m.kind) ?: return
        if (out.isEmpty()) return
        val t = out.toString()
        out.clear()
        disk.execute {
            try {
                f.parentFile?.mkdirs()
                if (f.length() > 4_000_000) f.renameTo(File(f.path + ".old"))
                f.appendText(t)
            } catch (e: IOException) { Log.e("droidHPSDR", "${f.name}: $e") }
        }
    }
}

internal val TextSentC = Color(0xFFF5C400)
