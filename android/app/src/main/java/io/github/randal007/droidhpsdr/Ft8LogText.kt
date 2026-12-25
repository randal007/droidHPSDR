// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.time.Instant
import java.time.LocalDateTime
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs

/** One contact. Times: UTC, seconds. hz: the frequency it was sent on; band: metres, 0 = not a band. The rest is what
 *  JS8's log box asks: myPota / mySota: the park or summit you're at; op: the operator, if it isn't your call; and the keyboard
 *  modes': qth, their place; sub: ADIF's name for the variant, "OLIVIA 32/1000"; stx, srx: contest numbers (0, "": none). extra: what another program's log had
 *  besides, as ADIF, so that it goes out again. */
data class Qso(val call: String, val grid: String, val sent: String, val rcvd: String, val began: Long, val ended: Long,
               val hz: Long, val band: Int, val mode: String = "FT8", val me: String = "", val myGrid: String = "",
               val name: String = "", val comment: String = "", val myPota: String = "", val mySota: String = "", val op: String = "",
               val qth: String = "", val sub: String = "", val stx: Int = 0, val srx: String = "", val extra: String = "")

/** The log as ADIF, which it's also kept in. Nothing of Android in here: tested on the PC (./gradlew ft8Test). */
internal object Adif {
    /** The modes ADIF has as a kind of another. */
    private val KIND = mapOf("JS8" to "MFSK", "FT4" to "MFSK", "FT2" to "MFSK", "PSK31" to "PSK", "FREEDV" to "DIGITALVOICE")
    private val DAY = DateTimeFormatter.ofPattern("yyyyMMdd", Locale.US)
    private val TIME = DateTimeFormatter.ofPattern("HHmmss", Locale.US)
    private val BANDS = listOf(160 to 1_800..2_000, 80 to 3_500..4_000, 60 to 5_060..5_450, 40 to 7_000..7_300, 30 to 10_100..10_150,
        20 to 14_000..14_350, 17 to 18_068..18_168, 15 to 21_000..21_450, 12 to 24_890..24_990, 11 to 26_000..27_999, 10 to 28_000..29_700,
        6 to 50_000..54_000, 4 to 70_000..71_000, 2 to 144_000..148_000)
    fun band(hz: Long): Int = BANDS.firstOrNull { hz / 1000 in it.second }?.first ?: 0

    /** "20 m", "CB"; "" = not on a band. ADIF has no 11 m: the frequency says it there. */
    fun bandName(b: Int) = if (b == 11) "CB" else if (b > 0) "$b m" else ""
    fun bandName(hz: Long) = bandName(band(hz))

    fun head() = "droidHPSDR's log\n<ADIF_VER:5>3.1.4 <PROGRAMID:10>droidHPSDR <EOH>\n"

    /** Müller: Muller. */
    private fun ascii(v: String) = (if (v.all { it <= '~' }) v else java.text.Normalizer.normalize(v, java.text.Normalizer.Form.NFD)).filter { it in ' '..'~' }

