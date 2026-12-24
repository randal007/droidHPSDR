// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import kotlin.math.abs

/*
 * JTTY's words: who a message is from, what comes next in a contact, contest numbers and when it's logged; the rules are OpenX6100's
 * (dialog_jtty.c, Kris SP2KMO, GPL-3.0-or-later), but for who sent what. Nothing of Android in here: tested on the PC (./gradlew jttyTest).
 */

/** A message on the screen. id: the core's, or our own name for it (tx: ours); hz: its lowest tone. done: that's all of it; gap: a piece is missing.
 *  state of ours: w waits, a on the air (frame of frames), d gone out, x stopped, n not sent. */
internal data class JttyRow(val id: String, val at: Long, val hz: Int, val db: Int, val text: String, val done: Boolean = true, val gap: Boolean = false,
                            val tx: Boolean = false, val state: Char = 'd', val frame: Int = 0, val frames: Int = 0)

internal object JttyText {
    /** WSJT-X's frequencies (the dial). */
    val BANDS = listOf("160 m" to 1_839_000L, "80 m" to 3_572_000L, "40 m" to 7_078_000L, "30 m" to 10_140_000L, "20 m" to 14_090_000L, "17 m" to 18_104_000L,
        "15 m" to 21_090_000L, "12 m" to 24_920_000L, "10 m" to 28_090_000L, "6 m" to 50_160_000L)
    /** WSJT-X's function keys: M my call, H theirs, E the exchange; and what they're for. */
    val KEYS = listOf("CQ %M CQ" to "CQ", "%H %E" to "Exchange", "%H TU CQ %M CQ" to "TU", "%M" to "My call", "%H" to "Their call", "TU NOW %H %E" to "TU NOW", "%H AGN?" to "AGN?", "%E" to "Number")
    /** WSJT-X looks for JTTY between these only, and around where its operator has clicked. */
    const val LOW = 1200
    const val HIGH = 1800
    const val WIDTH = 125
    const val MAX = 80
    const val NR_MAX = 131071

    private val PLAIN = Regex("[0-9A-Z]{1,2}[0-9][A-Z]{1,3}")
    /** A callsign the function keys can carry (jtty_source.c's jtty_call_standard): no stroke, one or two before the figure, up to three letters after it. */
    fun standard(c: String) = PLAIN.matches(c) && c[0] != 'Q' && (c[0] in 'A'..'Z' || c[1] in 'A'..'Z')

    fun number(nr: Int) = "599 %03d".format(java.util.Locale.US, nr)
    /** What key 1..8 says; null: a call it needs is missing or isn't a plain one. */
    fun key(k: Int, me: String, his: String, nr: Int): String? {
        val t = KEYS[k - 1].first
        if ("%M" in t && !standard(me) || "%H" in t && !standard(his)) return null
        return expand(t, me, his, nr)
    }
    /** %M, %H (and %Q), %E in what you typed, as WSJT-X has them. */
    fun expand(t: String, me: String, his: String, nr: Int): String =
        Regex("%([MHQE])", RegexOption.IGNORE_CASE).replace(t) { m -> when (m.groupValues[1].uppercase()) { "M" -> me; "E" -> number(nr); else -> his } }

    /** from: whose message it is, to: who it's for, as far as the words tell; exch: the exchange in it, after 599. */
    data class Said(val from: String, val to: String, val cq: Boolean, val exch: String)

    /** OpenX6100 takes the first callsign for the sender's. But "W9XYZ TU CQ K1ABC CQ", the end of nearly every contact, is K1ABC's,
     *  and "W9XYZ 599 012" is said to W9XYZ. */
    fun said(text: String): Said {
        val w = text.split(' ').filter { it.isNotEmpty() }
        val x = w.indices.firstOrNull { w[it] == "599" && it + 1 < w.size && w[it + 1] != "599" }?.plus(1) ?: -1
        val e = if (x < 0 || w[x] == "...") "" else w[x]
        val calls = w.indices.filter { it != x && (standard(w[it]) || TextQso.looksCall(w[it])) }
        val cq = w.indexOf("CQ")
        if (cq >= 0) {
            // "TU K1ABC CQ" too; but the start of "W9XYZ TU CQ K1ABC CQ" isn't W9XYZ's
            val from = calls.firstOrNull { it > cq } ?: calls.firstOrNull { it == cq - 1 && w.last() == "CQ" } ?: return Said("", calls.firstOrNull()?.let { w[it] } ?: "", true, e)
            return Said(w[from], calls.firstOrNull { it < from && it < cq }?.let { w[it] } ?: "", true, e)
        }
        val de = calls.firstOrNull { it > 0 && w[it - 1] == "DE" }
        if (de != null) return Said(w[de], calls.firstOrNull { it < de }?.let { w[it] } ?: "", false, e)
        val c = calls.firstOrNull() ?: return Said("", "", false, e)
        // a call and nothing else is one who answers a CQ; with something after it, it's who that is for
        return if (w.size == 1) Said(w[c], "", false, e) else Said("", w[c], false, e)
    }
}

