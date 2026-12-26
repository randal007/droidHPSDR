// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.util.Locale

/*
 * Hellschreiber's paper (docs/APPS-PLAN.md): the columns as the core sends them (apps/text/hell_mode.c), where a line ends, and the callsigns on it.
 * Nothing of Android in here: tested on the PC (./gradlew hellTest).
 */

/** A submode: id as in hell_kinds.c; width: Hz; shift: between its two tones, 0 = one; cps: characters a second, about; sub: ADIF's submode. */
internal class HellKind(val id: String, val name: String, val group: String, val width: Int, val shift: Int, val cps: Double, val sub: String, val note: String) {
    /** Keyed on and off: there's no other way round. */
    val keyed get() = shift == 0 && !tones && !id.startsWith("psk")
    val tones get() = id == "smt" || id == "cmt"
    /** Its edges can be chosen. */
    val edges get() = keyed || id.startsWith("duplo")
}

internal object HellKinds {
    const val USUAL = "THE USUAL ONES"
    const val SLOW = "SLOW, FOR WEAK SIGNALS"
    const val FAST = "FAST AND WIDE, FOR VHF"
    const val MORE = "MORE TONES"
    val all = listOf(
        HellKind("feld", "Feld-Hell", USUAL, 250, 0, 2.5, "", "The original, keyed like Morse, and what nearly everybody uses."),
        HellKind("fm105", "FM 105", USUAL, 170, 55, 2.5, "FSKH105", "Full power all the time and better in noise and fading than Feld-Hell. Needs careful tuning: Snap."),
        HellKind("fm245", "FM 245", USUAL, 300, 123, 2.5, "FSKH245", "As FM 105, twice as sharp and as wide."),
        HellKind("psk105", "PSK 105", USUAL, 210, 0, 2.5, "PSKHELL", "The phase turns instead of the tone. Good in noise; dislikes disturbed paths."),
        HellKind("psk245", "PSK 245", USUAL, 490, 0, 2.5, "PSKHELL", "As PSK 105, sharper and wider."),
        HellKind("slow", "Slow", SLOW, 32, 0, 0.31, "SLOWHELL", "Feld-Hell at an eighth of the speed: a letter takes three seconds."),
        HellKind("msk31", "MSK 31", SLOW, 52, 16, 0.75, "FMHELL", "Narrow as PSK31 and good far under the noise; a letter in a little over a second."),
        HellKind("msk63", "MSK 63", SLOW, 100, 31, 1.5, "FMHELL", "As MSK 31, twice as fast."),
        HellKind("press", "Press", FAST, 500, 0, 5.0, "", "Feld-Hell at twice the speed, as the news agencies had it."),
        HellKind("hell80", "Hell 80", FAST, 800, 300, 5.0, "HELL80", "After the Siemens Hell 80 machine, two tones 300 Hz apart."),
        HellKind("x5", "X5", FAST, 1250, 0, 12.5, "HELLX5", "Five times Feld-Hell."),
        HellKind("x9", "X9", FAST, 2250, 0, 22.5, "HELLX9", "Nine times Feld-Hell, as wide as a voice."),
        HellKind("duplo", "Duplo 245", MORE, 370, 245, 2.5, "", "Two columns at a time on two tones: each dot lasts twice as long."),
        HellKind("duplo490", "Duplo 490", MORE, 615, 490, 2.5, "", "As Duplo 245, the tones further apart."),
        HellKind("smt", "S/MT", MORE, 240, 0, 4.0, "", "A tone for each row, one after another: the letters stand in the waterfall. Read by eye."),
        HellKind("cmt", "C/MT", MORE, 240, 0, 2.0, "", "A tone for each row, all at once: the letters stand in the waterfall. Read by eye."),
    )
    fun of(id: String) = all.firstOrNull { it.id == id } ?: all[0]
    /** The mode finder's word for it: what the RSID said, or nothing. */
    fun heard(kind: String) = when (kind) { "FM 105" -> "fm105"; "FM 245" -> "fm245"; "PSK" -> "psk105"; "80" -> "hell80"; else -> "feld" }
}

