// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.net.URLEncoder
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.roundToInt

/** A decode. slot: when its two minutes began (UTC, s); dial: the frequency it was heard on; hz: audio, the middle of the
 *  four tones; dbm: the power it says it has. */
internal data class WsprSpot(val slot: Long, val dial: Long, val snr: Int, val dt: Double, val hz: Double, val call: String, val grid: String, val dbm: Int)

/** A slot that has ended. heard: it was listened to, whole; sent: we sent in it. */
internal data class WsprSlot(val slot: Long, val dial: Long, val count: Int, val heard: Boolean, val sent: Boolean)

/** WSPR's words and numbers, and what WSPRnet and wspr.live are sent and answer. The rules are OpenX6100's (src/wspr_net.c,
 *  VE7NHW). Nothing of Android in here (./gradlew wsprTest). */
internal object WsprText {
    class Band(val name: String, val hz: Long)
    val BANDS = listOf(Band("160 m", 1_836_600), Band("80 m", 3_568_600), Band("60 m", 5_287_200), Band("40 m", 7_038_600), Band("30 m", 10_138_700), Band("20 m", 14_095_600),
        Band("17 m", 18_104_600), Band("15 m", 21_094_600), Band("12 m", 24_924_600), Band("10 m", 28_124_600), Band("6 m", 50_293_000))
    /** wspr.live's name for a band: its MHz. */
    fun mhz(dial: Long) = ((dial + 1500) / 1_000_000).toInt()
    fun bandName(dial: Long) = BANDS.firstOrNull { mhz(it.hz) == mhz(dial) && abs(it.hz - dial) < 500_000 }?.name ?: ""

    /** What the radio can be told to send with, mW; each is a power a message can carry. */
    val POWERS = listOf(10, 20, 50, 100, 200, 500, 1000, 2000, 5000)
    /** ...and what a message can say with an amplifier behind the radio, dBm. */
    val REPORTS = listOf(30, 33, 37, 40, 43, 47, 50, 53, 57, 60)
    /** 23 → "200 mW", as WSPR's powers are spoken of. */
    fun power(dbm: Int): String {
        val w = 10.0.pow((dbm - 30) / 10.0)
        val unit = when { w >= 950 -> 1000.0 to "kW"; w >= 0.95 -> 1.0 to "W"; else -> 0.001 to "mW" }
        val v = w / unit.first
        val round = if (v >= 95) (v / 100).roundToInt() * 100 else if (v >= 9.5) (v / 10).roundToInt() * 10 else v.roundToInt()
        return "$round ${unit.second}"
    }
    fun mw(v: Double) = if (v >= 1000) "%.1f W".format(Locale.US, v / 1000).replace(".0", "") else "${v.roundToInt()} mW"

    fun line(f: List<String>): WsprSpot? = if (f.size < 9 || f[0] != "s") null else runCatching {
        WsprSpot(f[1].toLong(), f[2].toLong(), f[3].toInt(), f[4].toDouble(), f[5].toDouble(), f[6], f[7], f[8].toInt())
    }.getOrNull()
    fun end(f: List<String>): WsprSlot? = if (f.size < 7 || f[0] != "e") null else runCatching {
        WsprSlot(f[1].toLong(), f[2].toLong(), f[3].toInt(), f[5] == "1", f[6] == "1")
    }.getOrNull()

    /** What a beacon can say: a plain call (no stroke), and a grid. "" = fine. */
    fun wrong(call: String, grid: String) = when {
        call.isEmpty() -> "Your callsign is missing: Apps → My station"
        '/' in call || '-' in call || call.length !in 3..6 -> "WSPR's beacon can only send a plain callsign, without /"
        grid.length < 4 -> "Your grid is missing: Apps → My station"
        else -> ""
    }