    fun line(q: Qso): String {
        val b = StringBuilder()
        fun f(name: String, v: String) {
            val t = ascii(v)          // ADIF counts characters: only ASCII, so bytes and characters agree
            if (t.isNotEmpty()) b.append("<$name:${t.length}>$t ")
        }
        val a = Instant.ofEpochSecond(q.began).atZone(ZoneOffset.UTC)
        val e = Instant.ofEpochSecond(q.ended).atZone(ZoneOffset.UTC)
        f("CALL", q.call); f("GRIDSQUARE", q.grid); KIND[q.mode]?.let { f("MODE", it); f("SUBMODE", q.mode) } ?: run { f("MODE", q.mode); f("SUBMODE", q.sub) }
        f("RST_SENT", q.sent); f("RST_RCVD", q.rcvd)
        if (q.stx > 0) f("STX", "${q.stx}"); f("SRX", q.srx)
        f("QSO_DATE", DAY.format(a)); f("TIME_ON", TIME.format(a)); f("QSO_DATE_OFF", DAY.format(e)); f("TIME_OFF", TIME.format(e))
        if (q.band > 0 && !(q.band == 11 && band(q.hz) == 11)) f("BAND", "${q.band}m")
        if (q.hz > 0) f("FREQ", String.format(Locale.US, "%.6f", q.hz / 1e6))
        f("STATION_CALLSIGN", q.me); f("MY_GRIDSQUARE", q.myGrid)
        f("NAME", q.name); f("QTH", q.qth); f("COMMENT", q.comment); f("OPERATOR", q.op)
        if (q.myPota.isNotEmpty()) { f("MY_SIG", "POTA"); f("MY_SIG_INFO", q.myPota) }
        f("MY_SOTA_REF", q.mySota)
        return b.append(if (q.band > 0) q.extra.replace(CM, "") else q.extra).append("<EOR>\n").toString()
    }

    // QRZ.com's mark, ADIF's own fields; the log keeps them with what else it has no place for
    private val QRZ = Regex("<QRZCOM_QSO_UPLOAD_(?:STATUS|DATE):\\d+>[^<]*")
    private val PRIVATE = Regex("<(?:QRZCOM|APP)_[^:>]*:\\d+>[^<]*")
    private val MARK = Regex("<QRZCOM_QSO_UPLOAD_STATUS:1>([YMN])")
    /** 'Y': it's in the QRZ logbook; 'M': it was, and has been changed here since; 'N': it may be (no answer came, or all is sent again); ' ': not. */
    fun qrz(q: Qso): Char = if (q.extra.isEmpty()) ' ' else MARK.find(q.extra)?.groupValues?.get(1)?.get(0) ?: ' '
    fun withQrz(q: Qso, status: Char, day: java.time.LocalDate? = null): Qso = q.copy(extra = q.extra.replace(QRZ, "") +
        (if (status == ' ') "" else "<QRZCOM_QSO_UPLOAD_STATUS:1>$status ") + (day?.let { "<QRZCOM_QSO_UPLOAD_DATE:8>${DAY.format(it)} " } ?: ""))
    /** VE7XYZ/P, W7/VE7XYZ, KH6/W1A, K1ABC/9A, VP2E/K1AB: the callsign, the part that ends in a digit and letters; of two (VP2E), the one with
     *  more letters there. */
    private val CALL = Regex("[A-Z0-9]*[0-9][A-Z]+")
    /** Countries written with a letter at the end: they look like calls. */
    private val COUNTRY = setOf("VP2E", "VP2M", "VP2V", "C6A")
    private fun base(c: String) = c.uppercase().split('/').let { p ->
        p.filter { it.length > 2 && it !in COUNTRY && CALL.matches(it) }.reversed().maxByOrNull { x -> x.takeLastWhile { it.isLetter() }.length } ?: p.maxByOrNull { it.length } ?: c }
    private val SAID = DateTimeFormatter.ofPattern("d MMM yyyy", Locale.US)
    /** For the box a contact is written in: "worked before: 20 m SSB, 12 Mar 2026 · John", the last time of [l]; "" = never. */
    fun before(l: List<Qso>, call: String, now: Long): String {
        if (call.length < 3) return ""
        val had = l.filter { base(it.call) == base(call) }.sortedByDescending { it.began }
        val q = had.firstOrNull() ?: return ""
        fun day(t: Long) = Instant.ofEpochSecond(t).atZone(ZoneOffset.UTC).toLocalDate()
        val at = if (day(q.began) == day(now)) "today " + DateTimeFormatter.ofPattern("HH:mm", Locale.US).format(Instant.ofEpochSecond(q.began).atZone(ZoneOffset.UTC)) + " UTC" else SAID.format(day(q.began))
        return (if (had.size == 1) "worked before: " else "worked ${had.size} times, last: ") + listOf(bandName(q.band), q.mode).filter { it.isNotEmpty() }.joinToString(" ") + ", $at" +
            (had.firstOrNull { it.name.isNotEmpty() }?.let { " · ${it.name}" } ?: "")
    }

