// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.util.Locale
import kotlin.math.roundToInt

/*
 * Winlink, the part without Android in it (docs/APPS-PLAN.md "Winlink"; test: WinlinkTextTest.kt): the messages and how they're kept, what the
 * core's lines mean (apps/winlink/wl_app.c, mail/main.go), the link's signals in the order they went.
 */

/** Just enough JSON for the mail part's lines and our files: Map, List, String, Double, Boolean, null. */
internal object WlJson {
    class Bad(t: String) : Exception(t)

    fun write(v: Any?): String = StringBuilder().also { put(it, v) }.toString()
    private fun put(b: StringBuilder, v: Any?) {
        when (v) {
            null -> b.append("null")
            is String -> {
                b.append('"')
                // plain ASCII only: a piece of it may end anywhere, and nothing in it is a tab
                for (c in v) when { c == '"' || c == '\\' -> b.append('\\').append(c); c == '\n' -> b.append("\\n"); c in ' '..'~' -> b.append(c); else -> b.append("\\u%04x".format(c.code)) }
                b.append('"')
            }
            is Map<*, *> -> { b.append('{'); var n = 0; for ((k, x) in v) { if (n++ > 0) b.append(','); put(b, "$k"); b.append(':'); put(b, x) }; b.append('}') }
            is List<*> -> { b.append('['); v.forEachIndexed { i, x -> if (i > 0) b.append(','); put(b, x) }; b.append(']') }
            is Double -> b.append(if (v == Math.rint(v) && Math.abs(v) < 1e15) "${v.toLong()}" else "$v")
            else -> b.append("$v")
        }
    }

    fun read(t: String): Any? { val r = Reader(t); val v = r.value(0); r.space(); if (r.i != t.length) throw Bad("more after the end"); return v }
    /** Nothing when it isn't an object. */
    fun obj(t: String): Map<String, Any?>? = try { @Suppress("UNCHECKED_CAST") (read(t) as? Map<String, Any?>) } catch (_: Bad) { null }

    private class Reader(val t: String) {
        var i = 0
        fun space() { while (i < t.length && t[i] in " \t\r\n") i++ }
        private fun next(): Char = if (i < t.length) t[i++] else throw Bad("it ends too early")
        private fun word(w: String, v: Any?): Any? { if (!t.startsWith(w, i)) throw Bad("at $i"); i += w.length; return v }
        fun value(deep: Int): Any? {
            if (deep > 20) throw Bad("too deep")
            space()
            return when (if (i < t.length) t[i] else throw Bad("it ends too early")) {
                '{' -> {
                    i++
                    val m = LinkedHashMap<String, Any?>()
                    space()
                    if (i < t.length && t[i] == '}') { i++; return m }
                    while (true) {
                        space()
                        if (next() != '"') throw Bad("at $i")
                        val k = text()
                        space()
                        if (next() != ':') throw Bad("at $i")
                        m[k] = value(deep + 1)
                        space()
                        when (next()) { ',' -> {}; '}' -> return m; else -> throw Bad("at $i") }
                    }
                    @Suppress("UNREACHABLE_CODE") null
                }
                '[' -> {
                    i++
                    val l = ArrayList<Any?>()
                    space()
                    if (i < t.length && t[i] == ']') { i++; return l }
                    while (true) { l.add(value(deep + 1)); space(); when (next()) { ',' -> {}; ']' -> return l; else -> throw Bad("at $i") } }
                    @Suppress("UNREACHABLE_CODE") null
                }
                '"' -> { i++; text() }
                't' -> word("true", true)
                'f' -> word("false", false)
                'n' -> word("null", null)
                else -> { val a = i; while (i < t.length && t[i] in "+-.0123456789eE") i++; t.substring(a, i).toDoubleOrNull() ?: throw Bad("at $a") }
            }
        }
        private fun text(): String {
            val b = StringBuilder()
            while (true) when (val c = next()) {
                '"' -> return b.toString()
                '\\' -> when (val e = next()) {
                    'n' -> b.append('\n'); 't' -> b.append('\t'); 'r' -> b.append('\r'); 'b' -> b.append('\b'); 'f' -> b.append('\u000c')
                    'u' -> { if (i + 4 > t.length) throw Bad("at $i"); b.append((t.substring(i, i + 4).toIntOrNull(16) ?: throw Bad("at $i")).toChar()); i += 4 }
                    else -> b.append(e)
                }
                else -> b.append(c)
            }
        }
    }
}
internal fun Map<String, Any?>.s(k: String) = this[k] as? String ?: ""
internal fun Map<String, Any?>.n(k: String) = (this[k] as? Double)?.toLong() ?: 0L
internal fun Map<String, Any?>.b(k: String) = this[k] as? Boolean == true
internal fun Map<String, Any?>.l(k: String): List<Any?> = this[k] as? List<*> ?: emptyList<Any?>()
internal fun Map<String, Any?>.ls(k: String) = l(k).filterIsInstance<String>()

