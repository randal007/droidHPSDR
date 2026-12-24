// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.util.Locale
import kotlin.math.abs

/*
 * JS8 without Android in it (tested on the PC: ./gradlew js8Test): what the core says (apps/js8/js8_app.cpp lists its
 * lines), kept in order for the screen; APRS messages, alert words, who a message is for. The rules are OpenX6100's
 * (src/dialog_js8.c).
 */

/** A row of the list. info: a line from the app itself; the text of a message as heard: "FROM: TO ...". */
internal data class Js8Row(
    val id: Int, val ms: Long, val text: String, val info: Boolean = false, val snr: Int = 0, val dt: Double = 0.0, val hz: Int = 0,
    val flags: Int = 0, val submode: Int = 0, val from: String = "", val to: String = "", val state: Int = 0, val frame: Int = 0, val frames: Int = 0,
) {
    private fun f(b: Int) = flags and b != 0
    val tx get() = f(1); val partial get() = f(2); val low get() = f(4); val hb get() = f(8); val snrReport get() = f(16); val cq get() = f(32)
    val toMe get() = f(64); val group get() = f(128); val bad get() = f(512); val auto get() = f(1024); val isNew get() = f(2048)
    /** Without "FROM: ". */
    val body get() = if (from.isNotEmpty() && text.startsWith("$from:")) text.substring(from.length + 1).trim() else text
}

internal data class Js8Station(val call: String, val grid: String, val ms: Long, val snr: Int, val hz: Int = 0, val submode: Int = 0, val flags: Int = 0,
                               val heardMeMs: Long = 0, val reported: Int? = null, val via: String = "", val now: Boolean = true) {
    val heardMe get() = flags and 1 != 0; val gate get() = flags and 2 != 0; val qso get() = flags and 8 != 0
}

internal data class Js8Mail(val id: Int, val ms: Long, val from: String, val to: String, val path: String, val read: Boolean, val text: String,
                            val held: Boolean = false, val group: Boolean = false, val got: Int = 0)
internal data class Js8Offer(val id: Int, val call: String, val kind: String, val text: String)
/** state: 0 nothing, 1 waiting for its slot, 2 on the air. next: JS8's clock, ms. */
internal data class Js8Sending(val state: Int = 0, val frame: Int = 0, val frames: Int = 0, val next: Long = 0, val hz: Int = 0, val speed: Int = 0, val auto: Boolean = false, val text: String = "")
internal class Js8Past(val call: String, val grid: String, val first: Long, val last: Long, val heardMe: Long, val snr: Int, val reported: Int?,
                       val infoMs: Long, val info: String, val statusMs: Long, val status: String) {
    class Talk(val band: String, val start: Long, val lines: Int, val logged: Boolean) { val text = ArrayList<Js8Row>() }
    val talks = ArrayList<Talk>()
    var whole = false
}
internal data class Js8LogData(val call: String, val grid: String, val start: Long, val sent: String, val rcvd: String, val heard: String, val twoWay: Boolean)

/** Everything the core said, put together. */
internal class Js8Book {
    val rows = java.util.TreeMap<Int, Js8Row>()
    val stations = LinkedHashMap<String, Js8Station>()
    val ever = LinkedHashMap<String, Js8Station>()
    /** Messages (rows) of stations that heard you there: the core's stations are those of the frequency it's on, the rows stay for others. */
    val hearsMe = HashSet<Int>()
    val mail = java.util.TreeMap<Int, Js8Mail>()
    val held = java.util.TreeMap<Int, Js8Mail>()
    val offers = LinkedHashMap<Int, Js8Offer>()
    val marks = ArrayDeque<LongArray>()               // JS8's ms, Hz, submode, level
    var sending = Js8Sending(); private set
    var switches: Map<String, String> = emptyMap(); private set
    var drift = 0L; private set
    /** JS8's clock less this one, ms (in Remote it's the server's). */
    var clock = 0L; private set
    var past: Js8Past? = null; private set
    var snapping = false; private set
    private var talks = HashMap<String, Js8Past.Talk>()

    fun num(k: String): Long = switches[k]?.toLongOrNull() ?: 0
    fun on(k: String) = switches[k] == "1"

    fun clear() {
        rows.clear(); stations.clear(); ever.clear(); mail.clear(); held.clear(); offers.clear(); marks.clear(); hearsMe.clear()
        sending = Js8Sending(); switches = emptyMap(); past = null; snapping = false
    }