/** The messages, the station you've picked, the contacts under way and the contest number. now: seconds. */
internal class JttyQso(private val now: () -> Long = { System.currentTimeMillis() / 1000 }) {
    /** One you're working: sent: the number you gave it, 0 = none yet; got: theirs; called: you answered its CQ; again: it asked for yours once more;
     *  logged: only kept so that it can ask that, or you correct it. hz: where on the band your number went out. */
    class Contact(val call: String, val began: Long) { var hz = 0L; var sent = 0; var got = ""; var called = false; var again = false; var logged = false; var at = 0L }
    /** One to log. */
    data class Entry(val call: String, val nr: Int, val got: String, val began: Long, val hz: Long)
    /** A key as it would go out now; text "": why not, in [no]. */
    class Plan(val key: Int, val call: String, val nr: Int, val hz: Int, val text: String, val no: String = "")

    var me = ""
    val rows = ArrayList<JttyRow>()                // the newest last
    var hz = 1500                                  // where we send: the lowest tone
    var dial = 0L; private set                     // the dial that hz, and the rows', are from; kept while it's closed
    var serial = 1
        private set
    var sel = ""; private set                      // the picked message
    var call = ""; private set                     // ... and station
    var last = ""; private set                     // the last one given a number
    var total = 0; private set
    private val contacts = ArrayList<Contact>()
    /** A contact is done and its last message has gone out; or it hasn't. */
    var onLog: (Entry) -> Unit = {}
    var onLost: (String) -> Unit = {}

    fun contact(c: String) = contacts.firstOrNull { it.call == c }
    private fun contactFor(c: String): Contact {
        contact(c)?.let { if (it.logged && !it.again) contacts.remove(it) else return it }
        if (contacts.size == 12) contacts.removeAt(0)
        return Contact(c, now()).also(contacts::add)
    }
    fun setSerial(n: Int) { serial = if (n in 1..JttyText.NR_MAX) n else 1 }

    // ---- who's who

    /** The station a message is from: as it says, else by what was said before on the same frequency. "": can't be told. */
    fun stationOf(r: JttyRow): String {
        val s = JttyText.said(r.text)
        if (s.from.isNotEmpty() && s.from != me) return s.from
        if (s.cq) return ""
        val i = rows.indexOfFirst { it.id == r.id }.let { if (it < 0) rows.size else it }
        val before = rows.subList(0, i).asReversed().filter { abs(it.hz - r.hz) < 20 && r.at - it.at < 900 }
        if (s.to.isNotEmpty()) {
            // to somebody: from whoever calls CQ here
            if (s.to == me && call.isNotEmpty() && rows.any { it.id == sel && abs(it.hz - r.hz) < 20 }) return call
            val l = before.filter { !it.tx }.map { JttyText.said(it.text) }.filter { it.from.isNotEmpty() && it.from != me && it.from != s.to }
            return (l.firstOrNull { it.cq } ?: l.firstOrNull())?.from ?: ""
        }
        for (e in before) {                        // only a number, or words: the one who was just spoken to, or who spoke
            val b = JttyText.said(e.text)
            if (b.to.isNotEmpty() && b.to != me) return b.to
            if (!e.tx && b.from.isNotEmpty() && b.from != me) return b.from
        }
        return ""
    }
    fun toMe(r: JttyRow) = me.isNotEmpty() && !r.tx && me in r.text.split(' ')