internal enum class WlBox(val title: String) { IN("Inbox"), OUT("Outbox"), SENT("Sent"), ARCHIVE("Archive") }

/** An attachment; data: base64, as it goes to the mail part and into our files. */
internal class WlFile(val name: String, val data: String) {
    val size get() = data.length / 4 * 3 - data.takeLast(2).count { it == '=' }
}

/** date: seconds. p2p: only from station to station, never into Winlink. trouble: why it couldn't be made. */
internal data class WlMail(val mid: String, val box: WlBox, val from: String, val to: List<String>, val cc: List<String>, val subject: String, val body: String, val date: Long,
                           val files: List<WlFile> = emptyList(), val unread: Boolean = false, val p2p: Boolean = false, val trouble: String = "") {
    /** Who's named in the list: who it's from, or for. */
    fun who() = if (box == WlBox.OUT || box == WlBox.SENT) (to + cc).joinToString(", ") else from
    fun size() = body.length + files.sumOf { it.size }

    fun text() = WlJson.write(mapOf("mid" to mid, "box" to box.name, "from" to from, "to" to to, "cc" to cc, "subject" to subject, "body" to body, "date" to date,
        "files" to files.map { mapOf("name" to it.name, "data" to it.data) }, "unread" to unread, "p2p" to p2p, "trouble" to trouble))
    /** What the mail part is told, to send it. */
    fun post() = mapOf("do" to "post", "mid" to mid, "to" to to, "cc" to cc, "subject" to subject, "body" to body, "date" to date, "p2p" to p2p, "files" to files.map { mapOf("name" to it.name, "data" to it.data) })

    companion object {
        fun of(m: Map<String, Any?>, box: WlBox?): WlMail? {
            val mid = m.s("mid")
            val b = box ?: WlBox.entries.firstOrNull { it.name == m.s("box") } ?: return null
            if (!WlText.MID.matches(mid)) return null
            return WlMail(mid, b, plain(m.s("from")), m.ls("to").map(::plain), m.ls("cc").map(::plain), m.s("subject"), m.s("body"), m.n("date"),
                m.l("files").mapNotNull { f -> @Suppress("UNCHECKED_CAST") (f as? Map<String, Any?>)?.let { WlFile(it.s("name"), it.s("data")) } }, box != null || m.b("unread"), m.b("p2p"), m.s("trouble"))
        }
        fun read(t: String) = WlJson.obj(t)?.let { of(it, null) }
        private fun plain(a: String) = a.removePrefix("SMTP:")
    }
}

/** A station that takes Winlink mail; dial: Hz. */
internal data class WlStation(val call: String, val grid: String, val km: Int, val deg: Int, val dial: Long, val width: Int) {
    companion object {
        fun of(r: Any?): WlStation? {
            val l = r as? List<*> ?: return null
            fun n(i: Int) = (l.getOrNull(i) as? Double)?.toLong() ?: 0L
            return WlStation(l.getOrNull(0) as? String ?: return null, l.getOrNull(1) as? String ?: "", n(2).toInt(), n(3).toInt(), n(4), WlText.width("${l.getOrNull(5) ?: ""}"))
        }
    }
}

/**
 * The gateways' list without the internet, as Winlink Express does it: a message to INQUIRY asks for the catalogue's PUB_VARA, and some
 * minutes later the list waits as a message. How its lines are laid out isn't written down anywhere, so any layout is read (a call, perhaps a
 * grid, frequencies in Hz, kHz or MHz) and then checked against the list we have: most of the stations in both must be where they were, and
 * that also says whether the frequencies are the dial's or the signal's middle, 1500 Hz up. Otherwise it isn't used: a wrong list would call on a wrong frequency.
 */