/** What's kept of Hell's own settings. bw 0: the kind's own; trim: their clock, %; rows: a line's height, dp; clean: how much grey is taken away, %. */
internal data class HellOpts(
    val kind: String = "feld", val bw: Int = 0, val reverse: Boolean = false, val agc: Int = 1, val trim: Double = 0.0,
    val font: Int = 4, val wide: Int = 1, val edge: Int = 1, val dots: Boolean = true, val idle: Boolean = false, val id: Boolean = false, val club: String = "",
    val twice: Boolean = false, val white: Boolean = false, val rows: Int = 27, val clean: Int = 10, val under: Boolean = false,
) {
    fun write() = "kind=$kind;bw=$bw;reverse=$reverse;agc=$agc;trim=$trim;font=$font;wide=$wide;edge=$edge;dots=$dots;idle=$idle;id=$id;club=$club;twice=$twice;white=$white;rows=$rows;clean=$clean;under=$under"

    companion object {
        fun read(t: String): HellOpts {
            val m = t.split(';').mapNotNull { x -> x.indexOf('=').takeIf { it > 0 }?.let { x.take(it) to x.substring(it + 1) } }.toMap()
            val d = HellOpts()
            fun i(k: String, v: Int, r: IntRange) = m[k]?.toIntOrNull()?.takeIf { it in r } ?: v
            fun b(k: String, v: Boolean) = m[k]?.toBooleanStrictOrNull() ?: v
            return HellOpts(HellKinds.of(m["kind"] ?: "").id, i("bw", 0, 0..3000), b("reverse", false), i("agc", d.agc, 0..2), m["trim"]?.toDoubleOrNull()?.takeIf { it in -5.0..5.0 } ?: 0.0,
                i("font", d.font, 0..14), i("wide", d.wide, 1..3), i("edge", d.edge, 0..2), b("dots", d.dots), b("idle", d.idle), b("id", d.id), (m["club"] ?: "").filter { it.isLetterOrDigit() }.take(8),
                b("twice", d.twice), b("white", d.white), i("rows", d.rows, ROWS), i("clean", d.clean, 0..80), b("under", d.under))
        }
        val ROWS = 16..64
    }
}

/** What came in and went out, column by column. Main thread. */
internal class HellPaper(private var keep: Int = 50_000) {
    /** A stretch without a break: what we sent or what we heard, all of one kind. two: the column drawn above one is so much further on; wide: a column's width in 28ths of its height. */
    class Strip(val from: Long, val sent: Boolean, val two: Int, val wide: Double, val picture: Boolean)
    /** A line on the screen; v changes when it looks different. */
    class Line(val from: Long, var to: Long, val strip: Strip) { var v = 0 }
    /** A letter the core has read, or a gap. */
    class Letter(val col: Long, val cols: Int, val sure: Int, val c: Char)
    class Word(val from: Long, val to: Long, val text: String)

    private var grey = ByteArray(keep * R)
    private var phase = IntArray(keep)
    var end = 0L; private set                      // columns ever
    private var begin = 0L                         // cleared up to here
    private var base = 0L                          // the core's column 0
    val first get() = maxOf(begin, end - keep)
    private val strips = ArrayList<Strip>()
    val lines = ArrayList<Line>()
    val letters = ArrayList<Letter>()
    /** Words shaped like callsigns. */
    val calls = ArrayList<Word>()
    private var word = ArrayList<Letter>()        // not finished; one that's cut off isn't taken for a callsign
    private var two = 1
    private var wide = 28 / 7 / 1.5
    private var picture = false
    var reversed = false; private set
    /** Every font's look at the text asked for: its name and columns. */
    val looks = HashMap<Int, Pair<String, IntArray>>()
    private var across = 0.0                       // the screen's width over a line's height

    /** As it is now, for another thread to draw. */
    fun copy() = HellPaper(1).also { c ->
        c.keep = keep; c.grey = grey.copyOf(); c.phase = phase.copyOf(); c.end = end; c.begin = begin; c.across = across
        c.strips.addAll(strips); c.calls.addAll(calls)
        lines.forEach { l -> c.lines.add(Line(l.from, l.to, l.strip)) }
    }

    /** The core starts counting again. */
    fun restart() { base = end; reversed = false; word = ArrayList() }
    fun clear() {
        begin = end
        strips.clear(); lines.clear(); letters.clear(); calls.clear(); word.clear()
        now?.let { now = Strip(end, it.sent, it.two, it.wide, it.picture); strips.add(now!!) }
    }
    private var now: Strip? = null

