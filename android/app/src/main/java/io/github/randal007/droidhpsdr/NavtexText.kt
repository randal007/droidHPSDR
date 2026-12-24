// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.util.Locale
import kotlin.math.abs
import kotlin.math.asin
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

/*
 * NAVTEX without Android: messages out of the text, a message heard again put together with the first, what's in one, the stations with their
 * times, and the search over the frequencies. The rules for messages and positions are OpenX6100's (src/navtex/bulletin.c, by Hany El Imam,
 * LGPL-2.1-or-later), in our own words, with changes: see [NavtexMaker] and [NavtexText.join]. Tested by NavtexTextTest.kt.
 */

/** A station and its time. [letter]: B1, ' ' on the HF frequencies that have none. [state]: ' ' on the air, 'o' off, '?' not known. [starts]: minutes of the day, UTC;
 *  empty: not known. */
internal class NavStation(val hz: Long, val letter: Char, val name: String, val country: String, val lat: Double, val lon: Double, val miles: Int, val area: Int,
                          val lang: String, val state: Char, val call: String, val starts: List<Int>, val note: String) {
    /** English on 518 and 4209.5 needs no word. */
    val language get() = NavtexText.LANG[lang] ?: ""
    /** How long its turn is, minutes: NAVTEX's ten; on HF nobody says, they're longer. */
    val turn get() = if (letter == ' ') 30 else NavtexText.SLOT
    private fun until(start: Int, minute: Int) = if (Math.floorMod(minute - start, 1440) < turn) 0 else Math.floorMod(start - minute, 1440)
    /** Minutes until its turn, at this minute of the day; 0: it's on. -1: not known. */
    fun wait(minute: Int) = starts.minOfOrNull { until(it, minute) } ?: -1
    /** When that turn starts. */
    fun next(minute: Int): Int? = starts.minByOrNull { until(it, minute) }
}

/** One message. [text] and [sure] go together, character by character: '0' lost (the best guess, '*' if there's none), up to '9'. [at], [last]: when it was
 *  first and last heard, ms. [plain]: a SITOR-B message without NAVTEX's frame. [kept]: text you kept yourself. */
internal data class NavMsg(val id: String, val hz: Long, val station: Char?, val kind: Char?, val number: Int?, val at: Long, val last: Long, val text: String, val sure: String,
                           val noStart: Boolean = false, val noEnd: Boolean = false, val plain: Boolean = false, val kept: Boolean = false, val copies: Int = 1, val new: Boolean = true) {
    val code get() = if (station == null && kind == null) "" else "${station ?: '?'}${kind ?: '?'}${number?.let { "%02d".format(Locale.US, it) } ?: "??"}"
    /** Characters lost and doubtful, of 100. */
    val lost: Double by lazy { share { it == '0' } }
    val doubt: Double by lazy { share { it in '1'..'3' } }
    private fun share(f: (Char) -> Boolean): Double {
        var n = 0; var k = 0
        for (i in text.indices) if (text[i] > ' ') { n++; if (f(sure[i])) k++ }
        return if (n == 0) 100.0 else 100.0 * k / n
    }
    /** IEC 61097-6: up to 4 % lost is a message received; over 15 %, OpenX6100 calls it unreadable. */
    val grade get() = when { lost <= 4 -> Grade.GOOD; lost <= 15 -> Grade.DAMAGED; else -> Grade.BAD }
    /** The text as it's read: '*' for what was lost. */
    fun shown(): String = String(CharArray(text.length) { if (sure[it] == '0' && text[it] > ' ') '*' else text[it] })
    enum class Grade { GOOD, DAMAGED, BAD }
}

/** A piece of text as the receiver gives it (navtex_app.h, "t"). */
internal class NavPiece(val run: String, val nr: Long, val at: Long, val hz: Long, val what: Char, val text: String, val sure: String)

internal object NavtexText {
    /** The dial is this far below the station, which is then in the middle of the sound. */
    const val CENTRE = 1500
    /** A station's turn, minutes. */
    const val SLOT = 10
    const val INTERNATIONAL = 518_000L
    val MAIN = listOf(518_000L to "international, English", 490_000L to "national, the country's language", 4_209_500L to "national, for the tropics")
    /** The marine safety frequencies of the GMDSS, SITOR-B without NAVTEX's frame. */
    val SAFETY = listOf(4_210_000L, 6_314_000L, 8_416_500L, 12_579_000L, 16_806_500L, 19_680_500L, 22_376_000L, 26_100_500L)