internal object WlList {
    const val TO = "INQUIRY@winlink.org"
    const val SUBJECT = "REQUEST"
    const val ITEM = "PUB_VARA"
    private const val MIDDLE = 1500L
    private val GRID = Regex("[A-R]{2}[0-9]{2}([A-X]{2})?")
    private val NUMBER = Regex("([0-9]{1,8}(?:\\.[0-9]{1,6})?)(?:K?HZ|MHZ|#)?")
    private val WIDTH = Regex("(?:VARA)?-?(500|2300|2750)(?:HZ)?")
    private val APART = Regex("[\\s,;|]+")

    fun asks(m: WlMail) = m.to.any { it.substringBefore('@').equals("INQUIRY", true) } && ITEM in m.body.uppercase()
    fun answers(m: WlMail) = (m.subject + "\n" + m.body.take(600)).uppercase().let { ITEM in it || "VARA" in it && m.from.substringBefore('@').uppercase() in setOf("INQUIRY", "SERVICE") }

    private fun hz(t: String): Long? {
        val n = NUMBER.matchEntire(t)?.groupValues?.get(1) ?: return null
        val v = n.toDoubleOrNull() ?: return null
        val f = when {
            v < 30 && n.substringAfter('.', "").length >= 3 -> v * 1e6
            v in 1800.0..30_000.0 -> v * 1e3
            v in 1.8e6..30e6 -> v
            else -> return null
        }.let { Math.round(it) }
        return f.takeIf { Adif.bandName(it).isNotEmpty() && Adif.bandName(it) != "CB" }
    }

    private class Found(val call: String, val grid: String, val hz: Long, val width: Int?, val words: Int, val at: Int, val line: Int, val text: Int) {
        val column get() = words * 100 + at
        val fromEnd get() = words - 1 - at
    }
    private fun lines(text: Int, t: String): List<Found> {
        val l = ArrayList<Found>()
        var n = 0
        var call = ""
        var grid = ""
        for (line in t.uppercase().lineSequence()) {
            val w = line.split(APART).filter { it.isNotEmpty() }
            n++
            val g = w.firstOrNull(GRID::matches)
            w.firstOrNull { !GRID.matches(it) && !WIDTH.matches(it) && WlText.isCall(it) && it.length >= 4 && hz(it) == null }?.let { call = it; grid = "" }      // a line without one goes on with the last
            if (g != null) grid = g
            if (call.isEmpty()) continue
            val width = w.firstNotNullOfOrNull { WIDTH.matchEntire(it)?.groupValues?.get(1)?.toInt() }
            val f = w.mapIndexedNotNull { i, x -> hz(x)?.let { it to i } }.distinctBy { it.first }
            f.filter { (h, _) -> f.none { it.first == h - MIDDLE } }.forEach { (h, i) -> l += Found(call, grid, h, width, w.size, i, n, text) }     // both on one line: the dial's
        }
        return l
    }

    /** The list in a message; null: there is none, or one that doesn't fit what's known. me: my grid. */
    fun read(m: WlMail, known: List<WlStation>, me: String): List<WlStation>? {
        val texts = listOf(m.body) + m.files.mapNotNull { f -> try { String(java.util.Base64.getDecoder().decode(f.data), Charsets.ISO_8859_1) } catch (_: IllegalArgumentException) { null } }
        val all = texts.withIndex().flatMap { (i, t) -> lines(i, t) }
        val by = known.groupBy { it.call }
        fun same(f: Found, up: Long) = by[f.call]?.filter { kotlin.math.abs(it.dial - (f.hz - up)) <= 60 }.orEmpty()
        val both = all.filter { it.call in by }
        val dial = both.count { same(it, 0).isNotEmpty() }
        val middle = both.count { same(it, MIDDLE).isNotEmpty() }
        val up = if (middle > dial) MIDDLE else 0L
        if (maxOf(dial, middle) < 10 || minOf(dial, middle) * 4 > maxOf(dial, middle)) return null
        // a distance or an hour can look like a frequency: only the columns where the known ones are, for each length of line by itself
        fun <K> fits(key: (Found) -> K) = both.groupBy(key).filterValues { c -> c.count { same(it, up).isNotEmpty() } * 2 >= c.size }.keys
        val columns = fits { it.column }
        val lengths = both.mapTo(HashSet()) { it.words }
        // a line as long as no known one's (a place in several words, one more frequency): where the known ones have theirs, counted from the start or from the end
        val starts = fits { it.at }
        val ends = fits { it.fromEnd }
        // which of the two is settled for the line as a whole, or its distance passes for a frequency: the one by which more of its numbers are
        // where the known lines have a number (of any kind); both when it's a draw
        val (numbers, numbersEnd) = both.mapTo(HashSet()) { it.at } to both.mapTo(HashSet()) { it.fromEnd }
        val way = all.filter { it.words !in lengths }.groupBy { it.text to it.line }.mapValues { (_, l) -> l.count { it.at in numbers } - l.count { it.fromEnd in numbersEnd } }
        fun odd(f: Found) = (way[f.text to f.line] ?: 0).let { w -> w >= 0 && f.at in starts || w <= 0 && f.fromEnd in ends }
        val l = all.filter { it.column in columns || it.words !in lengths && odd(it) }.map { f ->
            val s = same(f, up).let { o -> o.firstOrNull { it.width == f.width } ?: o.firstOrNull() }
            val grid = f.grid.ifEmpty { s?.grid ?: by[f.call]?.first()?.grid ?: "" }
            val (km, deg) = way(me, grid) ?: ((s?.km ?: -1) to (s?.deg ?: 0))
            WlStation(f.call, grid, km, deg, s?.dial ?: (f.hz - up), f.width ?: s?.width ?: 2300)
        }.distinct().sortedBy { if (it.km < 0) Int.MAX_VALUE else it.km }
        return l.takeIf { it.size >= 20 && it.size * 2 >= known.size }     // a piece of a list mustn't take the whole one's place
    }