    /** What the decoder tried. Every pass reports its candidates again: one from moments ago gets the better colour where it is (OpenX6100's mark_show()). */
    private fun mark(ms: Long, hz: Long, submode: Long, level: Long) {
        val sp = Js8Text.SPEEDS[Js8Text.speedOf(submode.toInt())]
        val pass = minOf(8000L, sp.period * 500L)          // the passes over one frame; Turbo's next one can come 4 s after the last of them
        val i = marks.indexOfLast { it[2] == submode && ms - it[0] in 0..pass && kotlin.math.abs(it[1] - hz) <= sp.width / 2 }
        if (i < 0) { marks.addLast(longArrayOf(ms, hz, submode, level)); while (marks.size > 400) marks.removeFirst() }
        else if (level > marks[i][3]) marks[i] = longArrayOf(marks[i][0], marks[i][1], submode, level)
    }

    private fun rep(t: String) = t.toIntOrNull()

    /** One line. True: it's in here now; false: it's for the app (a notice, a preview, a question). */
    fun take(f: List<String>, now: Long): Boolean {
        fun s(i: Int) = f.getOrElse(i) { "" }
        fun n(i: Int) = s(i).toIntOrNull() ?: 0
        fun l(i: Int) = s(i).toLongOrNull() ?: 0
        when (f[0]) {
            "snap" -> { val m = marks.toList(); clear(); marks.addAll(m); snapping = true }
            "snapend" -> snapping = false
            "m" -> rows[n(1)] = Js8Row(n(1), l(2), s(10), false, n(3), s(4).toDoubleOrNull() ?: 0.0, s(5).toDoubleOrNull()?.toInt() ?: 0, n(6), n(7), s(8), s(9), n(11), n(12), n(13)).also { if (stations[it.from]?.heardMe == true) hearsMe.add(it.id) }
            "i" -> rows[n(1)] = Js8Row(n(1), l(2), s(3), true)
            "s" -> { stations[s(1)] = Js8Station(s(1), s(2), l(3), n(4), n(5), n(6), n(7), l(8), if (n(7) and 4 != 0) n(9) else null, s(10)); if (n(7) and 1 != 0) rows.values.forEach { if (it.from == s(1) && it.ms > l(3) - 3_600_000) hearsMe.add(it.id) } }
            "sx" -> stations.remove(s(1))
            "e" -> ever[s(1)] = Js8Station(s(1), s(2), l(3), n(6), flags = if (l(5) > 0) 1 else 0, heardMeMs = l(5), reported = rep(s(7)), now = false)
            "e0" -> ever.clear()
            "b" -> mail[n(1)] = Js8Mail(n(1), l(2), s(3), s(4), s(5), s(6) == "1", s(7))
            "bx" -> mail.remove(n(1))
            "h" -> held[n(1)] = Js8Mail(n(1), l(2), s(3), s(4), s(5), s(6) == "1", s(9), true, s(7) == "1", n(8))
            "hx" -> held.remove(n(1))
            "o" -> offers[n(1)] = Js8Offer(n(1), s(2), s(3), s(4))
            "ox" -> offers.remove(n(1))
            "t" -> sending = Js8Sending(n(1), n(2), n(3), l(4), n(5), n(6), s(7) == "1", s(8))
            "a" -> switches = s(1).split(' ').mapNotNull { w -> w.indexOf('=').takeIf { it > 0 }?.let { w.substring(0, it) to w.substring(it + 1) } }.toMap()
            "c" -> { clock = l(1) - now; drift = l(2) }
            "k" -> mark(l(1), l(2), l(3), l(4))
            "hc" -> { past = Js8Past(s(1), s(2), l(3), l(4), l(5), n(6), rep(s(7)), l(8), s(9), l(10), s(11)); talks = HashMap() }
            "hq" -> past?.let { p -> Js8Past.Talk(s(2), l(3), n(5), s(6) == "1").also { talks[s(1)] = it; p.talks.add(it) } }
            "hl" -> talks[s(1)]?.text?.add(Js8Row(0, l(2), s(5), snr = n(4), flags = n(3)))
            "hend" -> past?.whole = true
            else -> return false
        }
        while (rows.size > 400) rows.firstKey().let { rows.remove(it); hearsMe.remove(it) }
        return true
    }
}

