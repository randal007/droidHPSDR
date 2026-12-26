// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * FT8 (FT4, FT2) transmit, the phone's side: what you ask for, and what the core says it does (apps/ft8/ft8_tx.c keeps the
 * sequence and keys the radio: on the phone in Direct, on the server in Remote). Opening FT8 sends nothing; a tap on a
 * station only picks it. Main thread.
 */
internal object Ft8Tx {
    /** ft8_qso.h QS_*: the messages, and nobody. */
    const val NONE = 0; const val CALL = 1; const val REPORT = 2; const val RREPORT = 3; const val RR73 = 4; const val S73 = 5; const val CQ = 6; const val TEXT = 7

    data class State(val armed: Boolean = false, val sending: Boolean = false, val step: Int = NONE, val dx: String = "", val grid: String = "",
                     val given: String = "", val got: String = "", val next: String = "", val now: String = "", val hold: Boolean = false,
                     val why: Int = 0, val stops: Int = 0, val left: Int = 0, val seq: Int = 0, val run: Boolean = false) {
        /** Someone's being called or worked, or a free text is next; also while TX is off: the core keeps it. */
        val busy get() = step != NONE && step != CQ && (step == TEXT || dx.isNotEmpty())
    }
    data class Opts(val auto: Boolean = true, val watchdog: Int = 6, val hz: Int = 1500, val hold: Boolean = false, val seq: Int = 0,
                    val cq: String = "", val rrr: Boolean = false)

    val state = MutableStateFlow(State())
    val opts = MutableStateFlow(Opts())
    /** The station a tap picked: nothing goes out for it until Call. */
    val picked = MutableStateFlow<Ft8.Msg?>(null)
    val note = MutableStateFlow("" to 0L)
    private var prefs: SharedPreferences? = null

    fun init(ctx: Context) {
        val p = ctx.getSharedPreferences("ft8", Context.MODE_PRIVATE)
        prefs = p
        opts.value = Opts(p.getBoolean("txAuto", true), p.getInt("txWatchdog", 6), p.getInt("txHz", 1500), p.getBoolean("txHold", false),
            p.getInt("txSeq", 0), p.getString("txCq", "") ?: "", p.getBoolean("txRrr", false))
    }

    fun set(o: Opts) {
        val v = o.copy(hz = o.hz.coerceIn(200, 2850 - Ft8.mode.value.width))        // within the usual TX filter, 2900
        if (v == opts.value) return
        opts.value = v
        prefs?.edit()?.putBoolean("txAuto", v.auto)?.putInt("txWatchdog", v.watchdog)?.putInt("txHz", v.hz)?.putBoolean("txHold", v.hold)
            ?.putInt("txSeq", v.seq)?.putString("txCq", v.cq)?.putBoolean("txRrr", v.rrr)?.apply()
        if (Ft8.isOpen) send()
    }

    private fun cmd(vararg p: Any) = cmd(p.toList())
    /** One part, one field: a tab in a text can't shift the others. */
    private fun cmd(p: List<Any>) = engine.ft8Cmd(p.joinToString("\t") { "$it".replace('\t', ' ') })
    fun me() = Spots.call.value.trim().uppercase()
    private var sent: List<Any> = emptyList()

    /** The settings and your station, to the engine: at every start, and when one changes. */
    fun send(always: Boolean = true) {
        val o = opts.value
        val v = listOf<Any>("opts", me(), Station.grid.value.take(4), if (o.auto || Ft8Full.follows()) 1 else 0, o.watchdog, o.hz, o.seq, o.cq, if (o.rrr) 1 else 0, Ft8Full.giveUp(), if (Ft8Full.running()) 1 else 0)      // a new "never" list: Ft8Full.set sends it
        if (!always && v == sent) return
        sent = v
        cmd(v.dropLast(1))
        cmd("full", v.last())
        cmd("never", Ft8Full.never())
    }

    /** Which mode it is, decoder and transmitter: at every start, and when you change it. */
    fun sendMode() = cmd("mode", Ft8.mode.value.name)

