// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.io.ByteArrayOutputStream
import kotlin.math.asin
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

/* APRS's packets without Android in them (aprsTest): the KISS port's frames, and what a packet says, for the list. */

/** KISS, as every packet program talks to a TNC: C0, the type, the frame, C0. */
internal object Kiss {
    private const val END = 0xC0
    private const val ESC = 0xDB
    /** An empty frame: nothing for the program, but it sees that we're there (APRSdroid hangs up after two quiet minutes). */
    val ALIVE = byteArrayOf(END.toByte(), END.toByte())

    fun frame(x: ByteArray): ByteArray = ByteArrayOutputStream().apply {
        write(END); write(0)
        for (b in x) when (b.toInt() and 255) { END -> { write(ESC); write(0xDC) }; ESC -> { write(ESC); write(0xDD) }; else -> write(b.toInt()) }
        write(END)
    }.toByteArray()

    /** Takes the port's bytes as they come; gives the data frames, without the type. */
    class Reader {
        private val b = ByteArrayOutputStream()
        private var esc = false
        private var bad = false
        fun feed(x: ByteArray, n: Int = x.size): List<ByteArray> {
            val out = ArrayList<ByteArray>()
            for (i in 0 until n) {
                val c = x[i].toInt() and 255
                if (c == END) {
                    val f = b.toByteArray()
                    if (!bad && f.size > 1 && f[0].toInt() and 15 == 0) out.add(f.copyOfRange(1, f.size))      // the rest are settings for a TNC
                    b.reset(); esc = false; bad = false
                } else if (esc) { b.write(when (c) { 0xDC -> END; 0xDD -> ESC; else -> c }); esc = false }
                else if (c == ESC) esc = true
                else if (b.size() < 1000) b.write(c) else bad = true
            }
            return out
        }
    }

    fun hex(x: ByteArray) = x.joinToString("") { "%02x".format(it) }
    fun unhex(t: String): ByteArray? = if (t.length % 2 != 0) null else ByteArray(t.length / 2) { (t.substring(2 * it, 2 * it + 2).toIntOrNull(16) ?: return null).toByte() }
}

/** An AX.25 frame without a link (UI), as APRS has them. via: the stations it's to go through; "*" behind those it went through. */
internal class Ax(val from: String, val to: String, val via: List<String>, val info: String) {
    companion object {
        fun of(x: ByteArray): Ax? {
            val a = ArrayList<String>()
            var i = 0
            while (true) {
                if (i + 7 > x.size || a.size == 10) return null
                val c = String(CharArray(6) { ((x[i + it].toInt() and 255) shr 1).toChar() }).trimEnd()
                if (c.isEmpty() || c.any { it !in 'A'..'Z' && it !in '0'..'9' }) return null
                val s = x[i + 6].toInt() and 255
                a.add(c + (if (s shr 1 and 15 > 0) "-${s shr 1 and 15}" else "") + if (a.size >= 2 && s >= 128) "*" else "")
                i += 7
                if (s and 1 == 1) break
            }
            if (a.size < 2 || i + 2 > x.size || x[i].toInt() != 3 || x[i + 1].toInt() and 255 != 0xF0) return null
            return Ax(a[1], a[0], a.drop(2), String(x, i + 2, x.size - i - 2))
        }
        /** VE7XYZ-7 and VE7XYZ are the same person. */
        fun base(c: String) = c.trim().uppercase().substringBefore('-').substringBefore('/')
    }
}

internal enum class AprsKind { POSITION, MESSAGE, ACK, BULLETIN, OBJECT, STATUS, WEATHER, OTHER }
/** What a packet says. to: a message's; lat, lon: where, if it says so. by: whose it is, when another station passes it on. name: an object's. */
internal class AprsSays(val kind: AprsKind, val text: String, val to: String = "", val lat: Double? = null, val lon: Double? = null, val by: String = "", val name: String = "")

internal object AprsText {
    /** VARA HF's places for it, USB. 30 m first. */
    val DIALS = listOf(10_148_200L, 7_083_500L)

    /** The middle of a grid square, 4 or 6 letters. */
    fun grid(t: String): Pair<Double, Double>? {
        val g = t.trim().uppercase()
        if (!Regex("[A-R]{2}[0-9]{2}([A-X]{2}.*)?").matches(g)) return null
        val six = g.length >= 6
        val lo = (g[0] - 'A') * 20.0 + (g[2] - '0') * 2 + if (six) (g[4] - 'A' + 0.5) / 12 else 1.0
        val la = (g[1] - 'A') * 10.0 + (g[3] - '0') + if (six) (g[5] - 'A' + 0.5) / 24 else 0.5
        return la - 90 to lo - 180
    }
    /** How far and which way from a to b: km, degrees. */
    fun way(a: Pair<Double, Double>, b: Pair<Double, Double>): Pair<Int, Int> {
        val (p, l) = Math.toRadians(a.first) to Math.toRadians(a.second)
        val (q, m) = Math.toRadians(b.first) to Math.toRadians(b.second)
        val h = sin((q - p) / 2).pow(2) + cos(p) * cos(q) * sin((m - l) / 2).pow(2)
        val deg = Math.toDegrees(atan2(sin(m - l) * cos(q), cos(p) * sin(q) - sin(p) * cos(q) * cos(m - l)))
        return (12742 * asin(sqrt(h.coerceAtMost(1.0)))).roundToInt() to (deg.roundToInt() + 360) % 360
    }

