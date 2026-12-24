// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import java.io.IOException
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * NAVTEX (docs/APPS-PLAN.md), OpenX6100's app redrawn for the phone: sea warnings and weather in SITOR-B. The receiver is in the native core
 * (apps/navtex, its commands and lines in navtex_app.h), on the phone in Direct, on the server in Remote; messages, stations, times and the
 * search are NavtexText.kt's; messages are kept on the phone, one file each. It never transmits. Main thread, but the files.
 */
internal object Navtex {
    enum class View(val label: String) { LIST("Messages"), TEXT("Text"), MAP("Map"), TIMES("Timetable") }
    /** What the list shows, which frequencies the search takes, what it does when it has found one. [area]: 0 = yours, by your grid. */
    data class Opts(val hideKinds: Set<Char> = emptySet(), val hideStations: Set<String> = emptySet(), val scan: Set<Long> = NavtexText.MAIN.map { it.first }.toSet(), val coast: Boolean = false, val stay: Boolean = false, val area: Int = 0, val small: Boolean = false)
    /** What the receiver says: [near] 0..100, how near to finding a station; [secs] heard on [hz]. */
    data class State(val there: Boolean = false, val db: Int = -99, val off: Int = 0, val near: Int = 0, val muted: Boolean = false, val hz: Long = 0, val secs: Double = 0.0)

    /** The newest heard first. */
    var messages: List<NavMsg> = emptyList()
        private set
    /** Something changed: the screen follows. */
    val version = mutableIntStateOf(0)
    val note = MutableStateFlow("" to 0L)
    val opts = MutableStateFlow(Opts())
    val view = MutableStateFlow(View.LIST)
    var state by mutableStateOf(State())
        private set
    var scan by mutableStateOf<NavtexScan?>(null)
        private set
    val map = WorldMapState()
    /** The message whose places the map shows, all of them. */
    var focus by mutableStateOf<String?>(null)
    /** Only that message, near: its places and its station. */
    var only by mutableStateOf(false)
    fun toMap(id: String) { focus = id; only = true; map.picked = null; map.mode = MapMode.AUTO; setView(View.MAP) }
    /** All that comes in, as it comes: the text, and for each character how sure it is, or 'm' for a line of ours. */
    val live = StringBuilder(); val liveSure = StringBuilder()
    private var liveAt = 0L; private var liveHz = 0L

    private var prefs: SharedPreferences? = null
    private var dir: File? = null
    private var isOpen = false
    private var loaded = false
    private var last = NavtexText.INTERNATIONAL    // the station's frequency it was on
    private var want = 0L                          // where to go once the radio is live
    private var sent = 0L                          // where it was last told to go
    private val next = LinkedHashMap<String, Long>()   // by who counted them (a server, this phone; since it started): the first piece of text not seen yet
    private var caughtUp = false                   // all from before has come
    private var askedAt = 0L
    private val waiting = ArrayList<NavPiece>()    // what came before that
    private var stateAt = 0L                       // when the receiver last said how it stands
    private var lastAt = 0L; private var lastCame = 0L   // the last piece: when it was sent by its clock, when it came by ours
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private val disk = Executors.newSingleThreadExecutor()
    private val maker = NavtexMaker(::done)

    fun init(ctx: Context) {
        val p = ctx.getSharedPreferences("navtex", Context.MODE_PRIVATE)
        prefs = p
        dir = File(ctx.filesDir, "navtex")
        fun set(k: String) = p.getStringSet(k, null)
        opts.value = Opts((p.getString("kinds", "") ?: "").toSet() - NavtexText.ALWAYS.toSet(), set("stations") ?: emptySet(), set("scan")?.mapNotNull { it.toLongOrNull() }?.toSet() ?: Opts().scan, p.getBoolean("coast", false), p.getBoolean("stay", false), p.getInt("area", 0), p.getBoolean("small", false))
        view.value = View.entries.getOrElse(p.getInt("view", 0)) { View.LIST }
        last = p.getLong("hz", last)
        for (r in (p.getString("runs", "") ?: "").split(',')) r.split(':').let { if (it.size == 2) next[it[0]] = it[1].toLongOrNull() ?: 0 }
    }
    fun set(o: Opts) {
        opts.value = o
        prefs?.edit()?.putString("kinds", o.hideKinds.joinToString(""))?.putStringSet("stations", o.hideStations)?.putStringSet("scan", o.scan.map { "$it" }.toSet())?.putBoolean("coast", o.coast)?.putBoolean("stay", o.stay)?.putInt("area", o.area)?.putBoolean("small", o.small)?.apply()
        changed()
    }
    fun setView(v: View) { view.value = v; prefs?.edit()?.putInt("view", v.ordinal)?.apply() }
    private fun keepPlace() {
        val r = maker.resume()                                     // a message that's coming in is had again from its start
        prefs?.edit()?.putString("runs", next.entries.joinToString(",") { "${it.key}:${if (it.key == r?.first) r.second else it.value}" })?.apply()
    }

