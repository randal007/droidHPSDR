// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/*
 * FT8's full auto (Randal, 2026-12-25; after Auto CQ, Auto Call and Pounce in WSJT-Z by SQ9FVE; no code of it): whom to call, and when to call CQ. The QSO
 * itself is the core's (ft8_qso.c), as when you tap. Nothing of Android in here: tested on the PC (./gradlew ft8AutoTest).
 * Ft8Full.kt gives it what's heard and does what it says.
 */

/** short: on the button in the bottom row, "Auto: Hunt". */
enum class AutoMode(val label: String, val short: String, val sub: String) {
    OFF("Off", "off", ""), CQ("Call CQ", "CQ", "answers who comes back"),
    HUNT("Hunt", "Hunt", "answers CQs by itself"), BOTH("Both", "Both", "hunts, CQ when quiet")
}
enum class CallFirst(val label: String) { NEW("New ones"), STRONG("Strongest"), FAR("Farthest") }
enum class WorkedRule(val label: String) { BAND("Skip on this band"), ANY("Skip"), CALL("Call") }

/** What the operator set. continents: empty = all. giveUp: calls without an answer. minutes: how long it may run. qsos: 0 = no limit.
 *  cqAfter: slots with nobody to call until Both calls CQ. tail: also who has just finished with someone (WSJT-Z: "Treat 73's as CQ"). */
data class AutoRules(val first: CallFirst = CallFirst.NEW, val minSnr: Int = -16, val worked: WorkedRule = WorkedRule.BAND, val continents: Set<String> = emptySet(),
                     val never: Set<String> = emptySet(), val giveUp: Int = 4, val minutes: Int = 60, val qsos: Int = 0, val cqAfter: Int = 2, val tail: Boolean = false)

/** A station heard in the slot that's just over. word: what stands after its CQ (DX, POTA), "" nothing, null: it isn't calling CQ.
 *  done: it has just finished with someone (RR73, 73). toMe: it calls you, or answers you. km: null = not known. */
data class Cand(val call: String, val hz: Int, val snr: Int, val slot: Int, val text: String, val word: String?, val done: Boolean, val toMe: Boolean,
                val km: Double?, val continent: String, val newCountry: Boolean, val workedBand: Boolean, val workedAny: Boolean)

object Ft8Pick {
    val CONTINENTS = listOf("NA", "SA", "EU", "AF", "AS", "OC", "AN")
    private val ANYBODY = setOf("", "POTA", "SOTA", "IOTA", "WWFF", "QRP", "YL", "QRZ")
    private val DONE = setOf("RR73", "RRR", "73")

    /** CQ DX K1ABC: DX; CQ K1ABC: ""; not a CQ: null. */
    fun word(text: String): String? {
        val w = text.trim().split(Regex("\\s+")).map(Ft8Text::bare)
        if (w[0] != "CQ" || w.size < 2) return null
        return if (Ft8Text.isCall(w[1])) "" else w[1]
    }
    fun done(text: String): Boolean = text.trim().split(Regex("\\s+")).let { it.size == 3 && it[2] in DONE }
    /** Calls you or gives you a report: someone to answer. (RR73 and 73 belong to a QSO that was.) */
    fun callsMe(text: String): Boolean = text.trim().split(Regex("\\s+")).let { it.size in 2..3 && it.getOrNull(2) !in DONE }

    /** Is a CQ meant for you? CQ EU from Europe or not, CQ DX from another continent. What isn't known (a country, a contest) isn't answered by itself. */
    fun meant(word: String, mine: String, theirs: String): Boolean = when {
        word in ANYBODY || word.length == 3 && word.all { it.isDigit() } -> true        // CQ 290: they listen where they call too
        word == "DX" -> mine.isNotEmpty() && theirs.isNotEmpty() && mine != theirs
        word in CONTINENTS -> mine == word
        else -> false
    }

    fun never(call: String, r: AutoRules) = call in r.never || call.split('/').any { it in r.never }

    /** May it be called by itself? */
    fun may(c: Cand, r: AutoRules, mine: String): Boolean = (if (c.word != null) meant(c.word, mine, c.continent) else r.tail && c.done) && c.snr >= r.minSnr && !never(c.call, r) &&
        (r.continents.isEmpty() || c.continent in r.continents) &&
        when (r.worked) { WorkedRule.BAND -> !c.workedBand; WorkedRule.ANY -> !c.workedAny; WorkedRule.CALL -> true }

    fun best(l: List<Cand>, r: AutoRules): Cand? = when (r.first) {
        CallFirst.STRONG -> l.maxByOrNull { it.snr }
        CallFirst.FAR -> l.maxWithOrNull(compareBy({ it.km ?: -1.0 }, { it.snr }))
        // a new country, then one never worked, then the strongest
        CallFirst.NEW -> l.maxWithOrNull(compareBy({ it.newCountry }, { !it.workedAny }, { it.snr }))
    }

    /** Which half has fewer signals; null: one of them wasn't heard. heard: the half (0, 1) and how many, a slot each. */
    fun quieter(heard: List<Pair<Int, Int>>): Int? {
        val (a, b) = (0..1).map { h -> heard.filter { it.first == h }.map { it.second }.average() }
        return if (a.isNaN() || b.isNaN()) null else if (a <= b) 0 else 1
    }
}

