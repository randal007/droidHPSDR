// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.io.ByteArrayOutputStream
import java.io.OutputStream
import java.util.Locale
import java.util.zip.CRC32
import java.util.zip.Deflater
import kotlin.math.abs
import kotlin.math.roundToInt

/** One broadcast: the minute of the day it starts (UTC), what it is. */
internal data class WefaxEntry(val minute: Int, val text: String) { val time get() = "%02d%02d".format(Locale.US, minute / 60, minute % 60) }
/** hz: as published; the dial goes 1.9 kHz lower. */
internal data class WefaxFreq(val call: String, val hz: Long, val entries: List<WefaxEntry>) {
    val dial get() = hz - WefaxText.CENTRE
    val khz get() = WefaxText.khz(hz)
}
internal data class WefaxStation(val country: String, val place: String, val call: String, val note: String, val at: Pair<Double, Double>?, val months: IntRange?, val freqs: List<WefaxFreq>) {
    val name get() = call.ifEmpty { place }
    val key get() = "$call|$place"
    /** It sends at this time of year. */
    fun sends(utc: Long) = months == null || java.time.Instant.ofEpochSecond(utc).atZone(java.time.ZoneOffset.UTC).monthValue in months
}

/** What's known about a chart beside its points (<id>.txt). shift and slant: where its lines begin and how they lean, points (wefax_app.h). */
internal data class WefaxChart(
    val id: String, val utc: Long, val hz: Long, val lpm: Int, val ioc: Int, val how: Char, val rows: Int, val shift: Double, val slant: Double, val sure: Int,
    val call: String, val place: String, val title: String, val end: Char = 't',
    val turn: Int = 0, val negative: Boolean = false, val mirror: Boolean = false, val mine: Boolean = false,
    /** A cleaned one is there too: it was made with these. */
    val cleaned: Boolean = false, val cShift: Double = 0.0, val cSlant: Double = 0.0,
) {
    val secs get() = rows * 60 / lpm.coerceAtLeast(1)
    /** How high a point is drawn, against its width: IOC 288 has half the lines. */
    val tall get() = if (ioc == 288) 2f else 1f
    fun line() = listOf(1, utc, hz, lpm, ioc, how, rows, shift, slant, sure, call, place, title, end, turn, if (negative) 1 else 0, if (mirror) 1 else 0, if (mine) 1 else 0, if (cleaned) 1 else 0, cShift, cSlant)
        .joinToString("\t") { it.toString().replace('\t', ' ').replace('\n', ' ') }
    companion object {
        fun of(id: String, line: String): WefaxChart? = try {
            val f = line.trimEnd('\n').split('\t')
            WefaxChart(id, f[1].toLong(), f[2].toLong(), f[3].toInt(), f[4].toInt(), f[5][0], f[6].toInt(), f[7].toDouble(), f[8].toDouble(), f[9].toInt(), f[10], f[11], f[12], f[13].firstOrNull() ?: 't',
                f[14].toInt(), f[15] == "1", f[16] == "1", f[17] == "1", f[18] == "1", f[19].toDouble(), f[20].toDouble()).takeIf { it.rows > 0 && it.lpm > 0 }
        } catch (_: Exception) { null }
    }
}

/** A chart's lines as they come, in any order, some of them again. */
internal class WefaxLines {
    var g = ByteArray(WefaxText.W * 256); private set
    private val have = java.util.BitSet()
    var rows = 0; private set                      // up to the last one that's here
    /** False: it isn't a line. */
    fun put(row: Int, b64: String): Boolean {
        if (row !in 0 until WefaxText.ROWS) return false
        val b = try { java.util.Base64.getDecoder().decode(b64) } catch (_: IllegalArgumentException) { return false }
        if (b.size != WefaxText.W) return false
        if ((row + 1) * WefaxText.W > g.size) g = g.copyOf(minOf(WefaxText.ROWS, maxOf(row + 1, 2 * g.size / WefaxText.W)) * WefaxText.W)
        b.copyInto(g, row * WefaxText.W)
        have.set(row)
        rows = maxOf(rows, row + 1)
        return true
    }
    /** The first line that's missing among the first n; n: none. */
    fun missing(n: Int) = minOf(n, have.nextClearBit(0))
}

