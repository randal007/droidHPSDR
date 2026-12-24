// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/*
 * The CW reader's text: whose it is, the callsigns in it, what the abbreviations mean, and the lines of apps/cwread/cw_app.h put together
 * into stations. Nothing of Android in here: tested on the PC (./gradlew cwTest).
 */

/** A stretch of text without a pause. A letter is one sign, as in cw_read.h (k <SK>, n <KN>, a <AS>); [sure] has '1' or '0' for each. */
internal class CwLine(val at: Long, var hz: Long, var last: Long, val text: StringBuilder = StringBuilder(), val sure: StringBuilder = StringBuilder())

/** Somebody sending. [tone] on the waterfall, [hz] on the air; [idle] seconds since the last letter; [live] = the receiver still follows it. */
internal class CwStation(val key: String, val id: Int) {
    val lines = ArrayList<CwLine>()
    var tail = ""; var tailSure = ""                // what may still change
    var tone = 0f; var hz = 0L; var wpm = 0; var db = 0; var idle = 0; var main = false; var picked = false; var live = false
    var last = 0L                                  // when something came, by the phone's clock
    var call = ""
    val size get() = lines.sumOf { it.text.length }
    /** The end of it, as signs and how sure. */
    fun end(n: Int): Pair<String, String> {
        val t = StringBuilder(tail); val q = StringBuilder(tailSure)
        for ((i, l) in lines.asReversed().withIndex()) { if (t.length >= n) break; if (i > 0 && t.isNotEmpty() && t[0] != ' ') { t.insert(0, ' '); q.insert(0, '1') }; t.insert(0, l.text); q.insert(0, l.sure) }
        return t.takeLast(n).toString() to q.takeLast(n).toString()
    }
}

/** The receiver's lines into stations. Pieces are numbered: after a break in the link only what's missing is asked for, and nothing comes twice. */
internal class CwStore(private val ask: (String) -> Unit) {
    class Now(val muted: Boolean, val sending: Boolean, val load: Int, val hz: Long, val pitch: Int, val lsb: Boolean)
    val stations = ArrayList<CwStation>()
    var now: Now? = null
        private set
    var stateAt = 0L; private set                  // when it last said how it stands
    /** Settled text that came new, for the file: not what was in there before the app was restarted ([filed]). */
    var onText: (CwStation, CwLine, Int) -> Unit = { _, _, _ -> }
    private var run = ""
    private val next = LinkedHashMap<String, Long>()
    private val filed = LinkedHashMap<String, Long>()
    /** The number of the piece [onText] is told of. */
    var nr = 0L; private set
    /** How far it has come, to be kept, and given back at the next start of the app. [open]: what isn't in the file yet, run to piece. The run used last is last. */
    fun place(open: Map<String, Long> = emptyMap()) = ((filed - next.keys) + next).entries.toList().takeLast(7).joinToString(",") { "${it.key}:${minOf(it.value, open[it.key] ?: it.value)}" }
    fun place(t: String) { for (r in t.split(',')) r.split(':').let { if (it.size == 2) filed[it[0]] = it[1].toLongOrNull() ?: 0 } }
    private var caughtUp = false
    private var askedAt = 0L
    private val waiting = ArrayList<List<String>>()

    /** Everything since the last piece seen. What comes meanwhile waits for it. */
    fun begin(ms: Long) {
        caughtUp = false
        askedAt = ms
        ask("all" + next.entries.joinToString("") { "\t${it.key}\t${it.value}" })
    }
    fun tick(ms: Long) {
        if (!caughtUp && ms - askedAt > 5000 && ms - stateAt < 3000) begin(ms)       // the answer got lost
        if (ms - stateAt > 3000) { now = null; stations.forEach { it.live = false; it.main = false } }
        stations.removeAll { !it.live && !it.picked && ms - it.last > 1_200_000 }
        while (stations.size > MOST) stations.remove(stations.filter { !it.live }.minByOrNull { it.last } ?: break)
    }
    fun clear() { stations.removeAll { !it.live }; stations.forEach { it.lines.clear(); it.tail = ""; it.tailSure = ""; it.call = "" } }