    fun say(t: String) { note.value = t to System.currentTimeMillis() }
    private fun changed() { version.intValue++ }

    /** Yours, by your grid. */
    fun home(): Pair<Double, Double>? = Aprs.place(Station.grid.value)
    fun area(): Int = opts.value.area.takeIf { it > 0 } ?: NavtexText.area(home())

    // ---- open and closed

    fun open() {
        if (isOpen) return
        isOpen = true
        want = here().let { if (it > 0) it else last }
        AppRadio.open(near = 1, ritOff = true) { listOf(Radio.freq.value) }         // where to: go()
        if (loaded) begin() else disk.execute {
            val all = (dir?.listFiles() ?: emptyArray()).filter { it.name.endsWith(".txt") }.mapNotNull { f -> try { NavtexText.load(f.name.removeSuffix(".txt"), f.readText()) } catch (_: IOException) { null } }.sortedByDescending { it.last }
            main.post { if (!loaded) { loaded = true; messages = all; changed(); if (isOpen) begin() } }
        }
    }
    /** One of NAVTEX's frequencies, when the radio is on it already (or the dial says that very frequency); else 0. */
    private fun here(): Long = Radio.freq.value.let { f -> (NavtexText.MAIN.map { it.first } + NavtexText.SAFETY).firstOrNull { abs(f + NavtexText.CENTRE - it) <= 60 || abs(f - it) <= 60 } ?: 0 }
    private fun begin() {
        state = State()
        engine.appOn(ID, true)
        ask()
    }
    /** What was said since the last piece seen. What comes meanwhile waits for it: it may be from after a gap (a link that was away). */
    private fun ask() {
        caughtUp = false
        askedAt = System.currentTimeMillis()
        engine.appCmd(ID, "all" + next.entries.joinToString("") { "\t${it.key}\t${it.value}" })
    }
    fun close() {
        if (!isOpen) return
        isOpen = false
        scan = null
        want = 0
        engine.appOn(ID, false)
        keepPlace()
        AppRadio.close()
    }
    /** Remote connected or gone (any thread). */
    fun engineChanged() {
        if (engine !== Native) Native.appOn(null, false)
        main.post { if (isOpen) { if (scan == null) want = last; if (loaded) begin() } }
    }

    /** Several times a second while it's open. */
    fun poll() {
        if (!loaded) return
        AppRadio.setUp()
        val now = System.currentTimeMillis()
        if (want > 0 && AppRadio.live()) { val w = want; want = 0; if (abs(Radio.freq.value + NavtexText.CENTRE - w) > 5) go(w) }
        for (l in engine.appTake(ID).split('\n')) if (l.isNotEmpty()) line(l.split('\t'), now)
        if (!caughtUp && now - askedAt > 5000 && now - stateAt < 3000) ask()       // the answer got lost
        if (!state.there && caughtUp && now - stateAt < 3000) maker.tick(lastAt + (now - lastCame))   // not while the link is down; the two clocks needn't agree
        if (state.there && now - stateAt > 3000) state = state.copy(there = false, near = 0)     // the link, or the radio, is gone
        if (ended) { ended = false; keepPlace() }
    }