internal object Js8Text {
    class Speed(val name: String, val submode: Int, val period: Int, val width: Int)
    /** js8_speed_t's order: the number the core knows them by. */
    val SPEEDS = listOf(Speed("Normal", 0, 15, 50), Speed("Fast", 1, 10, 80), Speed("Turbo", 2, 6, 160), Speed("Slow", 4, 30, 25), Speed("Ultra", 8, 4, 250))
    fun speedOf(submode: Int) = SPEEDS.indexOfFirst { it.submode == submode }.coerceAtLeast(0)

    /** What's typed: JS8 has capitals only. */
    fun clean(t: String) = t.uppercase(Locale.ROOT).filter { it in ' '..'~' }.take(400)

    /** What goes out when it's typed in a chat: with their call in front, unless it's there or it's for somebody else. */
    fun air(chat: String, typed: String): String = to(chat, typed.trim()).let { if (REACH.containsMatchIn(it)) "$it?" else it }
    private val REACH = Regex(" QUERY CALL [A-Z0-9/]+$")            // it's a question: the ? goes on by itself
    private fun to(chat: String, t: String): String {
        if (chat.isEmpty() || t.isEmpty() || t.startsWith("@") || t.startsWith("$chat>") || t == chat || t.startsWith("$chat ")) return t
        if (t == "CQ" || t.startsWith("CQ ") || t == "HB" || t.startsWith("HB ") || t.startsWith("HEARTBEAT")) return t
        return "$chat $t"
    }

    /** What the list of everything shows: OpenX6100's Show button (All, No HB, Directed), and CQs and those who hear you by themselves. */
    enum class Show(val label: String) { ALL("All"), NO_HB("No heartbeats"), CQ("CQ"), HEARS_ME("Hears me"), FOR_ME("For me") }
    /** [hears]: the one who sent it hears you; [groups]: yours. Your own, and what's to you, always show; the app's notes with All and No heartbeats. */
    fun shows(r: Js8Row, show: Show, hears: Boolean, groups: Collection<String>) = when {
        show == Show.ALL || r.tx || !r.info && r.toMe -> true
        r.info -> show == Show.NO_HB
        show == Show.NO_HB -> !r.hb && !r.snrReport
        show == Show.CQ -> r.cq
        show == Show.HEARS_ME -> hears
        else -> r.to in groups && !r.hb && !r.cq
    }

    /** Belongs in the chat with that station or group; "" = everything. */
    fun inChat(r: Js8Row, chat: String) = chat.isEmpty() || (!r.info && (r.from == chat || r.to == chat || r.to.split('>').contains(chat)))

    /** How a bubble shows it: who it's from and to is plain there. */
    fun bubble(r: Js8Row, chat: String, me: String): String {
        val b = r.body
        val to = if (r.tx || chat.startsWith("@")) chat else me
        return if (to.isNotEmpty() && b.startsWith("$to ")) b.substring(to.length + 1).trim() else b
    }

    private val SPLIT = Regex("[> \\t:]+")
    private fun strip(t: String) = t.trim { !it.isLetterOrDigit() && it != '@' && it != '/' }
    private fun base(c: String) = c.split('/').maxByOrNull { p -> if (p.any(Char::isDigit)) p.length else 0 } ?: c

    /** The alert word this message has, or "". A callsign in the list also matches who sent it, /P or not. */
    fun alert(text: String, from: String, words: String): String {
        val have = text.uppercase().split(SPLIT).map(::strip)
        for (w in words.uppercase().split(' ', ',', '\t').filter { it.isNotEmpty() }.distinct().take(12)) {
            if (w in have) return w
            if (w.any(Char::isDigit) && w[0] != '@' && from.isNotEmpty() && base(from) == base(w)) return w
        }
        return ""
    }

    private val SIG = Regex("(?:^| )FROM ([A-Z0-9/]{3,})(?: NEXT MSG ID (\\d{1,6})(?: \\+\\d+)?)?\\s*$")
    /** A delivered message's "... FROM N0XYZ NEXT MSG ID 4": who wrote it, and the next one held there (0 = none). */
    fun signature(text: String): Pair<String, Int>? = SIG.find(text)?.takeIf { m -> m.groupValues[1].let { c -> c.any(Char::isDigit) && c.any(Char::isLetter) } }
        ?.let { it.groupValues[1] to (it.groupValues[2].toIntOrNull() ?: 0) }

    fun ago(ms: Long): String = when {
        ms < 60_000 -> "now"
        ms < 3_600_000 -> "${ms / 60_000} min"
        ms < 86_400_000 -> "${ms / 3_600_000} h"
        else -> "${ms / 86_400_000} d"
    }
    fun mmss(ms: Long): String = (ms.coerceAtLeast(0) / 1000).let { "%d:%02d".format(Locale.US, it / 60, it % 60) }
    fun db(v: Int) = if (v > 0) "+$v" else "$v".replace('-', '−')
}