    /** A message, or more of it. */
    fun heard(r: JttyRow) {
        val i = rows.indexOfFirst { it.id == r.id }
        if (i >= 0 && rows[i].done && rows[i].gap) return              // cut off: it isn't whole any more
        if (i >= 0) rows[i] = r else { rows.add(r); total++; trim() }
        val s = JttyText.said(r.text)
        val to = s.to.isEmpty() || s.to == me
        val from = stationOf(r)
        if (from.isEmpty()) return
        if (to) {
            val c = contact(from) ?: if (s.to == me && s.exch.isNotEmpty() && !s.cq) contactFor(from) else null
            if (c != null) {
                if (s.exch.isNotEmpty() && !c.logged) c.got = s.exch
                // it asks again, or gives its number again after yours went out: it hasn't got yours
                if (r.done && c.sent > 0 && ("AGN?" in r.text.split(' ') || c.logged && c.called && s.to == me && s.exch.isNotEmpty())) c.again = true
            }
        }
        // nobody picked: the one who calls you is: by your call, or by answering near your CQ, where nobody else calls CQ. Not before it's all there, a call
        // may be the start of "W9XYZ 599 012". Not its closing "VE7XYZ TU CQ K1ABC CQ", and one that's logged only when something didn't get through
        val open = contact(from)?.let { !it.logged || it.again || s.exch.isNotEmpty() } ?: true
        if (sel.isEmpty() && call.isEmpty() && r.done && !r.gap && !s.cq && open && (toMe(r) || to && answers(r))) pick(r, from)
    }
    private fun answers(r: JttyRow) = rows.any { it.tx && it.state in "ad" && now() - it.at < 180 && abs(r.hz - it.hz) <= 150 && JttyText.said(it.text).cq } &&
        rows.none { !it.tx && abs(it.hz - r.hz) < 20 && r.at - it.at < 180 && JttyText.said(it.text).cq }
    private fun trim() { while (rows.size > 300) rows.removeAt(0) }

    /** We start to send: what was coming in isn't heard to its end. */
    fun deaf() { for (i in rows.indices) if (!rows[i].tx && !rows[i].done) rows[i] = rows[i].copy(done = true, gap = true) }

    fun pick(r: JttyRow?, c: String = r?.let { stationOf(it) } ?: "") { sel = r?.id ?: ""; call = c }
    /** A call you typed. */
    fun work(c: String) { sel = ""; call = c.uppercase() }
    fun clear() { rows.clear(); pick(null) }
    /** Another band: nobody here is there. What's on its way out may still take back its number, nothing else. */
    fun moved() { clear(); contacts.clear(); last = ""; jobs.values.forEach { it.undo = {} } }
    /** The dial is at [f] now: everybody is that much further up or down in the sound, and who's out of it is gone. You stay with the one you're working. */
    fun at(f: Long) {
        val was = dial
        dial = f
        if (was == 0L || f == was) return
        if (Adif.band(f) != Adif.band(was)) { moved(); return }
        deaf()
        val new = rows.filter { it.tx && !it.done || it.hz - (f - was) in 200..2690 }.map { it.copy(hz = (it.hz - (f - was)).toInt()) }
        rows.clear(); rows.addAll(new)
        if (sel.isNotEmpty() && picked() == null) pick(null)
        else if (call.isNotEmpty() && hz - (f - was) in 200..2690) hz = (hz - (f - was)).toInt()
    }
    /** Its number, typed: also to correct one that's logged. */
    fun setGot(t: String) { if (call.isNotEmpty()) (contact(call) ?: contactFor(call)).got = t.uppercase() }
    fun picked() = rows.firstOrNull { it.id == sel }
    /** Your frequency onto the picked station's. */
    fun onto() { picked()?.takeIf { !it.tx }?.let { hz = it.hz } }

    // ---- what to send

    /** What Next sends: 1..8. Calling: CQ, the exchange, TU; answering: your call, then your exchange. */
    fun next(): Int {
        if (call.isEmpty()) return 1
        val c = contact(call)
        if (c != null && c.logged) {
            if (c.again) return if (c.called) 8 else 2
            // its number once more: it hasn't got your TU (which isn't logged twice)
            if (!c.called && picked()?.let { JttyText.said(it.text) }?.let { it.exch.isNotEmpty() && !it.cq } == true) return 3
        }
        else if (c != null && c.called) return if (c.got.isNotEmpty()) 8 else 4
        else if (c != null && c.sent > 0) return if (c.again) 2 else if (c.got.isNotEmpty()) 3 else 7
        val s = picked()?.let { JttyText.said(it.text) }
        return if (s != null && s.cq && s.from == call) 4 else 2
    }

    fun plan(key: Int): Plan {
        val c = contact(call)
        val nr = if (c != null && c.logged && c.again) c.sent else if (key == 6 && last.isNotEmpty() && last != call && contact(last)?.let { it.sent > 0 && !it.logged } == true) up(serial) else serial
        val at = if (key == 4) picked()?.takeIf { !it.tx }?.hz ?: hz else hz
        val t = JttyText.key(key, me, call, nr)
        if (t != null) return Plan(key, call, nr, at, t)
        val tmpl = JttyText.KEYS[key - 1].first
        return Plan(key, call, nr, at, "", when {
            "%M" in tmpl && !JttyText.standard(me) -> "$me doesn't fit JTTY's keys (no stroke, 6 at most): type it instead"
            call.isEmpty() -> if (sel.isEmpty()) "Pick a station first: tap its message" else "Whose message that is can't be told: tap a callsign"
            else -> "$call doesn't fit JTTY's keys (no stroke, 6 at most): type it instead"
        })
    }
    private fun up(n: Int) = if (n >= JttyText.NR_MAX) 1 else n + 1

