// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import androidx.compose.foundation.layout.height
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.compose.ui.unit.Dp
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.windowInsetsPadding
import android.content.Context
import android.content.SharedPreferences
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * FT8's full auto at work (Ft8Auto.kt decides) and the settings page, picture FA1 (Randal, 2026-12-25). It runs on the phone,
 * where the log and the country file are; the core sends (on the phone, or the server). The Auto button only chooses it ([on]);
 * it starts with Enable TX (Randal, 2026-12-26; WSJT-X's Enable Tx), at once when TX is on already, and never with Call or CQ. It ends with the time you gave it,
 * with Halt or Enable TX, when you use PTT, tune away or close FT8; it stays chosen, for the next Enable TX. If the phone
 * goes quiet, the core's watchdog ends it. Main thread.
 */
internal object Ft8Full {
    /** quietHalf: CQ in the quieter half; lock: full auto only sends in the half that's set (opts.seq), so it calls only who is heard in the other; clear: finds a clear spot by itself; hideWorked, where: the list. */
    data class More(val quietHalf: Boolean = false, val clear: Boolean = false, val hideWorked: Boolean = false, val where: Boolean = true, val lock: Boolean = false)

    val rules = MutableStateFlow(AutoRules())
    val more = MutableStateFlow(More())
    /** OFF: not running. */
    val mode = MutableStateFlow(AutoMode.OFF)
    /** The Auto button is on: Enable TX starts it. */
    val on = MutableStateFlow(false)
    /** The kind the Auto button starts (never OFF): kept; that it runs never is. */
    val kind = MutableStateFlow(AutoMode.HUNT)
    /** The one station to call as soon as it's free, "" = none. */
    val wait = MutableStateFlow("")
    private var run: Ft8Auto? = null
    private var waitUntil = 0L
    private var kept = 0L
    private var dial = 0L                             // where it was started
    private var fresh = 0L                            // the slot just decoded, all of it: when it began
    private var next = 0L
    private val received = ArrayDeque<Long>()         // the last ones received (not those sent in), also with nothing in them
    private var prefs: SharedPreferences? = null

    fun init(ctx: Context) {
        val p = ctx.getSharedPreferences("ft8", Context.MODE_PRIVATE)
        prefs = p
        fun set(k: String) = (p.getString(k, "") ?: "").split(' ').filter { it.isNotEmpty() }.toSet()
        rules.value = AutoRules(CallFirst.entries.getOrElse(p.getInt("autoFirst", 0)) { CallFirst.NEW }, p.getInt("autoSnr", -16), WorkedRule.entries.getOrElse(p.getInt("autoWorked", 0)) { WorkedRule.BAND },
            set("autoCont"), set("autoNever"), p.getInt("autoGiveUp", 4), p.getInt("autoMinutes", 60), p.getInt("autoQsos", 0), p.getInt("autoCqAfter", 2), p.getBoolean("autoTail", false))
        kind.value = AutoMode.entries.firstOrNull { it.name == p.getString("autoKind", "") && it != AutoMode.OFF } ?: AutoMode.HUNT
        more.value = More(p.getBoolean("quietHalf", false), p.getBoolean("clearSpot", false), p.getBoolean("hideWorked", false), p.getBoolean("where", true), p.getBoolean("autoLock", false))
    }

    fun set(r: AutoRules) {
        val never = r.never != rules.value.never
        rules.value = r
        if (never && Ft8.isOpen) Ft8Tx.send()
        prefs?.edit()?.putInt("autoFirst", r.first.ordinal)?.putInt("autoSnr", r.minSnr)?.putInt("autoWorked", r.worked.ordinal)?.putString("autoCont", r.continents.joinToString(" "))
            ?.putString("autoNever", r.never.joinToString(" "))?.putInt("autoGiveUp", r.giveUp)?.putInt("autoMinutes", r.minutes)?.putInt("autoQsos", r.qsos)?.putInt("autoCqAfter", r.cqAfter)?.putBoolean("autoTail", r.tail)?.apply()
    }
    fun set(m: More) {
        more.value = m
        prefs?.edit()?.putBoolean("quietHalf", m.quietHalf)?.putBoolean("clearSpot", m.clear)?.putBoolean("hideWorked", m.hideWorked)?.putBoolean("where", m.where)?.putBoolean("autoLock", m.lock)?.apply()
    }

    /** What the core gives up a station after: only when it was called without you. */
    fun giveUp() = if (mode.value != AutoMode.OFF) rules.value.giveUp else 0
    /** The contact it was in when it was stopped: its last answer is still followed and logged, also with "Follow the answers" off. */
    private var finish = ""
    fun follows(): Boolean {
        if (finish.isNotEmpty() && Ft8Tx.state.value.dx != finish) finish = ""
        return mode.value != AutoMode.OFF || finish.isNotEmpty()
    }
    /** ...or waiting for one station: PTT ends that too. */
    fun running() = run != null
    fun never() = if (mode.value != AutoMode.OFF) short(rules.value.never.joinToString(" ")) else ""
    private const val NEVER_MAX = 990                 // ft8_qso.h never[]: over 120 calls
    /** As much as the core takes, whole calls. */
    fun short(t: String) = if (t.length <= NEVER_MAX) t else t.take(NEVER_MAX).substringBeforeLast(' ')

    // ---- start and end

    /** The Auto button: chosen or not. With TX on already it starts at once; the tap that takes it away ends it (what's on the air is finished). */
    fun toggle() {
        on.value = !on.value
        if (!on.value) { if (mode.value != AutoMode.OFF) stop("Full auto is off") else Ft8Tx.say("Full auto is off") }
        else if (Ft8Tx.state.value.armed) start(kind.value)
        else Ft8Tx.say("Full auto: ${kind.value.label}. It starts with Enable TX")
    }
    /** Enable TX, with full auto chosen. */
    fun enable() {
        // it has just ended by itself (PTT, SWR, its time, another frequency): this tap was meant to stop it
        if (SystemClock.elapsedRealtime() - endedAt > 2000) start(kind.value) else Ft8Tx.say("Full auto had just stopped by itself: tap again to start it")
    }
    private var endedAt = -2001L
    /** Not by your tap. */
    fun ended(why: String) { if (mode.value != AutoMode.OFF) endedAt = SystemClock.elapsedRealtime(); stop(why) }

    private var paused = "" to 0L
    /** TX off, by your tap: in this contact. */
    fun paused(s: Ft8Tx.State) { paused = s.dx to SystemClock.elapsedRealtime() }
    /** Enable TX goes on with what the core still holds, before full auto: a free text, or the contact you stopped yourself a moment ago. Not a station it was only
     *  calling, one that's gone or in the log, or one that wants the half you closed. */
    fun resumes(s: Ft8Tx.State): Boolean = s.busy && !s.armed && (s.step == Ft8Tx.TEXT || s.step != Ft8Tx.CALL && s.dx == paused.first &&
        SystemClock.elapsedRealtime() - paused.second < 180_000 && (!more.value.lock || s.seq == Ft8Tx.opts.value.seq))

    /** Another kind. It only starts with Enable TX; while it runs it goes on as that one. */
    fun choose(m: AutoMode) {
        if (m == AutoMode.OFF) return
        if (mode.value != AutoMode.OFF) start(m) else keepKind(m)       // running: once it really is that one
    }
    private fun keepKind(m: AutoMode) {
        kind.value = m
        prefs?.edit()?.putString("autoKind", m.name)?.apply()
    }

    /** Only from your tap. Another kind while it runs: the time goes on. */
    private fun start(m: AutoMode) {
        if (m == mode.value) return
        AppTx.ready(Ft8Tx::say) {
            if (!on.value) return@ready                   // taken away while it asked
            val first = Ft8Tx.picked.value
            val core = Ft8Tx.state.value
            Ft8Tx.picked.value = null
            val now = System.currentTimeMillis()
            val a = run?.takeIf { mode.value != AutoMode.OFF }
            if (m == AutoMode.HUNT && Ft8Tx.state.value.let { it.armed && it.step == Ft8Tx.CQ }) Ft8Tx.off()      // no more CQs
            if (a != null) a.mode = m else { run = Ft8Auto(m, now, Ft8Tx.state.value.stops); dial = Radio.freq.value }
            mode.value = m
            keepKind(m)
            Ft8Tx.send()
            Ft8Tx.say("Full auto: ${m.label}, for ${if (a != null) "${left(now)} min more" else span(rules.value.minutes)}")
            // what you had begun comes first: the contact that goes on, whom you picked, the one that TX off had stopped
            if (a == null) when {
                core.armed && core.busy -> Ft8Tx.picked.value = first
                first != null -> { Ft8Tx.picked.value = first; Ft8Tx.call() }
                resumes(core) -> { asked(core.dx); Ft8Tx.on() }
            } else Ft8Tx.picked.value = first
        }
    }

    /** The end of it, and of waiting for one. What's on the air is finished; Halt cuts it. */
    fun stop(why: String = "") {
        val waited = wait.value.isNotEmpty()
        wait.value = ""
        if (mode.value == AutoMode.OFF) { run = null; if (waited && why.isNotEmpty()) Ft8Tx.say("Not waiting any more"); return }
        mode.value = AutoMode.OFF
        Ft8Tx.state.value.let { if (it.step != Ft8Tx.NONE && it.step != Ft8Tx.CQ && it.step != Ft8Tx.CALL) finish = it.dx }
        run = null
        Ft8Tx.off()
        Ft8Tx.send()
        if (why.isNotEmpty()) Ft8Tx.say(why)
    }

    /** Call it as soon as it calls CQ or has finished with the other one. */
    fun waitFor(call: String) = AppTx.ready(Ft8Tx::say) {
        Ft8Tx.picked.value = null
        wait.value = call
        waitUntil = System.currentTimeMillis() + Ft8Auto.LEAVE
        if (run == null) { run = Ft8Auto(AutoMode.OFF, System.currentTimeMillis(), Ft8Tx.state.value.stops); dial = Radio.freq.value }
    }

    fun logged(call: String) { if (call == finish) finish = ""; if (call == paused.first) paused = "" to 0L; run?.logged(call, System.currentTimeMillis()) }
    fun asked(call: String) { run?.asked(call, System.currentTimeMillis()) }
    fun dropped(call: String) { run?.leaveAlone(call, System.currentTimeMillis()) }

    fun left(now: Long): Int = run?.let { ((it.endsAt(rules.value) - now + 59_999) / 60_000L).toInt().coerceAtLeast(0) } ?: 0
    fun done() = run?.qsos ?: 0

    // ---- at work: with every poll of the screen (5 times a second)

    /** The slot the core has just decoded, all of it (when it began, by the core's clock), with every poll. Its last messages may come a poll later. */
    fun decoded(slot: Long) {
        fresh = next
        if (slot == next) return
        if (next != 0L && slot != 0L) {
            received.addLast(slot)
            while (received.size > 8) received.removeFirst()
        }
        next = slot
    }
    /** Another band or mode: what was heard is gone. */
    fun cleared() { received.clear(); fresh = 0 }

    fun poll(s: Ft8Tx.State, now: Long) {
        val a = run ?: return
        // the core sees it only when something's to go out
        if (kotlin.math.abs(Radio.freq.value - dial) > 20) { ended("Full auto stopped: the frequency changed"); return }
        if (wait.value.isNotEmpty() && now > waitUntil) { Ft8Tx.say("${wait.value} wasn't free for half an hour: not waiting any more"); wait.value = "" }
        if (mode.value == AutoMode.OFF && wait.value.isEmpty()) { run = null; return }
        val m = Ft8.mode.value
        val slotMs = (m.period * 1000).toLong()
        val me = Ft8Tx.me()
        val heard = if (!Ft8Auto.inTime(fresh, slotMs, now)) emptyList() else
            Ft8.msgs.asReversed().take(200).filter { kotlin.math.abs(slotStart(it.slot, now, m.period) - fresh) < 100 }.mapNotNull { cand(it, me) }.let { l ->
                // the half you gave it: who is heard in it can't be answered in it
                val half = Math.floorMod(Math.round(fresh / 1000.0 / m.period), 2L).toInt()
                if (more.value.lock && mode.value != AutoMode.OFF && half == Ft8Tx.opts.value.seq) l.filter { it.call == wait.value } else l
            }
        val core = Ft8Auto.Core(s.armed, s.step, s.dx, s.hold, s.stops, s.why)
        when (val act = a.next(now, slotMs, core, rules.value, wait.value, heard, MapData.continent(me, Station.grid.value))) {
            Ft8Auto.Act.None -> {}
            is Ft8Auto.Act.Call -> {
                if (act.c.call == wait.value) wait.value = ""
                clearSpot(act.c.hz)
                Ft8Tx.callNow(act.c)
            }
            Ft8Auto.Act.Cq -> { beforeCq(auto = true); Ft8Tx.cqNow() }
            Ft8Auto.Act.Clear -> Ft8Tx.drop()
            is Ft8Auto.Act.End -> { ended(if (act.why != 0) "Full auto stopped. ${Ft8Tx.why(act.why)}" else if (rules.value.qsos in 1..a.qsos) "Full auto stopped: ${a.qsos} QSOs" else "Full auto stopped: ${span(rules.value.minutes)} are over") }
        }
        // the operator gave it a time, so the watchdog waits; past that time it's the watchdog's again
        if (mode.value != AutoMode.OFF && s.armed && !a.over(now, rules.value) && now - kept > 10_000) { kept = now; Ft8Tx.keep() }
    }

    private fun cand(m: Ft8.Msg, me: String): Cand? {
        val t = Ft8Text.parse(m.text) ?: return null
        if (m.sent || t.from == me) return null
        val band = Ft8.bandNow()
        val home = MapData.place(me, Station.grid.value)
        val at = MapData.place(t.from, t.grid)
        return Cand(t.from, m.hz, m.snr, m.slot, m.text, Ft8Pick.word(m.text), Ft8Pick.done(m.text), me.isNotEmpty() && t.to == me,
            if (home != null && at != null) MapData.distance(home, at).first else null, MapData.continent(t.from, t.grid), isNew(t.from), Ft8Log.isWorked(t.from, band), Ft8Log.isWorked(t.from))
    }

    // ---- countries worked, from the log

    private val worked = HashSet<String>()
    private var workedOf = -1

    /** A country that's not in your log yet. */
    fun isNew(call: String): Boolean {
        if (MapData.state != MapData.Load.READY) return false
        val v = Ft8Log.version.intValue
        if (v != workedOf) { workedOf = v; worked.clear(); Ft8Log.list().mapTo(HashSet()) { it.call }.forEach { worked.add(MapData.country(it)) } }
        return MapData.country(call).let { it.isNotEmpty() && it !in worked }
    }

    /** For the list: "7 560 km"; "" when it isn't known. */
    fun far(call: String, grid: String): String {
        val home = MapData.place(Ft8Tx.me(), Station.grid.value) ?: return ""
        return MapData.place(call, grid)?.let { km(MapData.distance(home, it).first) } ?: ""
    }

    // ---- your frequency and your half

    /** Finds a clear spot when that's on; near: the station called. The one it's on is kept while it's clear. */
    private fun clearSpot(near: Int?, always: Boolean = false) {
        val o = Ft8Tx.opts.value
        if (more.value.clear || always && !o.hold) Ft8Tx.set(o.copy(hz = Ft8Tx.clearNear(o.hz)))
        else if (near != null && !o.hold) Ft8Tx.set(o.copy(hz = near))
    }

    /** Before a CQ, yours or full auto's: a clear spot, the quieter half, where they're switched on. Full auto's never stays on the
     *  frequency of the station it called last (Hold TX: it's where you want it). */
    fun beforeCq(auto: Boolean = false) {
        clearSpot(null, always = auto)
        if (!more.value.quietHalf) return
        val p = Ft8.mode.value.period
        val now = System.currentTimeMillis()
        val lately = received.filter { now - it < 9 * p * 1000 }
        val heard = lately.map { t -> Math.floorMod(Math.round(t / 1000.0 / p), 2L).toInt() to Ft8.msgs.count { kotlin.math.abs(slotStart(it.slot, now, p) - t) < 100 } }
        Ft8Pick.quieter(heard)?.let { Ft8Tx.set(Ft8Tx.opts.value.copy(seq = it)) }
    }
}

internal fun span(min: Int) = if (min < 60) "$min min" else "${min / 60} h"

// ---------------------------------------------------------------- the page

private val TABS = listOf("Full auto", "Who to call", "My calls", "List", "Safety")

@Composable
private fun Row_(label: String, sub: String = "", right: @Composable () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).clip(RoundedCornerShape(11.dp)).background(Color(0x0DFFFFFF)).padding(horizontal = 12.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Column(Modifier.weight(1f)) {
            Text(label, color = Txt, fontSize = 13.5.sp, fontWeight = FontWeight.Medium)
            if (sub.isNotEmpty()) Text(sub, color = Dim, fontSize = 11.sp, lineHeight = 13.sp)
        }
        right()
    }
}