    fun poll() {
        send(always = false)                            // My station changed
        val f = engine.ft8TxState().split('\t')
        fun n(i: Int) = f.getOrNull(i)?.toIntOrNull() ?: 0
        if (f.size >= 15) state.value = State(n(0) == 1, n(1) == 1, n(2), f[3], f[4], f[5], f[6], f[7], f[8], n(9) == 1, n(10), n(11), n(12), n(13), n(14) == 1)
        follow(state.value)
        Ft8Full.poll(state.value, System.currentTimeMillis())
    }

    private var followed = ""
    private var looked: Pair<String, Ft8.Msg?>? = null
    /** The blue bar goes where the contact is heard, as WSJT-X's does: also when they answered your CQ, and when they move. Only with something new from them, so
     *  you can still drag it away. */
    private fun follow(s: State) {
        if (!s.busy || !s.armed && !s.sending) return          // TX off: the bar is yours
        val now = s.dx to Ft8.msgs.lastOrNull()
        if (now == looked) return                       // nothing new
        looked = now
        val m = Ft8.msgs.lastOrNull { Ft8Text.parse(it.text)?.from == s.dx } ?: return
        val key = "${m.slot}|${m.text}"
        if (key == followed) return
        followed = key
        if (Ft8.rxHz.value != m.hz) Ft8.setRx(m.hz)
    }

    /** Another frequency: who was picked or called isn't there. (Armed, the core stops by itself and says so.) */
    fun moved() {
        picked.value = null
        AppTx.ask = null
        val full = Ft8Full.mode.value != AutoMode.OFF
        Ft8Full.ended("Full auto stopped: the frequency or the mode changed")
        if (full) cmd("clear")                       // the core may not have seen the new frequency yet: nobody of the old one stays
        else if (!state.value.armed && state.value.dx.isNotEmpty()) cmd("clear")
    }

    fun closed() { Ft8Full.on.value = false; Ft8Full.stop(); picked.value = null; AppTx.ask = null; state.value = State(); sent = emptyList() }

    fun say(t: String) { note.value = t to System.currentTimeMillis() }

    private fun ready(go: () -> Unit) = AppTx.ready(::say, go = go)

    fun cq() = ready { picked.value = null; Ft8Full.beforeCq(); cmd("cq") }
    fun halt() { AppTx.ask = null; cmd("halt"); Ft8Full.stop("Stopped") }
    fun clear() { picked.value = null; Ft8Full.dropped(state.value.dx); cmd("clear") }
    // full auto's (Ft8Full.kt)
    fun off() = cmd("off")
    fun on() = cmd("on")
    fun keep() = cmd("keep")
    fun drop() = cmd("clear")
    fun cqNow() = cmd("cq")
    fun callNow(c: Cand) { Ft8.setRx(c.hz); cmd("call", "%06d".format(c.slot), c.hz, c.snr, c.text) }
    /** Your frequency stays (WSJT-X's Hold Tx Freq), goes to the station called, or to a clear spot. */
    enum class Place(val label: String) { FOLLOW("Follows the contact"), HOLD("Stays (Hold TX)"), CLEAR("Finds a clear spot") }
    fun placeOf(o: Opts, x: Ft8Full.More) = if (x.clear) Place.CLEAR else if (o.hold) Place.HOLD else Place.FOLLOW
    fun toggleHold() = setPlace(if (placeOf(opts.value, Ft8Full.more.value) == Place.HOLD) Place.FOLLOW else Place.HOLD)
    fun setPlace(p: Place) { Ft8Full.set(Ft8Full.more.value.copy(clear = p == Place.CLEAR)); set(opts.value.copy(hold = p == Place.HOLD)) }
    /** You say in which half CQ goes out. */
    fun half(seq: Int) { Ft8Full.set(Ft8Full.more.value.copy(quietHalf = false)); set(opts.value.copy(seq = seq)) }
    fun pick(step: Int) = cmd("pick", step)
    fun text(t: String) { if (t.isNotBlank()) cmd("text", t.trim()) }

    /** Enable TX: on = full auto starts, when it's chosen; else the message that's next goes out in your next slot; off = this one is finished. */
    fun enable() {
        val s = state.value
        when {
            Ft8Full.mode.value != AutoMode.OFF -> { Ft8Full.paused(s); Ft8Full.stop("TX is off. Full auto waits for Enable TX") }
            s.armed -> { Ft8Full.paused(s); cmd("off") }
            Ft8Full.on.value -> Ft8Full.enable()
            picked.value != null -> call()
            s.step == NONE -> say("Tap a station to answer, or CQ")
            else -> ready { cmd("on") }
        }
    }