    /** One on its way out: what to log when it has gone, what to take back when it hasn't. */
    private class Job(val logs: List<Contact>, val number: () -> Unit, var undo: () -> Unit)
    private val jobs = HashMap<String, Job>()

    /** It's handed to the core as [tag]; what follows from that (the next number, who's picked) holds at once. */
    fun sending(tag: String, p: Plan) {
        rows.add(JttyRow(tag, now(), p.hz, 0, p.text, done = false, tx = true, state = 'w'))
        trim()
        hz = p.hz
        val logs = ArrayList<Contact>()
        val undo = ArrayList<() -> Unit>()
        val was = serial
        val wasSel = sel
        val wasCall = call
        val wasLast = last
        fun nr(n: Int) { serial = n }
        fun leave() { pick(null); undo.add { if (sel.isEmpty() && call.isEmpty() && (wasSel.isEmpty() || rows.any { it.id == wasSel })) { sel = wasSel; call = wasCall } } }
        val gives = p.key == 2 || p.key == 6 || p.key == 8 || p.key == 0 && JttyText.number(p.nr) in p.text
        if (p.key == 4 && p.call.isNotEmpty()) contactFor(p.call).called = true
        if (gives && p.call.isNotEmpty()) {
            val before = contact(p.call)
            val c = contactFor(p.call)
            val had = c.sent
            val again = c.again
            c.sent = p.nr
            c.again = false
            if (!c.logged) c.hz = dial + p.hz
            undo.add { c.sent = had; c.again = again; if (before == null && had == 0 && c.got.isEmpty()) contacts.remove(c); last = wasLast }
            last = p.call
            if (c.logged) leave()                  // the same number once more: it's in the log
            else {
                if (p.key == 6) {
                    if (wasLast != p.call) contact(wasLast)?.takeIf { it.sent > 0 && !it.logged }?.let(logs::add)
                    if (p.nr != serial) nr(p.nr)
                }
                if (p.key == 8 && c.called && c.got.isNotEmpty()) { logs.add(c); nr(up(serial)); leave() }
            }
        }
        if (p.key == 3) {
            contact(p.call)?.takeIf { it.sent > 0 && !it.logged }?.let { logs.add(it); nr(up(serial)) }
            leave()
        }
        if (p.key == 1) pick(null)
        val used = serial
        jobs[tag] = Job(logs, { if (serial == used) serial = was }) { undo.asReversed().forEach { it() } }
    }

    /** The core says how it goes with one of ours. */
    fun state(tag: String, state: Char, frame: Int, frames: Int, text: String) {
        val i = rows.indexOfFirst { it.id == tag }
        if (i >= 0) rows[i] = rows[i].let { r -> r.copy(state = if (state in "cfe") 'n' else state, frame = frame, frames = frames, text = text.ifEmpty { r.text }, done = state !in "wa", at = if (state == 'a' && r.state == 'w') now() else r.at) }
        if (state in "wa") return
        val j = jobs.remove(tag) ?: return
        if (state == 'd') j.logs.forEach { log(it) }
        else { j.number(); j.undo(); j.logs.forEach { onLost(it.call) } }
    }
    /** The core went away with whatever it had. */
    fun lost() { rows.filter { it.tx && !it.done }.forEach { state(it.id, if (it.state == 'a') 'x' else 'n', it.frame, it.frames, it.text) }; jobs.keys.toList().forEach { state(it, 'n', 0, 0, "") } }
    fun waiting() = rows.count { it.tx && it.state == 'w' }

    private fun log(c: Contact) {
        if (c.logged) return
        c.logged = true
        c.at = now()
        if (last == c.call) last = ""
        onLog(Entry(c.call, c.sent, c.got, c.began, if (c.hz > 0) c.hz else dial + hz))
    }
    /** The picked station, or the last one worked, now; again within ten minutes: corrected, later: worked again. false: there's none. */
    fun logNow(): Boolean {
        val who = call.ifEmpty { last }
        if (who.isEmpty()) return false
        val old = contact(who)
        val c = if (old != null && old.logged && now() - old.at > 600) {
            contacts.remove(old)
            contactFor(who).also { it.sent = old.sent; it.got = old.got }
        } else old ?: contactFor(who)
        c.logged = false
        val used = c.sent == serial
        log(c)
        if (used) serial = up(serial)
        return true
    }
}