@Composable
private fun Step(t: String, by: (Int) -> Unit) {
    SmallButton("−") { by(-1) }
    Text(t, color = Txt, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center, maxLines = 1, modifier = Modifier.width(72.dp))
    SmallButton("+") { by(1) }
}

@Composable
private fun <T> Pick(l: List<Pair<T, String>>, on: T, set: (T) -> Unit) = l.forEach { (v, t) -> SmallButton(t, on = v == on) { set(v) } }

/** One kind of full auto: a tap chooses it. Blue: the one; amber: the Auto button is on, it waits for Enable TX; red: it runs. */
@Composable
private fun AutoCard(a: AutoMode, modifier: Modifier, then: () -> Unit) {
    val on = Ft8Full.kind.collectAsState().value == a
    val c = if (Ft8Full.mode.collectAsState().value != AutoMode.OFF) Red else if (Ft8Full.on.collectAsState().value) Amb else Acc
    Column(modifier.clip(RoundedCornerShape(12.dp)).background(if (on) c.copy(alpha = 0.28f) else Color(0xFF0F1624))
        .border(1.dp, if (on) c else Line, RoundedCornerShape(12.dp)).clickable { Ft8Full.choose(a); then() }.padding(horizontal = 12.dp, vertical = 9.dp)) {
        Text(a.label, color = if (on) Color.White else Txt, fontSize = 15.sp, fontWeight = FontWeight.Bold, maxLines = 1)
        Text(a.sub, color = Dim, fontSize = 11.sp, maxLines = 1)
    }
}