    private fun of(run: String, id: Int): CwStation = "$run:$id".let { k -> stations.firstOrNull { it.key == k } ?: CwStation(k, id).also { stations.add(it) } }

    fun line(f: List<String>, ms: Long) {
        fun s(i: Int) = f.getOrElse(i) { "" }
        when (f[0]) {
            "t" -> {
                val nr = s(2).toLongOrNull() ?: return
                val due = next[s(1)] ?: 0
                if (nr < due) return
                if (caughtUp && nr > due) begin(ms)
                if (caughtUp) take(f, nr, ms) else waiting.add(f)
            }
            "n" -> {
                caughtUp = true
                run = s(1)
                val l = waiting.filter { it[1] == run }.sortedBy { it[2].toLong() }
                waiting.clear()
                l.forEach { take(it, it[2].toLong(), ms) }
                next[run] = maxOf(next[run] ?: 0, s(2).toLongOrNull() ?: 0)
            }
            "l" -> if (caughtUp) stations.firstOrNull { it.key == "$run:${s(1)}" }.let { it ?: if (s(2).isNotBlank()) of(run, s(1).toIntOrNull() ?: return) else null }?.let {
                it.tail = s(2); it.tailSure = s(3).padEnd(it.tail.length, '0'); if (it.tail.isNotEmpty()) it.last = ms
            }
            "s" -> {
                stateAt = ms
                now = Now(s(1) == "1", s(2) == "1", s(3).toIntOrNull() ?: 0, s(4).toLongOrNull() ?: 0, s(5).toIntOrNull() ?: 0, s(6) == "1")
                if (!caughtUp) return
                val there = HashSet<String>()
                for (x in s(7).split(';')) {
                    val v = x.split(',')
                    val st = of(run, v[0].toIntOrNull() ?: continue)
                    fun n(i: Int) = v.getOrNull(i)?.toFloatOrNull() ?: 0f
                    there.add(st.key)
                    st.live = true; st.main = n(1) > 0; st.picked = n(2) > 0; st.tone = n(3); if (n(4) > 0) st.wpm = n(4).toInt(); st.db = n(5).toInt(); st.idle = n(6).toInt()
                    st.hz = now!!.let { it.hz + (st.tone.toLong() - it.pitch) * if (it.lsb) -1 else 1 }
                    if (st.last == 0L) st.last = ms
                }
                for (st in stations) if (st.key !in there) { st.live = false; st.main = false; st.picked = false; if (st.tail.isNotEmpty()) { st.tail = ""; st.tailSure = "" } }
                stations.removeAll { !it.live && it.lines.isEmpty() }
            }
        }
    }
    private fun take(f: List<String>, nr: Long, ms: Long) {
        if (nr < (next[f[1]] ?: 0)) return
        next.remove(f[1]); next[f[1]] = nr + 1
        while (next.size > 7) next.remove(next.keys.first())
        val st = of(f[1], f.getOrNull(3)?.toIntOrNull() ?: return)
        val at = f.getOrNull(4)?.toLongOrNull() ?: ms
        val hz = f.getOrNull(5)?.toLongOrNull() ?: 0
        val t = f.getOrElse(6) { "" }
        val q = f.getOrElse(7) { "" }.padEnd(t.length, '0')
        if (hz > 0) st.hz = hz
        st.last = maxOf(st.last, minOf(ms, at))
        var l = st.lines.lastOrNull()
        if (t.isBlank() && (l == null || at - l.last > PAUSE)) return
        if (l == null || at - l.last > PAUSE || (l.text.length > 1500 && l.text.last() == ' ')) l = CwLine(at, hz, at).also { st.lines.add(it) }
        val from = l.text.length
        val skip = if (from == 0) t.length - t.trimStart().length else 0
        l.text.append(t, skip, t.length); l.sure.append(q, skip, t.length); l.last = at
        while (st.lines.size > 1 && st.size > 30_000) st.lines.removeAt(0)
        // it comes out of the tail: that says so itself a moment later
        if (st.tail.startsWith(t)) { st.tail = st.tail.drop(t.length); st.tailSure = st.tailSure.drop(t.length) } else { st.tail = ""; st.tailSure = "" }
        CwText.sender(st.lines)?.let { st.call = it }
        this.nr = nr
        if (nr >= (filed[f[1]] ?: 0)) onText(st, l, from)
    }
    companion object { const val PAUSE = 14_000L; const val MOST = 40 }
}

