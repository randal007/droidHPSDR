// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/**
 * What an FT8 message says: who sent it, to whom ("" for a CQ or nobody known) and the grid in it. Nothing of Android
 * in here: tested on the PC (./gradlew ft8Test).
 */
data class Ft8Text(val from: String, val to: String, val grid: String, val cq: Boolean) {
    companion object {
        // a callsign's middle: prefix, number, letters (K1ABC, 7K1ABC, LZ100XX, 3DA0RU); one part of it for PJ4/K1ABC
        private val CALL = Regex("(?:[0-9]?[A-Z]{1,2}|[A-Z][0-9]|[0-9][A-Z])[0-9]{1,4}[A-Z]{1,6}")
        private val PARTS = Regex("[A-Z0-9]{1,11}(?:/[A-Z0-9]{1,11}){0,2}")
        private val GRID = Regex("[A-R]{2}[0-9]{2}")

        /** a hashed call comes in brackets: <PJ4/K1ABC>; <...> is one not known */
        fun bare(w: String): String = w.removePrefix("<").removeSuffix(">")
        fun isCall(w: String): Boolean = PARTS.matches(w) && w.split('/').any { CALL.matches(it) }
        private fun gridIn(w: String?): String = if (w != null && w != "RR73" && GRID.matches(w)) w else ""

        /** null: nobody known sent it (free text, <...>, telemetry). */
        fun parse(text: String): Ft8Text? {
            val w = text.trim().split(Regex("\\s+")).map(::bare)
            if (w[0] == "CQ") {
                // CQ K1ABC FN42, CQ DX K1ABC FN42, CQ 290 K1ABC FN42, CQ K1ABC
                val i = (1..2).firstOrNull { it < w.size && isCall(w[it]) } ?: return null
                return Ft8Text(w[i], "", gridIn(w.getOrNull(i + 1)), true)
            }
            // a DXpedition's two in one: K1ABC RR73; W9XYZ <KH1/KH7Z> -08
            val at = if (w.size >= 4 && w[1] == "RR73;") 2 else 0
            val from = w.getOrNull(at + 1)?.takeIf(::isCall) ?: return null
            // W9XYZ K1ABC FN42, and a contest's W9XYZ K1ABC R FN42
            val grid = gridIn(w.getOrNull(at + 2)).ifEmpty { if (w.getOrNull(at + 2) == "R") gridIn(w.getOrNull(at + 3)) else "" }
            return Ft8Text(from, w[at].takeIf(::isCall) ?: "", grid, false)
        }
    }
}

/** FT8 and its two faster ones. period: a slot, seconds; width: the signal, Hz; first, second: when the two halves
 *  send; freqs: band in metres, Hz (FT8, FT4: WSJT-X's; FT2: where its stations are, IU8LMC's list as OpenX6100 has it). */
enum class Ft8Mode(val period: Double, val width: Int, val first: String, val second: String, val freqs: List<Pair<Int, Long>>) {
    FT8(15.0, 50, ":00/:30", ":15/:45", listOf(160 to 1_840_000L, 80 to 3_573_000L, 60 to 5_357_000L, 40 to 7_074_000L, 30 to 10_136_000L,
        20 to 14_074_000L, 17 to 18_100_000L, 15 to 21_074_000L, 12 to 24_915_000L, 11 to 27_265_000L, 10 to 28_074_000L, 6 to 50_313_000L, 2 to 144_174_000L)),
    FT4(7.5, 83, ":00/:15/…", ":07/:22/…", listOf(80 to 3_575_000L, 60 to 5_357_000L, 40 to 7_047_500L, 30 to 10_140_000L,
        20 to 14_080_000L, 17 to 18_104_000L, 15 to 21_140_000L, 12 to 24_919_000L, 10 to 28_180_000L, 6 to 50_318_000L, 2 to 144_170_000L)),
    FT2(3.75, 167, ":00/:07/…", ":03/:11/…", listOf(160 to 1_843_000L, 80 to 3_578_000L, 60 to 5_360_000L, 40 to 7_052_000L, 30 to 10_144_000L,
        20 to 14_084_000L, 17 to 18_108_000L, 15 to 21_144_000L, 12 to 24_923_000L, 10 to 28_184_000L, 6 to 50_316_000L));

    /** The frequency of the band f is on (the nearest one), or null if none is near. */
    fun near(f: Long): Pair<Int, Long>? = freqs.filter { (Adif.band(f) == 11) == (it.first == 11) }.minByOrNull { kotlin.math.abs(f - it.second) }?.takeIf { kotlin.math.abs(f - it.second) < 1_500_000 }
}

/** 14.080, 7.0475 */
internal fun ft8Mhz(hz: Long): String = "%.4f".format(java.util.Locale.US, hz / 1e6).let { if (it.endsWith('0')) it.dropLast(1) else it }

/** How long ago a slot (hhmmss) was, seconds: the order of lines over midnight too. */
internal fun slotAge(slot: Int, now: Long): Long = Math.floorMod(now / 1000 + 60 - (slot / 10000 * 3600 + slot / 100 % 100 * 60 + slot % 100), 86400L)

/** Which band the radio was on when: a decode comes after its slot has ended, maybe after a band change, and Remote
 *  sends the last 45 s again (code review). Times: UTC, ms. */
internal class BandLog {
    private val log = ArrayDeque<Pair<Long, Int>>()
    fun note(band: Int, now: Long) {
        if (log.lastOrNull()?.second == band) return
        log.addLast(now to band)
        while (log.size > 50) log.removeFirst()
    }

    /** The band for most of the slot (hhmmss, its start; period: s), heard within the last hours; the oldest known for older; null = none known. */
    fun of(slot: Int, now: Long, period: Double = 15.0): Int? {
        val day = 86_400_000L
        val sec = slot / 10000 * 3600 + slot / 100 % 100 * 60 + slot % 100
        val start = (kotlin.math.ceil(sec / period - 1e-6) * period * 1000).toLong()      // FT4's 7.5 is written 7
        val ago = Math.floorMod(now - start, day).let { if (it > day - 60_000) it - day else it }     // clocks a little apart
        val mid = now - ago + (period * 433).toLong()
        return (log.lastOrNull { it.first <= mid } ?: log.firstOrNull())?.second
    }
}