/** WeFax without Android: the stations' list, what's on when, a chart cut into its lines, its file (tools: ./gradlew wefaxTest). */
internal object WefaxText {
    const val W = 1810
    const val ROWS = 4000
    /** The middle of the two tones: a published frequency is this much over the dial's, in USB. */
    const val CENTRE = 1900L

    fun khz(hz: Long) = (hz / 1000.0).let { v -> "%.2f".format(Locale.US, v).removeSuffix("0").removeSuffix(".0") }

    /** OpenX6100's format (tools/wefax/stations.py): S|country|place|call|kHz[:call] ...|note[|lat,lon[|6-11, months]], G|kHz ..., E|HHMM|what. Lines it can't read are left out. */
    fun stations(text: String): List<WefaxStation> {
        class Raw(val f: List<String>) { val freqs = LinkedHashMap<Long, Pair<String, MutableList<WefaxEntry>>>() }
        val all = ArrayList<Raw>()
        var on = emptyList<Long>()
        fun hz(t: String) = t.toDoubleOrNull()?.takeIf { it in 100.0..60_000.0 }?.let { Math.round(it * 1000) }
        for (l in text.lineSequence()) {
            val f = l.trim().split('|')
            when (f[0]) {
                "S" -> if (f.size >= 5) {
                    val r = Raw(f)
                    for (w in f[4].split(' ')) { val (k, c) = w.split(':').let { it[0] to (it.getOrNull(1) ?: f[3]) }; r.freqs[hz(k) ?: continue] = c to ArrayList() }
                    all += r
                    on = r.freqs.keys.toList()
                }
                "G" -> on = f.getOrElse(1) { "" }.split(' ').mapNotNull(::hz)
                "E" -> { val m = f.getOrElse(1) { "" }.takeIf { it.length == 4 }?.toIntOrNull()?.takeIf { it / 100 < 24 && it % 100 < 60 }?.let { it / 100 * 60 + it % 100 } ?: continue
                    val t = f.drop(2).joinToString(" ").trim()
                    for (h in on) all.lastOrNull()?.freqs?.get(h)?.second?.let { e -> if (e.none { it.minute == m && it.text == t }) e += WefaxEntry(m, t) } }
            }
        }
        return all.filter { it.freqs.isNotEmpty() }.map { r ->
            val at = r.f.getOrNull(6)?.split(',')?.mapNotNull { it.toDoubleOrNull() }?.takeIf { it.size == 2 && abs(it[0]) <= 90 && abs(it[1]) <= 180 }?.let { it[0] to it[1] }
            WefaxStation(r.f[1], r.f[2], r.f[3], r.f.getOrElse(5) { "" }, at, r.f.getOrNull(7)?.split('-')?.mapNotNull { it.toIntOrNull() }?.takeIf { it.size == 2 }?.let { it[0]..it[1] }, r.freqs.map { (h, v) -> WefaxFreq(v.first, h, v.second.sortedBy { it.minute }) })
        }
    }