    private fun line(f: List<String>, now: Long) {
        fun s(i: Int) = f.getOrElse(i) { "" }
        fun n(i: Int) = s(i).toDoubleOrNull() ?: 0.0
        when (f[0]) {
            "s" -> {
                stateAt = now
                state = State(n(1) > 0, n(2).toInt(), n(3).toInt(), n(4).toInt(), n(5) > 0, n(6).toLong(), n(7))
                val c = scan
                if (c != null) {
                    if (Radio.status.value.locked) { scan = null; say("The search has stopped: the dial is locked") }
                    else if (state.muted || !Radio.running) { scan = null; say(if (state.muted) "The search has stopped: AF is all the way down" else "The search has stopped: the radio isn't running") }
                    else if (sent > 0 && abs(Radio.freq.value + NavtexText.CENTRE - sent) > 20 && now - moved > 1500) { scan = null; say("The search has stopped: the dial was turned") }
                    else {
                        c.step(now, state.hz - Radio.status.value.let { if (it.ritOn) it.rit else 0 }, state.secs, state.there, state.near)?.let(::go)
                        if (c.over) { scan = null; at(c.hz); say("${NavtexText.khz(c.hz)} kHz: a station") }
                    }
                } else if (state.hz > 0) NavtexText.channel(state.hz).let { if (it != last && AppRadio.live() && want == 0L) at(it) }
            }
            "t" -> {
                val p = NavPiece(s(1), n(2).toLong(), n(3).toLong(), n(4).toLong(), s(5).firstOrNull() ?: '=', s(6), s(7))
                val due = next[p.run] ?: 0
                if (p.nr < due) return
                if (caughtUp && p.nr > due) ask()
                if (caughtUp) take(p, now) else waiting.add(p)
            }
            "n" -> {
                caughtUp = true
                waiting.filter { it.run == s(1) }.sortedBy { it.nr }.forEach { take(it, now) }
                waiting.clear()
                keepPlace()
            }
        }
    }
    private fun take(p: NavPiece, now: Long) {
        if (p.nr < (next[p.run] ?: 0)) return
        next.remove(p.run); next[p.run] = p.nr + 1
        while (next.size > 7) next.remove(next.keys.first())
        lastAt = p.at; lastCame = now
        maker.piece(p)
        live(p)
        if (waiting.isEmpty() && abs(p.hz - (scan?.hz ?: 0)) < 100) scan?.characters(p.sure.count { it > '3' })
        changed()
    }
    /** The message that's coming in, as far as it is. */
    fun now(): NavMsg? = maker.now()

    private fun live(p: NavPiece) {
        fun mark(t: String) { if (live.isNotEmpty() && live.last() != '\n') { live.append('\n'); liveSure.append('m') }; live.append(t).append('\n'); liveSure.append("m".repeat(t.length + 1)) }
        val ch = NavtexText.channel(p.hz)
        if (p.what == '+' || ch != liveHz) mark("${UTC.format(Instant.ofEpochMilli(p.at).atZone(ZoneOffset.UTC))} UTC · ${NavtexText.khz(ch)} kHz")
        liveHz = ch
        if (live.isEmpty() || liveAt == 0L) liveAt = p.at
        live.append(p.text.replace('~', '\n')); liveSure.append(p.sure)
        if (live.length > 20_000) live.indexOf("\n", live.length - 16_000).let { i -> if (i > 0) { live.delete(0, i + 1); liveSure.delete(0, i + 1) } }
    }
    fun clearLive() { live.clear(); liveSure.clear(); liveAt = 0; liveHz = 0; changed() }
    /** The running text, kept among the messages. */
    fun keepLive() {
        val t = StringBuilder(); val q = StringBuilder()
        for (i in live.indices) { t.append(live[i]); q.append(if (liveSure[i] == 'm') '9' else liveSure[i]) }
        if (t.isBlank()) { say("Nothing to keep yet"); return }
        val at = liveAt.takeIf { it > 0 } ?: System.currentTimeMillis()
        put(NavMsg("${System.currentTimeMillis().toString(36)}-text", if (liveHz > 0) liveHz else last, null, null, null, at, System.currentTimeMillis(), "$t", "$q", kept = true, new = false))
        clearLive()
        say("Kept among the messages")
    }

    // ---- messages

