// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.util.Base64
import java.util.Locale
import java.util.zip.CRC32

/*
 * SSTV's modes, words, colours and the pictures' lines on the way, after OpenX6100's app (dialog_sstv_tx.inc, Hany El Imam,
 * LGPL-2.1-or-later). Nothing of Android in here: tested on the PC (./gradlew sstvTest).
 */

/** A mode, by the core's name for it (sstv_app.h). secs: the picture alone. */
internal enum class SstvMode(val key: String, val title: String, val w: Int, val h: Int, val secs: Double, val what: String) {
    ROBOT8("r8", "Robot 8", 160, 120, 8.91, "black and white, small"), ROBOT36("r36", "Robot 36", 320, 240, 36.91, "quick, less colour"), ROBOT72("r72", "Robot 72", 320, 240, 72.91, ""),
    MARTIN2("m2", "Martin M2", 320, 256, 58.97, "quicker"), MARTIN1("m1", "Martin M1", 320, 256, 115.20, "the usual one in Europe"),
    SCOTTIE2("s2", "Scottie S2", 320, 256, 72.01, "quicker"), SCOTTIE1("s1", "Scottie S1", 320, 256, 110.54, "the usual one in America"), SCOTTIEDX("dx", "Scottie DX", 320, 256, 269.80, "the finest, for weak signals");
    companion object { fun of(key: String) = entries.firstOrNull { it.key == key } }
}

/** What's written on a picture: a line at the top left, one or two in the middle, one at the bottom right. <CALL>, <RST>, <MYCALL>... are filled in. */
internal data class SstvWords(val name: String, val top: String = "", val mid: String = "", val bottom: String = "", val inset: Boolean = false)

/** The colours of the three. */
internal class SstvInk(val top: Int, val mid: Int, val bottom: Int)

/** The contact. reported: they've had their report from us. was: the whole call it's about, while another is typed. */
internal data class SstvContact(val dx: String = "", val name: String = "", val sent: String = "595", val rcvd: String = "595", val began: Long = 0, val logged: Boolean = false, val reported: Boolean = false, val was: String = "") {
    /** Their call typed by hand, letter by letter: put right by a letter or two the rest of it stays; emptied, another call in its place, or once
     *  it's logged, it's somebody new. now: seconds. */
    fun typed(call: String, now: Long): SstvContact {
        val from = was.ifEmpty { if (SstvText.looksCall(dx)) dx else "" }
        val whole = SstvText.looksCall(call)
        return if (call == dx) this
        else if (logged || call.isEmpty() || whole && from.isNotEmpty() && !call.startsWith(from) && !from.startsWith(call) && apart(from, call) > 2) SstvContact(call, began = if (call.isEmpty()) 0 else now)
        else copy(dx = call, began = if (began == 0L) now else began, was = if (whole && !from.startsWith(call)) call else from)
    }
    /** How many letters are to be changed, added or taken out to make b of a. */
    private fun apart(a: String, b: String): Int {
        var row = IntArray(b.length + 1) { it }
        for (i in a.indices) {
            val r = IntArray(b.length + 1) { i + 1 }
            for (k in b.indices) r[k + 1] = minOf(row[k] + (if (a[i] == b[k]) 0 else 1), row[k + 1] + 1, r[k] + 1)
            row = r
        }
        return row[b.length]
    }
    /** What comes next. */
    fun next(): SstvWords = SstvText.WORDS.first { it.name == if (dx.isEmpty() || logged) "CQ" else if (reported) "73" else "Report" }
}

/** A picture to send on its way to the core: "go" only once all of it is there, so when it's given up nothing can be keyed later. Times: ms. */
internal class SstvHandover(val key: String, private val rows: Int, private var at: Long) {
    var got = 0; private set
    var went = false; private set
    /** So many of its lines are there. True: that's all of them, send "go" (once). */
    fun ack(k: String, n: Int, now: Long): Boolean {
        if (k != key || n <= got) return false
        got = n; at = now
        if (n < rows || went) return false
        went = true
        return true
    }
    fun stuck(now: Long) = now - at > 30_000
    val part get() = got.toFloat() / rows
}

