// droidHPSDR - GPL v3 or later. WeFax's parts without Android: ./gradlew wefaxTest
package io.github.randal007.droidhpsdr

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.Base64
import java.util.zip.InflaterInputStream
import kotlin.system.exitProcess

private var fails = 0
private var tests = 0
private fun ck(what: String, ok: Boolean, info: Any? = "") { tests++; if (!ok) fails++; println("${if (ok) "PASS" else "FAIL"}  $what  $info") }

internal object WefaxTextTest {
    @JvmStatic fun main(a: Array<String>) {
        val text = listOf("src/main/assets/wefax/stations.txt", "app/src/main/assets/wefax/stations.txt").map(::File).first { it.exists() }.readText()
        val l = WefaxText.stations(text)
        val n = l.sumOf { it.freqs.size }
        ck("the list is read", l.size == 26 && n == 80 && l.all { it.at != null }, "${l.size} stations, $n frequencies, ${l.sumOf { s -> s.freqs.sumOf { it.entries.size } }} broadcasts")
        val nmc = l.first { it.call == "NMC" }
        val f = nmc.freqs.first { it.hz == 8_682_000L }
        ck("the dial is 1.9 kHz lower", f.dial == 8_680_100L && f.khz == "8682" && WefaxText.khz(4_317_900) == "4317.9" && WefaxText.khz(4_199_750) == "4199.75", f.khz)
        ck("Hamburg's frequencies have calls of their own", l.first { it.place == "Hamburg" }.freqs.map { it.call } == listOf("DDH3", "DDK3", "DDK6"))
        ck("a frequency has only what's sent on it", nmc.freqs.first { it.hz == 4_346_000L }.entries.size < f.entries.size && f.entries.zipWithNext().all { it.first.minute <= it.second.minute })
        ck("the Kodiak frequency NOAA adds", l.first { it.call == "NOJ" }.freqs[0].let { it.hz == 2_054_000L && it.entries.size == 53 })
        ck("the words are in small letters", f.entries.none { it.text.split(' ').count { w -> w.length > 4 && w.all { c -> c in 'A'..'Z' } } > 1 }, f.entries.take(3))
        ck("rubbish is left out", WefaxText.stations("hello\nS|a\nE|9999|x\nS|A|B|C|x 5000 700000:Q|\nG|\nE|0100|nowhere\nG|5000\nE|2460|x\nE|0159|y|z\nE|0159|y z\n").let { it.size == 1 && it[0].freqs.single().entries.single().text == "y z" })

        val e = listOf(WefaxEntry(10, "a"), WefaxEntry(300, "b"), WefaxEntry(320, "c"), WefaxEntry(1430, "d"))
        ck("next, over midnight", WefaxText.next(e, 1435, 2).map { it.text } == listOf("a", "b") && WefaxText.wait(e[0], 1435) == 15 && WefaxText.next(e, 300)[0].text == "b")
        ck("on the air now", WefaxText.onAir(e, 5)?.text == "d" && WefaxText.onAir(e, 319)?.text == "b" && WefaxText.onAir(e, 1000) == null)
        fun w(min: Int, j: Boolean = false) = WefaxText.which(e, min * 60L, j)?.text
        ck("which chart it is", w(299) == "b" && w(302) == "b" && w(318) == "c" && w(322) == "c" && w(335) == null && w(335, true) == "c" && w(318, true) == "b" && w(1439) == null && w(1432) == "d", listOf(w(299), w(302), w(318), w(322), w(335), w(335, true), w(318, true), w(1439)))
        ck("times", WefaxText.inTime(0) == "now" && WefaxText.inTime(5) == "in 5 min" && WefaxText.inTime(120) == "in 2 h" && WefaxText.inTime(61) == "in 1 h 1 min")
        ck("where the dial is", WefaxText.at(l, 8_680_100, 0)?.first?.call == "NMC" && WefaxText.at(l, 8_680_350, 0)?.first?.call == "NMC" && WefaxText.at(l, 8_682_000, 0) == null)
        val shared = WefaxText.at(l, 3_251_100, l.first { it.call == "VFR" }.freqs[0].entries[0].minute)
        ck("a shared frequency: one of the two", shared?.first?.call in listOf("VFF", "VFR"), shared?.first?.call)

        val c = WefaxChart("abc", 1_700_000_000, 8_680_100, 120, 288, 'j', 7, -12.5, 0.031, 1, "NMC", "Point Reyes", "Surface\tanalysis", 't', 1, negative = true, mirror = false, mine = true, cleaned = true, cShift = 3.0, cSlant = -0.01)
        ck("a chart's line, there and back", WefaxChart.of("abc", c.line() + "\n") == c.copy(title = "Surface analysis") && WefaxChart.of("x", "1\t2") == null && WefaxChart.of("x", "") == null)

        val rows = 9
        val g = ByteArray(WefaxText.W * rows) { ((it % WefaxText.W) / 8).toByte() }
        val lines = WefaxLines()
        for (r in listOf(0, 1, 3, 2, 5, 8, 6, 7)) lines.put(r, Base64.getEncoder().encodeToString(g.copyOfRange(r * WefaxText.W, (r + 1) * WefaxText.W)))
        ck("a line that's missing", lines.missing(9) == 4 && lines.missing(3) == 3 && lines.rows == 9 && !lines.put(4, "AAAA") && !lines.put(-1, "") && !lines.put(4, "%%"))
        lines.put(4, Base64.getEncoder().encodeToString(g.copyOfRange(4 * WefaxText.W, 5 * WefaxText.W)))
        lines.put(700, Base64.getEncoder().encodeToString(ByteArray(WefaxText.W)))
        ck("all there", lines.missing(9) == 9 && lines.g.copyOf(g.size).contentEquals(g))

        val p = c.copy(negative = false, mirror = false)
        val same = WefaxText.cut(g, rows, 0.0, 0.0)
        ck("uncut", same.third.contentEquals(g) && same.first == WefaxText.W && same.second == rows)
        val moved = WefaxText.cut(g, rows, 40.0, 1.0).third
        fun v(b: ByteArray, r: Int, x: Int) = b[r * WefaxText.W + x].toInt() and 0xff
        ck("moved and straightened", v(moved, 0, 0) == 5 && v(moved, 8, 0) == 6 && v(moved, 8, WefaxText.W - 1) == 255 && v(moved, 7, WefaxText.W - 1) == 46 / 8, listOf(v(moved, 0, 0), v(moved, 8, 0), v(moved, 7, WefaxText.W - 1)))
        ck("before its first point: white", v(WefaxText.cut(g, rows, -10.0, 0.0).third, 0, 3) == 255)
        val q = p.copy(ioc = 576, turn = 0)
        ck("negative and mirrored", v(WefaxText.page(g, rows, 0.0, 0.0, q.copy(negative = true, mirror = true)).third, 0, 0) == 255 - 1809 / 8)
        fun at(t: Int, x: Int, y: Int) = WefaxText.page(g, rows, 0.0, 0.0, q.copy(turn = t)).let { (w, _, b) -> b[y * w + x] }
        val (x0, y0) = 1003 to 2
        ck("turned", at(0, x0, y0) == at(1, rows - 1 - y0, x0) && at(0, x0, y0) == at(2, 1809 - x0, rows - 1 - y0) && at(0, x0, y0) == at(3, y0, 1809 - x0) && at(0, x0, y0) != at(0, x0 + 8, y0) && WefaxText.page(g, rows, 0.0, 0.0, q.copy(turn = 1)).let { it.first == rows && it.second == 1810 })
        ck("IOC 288: lines twice as high", WefaxText.page(g, rows, 0.0, 0.0, q.copy(ioc = 288)).let { it.second == 18 && it.third.copyOfRange(1810, 3620).contentEquals(g.copyOf(1810)) })
        ck("where a line begins", WefaxText.near(1000.0) == -810.0 && WefaxText.near(-905.0) == -905.0 && WefaxText.near(905.0) == -905.0 && WefaxText.near(-5.0) == -5.0)
        ck("which lines a new one changes", WefaxText.touched(0, 0.0, 0.0) == 0 && WefaxText.touched(100, 0.0, 0.0) == 99 && WefaxText.touched(100, 300.0, -5.0) == 98 && WefaxText.touched(1000, 0.0, 4.0) == 996)
        ck("how far", WefaxText.km(49.0 to -123.0, 38.1 to -122.94) in 1200..1225, WefaxText.km(49.0 to -123.0, 38.1 to -122.94))
        val small = WefaxText.cut(ByteArray(WefaxText.W * 64) { if (it % 32 == 0) 0 else -1 }, 64, 0.0, 0.0, 8)
        ck("small: thin lines stay", small.first == 226 && small.second == 8 && (small.third[0].toInt() and 0xff) < 180, small.third[0].toInt() and 0xff)

        val o = ByteArrayOutputStream()
        WefaxText.png(WefaxText.W, rows, g, o)
        val b = o.toByteArray()
        fun int(i: Int) = (b[i].toInt() and 0xff shl 24) or (b[i + 1].toInt() and 0xff shl 16) or (b[i + 2].toInt() and 0xff shl 8) or (b[i + 3].toInt() and 0xff)
        val raw = InflaterInputStream(ByteArrayInputStream(b, 41, int(33))).readBytes()
        val back = ByteArray(WefaxText.W * rows)
        for (y in 0 until rows) for (x in 0 until WefaxText.W) back[y * WefaxText.W + x] = (raw[y * (WefaxText.W + 1) + 1 + x] + if (raw[y * (WefaxText.W + 1)].toInt() == 2) back[(y - 1) * WefaxText.W + x] else 0).toByte()
        ck("the PNG holds it", int(16) == WefaxText.W && int(20) == rows && back.contentEquals(g), "${b.size} bytes")
        ck("file names", WefaxText.plain("Wind / wave analysis (00Z), é") == "Wind-wave-analysis-00Z" && WefaxText.plain("???") == "")
        ck("a clock's error", WefaxText.ppm(0.181) == 100)
        println("WeFax text: ${tests - fails}/$tests")
        if (fails > 0) exitProcess(1)
    }
}