    /** What a message is about (B2): the name, a short one. The first four can't be switched off in a ship's receiver, nor here. */
    val KINDS = linkedMapOf('A' to ("Navigational warning" to "nav warnings"), 'B' to ("Meteorological warning" to "gales, weather warnings"), 'D' to ("Search and rescue, piracy" to "search and rescue"), 'L' to ("Navigational warning (more)" to "more nav warnings"),
        'C' to ("Ice report" to "ice"), 'E' to ("Weather forecast" to "forecasts"), 'F' to ("Pilot service" to "pilots"), 'G' to ("AIS" to "AIS"), 'H' to ("Loran" to "Loran"), 'J' to ("Satellite navigation" to "GPS"),
        'K' to ("Other navigation aids" to "other aids"), 'T' to ("Test" to "tests"), 'V' to ("Special service" to "special V"), 'W' to ("Special service" to "special W"), 'X' to ("Special service" to "special X"), 'Y' to ("Special service" to "special Y"),
        'Z' to ("No messages on hand" to "no messages"))
    const val ALWAYS = "ABDL"
    val LANG = mapOf("EE" to "English", "FF" to "French", "SS" to "Spanish", "PP" to "Portuguese", "GG" to "German", "DD" to "Dutch", "IS" to "Icelandic", "TT" to "Turkish", "IT" to "Italian", "SC" to "Croatian", "GE" to "Georgian", "PE" to "Persian", "RO" to "Romanian",
        "AZ" to "Azerbaijani", "GK" to "Greek", "CR" to "Creole", "BU" to "Burmese", "KO" to "Korean", "VV" to "Vietnamese", "TH" to "Thai", "CC" to "Chinese", "NO" to "Norwegian")
    val ROMAN = listOf("", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII", "XIII", "XIV", "XV", "XVI", "XVII", "XVIII", "XIX", "XX", "XXI")
    /** The NAVAREAs in words. */
    val AREAS = listOf("", "north-east Atlantic, North Sea, Baltic", "east Atlantic", "Mediterranean, Black Sea", "west Atlantic, Caribbean", "Brazil", "Argentina, Uruguay", "southern Africa", "Indian Ocean", "Arabian Sea, Red Sea, Gulf", "Australia",
        "east Asia", "Alaska to Ecuador, Hawaii", "north-west Pacific", "New Zealand", "Chile", "Peru", "Arctic Canada, west", "Arctic Canada, Greenland", "Arctic Norway", "Arctic Russia, west", "Arctic Russia, east")

    val stations: List<NavStation> by lazy {
        fun mins(t: String) = t.split(' ').filter { it.length == 4 }.map { it.take(2).toInt() * 60 + it.drop(2).toInt() }
        fun rows(t: String) = t.trim().lines().map { it.split('|') }
        fun hz(t: String) = Math.round(t.toDouble() * 1000)
        rows(NavtexStations.NAVTEX).map { f ->
            fun s(i: Int) = f.getOrElse(i) { "" }
            val own = (s(1)[0] - 'A') * SLOT
            NavStation(hz(s(0)), s(1)[0], s(2), s(3), s(4).toDouble(), s(5).toDouble(), s(6).toIntOrNull() ?: 0, s(7).toInt(), s(8), when (s(9)) { "" -> ' '; "off" -> 'o'; else -> '?' }, s(10),
                mins(s(11)).ifEmpty { (0..5).map { own + 240 * it } }, s(12))
        } + rows(NavtexStations.HF).map { f -> NavStation(hz(f[0]), ' ', f[2], f[3], f[4].toDouble(), f[5].toDouble(), 0, f[6].toInt(), "", ' ', f[1], mins(f.getOrElse(7) { "" }), "") }
    }

    fun khz(hz: Long): String = if (hz % 1000 == 0L) "${hz / 1000}" else "%.2f".format(Locale.US, hz / 1000.0).trimEnd('0').trimEnd('.')
    /** The frequency from the list that this is, or itself. */
    fun channel(hz: Long): Long = (MAIN.map { it.first } + SAFETY + stations.map { it.hz }).minByOrNull { abs(it - hz) }?.takeIf { abs(it - hz) <= 100 } ?: hz
    fun hhmm(minute: Int) = "%02d:%02d".format(Locale.US, Math.floorMod(minute, 1440) / 60, Math.floorMod(minute, 60))

    /** Nautical miles, along the Earth. */
    fun miles(la1: Double, lo1: Double, la2: Double, lo2: Double): Double {
        val r = Math.PI / 180
        val h = sin((la2 - la1) * r / 2).pow(2) + cos(la1 * r) * cos(la2 * r) * sin((lo2 - lo1) * r / 2).pow(2)
        return 2 * 3440.065 * asin(sqrt(h.coerceIn(0.0, 1.0)))
    }
    /** Your NAVAREA: the nearest NAVTEX station's. */
    fun area(home: Pair<Double, Double>?): Int = home?.let { h -> stations.filter { it.hz == INTERNATIONAL && it.state == ' ' }.minByOrNull { miles(h.first, h.second, it.lat, it.lon) }?.area } ?: 0

    /** Whose message this is, and whether that's certain: by its name in the first lines; else the nearest to you with this letter on this frequency. */
    fun station(m: NavMsg, home: Pair<Double, Double>?): Pair<NavStation, Boolean>? {
        val ch = channel(m.hz)
        val all = stations.filter { it.hz == ch && (if (m.station == null) it.letter == ' ' else it.letter == m.station) }
        if (all.isEmpty() || m.kept) return null
        val top = m.text.lines().filter { it.isNotBlank() }.take(4).joinToString(" ")
        all.filter { s -> s.name.uppercase().split(Regex("[^A-Z]+")).any { it.length >= 4 && it !in DULL && Regex("\\b$it\\b").containsMatchIn(top) } }.let { if (it.size == 1) return it[0] to true }
        if (m.station == null) return null
        val on = all.filter { it.state != 'o' }.ifEmpty { all }
        if (on.size == 1) return on[0] to false
        return home?.let { h -> on.minByOrNull { miles(h.first, h.second, it.lat, it.lon) }?.let { it to false } }
    }
    private val DULL = setOf("RADIO", "COAST", "GUARD", "EAST", "WEST", "POINT", "ISLAND", "SITE")

    // ---- what's in a message

    /** A figure that came as a letter because the shift before it was lost: the same key. */
    private const val KEYS = "QWERTYUIOP"
    fun digit(c: Char): Int = if (c in '0'..'9') c - '0' else KEYS.indexOf(c).let { if (it < 0) -1 else (it + 1) % 10 }
    private fun figure(c: Char): Char? = when { c in KEYS -> '0' + digit(c); c == 'M' -> '.'; c == 'N' -> ','; c == 'A' -> '-'; else -> null }

    private fun sameKey(a: Char, b: Char) = a != b && (figure(a) == b || figure(b) == a)

    /** ZCZC and the four characters, with one of each wrong: station, kind, number; null: it isn't one. */
    fun header(l: String): Triple<Char?, Char?, Int?>? {
        for (i in 0..l.length - 8) {
            if ((0..3).count { l[i + it] == "ZCZC"[it] } < 3 || l[i] != 'Z' && l[i + 1] != 'C') continue
            var j = i + 4
            while (j < l.length && l[j] == ' ' && j < i + 7) j++
            if (j + 4 > l.length) continue
            val a = l[j].takeIf { it in 'A'..'Z' }; val b = l[j + 1].takeIf { it in 'A'..'Z' }
            val x = digit(l[j + 2]); val y = digit(l[j + 3])
            if (listOf(a == null, b == null, x < 0, y < 0).count { it } > 1 || l.drop(j + 4).count { it != ' ' } > 4) continue
            return Triple(a, b, if (x >= 0 && y >= 0) x * 10 + y else null)
        }
        return null
    }
    /** NNNN, with one lost, or with noise after it. */
    fun end(l: String): Boolean {
        val t = l.trim()
        if (t.startsWith("NNN")) return true
        return t.length in 3..5 && t.count { it == 'N' } >= t.length - 1 && t.count { it == 'N' } >= 2 && (t.length > 3 || '*' in t)
    }
    /** "231410 UTC DEC 26": how a message begins. */
    fun dated(l: String): Boolean {
        val t = l.trimStart()
        if (t.length < 10 || (0..5).count { digit(t[it]) >= 0 || t[it] == '*' } < 5 || t[6] != ' ' && t[6] != '*') return false
        val z = t.drop(6).trimStart().take(3)
        return z.length == 3 && listOf("UTC", "GMT", "LMT").any { u -> (0..2).count { z[it] == u[it] } >= 2 }
    }

    /** What the list shows: the station's own name for itself, the date line, the first two lines of the message proper. */
    class Summary(val station: String, val dated: String, val title: String, val more: String)
    private val NAMES = Regex("\\b(RADIO|RADYO|NAVTEX|RADIOSTATION|COASTGUARD|COAST GUARD|MRCC)\\b")
    fun summary(m: NavMsg): Summary {
        var st = ""; var d = ""; val t = ArrayList<String>()
        m.shown().lines().map { it.trim() }.filter { l -> l.any { it != '*' && it != ' ' } }.take(12).forEachIndexed { i, l ->
            when {
                d.isEmpty() && i < 2 && dated(l) -> d = l
                st.isEmpty() && i < 3 && NAMES.containsMatchIn(l) -> st = l
                l.count { it.isLetterOrDigit() } >= 3 -> t.add(l)
            }
        }
        return Summary(st, d, t.getOrElse(0) { "" }, t.getOrElse(1) { "" })
    }
    enum class Look { PLAIN, DOUBT, LOST, PLACE, MENDED }
    class Place(val lat: Double, val lon: Double, val from: Int, val to: Int)
    /** A message to read: figures whose shift was lost put back where a position is, what each character is, the positions. */
    class Reading(val text: String, val look: List<Look>, val places: List<Place>)

    fun read(m: NavMsg): Reading {
        val t = StringBuilder(m.shown())
        val look = MutableList(t.length) { i -> if (t[i] == '*') Look.LOST else if (t[i] > ' ' && m.sure[i] in '1'..'3') Look.DOUBT else Look.PLAIN }
        var s = 0
        for (line in t.toString().split('\n')) { mend(line).forEachIndexed { i, c -> if (c != line[i]) { t[s + i] = c; look[s + i] = Look.MENDED } }; s += line.length + 1 }
        val p = places(t.toString())
        for (q in p) for (i in q.from until q.to) if (look[i] == Look.PLAIN && t[i] > ' ') look[i] = Look.PLACE
        return Reading(t.toString(), look, p)
    }

    // words made only of the keys that are figures too: they're words
    private val WORDS = ("AM AN AT IN IT ON OR TO UP WE PM MAN MAY NOT NOW ONE OUR OUT PUT TOW TWO WAY WET WIN WON YOU ANY ARE EAT TEN TOP WAR AREA ITEM INTO IRON MANY MEAN MEET MINE MORE NAME NEAR NINE NONE NOON NOTE OPEN OUTER PART PIER PIPE PORT " +
        "POWER QUIT RATE REPORT RETURN RIOT ROUTE TIME TOWER TOWN TYPE UNIT UPON WAIT WANT WATER WAYPOINT WEAPON WERE WIRE WORE WORN WRITE YEAR YOUR MOTOR NORM POINT PRIOR OPERATE OPERATION OPERATOR IMPORTANT ENTER ENTRY EMPTY PROPER TERM TIMER AT ME").split(' ').toSet()
    private fun hemi(c: Char) = c in "NSEW"
    /** In a line with a position: words beside its numbers that are figures sent without their shift. Same length. */
    private fun mend(line: String): String {
        val w = Regex("\\S+").findAll(line).toList()
        val num = BooleanArray(w.size); val may = BooleanArray(w.size); val hem = BooleanArray(w.size)
        w.forEachIndexed { i, r ->
            val v = r.value
            val d = v.count { it in '0'..'9' }; val l = v.count { it in 'A'..'Z' }
            when {
                d >= 2 && l <= 1 -> { num[i] = true; hem[i] = l == 1 && hemi(v.last()) }
                v.length == 1 && hemi(v[0]) -> hem[i] = true
                l >= 2 && v.dropLast(1).all { figure(it) != null || it in ".,-*" } && (figure(v.last()) != null || hemi(v.last())) && v !in WORDS -> may[i] = true
            }
        }
        if (hem.none { it } || num.count { it } + may.count { it } < 2 || num.none { it } && may.count { it } < 2) return line
        val yes = BooleanArray(w.size)
        do {
            var more = false
            for (i in w.indices) if (may[i] && !yes[i] && listOf(i - 1, i + 1).any { it in w.indices && (num[it] || hem[it] || yes[it]) }) { yes[i] = true; more = true }
        } while (more)
        val o = StringBuilder(line)
        w.forEachIndexed { i, r ->
            // "RTMTN": its last letter is the hemisphere, unless that stands by itself after it
            val own = yes[i] && hemi(r.value.last()) && !(i + 1 in w.indices && hem[i + 1] && w[i + 1].value.length == 1)
            if (yes[i]) for (k in r.value.indices) if (!(own && k == r.value.length - 1)) figure(r.value[k])?.let { o[r.range.first + k] = it }
        }
        return o.toString()
    }

    // 49-12.5N 123-45.2W   40 25 31N - 18 15 30E   4912.5N 12345.2W   55N 130W   41-05.00K 029-10.00D (Turkish)
    private const val MIN = "(\\d{2}(?:[.,]\\d{1,4})?)"
    private fun half(d: String, h: String) = "(?<![\\d.])($d)(?:[ -]{0,2}$MIN)?(?:[ -]$MIN)?['\" -]{0,2}([$h])(?![A-Z])"
    private val POS = Regex(half("\\d{1,2}", "NSKG") + "[\\s,/-]{0,6}(?:AND\\s)?" + half("\\d{3}|\\d{1,2}", "EWDB"))
    fun places(t: String): List<Place> = POS.findAll(t).mapNotNull { r ->
        fun deg(k: Int, most: Int): Double? {
            val (d, m, s) = listOf(k, k + 1, k + 2).map { i -> r.groupValues[i].replace(',', '.').let { if (it.isEmpty()) 0.0 else it.toDouble() } }
            return (d + m / 60 + s / 3600).takeIf { m < 60 && s < 60 && it <= most }
        }
        val la = deg(1, 90) ?: return@mapNotNull null
        val lo = deg(5, 180) ?: return@mapNotNull null
        val a = r.groupValues[4][0]; val b = r.groupValues[8][0]
        if ((a in "KG") != (b in "DB")) return@mapNotNull null
        Place(if (a in "SG") -la else la, if (b in "WB") -lo else lo, r.range.first, r.range.last + 1)
    }.toList()

    // ---- the same message again

    /** [old] and [new] as one, when [new] is that message heard again; null: it isn't. What the two agree on becomes surer, and where one has lost something
     *  the other has it. OpenX6100 joins only lines of exactly the same length, and doesn't look at the frequency (two stations have the same letter there). */
    fun join(old: NavMsg, new: NavMsg): NavMsg? {
        if (old.kept || new.kept || channel(old.hz) != channel(new.hz)) return null
        fun whole(m: NavMsg) = m.station != null && m.kind != null && m.number != null
        val same = whole(old) && whole(new)
        if (same && old.code != new.code) return null
        // a header with something missing mustn't say otherwise
        if (listOf(old.station to new.station, old.kind to new.kind, old.number to new.number).any { (a, b) -> a != null && b != null && a != b }) return null
        val n = old.text.length; val m = new.text.length
        if (n == 0 || m == 0) return if (same) (if (n == 0) new else old).copy(id = old.id, at = old.at, last = new.last, copies = old.copies + new.copies, new = old.new || n == 0) else null
        val w = abs(n - m) + minOf(300, maxOf(n, m))
        if ((n + 1L) * (2 * w + 1) > 30_000_000) return null
        // the cheapest way from one to the other; what's missing at either end of one costs nothing
        val wide = 2 * w + 1
        val from = ByteArray((n + 1) * wide)
        var prev = IntArray(wide); var row = IntArray(wide)
        fun price(i: Int, j: Int): Int { val a = old.text[i]; val b = new.text[j]; return if (a == b) -2 else if (sameKey(a, b) || old.sure[i] < '4' || new.sure[j] < '4') 1 else 4 }
        // a stretch that was away (NavtexMaker) is only about as long as it says: that costs nothing
        fun away(m: NavMsg, i: Int) = m.text[i] == '*' && m.sure[i] == '0'
        for (i in 0..n) {
            for (k in 0 until wide) {
                val j = i + k - w
                if (j < 0 || j > m) { row[k] = BIG; continue }
                if (i == 0 || j == 0) { row[k] = 0; from[i * wide + k] = if (i == 0) 2 else 1; continue }
                var c = prev[k] + price(i - 1, j - 1); var d = 0
                val up = if (k + 1 < wide) prev[k + 1] + (if (j == m || away(old, i - 1)) 0 else 3) else BIG          // old has a character more
                val left = if (k > 0) row[k - 1] + (if (i == n || away(new, j - 1)) 0 else 3) else BIG
                if (up < c) { c = up; d = 1 }
                if (left < c) { c = left; d = 2 }
                row[k] = c; from[i * wide + k] = d.toByte()
            }
            val x = prev; prev = row; row = x
        }
        val path = ArrayList<IntArray>(n + m)                                                   // (i, j), -1: not in that one
        var i = n; var j = m; var good = 0; var both = 0
        while (i > 0 || j > 0) when (from[i * wide + j - i + w].toInt()) {
            0 -> { i--; j--; path.add(intArrayOf(i, j)); if (old.text[i] > ' ' && old.sure[i] > '0' && new.sure[j] > '0') { both++; if (old.text[i] == new.text[j]) good++ } }
            1 -> { i--; path.add(intArrayOf(i, -1)) }
            else -> { j--; path.add(intArrayOf(-1, j)) }
        }
        path.reverse()
        val short = minOf(old.text.count { it > ' ' }, new.text.count { it > ' ' })
        // numbers come round again every hundred messages: the text must be the same too; without a header, all the more
        if (if (same) good < both * 0.6 || good < short * 0.35 else good < both * 0.85 || good < 40 || good < short * 0.5) return null
        val t = StringBuilder(); val s = StringBuilder()
        var agreed = ' '                        // the last character both have, not a space
        var olds: Boolean? = null               // since then, where only the shift differs: is the old one right?
        var k = 0
        while (k < path.size) {
            val (a, b) = path[k]
            if (a >= 0 && b >= 0) {
                val x = old.sure[a] - '0'; val y = new.sure[b] - '0'
                if (old.text[a] == new.text[b]) { t.append(old.text[a]); s.append('0' + (x + y).coerceAtMost(9)); if (old.text[a] > ' ' && old.text[a] != '*') { agreed = old.text[a]; olds = null } }
                // only the shift was lost in one: the one heard more often, else the one that changed from figures to letters or back: it has heard a shift, the
                // other only didn't. At the start the figure (a receiver that comes in halfway starts with letters)
                else if (sameKey(old.text[a], new.text[b]) && x > 0 && y > 0) {
                    val o = if (old.copies != new.copies) old.copies > new.copies else olds ?: ((figure(new.text[b]) == old.text[a]) == (agreed == ' ' || agreed in 'A'..'Z')).also { olds = it }
                    t.append(if (o) old.text[a] else new.text[b]); s.append('0' + (if (o) x else y))
                }
                else { val o = x > y || x == y && old.text[a] != '*'; t.append(if (o) old.text[a] else new.text[b]); s.append('0' + abs(x - y)) }
                k++
                continue
            }
            // only in one: the other hasn't heard it (a stretch, or an end), or it's one that prints nothing (a shift) and was lost there
            var e = k
            while (e < path.size && (path[e][0] < 0) == (a < 0) && (path[e][1] < 0) == (b < 0)) e++
            val end = k == 0 || e == path.size
            for (p in k until e) {
                val c = if (a >= 0) old.text[path[p][0]] else new.text[path[p][1]]
                val q = if (a >= 0) old.sure[path[p][0]] else new.sure[path[p][1]]
                if (end || e - k > 3 && c != '*' || q >= '1') { t.append(c); s.append(q) }
            }
            k = e
        }
        return old.copy(station = old.station ?: new.station, kind = old.kind ?: new.kind, number = old.number ?: new.number, last = maxOf(old.last, new.last), at = minOf(old.at, new.at), text = "$t", sure = "$s",
            noStart = old.noStart && new.noStart, noEnd = old.noEnd && new.noEnd, plain = old.plain && new.plain, copies = old.copies + new.copies, new = old.new)
    }
    private const val BIG = 1 shl 28

    /** The one of [all] that [m] is another hearing of, and the two as one; null: it's a new one. Three days: a warning is sent again as long as it's in
     *  force, a forecast has another number by then. */
    fun again(all: List<NavMsg>, m: NavMsg): Pair<NavMsg, NavMsg>? = all.asSequence().filter { m.last - it.last < 3 * 86_400_000L && channel(it.hz) == channel(m.hz) }
        .filter { !it.kept && (it.code == m.code || '?' in it.code + m.code || it.code.isEmpty() || m.code.isEmpty()) }
        .sortedByDescending { it.code.isNotEmpty() && it.code == m.code }.take(25).firstNotNullOfOrNull { o -> join(o, m)?.let { o to it } }

    // ---- kept on the phone: one file each

    fun save(m: NavMsg): String = "NAVTEX 1\n${m.hz}\n${m.station ?: '-'}${m.kind ?: '-'}${m.number ?: '-'}\n${m.at} ${m.last} ${m.copies}\n" +
        "${if (m.noStart) "s" else ""}${if (m.noEnd) "e" else ""}${if (m.plain) "p" else ""}${if (m.kept) "k" else ""}${if (m.new) "n" else ""}.\n${m.sure}\n${m.text}"
    fun load(id: String, t: String): NavMsg? = try {
        val f = t.split("\n", limit = 7)
        val (at, last, n) = f[3].split(' ')
        if (f[0] != "NAVTEX 1" || f[5].length != f[6].length) null
        else NavMsg(id, f[1].toLong(), f[2][0].takeIf { it != '-' }, f[2][1].takeIf { it != '-' }, f[2].drop(2).toIntOrNull(), at.toLong(), last.toLong(), f[6], f[5], 's' in f[4], 'e' in f[4], 'p' in f[4], 'k' in f[4], n.toInt(), 'n' in f[4])
    } catch (_: RuntimeException) { null }

    /** To give away: with what it is on top. */
    fun share(m: NavMsg, st: NavStation?, utc: (Long) -> String): String = buildString {
        append(if (m.kept) "SITOR-B" else if (m.code.isEmpty()) "SITOR-B message" else "NAVTEX ${m.code}")
        m.kind?.let { KINDS[it] }?.let { append(" · ${it.first}") }
        append("\n")
        if (st != null) append("${st.name}, ${st.country} · ")
        append("${khz(channel(m.hz))} kHz · heard ${utc(m.at)}${if (m.copies > 1) " to ${utc(m.last)}, ${m.copies} times" else ""}\n")
        val bad = listOfNotNull(if (m.noStart) "the start is missing" else null, if (m.noEnd) "the end is missing" else null, if (m.lost >= 0.5) "%.0f %% lost (*)".format(Locale.US, m.lost) else null)
        if (bad.isNotEmpty()) append(bad.joinToString(", ").replaceFirstChar { it.uppercase() } + "\n")
        append("\n${m.shown().trim()}\n")
    }
}

/**
 * Messages out of the text, as it comes: from ZCZC to NNNN, or without them (a message that begins with its date, on HF), or what there is of one. As OpenX6100's, but a
 * line that begins with a date doesn't end a message that has a header (forecasts have such lines), and a new frequency ends one at once.
 */
internal class NavtexMaker(private val done: (NavMsg) -> Unit) {
    /** The piece the message that's coming in began with: from here on it has to be had again if the app goes meanwhile. */
    var first: Pair<String, Long>? = null
        private set
    private var run = ""
    private var nr = -1L                           // the last piece
    private var hz = 0L
    private var gone = 0L                          // when the station went, ms; 0: it's there
    private var heard = 0L