    /** One of the core's lines (hell_mode.c). false: it isn't one of the paper's. */
    fun take(f: List<String>): Boolean {
        fun n(i: Int) = f.getOrNull(i)?.toLongOrNull() ?: 0L
        when (f[0]) {
            "m" -> { two = n(2).toInt().coerceIn(1, 4); wide = f.getOrNull(3)?.toDoubleOrNull()?.takeIf { it in 0.2..20.0 } ?: wide; picture = n(4) == 1L }
            "b" -> { word.lastOrNull()?.let { if (end - it.col - it.cols > 24) endWord() }; word = ArrayList(); strip(n(2) == 1L) }
            "p" -> put(base + n(1), n(2).toInt(), n(3) == 1L, f.getOrElse(4) { "" })
            "a" -> move(base + n(1), base + n(2), n(3).toInt())
            "t" -> f.getOrElse(1) { "" }.split(';').forEach { x -> val v = x.split(',').mapNotNull { it.toLongOrNull() }; if (v.size == 4) letter(Letter(base + v[0], v[1].toInt(), v[2].toInt(), v[3].toInt().toChar())) }
            "k" -> reversed = n(1) == 1L && n(2) < 40 && n(3) == 1L
            "l" -> looks[n(1).toInt()] = f.getOrElse(2) { "" } to f.getOrElse(3) { "" }.split(',').mapNotNull { it.toIntOrNull(16) }.toIntArray()
            else -> return false
        }
        return true
    }

    private fun strip(sent: Boolean) {
        now?.let { if (it.from == end) { strips.remove(it); lines.removeAll { l -> l.strip === it } } }
        now = Strip(end, sent, two, wide, picture).also { strips.add(it) }
    }
    private fun put(at: Long, ph: Int, sent: Boolean, data: String) {
        if (now == null || now!!.sent != sent) strip(sent)
        if (at > end + 5000 || at < end) base += end - at         // it can't be: some got lost, or it counts anew
        else while (end < at) { fill(end, ph) { 0 }; end++ }
        for (c in 0 until data.length / R) { fill(end, ph) { value(data[c * R + it]) }; end++ }
        while (strips.size > 1 && strips[1].from <= first) strips.removeAt(0)
        while (letters.isNotEmpty() && letters[0].col < first) letters.removeAt(0)
        while (calls.isNotEmpty() && calls[0].from < first) calls.removeAt(0)
        while (lines.isNotEmpty() && lines[0].to <= first) lines.removeAt(0)
        grow()
    }
    private inline fun fill(col: Long, ph: Int, v: (Int) -> Int) { val i = (col % keep).toInt(); phase[i] = ph; for (r in 0 until R) grey[i * R + r] = v(r).toByte() }
    private fun move(from: Long, to: Long, ph: Int) {
        for (c in maxOf(from, first) until minOf(to, end)) phase[(c % keep).toInt()] = ph
        lines.forEach { if (it.to > from - 2 && it.from < to) it.v++ }
    }

    private fun letter(l: Letter) {
        letters.add(l)
        if (l.c == ' ' || !(l.c in 'A'..'Z' || l.c in '0'..'9' || l.c == '/' || l.c == '*')) endWord()
        else word.add(if (l.sure < 50) Letter(l.col, l.cols, l.sure, '*') else l)                // guessed: no callsign with it
    }
    private fun endWord() {
        val w = word.joinToString("") { it.c.toString() }
        if (word.isNotEmpty() && TextQso.looksCall(w)) {
            val c = Word(word[0].col, word.last().let { it.col + it.cols }, w)
            calls.add(c)
            lines.forEach { if (it.to > c.from && it.from < c.to) it.v++ }
        }
        word = ArrayList()
    }
    /** The callsign at a column, or right beside it. */
    fun callAt(col: Long) = calls.lastOrNull { col >= it.from - 3 && col < it.to + 3 }?.text
    /** What was read in a line. */
    fun read(l: Line) = buildString { for (x in letters) if (x.col >= l.from && x.col < l.to) append(if (x.c == '*' || x.sure < 50) '·' else x.c) }.trim()

    // ---- the lines
    /** Columns in a line. */
    fun per(s: Strip) = (across * R / s.wide).toInt().coerceAtLeast(20)
    /** w: the screen's width over a line's height. */
    fun fit(w: Double) { if (w == across || w <= 0) return; across = w; lines.clear(); grow() }
    private fun grow() {
        if (across <= 0) return
        if (lines.isEmpty() || strips.none { it === lines.last().strip }) { val s = strips.firstOrNull { it.from >= (lines.lastOrNull()?.to ?: 0) || until(it) > first } ?: return; lines.add(Line(maxOf(s.from, first), maxOf(s.from, first), s)) }
        while (true) {
            val l = lines.last()
            val stop = until(l.strip)
            val per = per(l.strip)
            val to = minOf(stop, l.from + per)
            if (to != l.to) { l.to = to; l.v++ }
            if (l.from + per < stop) {             // there's more: it ends where there's least ink over the width of a space, so no word is cut
                var best = to
                var low = Double.MAX_VALUE
                for (c in to downTo maxOf(l.from + per / 2, to - GAP)) {
                    var v = 2.0 * (ink(c - 1) + ink(c))
                    for (k in -4..3) v += ink(c + k)
                    v = (v + 200) * (1 + 0.5 * (to - c) / GAP)       // the later the better
                    if (v < low) { low = v; best = c }
                }
                l.to = best
                lines.add(Line(best, best, l.strip))
                continue
            }
            val next = strips.indexOf(l.strip) + 1
            if (next !in 1 until strips.size) return
            if (l.to == l.from) lines.removeAt(lines.size - 1)
            lines.add(Line(strips[next].from, strips[next].from, strips[next]))
        }
    }
    private fun until(s: Strip): Long { val i = strips.indexOf(s); return if (i >= 0 && i + 1 < strips.size) strips[i + 1].from else end }
    private fun ink(c: Long): Double { if (c < first || c >= end) return 0.0; val i = (c % keep).toInt() * R; var s = 0; for (r in 0 until R) s += grey[i + r]; return s.toDouble() }