internal object CwText {
    private val SIGNS = mapOf('k' to "<SK>", 'n' to "<KN>", 'a' to "<AS>")
    /** As one reads it: "K1ABC DE W1XYZ <KN>". */
    fun shown(c: Char): String = SIGNS[c] ?: c.toString()
    fun shown(t: CharSequence) = buildString { for (c in t) append(shown(c)) }

    // a report run together with the word before it looks like one
    private val NOT = Regex("[A-Z]{1,2}5(?:NN|N9|9N|TT|N)|[A-Z]{1,2}[0-9]{2,}(?:HZ|KHZ|MHZ|EL|WPM|W|M|FT|C|F)")
    fun looksCall(w: String) = TextQso.looksCall(w) && !NOT.matches(w) && w.length in 3..12

    /** The callsign at the end of a tapped or read word, without what the space got lost before: "DEK1ABC" is K1ABC. */
    fun callIn(w: String): String? {
        val t = w.trim('/', '?', '.', ',', '=', '+')
        if (t.startsWith("DE") && t.length > 5 && looksCall(t.drop(2))) return t.drop(2)
        return t.takeIf(::looksCall)
    }

    /** Whose text this is: the last one who called CQ or said DE; else a callsign sent more than once. */
    fun sender(lines: List<CwLine>): String? {
        var by: String? = null
        val seen = LinkedHashMap<String, Int>()
        for (l in lines.takeLast(12)) {
            var before = ""; var before2 = ""
            var at = 0
            for (w in l.text.toString().split(' ')) {
                val c = if (w.endsWith('/') || l === lines.last() && at + w.length == l.text.length) null else callIn(w)      // the last word may go on
                if (c != null && l.sure.substring(at, at + w.length).count { it == '1' } * 2 > w.length) {
                    seen[c] = (seen[c] ?: 0) + 1
                    if (before == "DE" || before == "CQ" || before == "TEST" && before2 == "CQ" || w.startsWith("DE") && c != w) by = c
                }
                if (w.isNotEmpty() && c == null) { before2 = before; before = w } else if (c != null && before != "DE") before = c      // "DE K1ABC K1ABC"
                at += w.length + 1
            }
        }
        val c = by ?: seen.entries.filter { it.value > 1 }.maxByOrNull { it.value }?.key ?: return null
        return whole(c, seen)
    }
    /** "G4XY Z": a gap too long, once. The whole one was there too, as often or more. */
    private fun whole(c: String, seen: Map<String, Int>) = seen.entries.filter { it.key.startsWith(c) && it.key.length <= c.length + 2 && '/' !in it.key.drop(c.length) && it.value >= (seen[c] ?: 0) }.maxByOrNull { it.key.length }?.key ?: c
    /** A tapped callsign as it was sent the other times. */
    fun whole(c: String, lines: List<CwLine>): String = whole(c, lines.flatMap { it.text.split(' ') }.mapNotNull(::callIn).groupingBy { it }.eachCount())

    /** One line for the file: when, where, who, what. */
    fun fileLine(utc: String, hz: Long, call: String, text: String) = "$utc UTC  ${"%.2f".format(java.util.Locale.US, hz / 1000.0)} kHz  ${call.ifEmpty { "?" }}: ${shown(text).trim()}\n"

    // ---- what it means