    fun minute(utc: Long) = Math.floorMod(utc / 60, 1440L).toInt()
    /** Minutes until e starts, 0..1439. */
    fun wait(e: WefaxEntry, minute: Int) = Math.floorMod(e.minute - minute, 1440)
    /** The next n, soonest first; one that starts this minute counts. */
    fun next(l: List<WefaxEntry>, minute: Int, n: Int = 1) = l.sortedBy { wait(it, minute) }.take(n)
    /** What's on the air by the schedule: the last one that has started, if that's no longer ago than a chart takes. */
    fun onAir(l: List<WefaxEntry>, minute: Int): WefaxEntry? = l.minByOrNull { Math.floorMod(minute - it.minute, 1440) }?.takeIf { Math.floorMod(minute - it.minute, 1440) < 20 }
    /** Which one a chart is that began then: clocks and schedules are a few minutes off. joined: it may have begun long before. */
    fun which(l: List<WefaxEntry>, utc: Long, joined: Boolean): WefaxEntry? {
        val m = minute(utc)
        l.filter { val d = wait(it, m); d in 0..3 || d in 1437..1439 }.minByOrNull { val d = wait(it, m); if (d > 720) 1440 - d else d }?.let { if (!joined || wait(it, m) == 0) return it }
        return l.minByOrNull { Math.floorMod(m - it.minute, 1440) }?.takeIf { Math.floorMod(m - it.minute, 1440) <= if (joined) 20 else 8 }
    }
    fun inTime(min: Int) = when { min == 0 -> "now"; min < 60 -> "in $min min"; min % 60 == 0 -> "in ${min / 60} h"; else -> "in ${min / 60} h ${min % 60} min" }

    /** The frequency the dial (USB) is on, within 300 Hz: some are shared (Iqaluit and Resolute): the one with something on now or soonest. */
    fun at(l: List<WefaxStation>, dial: Long, minute: Int): Pair<WefaxStation, WefaxFreq>? =
        l.flatMap { s -> s.freqs.map { s to it } }.filter { abs(it.second.dial - dial) <= 300 }
            .minWithOrNull(compareBy({ abs(it.second.dial - dial) }, { p -> if (onAir(p.second.entries, minute) != null) 0 else next(p.second.entries, minute).firstOrNull()?.let { 1 + wait(it, minute) } ?: 9999 }))

    /** The points of a chart, cut into its lines: (width, height, greys). s: every how many points one (a small picture). */
    fun cut(g: ByteArray, rows: Int, shift: Double, slant: Double, s: Int = 1): Triple<Int, Int, ByteArray> {
        val w = W / s
        val h = maxOf(1, rows / s)
        val n = rows.toLong() * W
        val out = ByteArray(w * h)
        if (s == 1) { for (r in 0 until rows) line(g, n, r, shift, slant) { x, v -> out[r * w + x] = v.toByte() }; return Triple(w, h, out) }
        for (r in 0 until h) {
            val a = from(r * s, shift, slant)
            for (x in 0 until w) {                         // the mean of a square, a little darker: thin lines don't vanish
                var sum = 0; var low = 255
                for (y in 0 until s) { val b = a + y * W + x * s; for (k in 0 until s) { val i = b + k; val q = if (i in 0 until n) g[i.toInt()].toInt() and 0xff else 255; sum += q; if (q < low) low = q } }
                out[r * w + x] = ((2 * (sum / (s * s)) + low) / 3).toByte()
            }
        }
        return Triple(w, h, out)
    }
    private fun from(r: Int, shift: Double, slant: Double) = r.toLong() * W + Math.round(shift + slant * r)
    /** One line; n: the points there are. White where there's nothing. */
    inline fun line(g: ByteArray, n: Long, r: Int, shift: Double, slant: Double, put: (Int, Int) -> Unit) {
        val a = r.toLong() * W + Math.round(shift + slant * r)
        val lo = (-a).coerceIn(0, W.toLong()).toInt()
        val hi = (n - a).coerceIn(0, W.toLong()).toInt()
        for (x in 0 until lo) put(x, 255)
        for (x in lo until hi) put(x, g[(a + x).toInt()].toInt() and 0xff)
        for (x in maxOf(lo, hi) until W) put(x, 255)
    }
    /** The lines whose points come from the stream's line n on. */
    fun touched(n: Int, shift: Double, slant: Double) = maxOf(0, n - 1 - kotlin.math.ceil(abs(shift + slant * n) / W).toInt())