    /** A tap on a decode: picks it; a second one calls it. */
    fun tap(m: Ft8.Msg) {
        val from = Ft8Text.parse(m.text)?.from
        if (m.sent || from == null || from == me()) return
        if (picked.value?.let { it.slot == m.slot && it.text == m.text } == true) call() else picked.value = m
    }

    fun call() {
        val m = picked.value ?: return
        ready {
            Ft8.setRx(m.hz)
            if (Ft8Full.more.value.clear) set(opts.value.copy(hz = clearNear(opts.value.hz)))
            else if (!opts.value.hold) set(opts.value.copy(hz = m.hz))
            followed = "${m.slot}|${m.text}"
            Ft8Full.wait.value = ""
            Ft8Full.asked(Ft8Text.parse(m.text)?.from ?: "")
            cmd("call", "%06d".format(m.slot), m.hz, m.snr, m.text)
            picked.value = null
        }
    }

    fun clearNear(hz: Int): Int {
        val last = Ft8.msgs.map { it.slot }.distinct().takeLast(4).toSet()
        return ft8Clear(Ft8.msgs.filter { it.slot in last }.map { it.hz }, hz, Ft8.mode.value.width)
    }
    /** Your tap: there, and it stays there. */
    fun clearSpot() { setPlace(Place.HOLD); set(opts.value.copy(hz = clearNear(opts.value.hz))) }

    /** Why it stopped by itself, or didn't start: app_tx.h; the rest: AppTx.why. "" = nothing to say. */
    fun why(w: Int): String = when (w) {
        20 -> "QSO finished"
        21 -> "No answer: stopped"
        22 -> "Watchdog: ${opts.value.watchdog} min without an answer. TX is off"
        else -> AppTx.why(w, opts.value.hz, Ft8.mode.value.name)
    }
}

internal val SentC = Color(0xFFFFC36B)
internal fun neat(t: String) = t.replace(Regex("-(\\d\\d)"), "−$1")