/** APRS messages over JS8 ("@APRSIS CMD :ADDRESSEE:text"): a JS8Call gateway that hears them passes them on. */
internal object Aprs {
    const val CMD = "@APRSIS CMD :"
    const val MAX = 67
    class Service(val name: String, val to: String, val text: String, val hint: String)
    private const val POS = "uses your last APRS position: spot your grid first"
    /** The ones that answered (OpenX6100's list, 2026-09-28). %s: your grid. */
    val SERVICES = listOf(
        Service("Weather today", "MPAD", "grid %s today", "MPAD: the weather at your grid, worldwide"),
        Service("Weather tomorrow", "MPAD", "grid %s tomorrow", "MPAD: the weather at your grid, worldwide"),
        Service("US forecast", "WXBOT", "grid %s brief", "WXBOT: the US National Weather Service only"),
        Service("Nearest wx station", "WXNOW", "N 1", "WXNOW: $POS"),
        Service("Sunrise / sunset", "MPAD", "riseset", "MPAD: $POS"),
        Service("Nearest repeater", "MPAD", "repeater 2m", "MPAD: 2m, 70cm, c4fm, dmr…; $POS"),
        Service("Next ISS pass", "MPAD", "satpass iss", "MPAD: $POS"),
        Service("Nearest hospital", "MPAD", "osm hospital", "MPAD: $POS"),
        Service("Nearest fuel", "MPAD", "osm fuel", "MPAD: $POS"),
        Service("Drinking water", "MPAD", "osm drinking_water", "MPAD: $POS"),
        Service("Where am I", "MPAD", "whereami", "MPAD: $POS"),
        Service("Email my position", "MPAD", "posmsg ", "MPAD emails a map link: type the address; it $POS"),
        Service("Airport weather", "MPAD", "metar", "MPAD: the nearest airport's; $POS"),
        Service("Callsign lookup", "WHO-IS", "", "WHO-IS: type a callsign"),
        Service("Magic 8-ball", "MPAD", "magic8ball", "MPAD's magic 8-ball"),
        Service("Joke", "JOKE", "joke", "a joke from JOKE"),
    )
    fun head(to: String) = CMD + to.padEnd(9) + ":"

    /** text: what to send, "" with an error. id: its gateway's receipt will carry it (ACKid). */
    class Ready(val text: String, val error: String = "", val id: String = "", val to: String = "", val dest: String = "", val pota: String = "", val sota: String = "")
    private val ID = Regex("\\{([A-Za-z0-9]{1,5})\\}?$")

    /** Anything typed goes through here: an APRS message is checked, and an SMS or email gets a message id. nextId: 1..99.
     *  Winlink answers each message with its own reply, so it gets none. */
    fun prepare(t: String, nextId: () -> Int): Ready {
        if (!t.startsWith(CMD)) return Ready(t)
        val rest = t.substring(CMD.length)
        if (rest.length < 10 || rest[9] != ':') return Ready("", "APRS: the addressee is 9 characters, then “:”")
        val to = rest.take(9).trim()
        val body = rest.substring(10).trim()
        if (body.isEmpty()) return Ready("", "APRS: nothing to send to $to yet")
        val wants = to == "SMS" || to == "EMAIL-2"
        val out = if (wants && '{' !in body) "$body{%02d}".format(Locale.US, nextId()) else body
        val id = ID.find(out)
        val len = id?.range?.first ?: out.length
        if (len > MAX) return Ready("", "APRS takes $MAX characters, this is $len: shorten it")
        val w = body.split(' ').filter { it.isNotEmpty() }
        val pota = if (to == "APSPOT" && w.getOrNull(0) == "!" && w.getOrNull(1) == "POTA") w.getOrElse(2) { "" } else ""
        val sota = if (to == "APRS2SOTA") w[0] else ""
        return Ready(CMD + to.padEnd(9) + ":" + out, "", if (wants) id?.groupValues?.get(1) ?: "" else "", to, w[0], pota, sota)
    }

    fun kind(to: String) = when (to) { "SMS" -> "SMS"; "EMAIL-2" -> "Email"; "WLNK-1" -> "Winlink"; else -> to }