    /** One contact as it goes there: without the log's own marks. */
    fun forQrz(q: Qso) = line(q.copy(extra = q.extra.replace(PRIVATE, ""))).trim()
    /** [new] in the place of [old]: what QRZ has isn't what's here any more, if anything it gets was changed. */
    fun edited(old: Qso, new: Qso): Qso = when {
        qrz(old) == ' ' -> withQrz(new, ' ')
        forQrz(old) == forQrz(new) -> new.copy(extra = old.extra)
        else -> withQrz(new, 'M')
    }

    /** What's in an ADIF text; a record without a call or a time is left out. */
    fun read(text: String): List<Qso> {
        val out = ArrayList<Qso>()
        val rec = LinkedHashMap<String, String>()
        var i = Regex("<EOH>", RegexOption.IGNORE_CASE).find(text)?.let { it.range.last + 1 } ?: 0
        while (true) {
            val a = text.indexOf('<', i)
            val e = if (a < 0) -1 else text.indexOf('>', a)
            if (e < 0) break
            val tag = text.substring(a + 1, e).split(':')
            val said = (tag.getOrNull(1)?.toIntOrNull() ?: 0).coerceAtLeast(0)
            val n = said.coerceAtMost(text.length - e - 1)
            i = e + 1 + n
            // with accents in it, many programs count bytes, not letters: the right end is the one with a tag after it
            // (one that has gone past its end into the next field shows a < in it)
            if (n > 0 && text.substring(e + 1, i).let { v -> v.any { it > '~' } && (said > n || '<' in v || !tagAt(text, i)) }) {
                var k = e + 1
                var m = 0
                while (k < text.length && m < said) { val c = text[k++]; m += if (c < '\u0080') 1 else if (c < '\u0800' || c.isSurrogate()) 2 else 3 }
                if (m == said && tagAt(text, k)) i = k
            }
            if (tag[0].equals("EOR", true)) { qso(rec)?.let(out::add); rec.clear() } else rec[tag[0].uppercase()] = text.substring(e + 1, i)
        }
        return out
    }

    private fun tagAt(t: String, at: Int): Boolean { var k = at; while (k < t.length && t[k].isWhitespace()) k++; return k == t.length || t[k] == '<' }

    private fun qso(r: Map<String, String>): Qso? {
        val on = time(r["QSO_DATE"], r["TIME_ON"]) ?: return null
        val hz = r["FREQ"]?.toDoubleOrNull()?.let { Math.round(it * 1e6) } ?: 0
        return Qso(r["CALL"]?.takeIf { it.isNotEmpty() } ?: return null, r["GRIDSQUARE"] ?: "", r["RST_SENT"] ?: "", r["RST_RCVD"] ?: "",
            on, r["TIME_OFF"]?.let { time(r["QSO_DATE_OFF"] ?: r["QSO_DATE"], it) } ?: on, hz,
            metres(r) ?: band(hz), (r["SUBMODE"]?.takeIf { it in KIND } ?: r["MODE"]) ?: "FT8", r["STATION_CALLSIGN"] ?: "", r["MY_GRIDSQUARE"] ?: "",
            r["NAME"] ?: "", r["COMMENT"] ?: "", if (r["MY_SIG"] == "POTA") r["MY_SIG_INFO"] ?: "" else "", r["MY_SOTA_REF"] ?: "", r["OPERATOR"] ?: "",
            r["QTH"] ?: "", r["SUBMODE"]?.takeIf { it !in KIND } ?: "", r["STX"]?.toIntOrNull() ?: 0, r["SRX"] ?: "", extra(r))
    }