    private fun place(g: String): Pair<Double, Double>? {
        val t = g.uppercase()
        if (!GRID.matches(t.take(6)) && !GRID.matches(t.take(4))) return null
        val six = t.length >= 6
        return ((t[1] - 'A') * 10 + (t[3] - '0') + (if (six) ((t[5] - 'A') + 0.5) / 24 else 0.5) - 90) to ((t[0] - 'A') * 20 + (t[2] - '0') * 2 + (if (six) ((t[4] - 'A') + 0.5) / 12 else 1.0) - 180)
    }
    /** From one grid to another: km and degrees. */
    fun way(a: String, b: String): Pair<Int, Int>? {
        val (la, lo) = place(a) ?: return null
        val (lb, lp) = place(b) ?: return null
        val x = Math.toRadians(la); val y = Math.toRadians(lb); val d = Math.toRadians(lp - lo)
        val h = Math.sin((y - x) / 2).let { it * it } + Math.cos(x) * Math.cos(y) * Math.sin(d / 2).let { it * it }
        val deg = Math.toDegrees(Math.atan2(Math.sin(d) * Math.cos(y), Math.cos(x) * Math.sin(y) - Math.sin(x) * Math.cos(y) * Math.cos(d)))
        return (6371 * 2 * Math.asin(Math.sqrt(h.coerceIn(0.0, 1.0)))).toInt() to ((deg + 360) % 360).toInt()
    }
}

/** The modem's line of now (bridge/src/lib.rs state()). */
internal data class WlNow(val t: Double = 0.0, val state: String = "idle", val peer: String = "", val ptt: Boolean = false, val busy: Boolean = false, val txLevel: Int = 0, val txBps: Int = 0, val rxLevel: Int = 0, val rxBps: Int = 0,
                          val snr: Double? = null, val waiting: Long = 0, val sent: Long = 0, val got: Long = 0, val since: Double = 0.0, val width: Int = 2300, val packed: String = "", val level: Int = -200, val floor: Int = -200, val peak: Int = -200) {
    val linked get() = state == "linked"
    val secs get() = if (since > 0) (t - since).coerceAtLeast(0.0) else 0.0

    companion object {
        private val RATE = Regex("""\((\d+)\) +(\d+) bps.*""")
        fun of(f: List<String>): WlNow? {
            if (f.size < 19 || f[0] != "v") return null
            fun i(k: Int) = f[k].toIntOrNull() ?: 0
            val tx = RATE.matchEntire(f[6])?.groupValues
            val rx = RATE.matchEntire(f[7])?.groupValues
            return WlNow(f[1].toDoubleOrNull() ?: return null, f[2], f[3], f[4] == "1", f[5] == "1", tx?.get(1)?.toInt() ?: 0, tx?.get(2)?.toInt() ?: 0, rx?.get(1)?.toInt() ?: 0, rx?.get(2)?.toInt() ?: 0,
                f[8].toDoubleOrNull(), f[9].toLongOrNull() ?: 0, f[10].toLongOrNull() ?: 0, f[11].toLongOrNull() ?: 0, f[12].toDoubleOrNull() ?: 0.0, i(13), f[14], i(16), i(17), i(18))
        }
    }
}