    private var code: Triple<Char?, Char?, Int?>? = null
    private val text = StringBuilder(); private val sure = StringBuilder()
    private val line = StringBuilder(); private val lineSure = StringBuilder()
    private var at = 0L
    private var lineAt = 0L; private var lineNr = 0L
    private var lines = 0
    private var dated = false                      // no header, but the date came first
    private var blank = false                      // the last line was an empty one

    /** The message that's coming in, as far as it is; null: none that's worth showing yet. */
    fun now(): NavMsg? = if (code == null && text.length + line.length < 60) null else make("$text$line", "$sure$lineSure", noEnd = false)
    private fun make(t: String, s: String, noEnd: Boolean) = NavMsg("${at.toString(36)}-${(hz / 100).toString(36)}", hz, code?.first, code?.second, code?.third, at, heard, t, s,
        noStart = code == null && !dated, noEnd = noEnd, plain = code == null && dated)

    fun piece(p: NavPiece) {
        if (p.run == run && p.nr <= nr) return
        if (p.run != run || p.nr > nr + 1) { if (run.isNotEmpty()) flush(); first = null }
        run = p.run; nr = p.nr
        if (hz != 0L && abs(p.hz - hz) > 20 || heard != 0L && p.at - heard > SILENCE || gone != 0L && p.at - gone > GONE) flush()
        hz = p.hz
        if (p.what == '+') {
            // it was away in the middle of a message: say so, as long as it was
            if (gone != 0L && !idle()) { val n = ((p.at - gone) / 140).toInt().coerceIn(1, 143); line.append("*".repeat(n)); lineSure.append("0".repeat(n)) }
            gone = 0
        }
        heard = p.at
        for (i in p.text.indices) {
            val c = if (p.text[i] == '~') '\n' else p.text[i]
            if (at == 0L) at = p.at
            if (line.isEmpty()) { lineAt = p.at; lineNr = p.nr }
            if (c == '\n') { commit(); if (idle()) first = null } else { if (first == null) first = p.run to p.nr; line.append(c); lineSure.append(p.sure.getOrElse(i) { '0' }); if (line.length >= 200) commit() }
        }
        if (p.what == '-') gone = p.at + 1
    }
    /** All that was said has been taken in: where to go on from next time. */
    fun resume(): Pair<String, Long>? = first ?: if (run.isEmpty()) null else run to nr + 1
    /** Now and then: a message whose station has gone, or that has fallen silent, is over. */
    fun tick(ms: Long) { if (!idle() && (gone != 0L && ms - gone > GONE || heard != 0L && ms - heard > SILENCE)) flush() }
    fun flush() {
        if (line.isNotEmpty()) commit()
        if (!idle()) close(End.SIGNAL)
        clear(); first = null; gone = 0; heard = 0
    }