    private val CM = Regex("<BAND:\\d+>[^<]*")
    private fun metres(r: Map<String, String>) = r["BAND"]?.lowercase()?.removeSuffix("m")?.toIntOrNull()
    private val OURS = ("CALL GRIDSQUARE MODE SUBMODE RST_SENT RST_RCVD STX SRX QSO_DATE TIME_ON QSO_DATE_OFF TIME_OFF BAND FREQ STATION_CALLSIGN MY_GRIDSQUARE NAME QTH COMMENT OPERATOR " +
        "MY_SOTA_REF").split(' ').toSet()
    private fun extra(r: Map<String, String>) = r.entries.filter { (k, _) -> (k !in OURS || k == "BAND" && metres(r) == null) && !(r["MY_SIG"] == "POTA" && k.startsWith("MY_SIG")) }.joinToString("") { (k, v) ->
        val t = ascii(v)
        if (t.isEmpty()) "" else "<$k:${t.length}>$t "
    }

    private val TYPED = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm", Locale.US)
    fun typed(at: Long): String = TYPED.format(Instant.ofEpochSecond(at).atZone(ZoneOffset.UTC))
    /** "2026-12-23 18:05", UTC; null: it isn't a time. */
    fun typed(t: String): Long? = try { LocalDateTime.parse(t.trim(), TYPED).toEpochSecond(ZoneOffset.UTC) } catch (_: java.time.format.DateTimeParseException) { null }

    /** What a search finds: every word of it in the call, name, place, grid, comment, park or summit; mode "" and band 0: all. */
    fun find(l: List<Qso>, words: String, mode: String, band: Int): List<Qso> {
        val w = words.uppercase().split(' ').filter { it.isNotEmpty() }
        return l.filter { q -> (mode.isEmpty() || q.mode == mode) && (band == 0 || q.band == band) &&
            (w.isEmpty() || "${q.call} ${q.name} ${q.qth} ${q.grid} ${q.comment} ${q.myPota} ${q.mySota}".uppercase().let { t -> w.all { it in t } }) }
    }

    private fun time(d: String?, t: String?): Long? = try {
        LocalDateTime.parse((d ?: "") + (t ?: "").padEnd(6, '0'), DateTimeFormatter.ofPattern("yyyyMMddHHmmss", Locale.US)).toEpochSecond(ZoneOffset.UTC)
    } catch (_: java.time.format.DateTimeParseException) { null }

    /** ft8_tx.c's line for a QSO: call|grid|report given|report got|began|ended|Hz|mode; null = it isn't one. */
    fun fromCore(t: String, me: String, myGrid: String): Qso? {
        val f = t.split('|')
        if (f.size < 7 || f[0].isEmpty()) return null
        val hz = f[6].toLongOrNull() ?: 0
        return Qso(f[0], f[1], f[2], f[3], f[4].toLongOrNull() ?: return null, f[5].toLongOrNull() ?: return null, hz, band(hz), f.getOrNull(7)?.takeIf { it.isNotEmpty() } ?: "FT8", me, myGrid)
    }
}

/** A free spot for your signal (as wide as theirs: width, Hz), 300..2700 Hz, in the middle of the widest gap: of gaps nearly as wide, the
 *  nearest to where you are. used: where the last slots' signals start. */
internal fun ft8Clear(used: List<Int>, near: Int, width: Int = 50): Int {
    val s = (listOf(300 - width) + used.filter { it in 300 - width..2750 } + listOf(2750)).sorted()
    val gaps = s.zipWithNext().map { (a, b) -> (a + width) to b - width }.filter { it.second >= it.first }.ifEmpty { return near }
    val wide = gaps.maxOf { it.second - it.first }
    val (a, b) = gaps.filter { it.second - it.first >= minOf(wide, 100) }.minBy { (a, b) -> abs(near.coerceIn(a, b) - near) }
    // at least 25 Hz off both, where there's room
    val m = minOf(25, (b - a) / 2)
    return near.coerceIn(a + m, b - m)
}