    /** The packet as programs write it: FROM>TO,VIA:what it says. */
    fun plain(p: Ax) = "${p.from}>${(listOf(p.to) + p.via).joinToString(",")}:${p.info.map { if (it < ' ' || it == '\u007f') '·' else it }.joinToString("")}"

    fun says(p: Ax): AprsSays = says(p.info, 0)
    private fun says(i: String, deep: Int): AprsSays {
        if (i.isEmpty()) return AprsSays(AprsKind.OTHER, "")
        return when (i[0]) {
            '!', '=' -> place(i.substring(1)) ?: other(i)
            '/', '@' -> if (i.length > 8) place(i.substring(8)) ?: other(i) else other(i)
            ':' -> message(i) ?: other(i)
            ';' -> if (i.length > 18 && i[10] in "*_") place(i.substring(18)).let { p -> AprsSays(AprsKind.OBJECT, listOf(i.substring(1, 10).trim() + if (i[10] == '_') " (gone)" else "", p?.text ?: "").filter { it.isNotEmpty() }.joinToString(": "), "", p?.lat, p?.lon, name = i.substring(1, 10).trim()) } else other(i)
            ')' -> { val e = i.indexOfFirst { it in "!_" }; if (e in 4..10) place(i.substring(e + 1)).let { p -> AprsSays(AprsKind.OBJECT, listOf(i.substring(1, e) + if (i[e] == '_') " (gone)" else "", p?.text ?: "").filter { it.isNotEmpty() }.joinToString(": "), "", p?.lat, p?.lon, name = i.substring(1, e)) } else other(i) }
            '>' -> AprsSays(AprsKind.STATUS, clean(i.substring(1).let { if (Regex("""\d{6}z.*""").matches(it)) it.substring(7) else it }))
            '_' -> AprsSays(AprsKind.WEATHER, clean(i.substring(1)))
            '`', '\'' -> AprsSays(AprsKind.POSITION, "")                                 // Mic-E: APRSdroid reads it, here it's only a line
            '}' -> if (deep == 0 && i.indexOf('>') in 2 until i.indexOf(':')) says(i.substringAfter(':'), 1).let { AprsSays(it.kind, "${i.substring(1).substringBefore('>')}: ${it.text}", it.to, it.lat, it.lon, i.substring(1).substringBefore('>').trim().uppercase(), it.name) } else other(i)      // passed on by another station
            else -> other(i)
        }
    }
    private fun other(i: String) = AprsSays(AprsKind.OTHER, clean(i))
    private fun clean(t: String) = t.filter { it >= ' ' && it != '\u007f' }.trim()

    /** What somebody wrote after a position, without the speed, direction and height programs put there. */
    private fun words(t: String) = clean(t.replace(Regex("^[0-9]{3}/[0-9]{3}"), "").replace(Regex("/A=-?[0-9]{5,6}"), " "))

    private val ID = Regex("""\{[A-Za-z0-9]{1,5}(\}[A-Za-z0-9]{0,5})?$""")
    private fun message(i: String): AprsSays? {
        if (i.length < 11 || i[10] != ':') return null
        val to = i.substring(1, 10).trim()
        val t = clean(i.substring(11))
        return when {
            to.startsWith("BLN") -> AprsSays(AprsKind.BULLETIN, t.replace(ID, "").trim(), to)
            Regex("""(ack|rej)[A-Za-z0-9]{1,5}(\}[A-Za-z0-9]{0,5})?""").matches(t) -> AprsSays(AprsKind.ACK, if (t.startsWith("ack")) "Got it" else "Refused", to)
            else -> AprsSays(AprsKind.MESSAGE, t.replace(ID, "").trim(), to)
        }
    }

    private val PLAIN = Regex("""^(\d\d)([\d ]{2}\.[\d ]{2})([NSns]).(\d{3})([\d ]{2}\.[\d ]{2})([EWew])(.)(.*)$""", RegexOption.DOT_MATCHES_ALL)
    private fun place(t: String): AprsSays? {
        PLAIN.matchEntire(t)?.let { m ->
            val g = m.groupValues
            fun deg(d: String, min: String) = min.replace(' ', '0').toDouble().takeIf { it < 60 }?.let { d.toInt() + it / 60 }
            val la = deg(g[1], g[2])?.takeIf { it <= 90 } ?: return null
            val lo = deg(g[4], g[5])?.takeIf { it <= 180 } ?: return null
            return AprsSays(if (g[7] == "_") AprsKind.WEATHER else AprsKind.POSITION, if (g[7] == "_") clean(g[8]) else words(g[8]), "", if (g[3] in "Ss") -la else la, if (g[6] in "Ww") -lo else lo)
        }
        // squeezed: the table, four letters for each, the symbol, three more
        if (t.length < 13 || t[0] !in '/'..'z' || t.substring(1, 9).any { it !in '!'..'{' }) return null
        fun n(a: Int) = (0..3).sumOf { (t[a + it].code - 33) * 91.0.pow(3 - it) }
        val la = 90 - n(1) / 380926
        val lo = -180 + n(5) / 190463
        if (la !in -90.0..90.0 || lo !in -180.0..180.0) return null
        return AprsSays(if (t[9] == '_') AprsKind.WEATHER else AprsKind.POSITION, words(t.substring(13)), "", la, lo)
    }
}