/** Under the picture in every view: the TX frequency and which slots, the QSO, what goes out next or now. A tap opens the TX box. */
@Composable
internal fun Ft8Strip(now: Long, see: Boolean, open: () -> Unit) {
    val s by Ft8Tx.state.collectAsState()
    val o by Ft8Tx.opts.collectAsState()
    val p by Ft8Tx.picked.collectAsState()
    val note by Ft8Tx.note.collectAsState()
    val m by Ft8.mode.collectAsState()
    val wait by Ft8Full.wait.collectAsState()
    val full by Ft8Full.mode.collectAsState()
    val chosen by Ft8Full.on.collectAsState()
    val kind by Ft8Full.kind.collectAsState()
    val x by Ft8Full.more.collectAsState()
    Row(Modifier.fillMaxWidth().height(28.dp).background(if (s.sending) Color(0xFF4A1016) else if (s.armed) Color(0xFF241016) else if (see) Color.Transparent else Color(0xFF0B101C))
        .clickable(onClick = open).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        val seq = if (s.step == Ft8Tx.NONE) o.seq else s.seq
        Text("TX ${o.hz} Hz${if (o.hold && !x.clear) " held" else ""} · ${if (seq == 0) m.first else m.second}", color = Dim, fontSize = 11.sp, maxLines = 1)
        val pick = p
        when {
            s.sending -> {
                val tx = Tx.v.collectAsState().value
                Text("▲ ${neat(s.now)}", color = Color.White, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.weight(1f))
                Text("%.1f W · SWR %.1f".format(tx[Tx.FWD], tx[Tx.SWR]), color = if (tx[Tx.HIGH_SWR] != 0.0) Red else Txt, fontSize = 11.5.sp, maxLines = 1)
            }
            pick != null -> {
                Text(neat(pick.text), color = Acc, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Mini("Call ${Ft8Text.parse(pick.text)?.from ?: ""}", Red) { Ft8Tx.call() }
                Ft8Text.parse(pick.text)?.from?.let { c -> Mini("Wait for it", Amb) { Ft8Full.waitFor(c) } }
                Mini("✕", Dim) { Ft8Tx.picked.value = null }
            }
            wait.isNotEmpty() && !s.armed -> {
                Text("waiting for $wait: called as soon as it's free", color = Amb, fontSize = 12.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
                Mini("✕", Dim) { Ft8Full.wait.value = "" }
            }
            now - note.second < 6000 -> Text(note.first, color = Amb, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
            else -> {
                val why = if (s.armed && s.why < 32) "" else Ft8Tx.why(s.why)
                Text(when {
                    s.armed && s.hold -> "${s.dx} is answering someone else: waiting"
                    s.armed && s.next.isEmpty() -> "waiting for ${s.dx.ifEmpty { "an answer" }}"
                    s.armed -> "next: ${neat(s.next)}"
                    full == AutoMode.OFF && chosen -> if (Ft8Full.resumes(s)) "ready: ${neat(s.next)}, then full auto. Enable TX starts it" else "full auto, ${kind.label}: Enable TX starts it"
                    s.next.isNotEmpty() -> "ready: ${neat(s.next)}"
                    full != AutoMode.OFF -> "full auto: listening for someone to call" + Ft8Full.rules.value.continents.let { if (it.isEmpty()) "" else " · only from " + it.joinToString(", ") }
                    else -> "tap a station to answer it, or CQ"
                }, color = if (s.armed) Color(0xFFFFB4B4) else if (chosen && full == AutoMode.OFF) Amb else Txt, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (why.isNotEmpty()) Text(why, color = if (s.why == 20) Grn else Amb, fontSize = 11.5.sp, maxLines = 1)
                if (s.armed && full == AutoMode.OFF) Text("%d:%02d".format(s.left / 60, s.left % 60), color = Dim, fontSize = 11.sp)
            }
        }
        Text("▴", color = Dim, fontSize = 11.sp)
    }
}

@Composable
internal fun Mini(t: String, c: Color, tap: () -> Unit) {
    Box(Modifier.fillMaxHeight().padding(vertical = 2.dp).clip(RoundedCornerShape(7.dp)).background(c.copy(alpha = 0.25f)).clickable(onClick = tap).padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center) { Text(t, color = Txt, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1) }
}

/** A button that shows a state in its own colour. */
@Composable
internal fun Btn(t: String, c: Color, on: Boolean, modifier: Modifier = Modifier, tap: () -> Unit) = HoldBtn(t, c, on, modifier, null, tap)
/** ...and one that does something else when it is held. */
@Composable
internal fun HoldBtn(t: String, c: Color, on: Boolean, modifier: Modifier, hold: (() -> Unit)?, tap: () -> Unit) {
    Box(modifier.height(34.dp).clip(RoundedCornerShape(10.dp)).background(if (on) c.copy(alpha = 0.32f) else Color(0xFF0F1624))
        .border(1.dp, c.copy(alpha = if (on) 0.9f else 0.35f), RoundedCornerShape(10.dp)).combinedClickable(onLongClick = hold, onClick = tap).padding(horizontal = if (hold == null) 12.dp else 6.dp),
        contentAlignment = Alignment.Center) { Text(t, color = if (on) Color.White else Txt, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1) }
}

/** The TX box: the messages (a tap makes it the next one), free text, your frequency, CQ, drive, watchdog. */
@Composable
internal fun Ft8TxBox(close: () -> Unit) {
    val s by Ft8Tx.state.collectAsState()
    val o by Ft8Tx.opts.collectAsState()
    val tx by Tx.v.collectAsState()
    val rx by Ft8.rxHz.collectAsState()
    val x by Ft8Full.more.collectAsState()
    val m by Ft8.mode.collectAsState()
    val me = Spots.call.collectAsState().value.trim().uppercase()
    val grid = Station.grid.collectAsState().value.take(4)
    var free by remember { mutableStateOf("") }
    BackHandler(onBack = close)
    Box(Modifier.fillMaxSize().background(Color(0x99000000)).clickable(onClick = close), contentAlignment = Alignment.Center) {
        Column(Modifier.width(760.dp).glass(16).background(Color(0xF50A0E1A)).clickable(enabled = false) {}.verticalScroll(rememberScrollState()).padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(9.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(if (s.dx.isEmpty()) "${m.name} transmit" else "QSO with ${s.dx}", color = Txt, fontSize = 16.sp, fontWeight = FontWeight.Medium)
                Text(listOf(s.grid, if (s.given.isEmpty()) "" else "heard at ${neat(s.given)} dB", if (s.got.isEmpty()) "" else "they hear you at ${neat(s.got)}").filter { it.isNotEmpty() }.joinToString(" · "),
                    color = Dim, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
                if (s.dx.isNotEmpty()) SmallButton("Drop QSO") { Ft8Tx.clear() }
                SmallButton("Close", onClick = close)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                    Head("MESSAGES · tap = the next one")
                    val dx = s.dx.ifEmpty { "–" }
                    val rep = s.given.ifEmpty { "–" }
                    listOf(Ft8Tx.CALL to "$dx $me $grid", Ft8Tx.REPORT to "$dx $me $rep", Ft8Tx.RREPORT to "$dx $me R$rep",
                        Ft8Tx.RR73 to "$dx $me ${if (o.rrr) "RRR" else "RR73"}", Ft8Tx.S73 to "$dx $me 73",
                        Ft8Tx.CQ to "CQ ${o.cq}${if (o.cq.isEmpty()) "" else " "}$me $grid").forEach { (n, t) ->
                        val can = me.isNotEmpty() && (n == Ft8Tx.CQ || s.dx.isNotEmpty())
                        val on = s.step == n
                        Row(Modifier.fillMaxWidth().height(29.dp).clip(RoundedCornerShape(8.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x0DFFFFFF))
                            .clickable(enabled = can) { Ft8Tx.pick(n) }.padding(horizontal = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text(neat(t), color = if (!can) Dim.copy(alpha = 0.5f) else if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1, modifier = Modifier.weight(1f))
                            if (on) Text("next", color = Acc, fontSize = 10.sp)
                        }
                    }
                    SpotField("Free text, 13 characters", free, caps = true, clean = { t -> t.uppercase().filter { it in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 +-./?" }.take(13) },
                        leave = { !Ft8Tx.state.value.armed }) { free = it; Ft8Tx.text(it) }     // sending already: only Done, not a half-typed one
                    if (s.step == Ft8Tx.TEXT) Text("“${s.next}” is next: ${if (s.armed) "goes out once" else "Enable TX sends it once"}", color = Acc, fontSize = 11.sp)
                }
                Column(Modifier.weight(1.1f), verticalArrangement = Arrangement.spacedBy(7.dp)) {
                    Head("YOUR FREQUENCY")
                    Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
                        fun by(d: Int) = Ft8Tx.set(o.copy(hz = o.hz + d))
                        SmallButton("−50") { by(-50) }; SmallButton("−10") { by(-10) }
                        Text("${o.hz} Hz", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.padding(horizontal = 4.dp))
                        SmallButton("+10") { by(10) }; SmallButton("+50") { by(50) }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                        SmallButton("Clear spot") { Ft8Tx.clearSpot() }
                        SmallButton("Same as RX") { Ft8Tx.set(o.copy(hz = rx)) }
                        SmallButton("Hold TX", on = Ft8Tx.placeOf(o, x) == Ft8Tx.Place.HOLD) { Ft8Tx.toggleHold() }
                    }
                    Head("CQ")
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                        listOf("" to "CQ", "DX" to "DX", "NA" to "NA", "EU" to "EU", "AS" to "AS", "SA" to "SA", "OC" to "OC", "POTA" to "POTA").forEach { (v, t) ->
                            SmallButton(t, on = o.cq == v) { Ft8Tx.set(o.copy(cq = v)) }
                        }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                        SmallButton(m.first, on = o.seq == 0) { Ft8Tx.half(0) }
                        SmallButton(m.second, on = o.seq == 1) { Ft8Tx.half(1) }
                        SmallButton(if (o.rrr) "RRR" else "RR73") { Ft8Tx.set(o.copy(rrr = !o.rrr)) }
                        SmallButton("Watchdog ${o.watchdog} min") { val l = listOf(3, 6, 10, 20); Ft8Tx.set(o.copy(watchdog = l[(l.indexOf(o.watchdog) + 1) % l.size])) }
                    }
                    Setting("Drive", tx[Tx.DRIVE], 0f..100f, 1.0, { Tx.driveLabel(it, false) }) { Tx.set(Tx.DRIVE, it) }
                }
            }
        }
    }
}

@Composable
internal fun Head(t: String) = Text(t, color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp)