    private val DAY = DateTimeFormatter.ofPattern("yyMMdd", Locale.US)
    private val MIN = DateTimeFormatter.ofPattern("HHmm", Locale.US)
    private fun at(slot: Long) = Instant.ofEpochSecond(slot).atZone(ZoneOffset.UTC)
    fun hhmm(slot: Long): String = MIN.format(at(slot)).let { "${it.take(2)}:${it.drop(2)}" }
    fun callOk(c: String) = c.length in 3..12 && c.all { it in 'A'..'Z' || it in '0'..'9' || it == '/' }
    private fun mhz6(hz: Double) = "%.6f".format(Locale.US, hz / 1e6)
    private fun enc(s: String) = URLEncoder.encode(s, "UTF-8")
    /** Enough to report from. */
    fun canReport(me: String, grid: String) = callOk(me) && grid.length >= 4

    /** A type 3 message has the call in brackets, "<K1ABC>"; "<...>" is one we haven't heard whole. */
    fun plain(call: String) = call.removeSurrounding("<", ">")

    /** The form WSPRnet takes for a spot, as WSJT-X fills it in; null: it can't be reported. */
    fun report(s: WsprSpot, me: String, grid: String, version: String): String? {
        val c = plain(s.call)
        if (!canReport(me, grid) || !callOk(c)) return null
        val t = at(s.slot)
        return "function=wspr&rcall=${enc(me)}&rgrid=${enc(grid)}&rqrg=${mhz6(s.dial.toDouble())}&date=${DAY.format(t)}&time=${MIN.format(t)}&sig=${s.snr}" +
            "&dt=%.1f&drift=0".format(Locale.US, s.dt) + "&tqrg=${mhz6(s.dial + s.hz)}&tcall=${enc(c)}&tgrid=${enc(s.grid)}&dbm=${s.dbm}&version=${enc(version)}&mode=2"
    }

    /** Nothing heard in a slot: we're listening, though. percent: how much of the time we send. */
    fun listening(dial: Long, txHz: Int, percent: Int, dbm: Int, me: String, grid: String, version: String): String? = if (!canReport(me, grid)) null else
        "function=wsprstat&rcall=${enc(me)}&rgrid=${enc(grid)}&rqrg=${mhz6(dial.toDouble())}&tpct=$percent&tqrg=${mhz6((dial + txHz).toDouble())}&dbm=$dbm&version=${enc(version)}&mode=2"

    /** wspr.live, a copy of WSPRnet's spots that can be asked: who heard this call on this band in the last hour. */
    fun question(me: String, mhz: Int) = "/?query=" + enc("SELECT rx_sign, rx_loc, max(snr), toUnixTimestamp(max(time)) FROM wspr.rx WHERE time > now() - INTERVAL 1 HOUR AND band = $mhz AND tx_sign = '$me' " +
        "GROUP BY rx_sign, rx_loc ORDER BY max(snr) DESC LIMIT 100 FORMAT TSV")
    fun answer(tsv: String, me: String): List<HeardYou> = tsv.split('\n').mapNotNull { l ->
        val f = l.trim().split('\t')
        val snr = f.getOrNull(2)?.toIntOrNull()
        if (f.size < 4 || !callOk(f[0].uppercase()) || f[0].uppercase() == me || snr == null) null else HeardYou(f[0].uppercase(), f[1].uppercase().take(6), snr, f[3].toLongOrNull() ?: 0)
    }.distinctBy { it.call }

    /** A line of wspr_spots.txt, as wsprd writes it: date time sync snr dt MHz call grid dBm drift cycles jitter. */
    fun fileLine(s: WsprSpot): String = at(s.slot).let { t ->
        "%s %s %2d %4d %5.1f %11.6f  %-6s %-4s %2d %4d %4d %4d\n".format(Locale.US, DAY.format(t), MIN.format(t), 0, s.snr, s.dt, (s.dial + s.hz) / 1e6, s.call, s.grid, s.dbm, 0, 0, 0)
    }

    /** How far off the clock seems to be, s: the middle of what the stations of a slot say, if it's a lot and they agree. */
    fun clockOff(dts: List<Double>): Double? {
        if (dts.size < 4) return null
        val s = dts.sorted()
        val m = s[s.size / 2]
        return m.takeIf { abs(m) >= 1.0 && s.count { abs(it - m) < 0.6 } * 2 > s.size }
    }
}