    private enum class End { NNNN, NEXT, DATE, SIGNAL }
    private fun idle() = code == null && text.isEmpty() && line.isEmpty()
    private fun clear() { code = null; text.clear(); sure.clear(); line.clear(); lineSure.clear(); at = 0; lines = 0; dated = false; blank = false }

    private fun commit() {
        val l = "$line"; val q = "$lineSure"
        line.clear(); lineSure.clear()
        val h = NavtexText.header(l)
        if (h != null) {
            if (code != null || text.isNotEmpty()) close(End.NEXT)
            code = h; at = lineAt
            first = run to lineNr
            return
        }
        if (NavtexText.end(l)) { if (code != null || text.isNotEmpty()) close(End.NNNN) else clear(); return }
        if (code == null && lines >= 2 && NavtexText.dated(l)) { close(End.DATE); at = lineAt; first = run to lineNr }
        if (text.length + l.length > MOST) { val c = code; close(End.SIGNAL); code = c; at = lineAt; first = run to lineNr }
        if (l.isNotBlank()) { if (lines == 0 && code == null && NavtexText.dated(l)) dated = true; lines++ }
        blank = l.isBlank() && lines > 0
        if (lines == 0) { if (code == null) at = 0; return }
        text.append(l).append('\n'); sure.append(q).append('9')
    }