    /** How dark: 0..63; row counts from below, in 28ths, through all that's above a column (twice: 0..55). */
    fun dark(l: Line, col: Long, row: Int, twice: Boolean): Int {
        val s = l.strip
        if (s.picture) return if (row < R) at(col, row, l) else 0
        val i = if (twice) row else row + (if (col in first until end) phase[(col % keep).toInt()] else 0)
        return at(col + Math.floorDiv(i, R).toLong() * s.two, Math.floorMod(i, R), l)
    }
    private fun at(c: Long, r: Int, l: Line): Int = if (c < maxOf(first, l.strip.from) || c >= until(l.strip)) 0 else grey[(c % keep).toInt() * R + r].toInt()

    companion object {
        const val R = 28
        private const val GAP = 90                 // columns: a long word
        private fun value(c: Char) = when (c) { in 'A'..'Z' -> c - 'A'; in 'a'..'z' -> c - 'a' + 26; in '0'..'9' -> c - '0' + 52; '+' -> 62; else -> 63 }
        fun rate(cps: Double) = if (cps < 1) "%.0f s a letter".format(Locale.US, 1 / cps) else "${"%.1f".format(Locale.US, cps).removeSuffix(".0")} letters a second"
    }
}

/** Letters the fonts don't have go to the core as small pictures, in places of their own (characters 14..31). */
internal class HellSigns {
    private val chars = CharArray(18)
    private val busy = IntArray(18)            // so many times in what isn't out yet: its picture must stay
    private var next = 0
    /** Everything sent is out. */
    fun free() = busy.fill(0)
    /** The text as the core wants it; new: a sign's place and the sign, before it's sent. Capitals, as the fonts have them; no more than 18 different ones on their way: the rest goes out as what's nearest, or ?. */
    fun encode(t: String, new: (Int, Char) -> Unit) = buildString {
        for ((at, small) in t.withIndex()) {
            if (small in ' '..'~' || small == '\n') { append(small); continue }
            if (small < ' ') continue
            // micro, not a capital M; in a Greek word it's a letter
            if (small == 'µ' || small == 'μ' && !greek(t.getOrNull(at - 1)) && !greek(t.getOrNull(at + 1))) { append('u'); continue }
            val c = small.uppercaseChar()
            val same = SAME.indexOf(c)
            if (same >= 0) { append(AS[same]); continue }
            var i = chars.indexOf(c)
            if (i < 0) {
                i = (0 until 18).map { (next + it) % 18 }.firstOrNull { busy[it] == 0 } ?: -1
                if (i < 0) { append(java.text.Normalizer.normalize("$c", java.text.Normalizer.Form.NFD).firstOrNull { it in ' '..'~' } ?: '?'); continue }
                next = (i + 1) % 18; chars[i] = c; new(i + 14, c)
            }
            busy[i]++
            append((i + 14).toChar())
        }
    }
    /** What went out. */
    fun out(t: String): String { for (c in t) if (c.code in 14..31 && busy[c.code - 14] > 0) busy[c.code - 14]--; return decode(t) }
    fun decode(t: String) = t.map { if (it.code in 14..31) chars[it.code - 14].takeIf { c -> c.code != 0 } ?: '?' else it }.joinToString("")
    /** Another engine doesn't know them. */
    fun forget() { chars.fill(0.toChar()); free() }
    private companion object {
        fun greek(c: Char?) = c != null && c != 'μ' && c in 'Ͱ'..'Ͽ'
        // Greek and Cyrillic capitals that look like ours
        const val SAME = "ΑΒΕΖΗΙΚΜΝΟΡΤΥΧАВЕЅІЈКМНОРСТУХ"
        const val AS = "ABEZHIKMNOPTYXABESIJKMHOPCTYX"
    }
}