/** One signal of the link: from .. to, seconds of the radio's side. */
internal class WlBurst(val from: Double, val to: Double, val mine: Boolean, val what: String, val red: Boolean)

/** The signals of the link as they went. Ours are told as they start; theirs once they're understood, at their end: it began when ours before it had ended. */
internal class WlTalk {
    val list = ArrayList<WlBurst>()
    fun clear() = list.clear()
    /** linked: before that it's a call, or the answer to one, whatever its shape. */
    fun add(f: List<String>, linked: Boolean = true) {
        if (f.size < 6) return
        val what = if (linked) f[3] else "CALL"
        val t = f[1].toDoubleOrNull() ?: return
        val mine = f[2] == "1"
        val secs = f[4].toDoubleOrNull() ?: return
        val last = list.lastOrNull()
        val b = if (mine) WlBurst(t, t + secs, true, what, f[5] == "1") else {
            val since = last?.let { t - it.to } ?: 99.0
            WlBurst(if (since in 0.2..9.0) last!!.to + 0.1 else t - minOf(secs, 0.5), t, false, what, f[5] == "1")
        }
        list.add(b)
        while (list.size > 60) list.removeAt(0)
    }
    /** What was last heard or sent, at [t]; nothing when that's a while ago. */
    fun lit(t: Double) = list.lastOrNull()?.takeIf { t - it.to < 1.2 && t >= it.from }?.what
}

/** The points of the last frame that came: x, y, one after the other, the ideal ones about 1 from the middle. */
internal class WlPoints(val level: Int, val name: String, val xy: FloatArray) {
    companion object {
        fun of(f: List<String>): WlPoints? {
            if (f.size < 5) return null
            val h = f[4]
            val a = FloatArray(h.length / 4 * 2) { ((h.substring(2 * it, 2 * it + 2).toIntOrNull(16) ?: 128) - 128) / 64f }
            val bits = f[3].toIntOrNull() ?: 0
            return WlPoints(f[1].toIntOrNull() ?: 0, when { f[2] == "FSK" -> "FSK"; bits == 1 -> "BPSK"; bits == 2 -> "QPSK"; bits == 3 -> "8PSK"; bits in 4..8 -> "${1 shl bits}QAM"; else -> f[2] }, a)
        }
    }
}

/** The message that goes over now. */
internal data class WlProgress(val title: String, val done: Long, val of: Long, val incoming: Boolean, val over: Boolean)

internal object WlText {
    val MID = Regex("[A-Za-z0-9_-]{1,12}")
    /** VARA's speed levels at each width. */
    const val LEVELS = 17
    /** What Winlink takes for one message, about; over HF much less is wise. */
    const val MOST = 120_000

    /** 12 letters and digits, as Winlink's own. */
    fun mid(rnd: java.util.Random) = String(CharArray(12) { "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"[rnd.nextInt(36)] })

    fun width(t: String) = t.filter { it.isDigit() }.toIntOrNull().let { if (it == 500 || it == 2750) it else 2300 }

    private val CALL = Regex("[A-Z0-9]{1,3}[0-9][A-Z0-9]*[A-Z](-[0-9A-Z]{1,2})?")
    private val MAIL = Regex("[^@\\s,;:<>]+@[A-Za-z0-9-]+(\\.[A-Za-z0-9-]+)+")
    private val TACTICAL = Regex("[A-Z]+(-[A-Z0-9]+)*")
    fun isCall(t: String) = CALL.matches(t) && t.length <= 15
    /** The addresses in a line: calls, tactical addresses and e-mail addresses, commas or spaces between them; and the first that isn't one. */
    fun addresses(t: String): Pair<List<String>, String?> {
        val l = t.split(',', ';', ' ', '\n').map { it.trim() }.filter { it.isNotEmpty() }.map { if ('@' in it) it else it.uppercase() }
        return l.distinct() to l.firstOrNull { if ('@' in it) !MAIL.matches(it) else !(CALL.matches(it) || TACTICAL.matches(it) && it.length in 3..12) }
    }