    private fun close(why: End) {
        val from = 0; val to = text.trimEnd().length
        val plain = code == null && dated && why != End.NNNN
        val m = make(text.substring(from, to), sure.substring(from, to), noEnd = why != End.NNNN && !(plain && (why != End.SIGNAL || blank)) && !(why == End.DATE && code == null))
            .copy(noStart = code == null && !plain, plain = plain)
        val empty = m.text.isBlank()
        if (if (code != null) !(empty && why == End.SIGNAL) else !empty && worth(m)) done(m)
        clear()
        first = null
    }
    /** Text without a header: enough of it, and most of it read? */
    private fun worth(m: NavMsg) = m.text.count { it.isLetterOrDigit() } >= 40 && m.text.lines().count { it.isNotBlank() } >= 2 && m.lost + m.doubt <= 30

    companion object {
        const val GONE = 20_000L                   // a station may fade out this long in the middle, ms
        const val SILENCE = 60_000L
        const val MOST = 12_000                    // characters: a program that never ends is cut
    }
}

/** The search: from frequency to frequency until a station is there. The receiver itself says when one is; before that, how near it is to one. */
internal class NavtexScan(val list: List<Long>, start: Long, private val stay: Boolean) {
    var on = 0
        private set
    /** Staying with this one for good: it's over. */
    var over = false
        private set
    var found = false
        private set
    private var since = 0L                         // when it went there, ms
    private var read = 0                           // characters since then
    private var quiet = 0L                         // since when the one that was found is gone
    init { on = list.indexOf(list.minByOrNull { abs(it - start) } ?: 0L).coerceAtLeast(0) }
    val hz get() = list[on]

