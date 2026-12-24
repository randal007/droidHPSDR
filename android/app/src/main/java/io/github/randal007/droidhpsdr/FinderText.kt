// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import kotlin.math.abs

/** The mode finder's list and its lane, without Android: what the lines say, what fits next to what, where to go. Test: ./gradlew finderTest */
internal data class Heard(val name: String, val kind: String, val sure: Boolean, val lo: Long, val hi: Long, val hz: Long) {
    /** What the lane says. */
    val label: String get() = when {
        name == "Olivia" && kind.isNotEmpty() -> "Olivia $kind"
        name == "MFSK" -> "MFSK$kind"
        name == "RADE" -> "RADE $kind"
        else -> name
    } + if (sure) "" else "?"
}

/** A label on the lane: its box, the signals it stands for (several stations of one mode side by side share one). Pixels. */
internal class LaneTag(var x0: Float, var x1: Float, val of: MutableList<Heard>) {
    val text: String get() = of[0].label + if (of.size > 1) " ×${of.size}" else ""
}

/** Where to tune, and where the signal is in the sound then (0: the whole passband matters). */
internal data class FinderAim(val dial: Long, val audio: Int)

internal object FinderText {
    /** finder_app.h's lines. */
    fun read(t: String): List<Heard> = t.split('\n').mapNotNull { l ->
        val f = l.split('\t')
        if (f.size < 6) null else Heard(f[0], f[1], f[2] == "1", f[3].toLongOrNull() ?: return@mapNotNull null, f[4].toLongOrNull() ?: return@mapNotNull null, f[5].toLongOrNull() ?: return@mapNotNull null)
    }

    /** The key of the app in the Apps box that works with it, "" = a mode of the radio (CW, RADE), null = none yet. */
    fun app(h: Heard): String? = when (h.name) {
        "CW", "RADE" -> ""
        "FT8", "FT4", "FT2" -> "ft8"
        "JS8" -> "js8"
        "WSPR" -> "wspr"
        "PSK31" -> "psk"
        "JTTY" -> "jtty"
        "SSTV" -> "sstv"
        "RTTY" -> "rtty"
        "Olivia" -> if (h.kind in OLIVIA) "oli" else null
        else -> null
    }
    private val OLIVIA = setOf("4/125", "4/250", "8/250", "8/500", "16/500", "16/1000", "32/1000", "64/2000")      // the app's

    /** RTTY's kind: speed, shift, and whether the mark is the lower tone. */
    fun rtty(kind: String): Triple<Double, Int, Boolean>? {
        val m = Regex("(\\d+)/(\\d+)(r?)").matchEntire(kind) ?: return null
        return Triple(if (m.groupValues[1] == "45") 45.45 else m.groupValues[1].toDouble(), m.groupValues[2].toInt(), m.groupValues[3].isNotEmpty())
    }

    /** RADE's dial, 1500 Hz under its middle: that's measured to 40 Hz or so, and people use whole and half kHz. */
    fun rade(mid: Long): Long {
        val d = mid - 1500
        val round = (d + 250) / 500 * 500
        return if (abs(d - round) <= 60) round else (d + 25) / 50 * 50
    }
    /** SSTV's hz is the dial, from its sync tone. */
    fun sstv(h: Heard, dials: List<Long>): FinderAim = FinderAim(dials.firstOrNull { abs(it - h.hz) <= 20 } ?: ((h.hz + 5) / 10 * 10), 0)

    /** On the upper sideband, 0 to 3000 Hz: a dial the app uses anyway if the signal is well inside, else one of our own. */
    fun aim(h: Heard, dials: List<Long>): FinderAim {
        val group = h.name in GROUPS
        if (group) {
            // the usual one if half of the group is where its app listens, or much of it: one station beside it doesn't move everybody
            fun inside(d: Long) = minOf(h.hi, d + 3000) - maxOf(h.lo, d + 200)
            dials.maxByOrNull { inside(it) }?.takeIf { inside(it) * 2 >= h.hi - h.lo || inside(it) >= 1000 }?.let { return FinderAim(it, 0) }
            return FinderAim((h.lo - 200) / 500 * 500, 0)
        }
        val wide = (h.hi - h.lo) / 2
        dials.filter { h.hz - wide - it >= 300 && h.hz + wide - it <= 2700 }.minByOrNull { abs(h.hz - it - 1500) }?.let { return FinderAim(it, (h.hz - it).toInt()) }
        val d = (h.hz - 1500 + 250) / 500 * 500
        return FinderAim(d, (h.hz - d).toInt())
    }
    private val GROUPS = setOf("FT8", "FT4", "FT2", "JS8", "WSPR")

    /** The labels that fit into a lane this wide, from left to right. x: where a frequency is; w: how wide a text's box is. */
    fun place(l: List<Heard>, width: Float, gap: Float, x: (Long) -> Float, w: (String) -> Float): List<LaneTag> {
        val out = ArrayList<LaneTag>()
        fun box(t: LaneTag) {
            val a = x(t.of.minOf { it.lo }).coerceAtLeast(0f)
            val b = x(t.of.maxOf { it.hi }).coerceAtMost(width)
            val half = maxOf(b - a, w(t.text)) / 2
            val mid = ((a + b) / 2).coerceIn(minOf(half, width / 2), maxOf(width - half, width / 2))
            t.x0 = mid - half; t.x1 = mid + half
        }
        for (h in l.filter { x(it.hi) > 0 && x(it.lo) < width }.sortedBy { it.lo + it.hi }) {
            var t = LaneTag(0f, 0f, mutableListOf(h))
            box(t)
            while (true) {
                val last = out.lastOrNull() ?: break
                if (t.x0 >= last.x1 + gap || last.of[0].label != t.of[0].label) break
                out.removeAt(out.size - 1)                 // the same mode next to it: one label for both
                last.of += t.of
                t = last
                box(t)
            }
            val last = out.lastOrNull()
            if (last != null && t.x0 < last.x1 + gap) {
                val by = last.x1 + gap - t.x0              // a little to the side, or none: its line is there all the same
                if (by > (t.x1 - t.x0) * 0.7f || t.x1 + by > width) continue
                t.x0 += by; t.x1 += by
            }
            out += t
        }
        return out
    }
}