internal object SstvText {
    val WORDS = listOf(
        SstvWords("CQ", "CQ CQ SSTV", "", "<MYCALL>"), SstvWords("Answer", "<CALL>", "", "DE <MYCALL>"), SstvWords("Report", "<CALL>", "UR <RST>", "DE <MYCALL>"),
        SstvWords("With QRM", "<CALL>", "UR <RST> QRM", "DE <MYCALL>"), SstvWords("With QSB", "<CALL>", "UR <RST> QSB", "DE <MYCALL>"), SstvWords("Your picture", "<CALL>", "UR <RST>", "DE <MYCALL>", true),
        SstvWords("QSL?", "<CALL>", "PSE QSL TNX", "DE <MYCALL>"), SstvWords("73", "<CALL>", "THANKS FOR QSO", "73 DE <MYCALL>"), SstvWords("No text"),
    )
    val TOKENS = listOf("<CALL>" to "who you're working", "<RST>" to "their report", "<MYCALL>" to "you", "<MYNAME>" to "your name", "<MYQTH>" to "your place", "<MYLOC>" to "your locator", "<UTC>" to "the time")

    /** The words filled in; second: the first of <...> with nothing in it. */
    fun fill(w: SstvWords, of: Map<String, String>): Pair<SstvWords, String?> {
        var empty: String? = null
        fun f(t: String) = Regex("<[A-Z]+>").replace(t) { m -> of[m.value]?.also { if (it.isEmpty() && empty == null) empty = m.value } ?: m.value }.trim()
        return SstvWords(w.name, f(w.top), f(w.mid), f(w.bottom), w.inset) to empty
    }

    /** In two lines at most: the break nearest the middle that leaves the longer one shortest. */
    fun wrap(t: String, wide: (String) -> Float, room: Float): List<String> {
        if (t.isEmpty()) return emptyList()
        if (wide(t) <= room) return listOf(t)
        val at = t.indices.filter { t[it] == ' ' }.minByOrNull { maxOf(wide(t.substring(0, it)), wide(t.substring(it + 1))) } ?: return listOf(t)
        return listOf(t.substring(0, at), t.substring(at + 1))
    }

    private fun rgb(r: Int, g: Int, b: Int) = (0xFF shl 24) or (r shl 16) or (g shl 8) or b
    private val RED = rgb(255, 0, 0); private val WHITE = rgb(255, 255, 255); private val YELLOW = rgb(255, 255, 0); private val GREEN = rgb(0, 255, 0)
    private val BLUE = rgb(64, 128, 255); private val ORANGE = rgb(255, 128, 0); private val VIOLET = rgb(192, 64, 255); private val LIGHT = rgb(64, 192, 255)
    /** OpenX6100's: ten bright ones for dark pictures, ten dark ones for light pictures. The first of the bright ones here is white. */
    val INKS = listOf(SstvInk(WHITE, WHITE, WHITE), SstvInk(RED, RED, RED), SstvInk(YELLOW, GREEN, BLUE), SstvInk(ORANGE, VIOLET, LIGHT), SstvInk(RED, YELLOW, GREEN), SstvInk(BLUE, ORANGE, WHITE), SstvInk(VIOLET, GREEN, YELLOW),
        SstvInk(GREEN, LIGHT, ORANGE), SstvInk(YELLOW, RED, VIOLET), SstvInk(LIGHT, YELLOW, rgb(255, 64, 160)),
        SstvInk(rgb(0, 112, 32), rgb(0, 64, 160), rgb(160, 0, 0)), SstvInk(rgb(128, 64, 0), rgb(96, 0, 128), rgb(0, 112, 112)), SstvInk(rgb(0, 80, 144), rgb(144, 64, 0), rgb(112, 0, 80)), SstvInk(rgb(72, 104, 0), rgb(0, 72, 112), rgb(128, 32, 32)),
        SstvInk(rgb(112, 0, 128), rgb(0, 104, 64), rgb(160, 80, 0)), SstvInk(rgb(0, 88, 128), rgb(128, 0, 64), rgb(64, 112, 0)), SstvInk(rgb(144, 48, 0), rgb(48, 64, 144), rgb(0, 120, 96)), SstvInk(rgb(80, 0, 128), rgb(144, 80, 0), rgb(0, 96, 128)),
        SstvInk(rgb(0, 128, 64), rgb(128, 0, 32), rgb(64, 64, 160)), SstvInk(rgb(128, 48, 96), rgb(32, 112, 80), rgb(144, 96, 0)))
    /** The outline that makes them readable on anything: black round a bright one, white round a dark one. */
    fun edge(c: Int) = if ((c shr 16 and 255) * 299 + (c shr 8 and 255) * 587 + (c and 255) * 114 >= 105_000 || c == RED) rgb(0, 0, 0) else WHITE