    private fun next(ms: Long): Long { on = (on + 1) % list.size; since = ms; read = 0; quiet = 0; found = false; return list[on] }
    fun begin(ms: Long): Long { since = ms; return hz }
    fun characters(n: Int) { read += n }
    /** What the receiver says, twice a second (navtex_app.h, "s"); null: stay; else the frequency to go to. */
    fun step(ms: Long, at: Long, heard: Double, there: Boolean, near: Int): Long? {
        if (over) return null
        val secs = minOf(heard, (ms - since) / 1000.0)      // it may have been there long before the search
        if (abs(at - hz) > 20) return if (ms - since > 5000) next(ms) else null      // it didn't go there: out of the radio's range, locked
        if (there && read >= ENOUGH) { found = true; quiet = 0; if (stay) over = true; return null }
        return when {
            found -> { if (there) quiet = 0 else if (quiet == 0L) quiet = ms; if (quiet != 0L && ms - quiet > LEFT) next(ms) else null }
            there -> if (secs > MOST) next(ms) else null                             // a marker, or phasing and nothing else
            secs < LEAST -> null
            near >= 60 && secs < WAIT -> null
            else -> next(ms)
        }
    }
    companion object {
        const val LEAST = 3.5; const val WAIT = 8.0; const val MOST = 25.0; const val ENOUGH = 12; const val LEFT = 15_000L
    }
}