/** Where you send: with the contact, or not (WSJT-X's Hold Tx Freq). */
@Composable
private fun PlaceRow(o: Ft8Tx.Opts, x: Ft8Full.More) = Row_("My TX frequency", "${o.hz} Hz now") { Pick(Ft8Tx.Place.entries.map { it to it.label }, Ft8Tx.placeOf(o, x), Ft8Tx::setPlace) }

/** The Auto button held: which kind. start: the button's left edge. */
@Composable
internal fun AutoKinds(start: Dp, close: () -> Unit) {
    BackHandler(onBack = close)
    Box(Modifier.fillMaxSize().clickable(interactionSource = null, indication = null, onClick = close)
        .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)), contentAlignment = Alignment.BottomStart) {
        // Halt, left of the button, has to work at the first tap; any other tap only closes the list
        Box(Modifier.padding(start = start - 67.dp).width(60.dp).height(48.dp).clickable { Ft8Tx.halt(); close() })
        Column(Modifier.padding(start = start, bottom = 52.dp).width(196.dp).glass(16).background(Color(0xF50A0E1A)).clickable(enabled = false) {}.padding(8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp)) { AutoMode.entries.drop(1).forEach { AutoCard(it, Modifier.fillMaxWidth(), close) } }
    }
}

@Composable
internal fun Ft8Settings(close: () -> Unit) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    val r by Ft8Full.rules.collectAsState()
    val x by Ft8Full.more.collectAsState()
    val o by Ft8Tx.opts.collectAsState()
    val run by Ft8Full.mode.collectAsState()
    val m by Ft8.mode.collectAsState()
    val sub = if (run == AutoMode.OFF) "" else "full auto: ${run.label}, ${Ft8Full.left(System.currentTimeMillis())} min left, ${Ft8Full.done()} QSOs"
    Page("${m.name} settings", close, 736, sub = sub, subC = Amb) {
        Seg(TABS, tab) { tab = it }
        when (tab) {
            0 -> {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { AutoMode.entries.drop(1).forEach { AutoCard(it, Modifier.weight(1f)) {} } }
                Text("Auto in the bottom row chooses it (amber), Enable TX starts it (red). Hold Auto to change the kind. It transmits by itself: stay at the radio while it runs.", color = Amb, fontSize = 11.5.sp, lineHeight = 14.sp)
                PlaceRow(o, x)
                Row_("Full auto sends in", when { !x.lock -> "the half the station needs; CQ: see My calls"; else -> "it only answers who is heard in the other half" }) {
                    SmallButton("Either half", on = !x.lock) { Ft8Full.set(x.copy(lock = false)) }
                    SmallButton("Even ${m.first}", on = x.lock && o.seq == 0) { Ft8Tx.half(0); Ft8Full.set(Ft8Full.more.value.copy(lock = true)) }
                    SmallButton("Odd ${m.second}", on = x.lock && o.seq == 1) { Ft8Tx.half(1); Ft8Full.set(Ft8Full.more.value.copy(lock = true)) }
                }
                Row_("Stop after", "then nothing goes out until you start it again") { Pick(listOf(30, 60, 120, 240).map { it to span(it) }, r.minutes) { Ft8Full.set(r.copy(minutes = it)) } }
                Row_("Or after") { Pick(listOf(0 to "No limit", 5 to "5 QSOs", 10 to "10", 25 to "25"), r.qsos) { Ft8Full.set(r.copy(qsos = it)) } }
                Row_("Both: CQ when there's nobody to answer for") { Step("${r.cqAfter} slots") { Ft8Full.set(r.copy(cqAfter = (r.cqAfter + it).coerceIn(1, 20))) } }
            }
            1 -> {
                Row_("Call first", if (r.first == CallFirst.NEW) "a new country, then who isn't in your log, then the strongest" else "") { Pick(CallFirst.entries.map { it to it.label }, r.first) { Ft8Full.set(r.copy(first = it)) } }
                Row_("Not weaker than") { Step("${r.minSnr} dB".replace('-', '−')) { Ft8Full.set(r.copy(minSnr = (r.minSnr + it).coerceIn(-26, 10))) } }
                Row_("Worked before") { Pick(WorkedRule.entries.map { it to it.label }, r.worked) { Ft8Full.set(r.copy(worked = it)) } }
                Row_("Only from") {
                    SmallButton("All", on = r.continents.isEmpty()) { Ft8Full.set(r.copy(continents = emptySet())) }
                    Ft8Pick.CONTINENTS.dropLast(1).forEach { c -> SmallButton(c, on = c in r.continents) { Ft8Full.set(r.copy(continents = if (c in r.continents) r.continents - c else r.continents + c)) } }
                }
                SwitchRow("Also who has just finished", "a station that sends RR73 or 73 to someone is free: it doesn't have to call CQ first", r.tail) { Ft8Full.set(r.copy(tail = it)) }
                Row_("Give up after", "then it leaves that station alone for 30 min") { Step("${r.giveUp} calls") { Ft8Full.set(r.copy(giveUp = (r.giveUp + it).coerceIn(1, 10))); Ft8Tx.send(always = false) } }
                SpotField("Never call", r.never.joinToString(" "), caps = true, clean = { t -> t.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' || it == '/' || it == ' ' }.let(Ft8Full::short) }) { t ->
                    Ft8Full.set(r.copy(never = t.split(' ').filter { it.isNotEmpty() }.toSet())) }
                Text("It answers a CQ for a continent only when you're in it, CQ DX only from another one, and never a contest's.", color = Dim, fontSize = 11.5.sp)
            }
            2 -> {
                SwitchRow("Follow the answers", if (run == AutoMode.OFF) "after your tap the contact goes on by itself; off: you pick every message" else "full auto always follows them; this is for your own contacts", o.auto) { Ft8Tx.set(o.copy(auto = it)) }
                Row_("CQ goes out in", "the two halves of the minute: a station you answer decides it for you") {
                    SmallButton("Quieter half", on = x.quietHalf) { Ft8Full.set(x.copy(quietHalf = !x.quietHalf, lock = false)) }
                    SmallButton("Even ${m.first}", on = !x.quietHalf && o.seq == 0) { Ft8Tx.half(0) }
                    SmallButton("Odd ${m.second}", on = !x.quietHalf && o.seq == 1) { Ft8Tx.half(1) }
                }
                PlaceRow(o, x)
                Row_("CQ") { Pick(listOf("" to "CQ", "DX" to "DX", "NA" to "NA", "EU" to "EU", "AS" to "AS", "SA" to "SA", "OC" to "OC", "POTA" to "POTA"), o.cq) { Ft8Tx.set(o.copy(cq = it)) } }
                Row_("Confirm with") { Pick(listOf(false to "RR73", true to "RRR"), o.rrr) { Ft8Tx.set(o.copy(rrr = it)) } }
            }
            3 -> {
                SwitchRow("CQ only", "calls to you always show at the right", Ft8.cqOnly.collectAsState().value) { Ft8.setCqOnly(it) }
                SwitchRow("Hide who's worked on this band", "", x.hideWorked) { Ft8Full.set(x.copy(hideWorked = it)) }
                SwitchRow("Country and distance", "amber: a country that isn't in your log", x.where) { Ft8Full.set(x.copy(where = it)) }
            }
            else -> {
                Row_("Watchdog", "without full auto: transmit goes off after this long without an answer") { Pick(listOf(3, 6, 10, 20).map { it to "$it min" }, o.watchdog) { Ft8Tx.set(o.copy(watchdog = it)) } }
                Text("What stops full auto: its time or its number of QSOs, Halt, the TX button, the Auto button, PTT or TUNE, another frequency or mode, high SWR (with SWR protection on), and closing ${m.name}.", color = Txt, fontSize = 13.sp, lineHeight = 18.sp)
                Text("It doesn't change the band. It can't hear who else is on your frequency while you send, so look at the waterfall now and then. In many countries you have to be at the radio while it runs.", color = Dim, fontSize = 12.sp, lineHeight = 16.sp)
            }
        }
    }
}