/** Full auto, from its start to its end; also what waits for one station with full auto off. Times: ms. */
class Ft8Auto(mode: AutoMode, val began: Long, stops0: Int) {
    /** Changed while it runs: the time, the QSOs and who is left alone stay. */
    var mode = mode
    /** The core's state (Ft8Tx.State), what of it counts here. step: ft8_qso.h QS_*. */
    data class Core(val armed: Boolean, val step: Int, val dx: String, val hold: Boolean, val stops: Int, val why: Int)

    sealed interface Act {
        data object None : Act
        data class Call(val c: Cand) : Act
        data object Cq : Act
        data object Clear : Act                       // give this one up, nobody instead
        data class End(val why: Int) : Act            // the core's reason; 0 = the time or the number of QSOs is reached
    }

    var qsos = 0; private set
    private var stops = stops0
    private var quietUntil = 0L                       // a command is on its way: the state is still the old one (Remote)
    private var idleSince = began
    private var holdSince = 0L
    private var dx = ""
    private val leave = HashMap<String, Long>()       // call to until when it's left alone

    fun logged(call: String, t: Long) { qsos++; leaveAlone(call, t) }
    /** The operator called someone: nobody else until the core says so. */
    fun asked(call: String, t: Long) { dx = call; holdSince = 0; idleSince = t; quietUntil = t + QUIET }
    fun leaveAlone(call: String, t: Long) { if (call.isNotEmpty()) leave[call] = t + LEAVE }
    fun endsAt(r: AutoRules) = began + r.minutes * 60_000L
    fun over(t: Long, r: AutoRules) = mode != AutoMode.OFF && (t >= endsAt(r) || r.qsos > 0 && qsos >= r.qsos)

    /** wait: the one station to call as soon as it's free, "" = none. fresh: heard in the slot that's just over, at the time to answer it; else empty. */
    fun next(t: Long, slotMs: Long, s: Core, r: AutoRules, wait: String, fresh: List<Cand>, mine: String): Act {
        if (t < quietUntil) return Act.None
        if (s.dx.isNotEmpty()) dx = s.dx
        if (s.stops != stops) {
            stops = s.stops
            when (s.why) {
                DONE -> { leaveAlone(dx, t); idleSince = t }
                NO_ANSWER -> { leaveAlone(dx, t); idleSince = t }
                else -> if (!s.armed) return Act.End(s.why)      // PTT, SWR, another frequency, the watchdog: the operator's again
            }
        }
        val calling = s.armed && s.step == Ft8Tx.CALL
        val qso = s.armed && s.step != Ft8Tx.NONE && s.step != Ft8Tx.CQ && !calling
        if (qso) { holdSince = 0; idleSince = t; return Act.None }
        val others = fresh.filter { it.call != s.dx || !calling }
        if (wait.isNotEmpty()) others.firstOrNull { it.call == wait && (it.word != null || it.done || it.toMe) }?.let { return call(it, t) }
        if (mode == AutoMode.OFF) return Act.None
        if (over(t, r)) return Act.End(0)
        // someone calls you: a sure one. (After a CQ the core answers them itself.)
        if (!(s.armed && s.step == Ft8Tx.CQ)) others.filter { it.toMe && Ft8Pick.callsMe(it.text) && !Ft8Pick.never(it.call, r) }.maxByOrNull { it.snr }?.let { return call(it, t) }
        val hunt = if (mode == AutoMode.CQ) null else Ft8Pick.best(others.filter { !it.toMe && (leave[it.call] ?: 0) < t && Ft8Pick.may(it, r, mine) }, r)
        if (calling) {
            idleSince = t
            if (!s.hold) { holdSince = 0; return Act.None }
            // it answered someone else: another one, or wait for it a little
            if (holdSince == 0L) holdSince = t
            if (hunt != null) return call(hunt, t)
            if (t - holdSince > HOLD * slotMs) { holdSince = 0; quietUntil = t + QUIET; return Act.Clear }
            return Act.None
        }
        holdSince = 0
        if (hunt != null) return call(hunt, t)
        if (!s.armed && (mode == AutoMode.CQ || mode == AutoMode.BOTH && t - idleSince >= r.cqAfter * slotMs)) { quietUntil = t + QUIET; return Act.Cq }
        return Act.None
    }

    private fun call(c: Cand, t: Long): Act { dx = c.call; holdSince = 0; idleSince = t; quietUntil = t + QUIET; return Act.Call(c) }

    companion object {
        const val LEAVE = 30 * 60_000L
        const val HOLD = 6                            // slots
        const val QUIET = 1500L
        const val DONE = 20; const val NO_ANSWER = 21 // app_tx.h FTS_*

        /** Is it the time to answer who was heard in the slot that began at start (once all of it is decoded)? From half a second before it ends to a good way into the next. */
        fun inTime(start: Long, slotMs: Long, t: Long) = t - start in slotMs - 500..slotMs + slotMs * 2 / 5
    }
}

/** When a slot (hhmmss, FT4's 7.5 is 7) heard within the last hours began, ms UTC. */
internal fun slotStart(slot: Int, now: Long, period: Double): Long {
    val day = 86_400_000L
    val sec = slot / 10000 * 3600 + slot / 100 % 100 * 60 + slot % 100
    val start = (kotlin.math.ceil(sec / period - 1e-6) * period * 1000).toLong()
    return now - Math.floorMod(now - start, day).let { if (it > day - 60_000) it - day else it }     // clocks a little apart
}