    private val WORDS: Map<String, String> = """
AA all after|AB all before|ABT about|ADR address|AGN again|ANT antenna|BCNU be seeing you|BK break: over to you, no callsigns|BN between|BTU back to you|C yes|CFM I confirm|CK check|CL closing the station|CLG calling|CPY copy|CQ calling anyone
CONDX conditions on the band|CUL see you later|CUAGN see you again|CU see you|CW Morse|DE from: the callsign of the one who sends follows|DR dear|DX a far station|EL elements (of the antenna)|ES and|FB fine: well done|FER for|FM from
GA good afternoon, or go ahead|GB goodbye, God bless|GD good day|GE good evening|GL good luck|GM good morning|GN good night|GND ground|GUD good|HI laughing|HNY happy new year|HPE hope|HR here, or hear|HRD heard|HV have|HW how do you copy?|HW? how do you copy?
INFO information|K over: anyone may answer|KW kilowatt|LID a poor operator|LOG logbook|LSN listen|MNI many|MSG message|MX merry Christmas|N no, or nine|NIL nothing heard|NR number|NW now|OB old boy|OC old chap|OK all right|OM old man: any man on the air|OP operator: the name follows|OT old timer
PSE please|PWR power|R received|RCVR receiver|RIG the radio|RPT repeat, or report|RPRT report|RST report: readable, strong, tone|RX receiver|SIG signal|SIGS signals|SKED an arranged contact|SN soon|SRI sorry|STN station|TEST a contest: calling anyone|TKS thanks|TMW tomorrow|TNX thanks|TRX transceiver|TU thank you|TX transmitter
UFB ultra fine|UP listening higher up|UR your, or you are|VERT vertical antenna|VY very|WID with|WKD worked|WKG working|WPM words a minute|WL well, or will|WX weather|XCVR transceiver|XMAS Christmas|XMTR transmitter|XYL wife|YL a woman on the air|YR year
33 love, between women|44 for the parks (WWFF)|55 much success|72 best wishes, low power|73 best wishes|88 love and kisses|5NN report 599|599 readable, very strong, clean tone|PARK a park: Parks on the Air|POTA Parks on the Air|SOTA Summits on the Air|REF reference number|QRPP very low power|FISTS a Morse club|SKCC a straight key club: a number follows|NAME my name is|EE goodbye, two dots
= a break between two thoughts|+ end of the message|<SK> end of the contact|<KN> over, only to the one named|<AS> wait"""
        .trim().split('|', '\n').associate { it.substringBefore(' ') to it.substringAfter(' ') }

    private val Q: Map<String, String> = """
QRA the name of the station|QRG exact frequency|QRK how readable|QRL busy|QRM disturbed by other stations|QRN disturbed by static|QRO high power|QRP low power|QRQ send faster|QRS send slower|QRT stops sending, closing|QRU nothing more to say|QRV ready|QRX wait
QRZ who is calling|QSA signal strength|QSB fading|QSD bad keying|QSK can hear between the dots|QSL received, or a contact card|QSO contact|QSP pass on|QST to all|QSX listening on another frequency|QSY change frequency|QTC messages to pass on|QTH the place|QTR the time"""
        .trim().split('|', '\n').associate { it.substringBefore(' ') to it.substringAfter(' ') }

    private val CUT = mapOf('T' to '0', 'O' to '0', 'A' to '1', 'U' to '2', 'V' to '3', 'E' to '5', 'N' to '9')
    private val RST = Regex("[1-5][1-9N][1-9N]")

    /** What a word means, or null. */
    fun explain(word: String): String? {
        val w = word.trimEnd('.', ',').let { if (it.length > 1 && it.last() == '?' && it != "HW?") it.dropLast(1) else it }
        val asks = word.length > 1 && word.endsWith("?")
        WORDS[w]?.let { return "$w: $it" }
        Q[w]?.let { return if (asks) "$w?: a question: $it?" else "$w: $it" }
        if (RST.matches(w)) return w.map { if (it == 'N') '9' else it }.let { "$w: report ${it.joinToString("")}: readable ${it[0]} of 5, strength ${it[1]} of 9, tone ${it[2]} of 9" }
        if (w.length in 2..4 && (w.any { it.isDigit() } || w.length == 3 && w.all { it == 'T' || it == 'N' }) && w.all { it.isDigit() || it in CUT } && w.any { it in CUT })
            return "$w: a number with short digits, ${w.map { CUT[it] ?: it }.joinToString("")}"
        return null
    }
}