    /** "=4916.9 N/12307.2 WG MESSAGE": to about 185 m, which JS8 sends in far fewer bits; /G is the grid square's symbol. */
    fun position(lat: Double, lon: Double, comment: String): String {
        fun part(v: Double, digits: Int): String {
            var d = abs(v).toInt()
            var m = (abs(v) - d) * 60
            if (m >= 59.95) { d++; m = 0.0 }
            return "%0${digits}d%04.1f ".format(Locale.US, d, m)
        }
        return "=" + part(lat, 2) + (if (lat < 0) 'S' else 'N') + "/" + part(lon, 3) + (if (lon < 0) 'W' else 'E') + "G " + comment
    }

    /** A place report: "@APRSIS GRID <grid>" as desktop JS8Call sends it; with a message, a position with it as its comment. */
    fun beacon(grid: String, lat: Double, lon: Double, message: String): String {
        val m = message.trim()
        return if (m.isEmpty()) "@APRSIS GRID ${grid.uppercase()}" else "@APRSIS CMD " + position(lat, lon, m)
    }

    /** A grid of so many characters (2..10) for a place. */
    fun grid(lat: Double, lon: Double, chars: Int): String {
        var x = (lon + 180) / 20
        var y = (lat + 90) / 10
        if (x < 0 || x >= 18 || y < 0 || y >= 18) return ""
        val b = StringBuilder()
        var i = 0
        while (b.length < chars) {
            val a = x.toInt()
            val c = y.toInt()
            if (i % 2 == 0) b.append('A' + a).append('A' + c) else b.append(a).append(c)
            val m = if (i % 2 == 0) 10 else 24        // fields and subsquares have 10 x 10 in them, squares 24 x 24
            x = (x - a) * m
            y = (y - c) * m
            i++
        }
        return b.toString()
    }

    /** The middle of a grid (4 or 6 characters): latitude, longitude; null = it isn't one. */
    fun place(grid: String): Pair<Double, Double>? {
        val g = grid.uppercase()
        if (g.length < 4 || g[0] !in 'A'..'R' || g[1] !in 'A'..'R' || !g[2].isDigit() || !g[3].isDigit()) return null
        var lon = (g[0] - 'A') * 20.0 - 180 + (g[2] - '0') * 2
        var lat = (g[1] - 'A') * 10.0 - 90 + (g[3] - '0')
        if (g.length >= 6 && g[4] in 'A'..'X' && g[5] in 'A'..'X') { lon += (g[4] - 'A') / 12.0 + 1 / 24.0; lat += (g[5] - 'A') / 24.0 + 1 / 48.0 } else { lon += 1; lat += 0.5 }
        return lat to lon
    }

    /** MHz with at least 3 decimals, more only when needed: "7.078", "7.1855". */
    fun mhz(hz: Long): String {
        var s = "%d.%06d".format(Locale.US, hz / 1_000_000, hz % 1_000_000)
        while (s.endsWith('0') && s.length - s.indexOf('.') > 4) s = s.dropLast(1)
        return s
    }
    /** kHz ("7185.5"), or MHz under 1000 ("144.2"); null = not a frequency from 1.8 MHz to 1.3 GHz. */
    fun hz(t: String): Long? {
        val v = t.trim().replace(',', '.').toDoubleOrNull() ?: return null
        val hz = Math.round(if (v < 1000) v * 1e6 else v * 1e3)
        return hz.takeIf { it in 1_800_000..1_300_000_000 }
    }

    val POTA_MODES = listOf("DATA", "SSB", "CW", "FM", "AM", "FT8")
    val SOTA_MODES = listOf("DATA", "SSB", "CW", "FM", "AM", "DV")
    fun pota(park: String, hz: Long, mode: String, note: String) = head("APSPOT") + "! POTA $park ${mhz(hz)} $mode $note".trim()
    fun sota(summit: String, hz: Long, mode: String, me: String, note: String) = head("APRS2SOTA") + "$summit ${mhz(hz)} $mode $me $note".trim()

    /** Who sent a message a gateway passed on: "... DE N0CALL". */
    fun sender(text: String): String? = text.trim().let { t -> t.lastIndexOf(" DE ").takeIf { it >= 0 }?.let { t.substring(it + 4).trim() } }?.takeIf { it.isNotEmpty() && ' ' !in it && it.length <= 9 }

    /** A text from a phone starts with "@number", which the gateway needs at the front of the answer. */
    fun smsFrom(text: String, sender: String): String? =
        if (!sender.startsWith("SMS")) null else text.trim().substringBefore(' ').takeIf { it.length > 1 && it[0] == '@' && it.drop(1).all(Char::isLetterOrDigit) }
}