    fun reply(m: WlMail, me: String): Triple<String, String, String> {
        val mine = m.box == WlBox.SENT || m.box == WlBox.OUT
        return Triple(if (mine) m.to.joinToString(", ") else m.from.takeIf { it != me } ?: "", if (m.subject.startsWith("Re:", true)) m.subject else "Re: ${m.subject}".trim(), "")
    }
    fun forward(m: WlMail) = Pair(if (m.subject.startsWith("Fw:", true)) m.subject else "Fw: ${m.subject}".trim(), "\n\n-- from ${m.from}, ${day(m.date, Long.MAX_VALUE)}\n${m.body}")

    private val HM = DateTimeFormatter.ofPattern("HH:mm", Locale.US)
    private val WD = DateTimeFormatter.ofPattern("EEE", Locale.US)
    private val DM = DateTimeFormatter.ofPattern("d MMM", Locale.US)
    private val DMY = DateTimeFormatter.ofPattern("d MMM yyyy", Locale.US)
    /** 14:02 today, Fri in the last week, 3 Dec, 3 Dec 2025; the phone's own time. */
    fun day(secs: Long, now: Long, zone: ZoneId = ZoneId.systemDefault()): String {
        if (secs <= 0) return ""
        val d = Instant.ofEpochSecond(secs).atZone(zone)
        if (now == Long.MAX_VALUE) return "${DMY.format(d)} ${HM.format(d)}"
        val n = Instant.ofEpochSecond(now).atZone(zone)
        val days = ChronoUnit.DAYS.between(d.toLocalDate(), n.toLocalDate())
        return when { days == 0L -> HM.format(d); days in 1..6 -> WD.format(d); d.year == n.year -> DM.format(d); else -> DMY.format(d) }
    }

    fun size(b: Long) = when { b < 1000 -> "$b B"; b < 100_000 -> "%.1f kB".format(Locale.US, b / 1000.0); else -> "${(b / 1000.0).roundToInt()} kB" }
    fun clock(secs: Double): String { val s = secs.toInt(); return if (s < 3600) "%d:%02d".format(s / 60, s % 60) else "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) }
    fun left(secs: Double) = when { secs < 5 -> "nearly there"; secs < 90 -> "about ${(secs / 5).roundToInt() * 5} s left"; else -> "about ${(secs / 60).roundToInt()} min left" }

    /** A command in pieces that go over the link: each is that one's text, the last with 0 before it. */
    fun pieces(json: String, most: Int = 2400): List<String> = json.chunked(most).let { l -> l.mapIndexed { i, p -> "mail\t${if (i < l.size - 1) 1 else 0}\t$p" } }

    /** Why a link ended or didn't come, from Pat's words; linked: there was one. */
    fun why(t: String, linked: Boolean = true): String {
        val s = t.substringAfter("Unable to establish connection to remote: ").substringAfter("Exchange failed: ").trim().trimEnd('.')
        return when {
            s.isEmpty() || s == "EOF" || "connection lost" in s || "unexpected EOF" in s -> if (linked) "the link was lost" else "no answer"
            "clear channel" in s -> "stopped: the frequency was busy"
            "timeout" in s.lowercase() || "failed to connect" in s.lowercase() -> "no answer"
            "cancel" in s.lowercase() || "abort" in s.lowercase() -> "stopped"
            "password" in s.lowercase() || "secure login" in s.lowercase() -> "Winlink didn't take the password"
            "account not confirmed" in s.lowercase() || "account" in s.lowercase() && "activ" in s.lowercase() -> "there's no Winlink account for this callsign yet"
            else -> s.take(120)
        }
    }

    /** Pat's words that say something to a person; the rest is only in the log. */
    fun news(t: String): String? = when {
        t.startsWith("Connecting to") -> "Calling ${t.substringAfter("Connecting to ").substringBefore(" (")}"
        t.startsWith("Waiting for clear channel") -> "Somebody else is on the frequency: waiting"
        t.startsWith("Channel clear") -> "The frequency is free"
        t.startsWith("Got connect") -> "A station calls: ${t.substringAfterLast(':').trimEnd(')')}"
        t == "Disconnected." -> "Said goodbye"
        else -> null
    }

    /** Where a station lies on the short way there: N, NE ... */
    fun way(deg: Int) = listOf("N", "NE", "E", "SE", "S", "SW", "W", "NW")[((deg % 360 + 360) % 360 + 22) / 45 % 8]

    /** The S/N curve's scale: a few dB round what there is. */
    fun scale(l: List<Double>): Pair<Double, Double> = if (l.isEmpty()) 0.0 to 10.0 else { val a = l.min(); val b = l.max(); val m = maxOf(6.0 - (b - a), 1.0) / 2; a - m to b + m }
}