    private var ended = false
    private fun done(m: NavMsg) {
        ended = true
        val again = messages.firstOrNull { it.id == m.id }
        if (again != null && (again.copies > 1 || again.text.length >= m.text.length)) return     // had it, whole or better
        val (old, both) = if (again != null) again to m.copy(new = again.new) else NavtexText.again(messages, m) ?: (null to m)
        put(both, old?.id)
        say(listOf(if (old != null && again == null) "Again:" else "New:", m.code, m.kind?.let { NavtexText.KINDS[it]?.first } ?: "a message").filter { it.isNotEmpty() }.joinToString(" "))
    }
    private fun put(m: NavMsg, instead: String? = null) {
        val all = (messages.filter { it.id != instead && it.id != m.id } + m).sortedByDescending { it.last }
        // the oldest go, but search and rescue and what you kept stay longer (OpenX6100 keeps D for good)
        val out = if (all.size <= MOST) emptySet() else (all.asReversed().filter { it.kind != 'D' && !it.kept } + all.asReversed().filter { it.kind == 'D' || it.kept }).take(all.size - MOST).map { it.id }.toSet()
        messages = all.filter { it.id !in out }
        val d = dir
        if (d != null) disk.execute {
            try {
                d.mkdirs()
                File(d, "${m.id}.tmp").let { it.writeText(NavtexText.save(m)); it.renameTo(File(d, "${m.id}.txt")) }
                if (instead != null && instead != m.id) File(d, "$instead.txt").delete()
                out.forEach { File(d, "$it.txt").delete() }
            } catch (e: IOException) { main.post { say("The message couldn't be kept: ${e.message}") } }
        }
        changed()
    }
    fun read(m: NavMsg) { if (m.new) put(m.copy(new = false)) }
    fun delete(ids: Set<String>) {
        messages = messages.filter { it.id !in ids }
        val d = dir
        if (d != null) disk.execute { ids.forEach { File(d, "$it.txt").delete() } }
        if (focus in ids) { focus = null; map.picked = null }
        changed()
    }
    /** Whether the list shows it. What's hidden is kept all the same. The four kinds a ship may not refuse always show. */
    fun shown(m: NavMsg, o: Opts, st: NavStation?): Boolean = m.kept || m.kind?.let { it in NavtexText.ALWAYS } == true || (m.kind == null || m.kind !in o.hideKinds) && (st == null || key(st) !in o.hideStations)
    fun key(s: NavStation) = "${s.hz}:${s.letter}:${s.name}"

    // ---- where to

    private var moved = 0L
    private fun at(hz: Long) { last = hz; prefs?.edit()?.putLong("hz", hz)?.apply() }
    /** false: it can't go there. */
    private fun go(hz: Long): Boolean {
        val dial = hz - NavtexText.CENTRE
        if (!Radio.canTune(dial)) return false
        moved = System.currentTimeMillis()
        sent = hz
        Radio.tune(dial.toDouble(), exact = true)
        return true
    }
    fun tune(hz: Long) {
        if (scan != null) { scan = null; say("The search has stopped") }
        when {
            !Radio.running -> { say("The radio isn't running"); want = hz; last = hz }
            Radio.status.value.locked -> say("The dial is locked")
            !go(hz) -> say("The radio doesn't go to ${NavtexText.khz(hz)} kHz")
            else -> at(hz)
        }
    }
    /** A tap on the waterfall: that's where the station is. */
    fun centre(audio: Int) = tune(Radio.freq.value + audio)
    /** The frequencies the search goes over. */
    fun scanList(o: Opts = opts.value): List<Long> = (o.scan + if (o.coast) NavtexText.stations.filter { it.letter == ' ' }.map { it.hz } else emptyList()).filter { Radio.canTune(it - NavtexText.CENTRE) }.distinct().sorted()
    fun search(on: Boolean) {
        if (!on) { scan = null; say("The search has stopped"); return }
        val l = scanList()
        when {
            !Radio.running -> say("The radio isn't running")
            Radio.status.value.locked -> say("The dial is locked")
            l.size < 2 -> say("Pick at least two frequencies to search: Frequency")
            else -> NavtexScan(l, last, opts.value.stay).let { want = 0; go(it.begin(System.currentTimeMillis())); scan = it }
        }
    }

    private val UTC = DateTimeFormatter.ofPattern("d MMM HH:mm", Locale.UK)
    private const val ID = "nav"
    private const val MOST = 500
}