    /** As it's to be seen: cut, IOC 288's lines twice, mirrored, negative, turned. */
    fun page(g: ByteArray, rows: Int, shift: Double, slant: Double, c: WefaxChart, s: Int = 1): Triple<Int, Int, ByteArray> {
        val (w, h0, p) = cut(g, rows, shift, slant, s)
        val t = c.tall.toInt()
        val h = h0 * t
        val q = c.turn and 3
        val ow = if (q % 2 == 0) w else h
        val oh = if (q % 2 == 0) h else w
        val out = ByteArray(w * h)
        val flip = if (c.negative) 0xff else 0
        for (y in 0 until h) for (x in 0 until w) {
            val v = p[y / t * w + if (c.mirror) w - 1 - x else x].toInt() xor flip
            val i = when (q) { 0 -> y * w + x; 1 -> x * ow + (ow - 1 - y); 2 -> (h - 1 - y) * w + (w - 1 - x); else -> (oh - 1 - x) * ow + y }
            out[i] = v.toByte()
        }
        return Triple(ow, oh, out)
    }
    /** Where a line begins, in -W/2 .. W/2: a whole line more is the same picture. */
    fun near(shift: Double): Double { val v = shift - W * Math.floor(shift / W + 0.5); return if (v >= W / 2.0) v - W else v }

    /** An 8 bit grey PNG. */
    fun png(w: Int, h: Int, g: ByteArray, out: OutputStream) {
        fun chunk(name: String, b: ByteArray, n: Int = b.size) {
            fun int(v: Int) = byteArrayOf((v shr 24).toByte(), (v shr 16).toByte(), (v shr 8).toByte(), v.toByte())
            val t = name.toByteArray(Charsets.US_ASCII)
            out.write(int(n)); out.write(t); out.write(b, 0, n)
            out.write(int(CRC32().apply { update(t); update(b, 0, n) }.value.toInt()))
        }
        out.write(byteArrayOf(0x89.toByte(), 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a))
        chunk("IHDR", byteArrayOf((w shr 24).toByte(), (w shr 16).toByte(), (w shr 8).toByte(), w.toByte(), (h shr 24).toByte(), (h shr 16).toByte(), (h shr 8).toByte(), h.toByte(), 8, 0, 0, 0, 0))
        val d = Deflater(6)
        val z = ByteArrayOutputStream()
        val buf = ByteArray(65536)
        val line = ByteArray(w + 1)
        fun drain() { while (true) { val n = d.deflate(buf); if (n <= 0) break; z.write(buf, 0, n) } }
        for (y in 0 until h) {
            val a = y * w
            line[0] = if (y == 0) 0 else 2                 // each point against the one above it
            for (x in 0 until w) line[x + 1] = if (y == 0) g[a + x] else (g[a + x] - g[a - w + x]).toByte()
            d.setInput(line)
            drain()
        }
        d.finish(); drain(); d.end()
        chunk("IDAT", z.toByteArray())
        chunk("IEND", ByteArray(0))
        out.flush()
    }

    /** For files: letters, digits and dashes. */
    fun plain(t: String) = t.map { if (it.isLetterOrDigit() && it.code < 128) it else '-' }.joinToString("").replace(Regex("-+"), "-").trim('-').take(50).trim('-')

    fun km(a: Pair<Double, Double>, b: Pair<Double, Double>): Int {
        val (la, lo) = Math.toRadians(a.first) to Math.toRadians(a.second)
        val (lb, lp) = Math.toRadians(b.first) to Math.toRadians(b.second)
        return (6371 * Math.acos((Math.sin(la) * Math.sin(lb) + Math.cos(la) * Math.cos(lb) * Math.cos(lo - lp)).coerceIn(-1.0, 1.0))).roundToInt()
    }
    fun ppm(slant: Double) = (slant / W * 1e6).roundToInt()
}