    /** The calling frequencies, by IARU region: the band plans' "image centre of activity", and those in use. */
    fun bands(region: Int): List<Pair<String, Long>> = listOf("80 m" to if (region == 1) 3_735_000L else 3_845_000L, "40 m" to if (region == 1) 7_165_000L else 7_171_000L, "20 m" to 14_230_000L, "20 m, 2nd" to 14_233_000L,
        "15 m" to 21_340_000L, "10 m" to 28_680_000L, "6 m" to if (region == 1) 50_510_000L else 50_680_000L)
    /** Pictures are sent as speech is: the lower sideband below 10 MHz (but on 60 m). */
    fun lower(hz: Long) = hz < 10_000_000 && hz !in 5_000_000..5_500_000

    /** An over's length: the picture, and your call as FSK ID after it (MMSSTV's; sstv_tx.c). */
    fun seconds(m: SstvMode, id: String) = m.secs + if (id.isEmpty()) 0.0 else 0.222 + 0.132 * (3 + id.length)
    /** apps.c refuses an over longer than the TX timeout less a second; 0: no timeout. */
    fun fits(m: SstvMode, id: String, limit: Double) = limit <= 0 || seconds(m, id) + 0.5 <= limit - 1
    fun time(s: Double) = s.toInt().let { "%d:%02d".format(Locale.US, it / 60, it % 60) }

    fun call(t: String) = t.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' || it == '/' }.take(15)
    fun looksCall(c: String) = c.length in 3..15 && c.any { it in '0'..'9' } && c.any { it in 'A'..'Z' }

    // ---- a picture in pieces (sstv_app.h): to the core, whole lines, base64
    fun crc(b: ByteArray) = "%08x".format(CRC32().apply { update(b) }.value)
    /** The commands that carry it: "up", its lines (the server takes 8000 characters at a time), then "go" is sent by itself. */
    fun upload(key: String, m: SstvMode, rgb: ByteArray): List<String> {
        val per = m.w * 3
        val n = 3840 / per                          // 5120 characters
        return listOf("up\t$key\t${m.key}\t${crc(rgb)}") + (0 until m.h step n).map { r ->
            "ur\t$key\t$r\t" + Base64.getEncoder().encodeToString(rgb.copyOfRange(r * per, minOf(r + n, m.h) * per))
        }
    }
}

/** A picture coming from the core, line by line. */
internal class SstvRows(val w: Int, val h: Int) {
    val rgb = ByteArray(w * h * 3)
    private val got = BooleanArray(h)
    var lines = 0; private set
    /** The line is in; false: it isn't one of ours. */
    fun put(row: Int, b64: String): Boolean {
        if (row !in 0 until h) return false
        val b = try { Base64.getDecoder().decode(b64) } catch (_: IllegalArgumentException) { return false }
        if (b.size != w * 3) return false
        b.copyInto(rgb, row * w * 3)
        if (!got[row]) { got[row] = true; lines++ }
        return true
    }
    fun argb(row: Int, out: IntArray) { for (x in 0 until w) { val i = (row * w + x) * 3; out[x] = (0xFF shl 24) or ((rgb[i].toInt() and 255) shl 16) or ((rgb[i + 1].toInt() and 255) shl 8) or (rgb[i + 2].toInt() and 255) } }
    fun whole(crc: String) = lines == h && SstvText.crc(rgb) == crc
}
