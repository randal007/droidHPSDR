// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.util.Base64

/** SSTV's words, frequencies and the pictures' lines on the way (SstvText.kt), and its log: cd android; ./gradlew sstvTest */
fun main() {
    var bad = 0
    var all = 0
    fun check(ok: Boolean, what: String) { all++; if (!ok) { bad++; println("FAIL $what") } }
    val of = mapOf("<CALL>" to "K1ABC", "<RST>" to "595", "<MYCALL>" to "VE7XYZ", "<MYNAME>" to "")
    val w = SstvText.WORDS.associateBy { it.name }
    check(SstvText.fill(w.getValue("CQ"), of).first.let { it.top == "CQ CQ SSTV" && it.bottom == "VE7XYZ" }, "CQ")
    check(SstvText.fill(w.getValue("Report"), of).first.let { it.top == "K1ABC" && it.mid == "UR 595" && it.bottom == "DE VE7XYZ" }, "a report")
    check(SstvText.fill(w.getValue("73"), of).first.bottom == "73 DE VE7XYZ", "73")
    check(SstvText.fill(SstvWords("x", "OP <MYNAME>"), of).second == "<MYNAME>", "what's empty is named")
    check(SstvText.fill(SstvWords("x", "a <NOPE> b"), of).first.top == "a <NOPE> b", "not a token: as typed")
    val wide = { t: String -> t.length * 10f }
    check(SstvText.wrap("THANKS FOR QSO", wide, 200f) == listOf("THANKS FOR QSO"), "it fits")
    check(SstvText.wrap("THANKS FOR QSO", wide, 100f) == listOf("THANKS", "FOR QSO"), "two lines: ${SstvText.wrap("THANKS FOR QSO", wide, 100f)}")
    check(SstvText.wrap("NOBREAKINHERE", wide, 50f).size == 1 && SstvText.wrap("", wide, 50f).isEmpty(), "nowhere to break")
    check(SstvText.INKS.size == 20 && SstvText.edge(SstvText.INKS[0].top) == 0xFF000000.toInt() && SstvText.INKS.drop(10).all { SstvText.edge(it.top) == -1 }, "the colours' outlines")

    check(SstvText.lower(7_171_000) && SstvText.lower(3_845_000) && !SstvText.lower(14_230_000) && !SstvText.lower(5_360_000), "the sideband")
    check((1..3).all { r -> SstvText.bands(r).all { Adif.band(it.second) > 0 } }, "frequencies in the bands")
    check(SstvText.fits(SstvMode.MARTIN1, "VE7XYZ", 120.0) && SstvText.fits(SstvMode.SCOTTIE1, "", 120.0) && !SstvText.fits(SstvMode.SCOTTIEDX, "", 120.0) && SstvText.fits(SstvMode.SCOTTIEDX, "", 0.0) && !SstvText.fits(SstvMode.ROBOT72, "", 60.0), "what the TX timeout allows")
    check(SstvText.time(115.2) == "1:55", "a time")
    check(SstvText.call(" ve7xyz/p ") == "VE7XYZ/P" && SstvText.looksCall("K1ABC") && !SstvText.looksCall("SSTV") && !SstvText.looksCall("73"), "a call")

    for (m in SstvMode.entries) {
        val rgb = ByteArray(m.w * m.h * 3) { (it * 31 + it / 977).toByte() }
        val c = SstvText.upload("k1", m, rgb)
        val r = SstvRows(m.w, m.h)
        for (l in c.drop(1)) { val f = l.split('\t'); val b = Base64.getDecoder().decode(f[3]); for (i in 0 until b.size / (m.w * 3)) r.put(f[2].toInt() + i, Base64.getEncoder().encodeToString(b.copyOfRange(i * m.w * 3, (i + 1) * m.w * 3))) }
        check(r.whole(c[0].split('\t')[3]) && r.rgb.contentEquals(rgb) && c.all { it.length < 7000 }, "${m.title} there and back, in ${c.size} pieces")
    }
    val r = SstvRows(320, 2)
    check(!r.put(2, "") && !r.put(0, "AAAA") && !r.put(0, "???") && !r.whole("00000000"), "lines that aren't")

    val q = Qso("K1ABC", "", "595", "585", 1_760_000_000, 1_760_000_300, 14_230_000, 20, "SSTV", "VE7XYZ", "CN89", name = "John")
    val b = Adif.read(Adif.head() + Adif.line(q))
    check("<MODE:4>SSTV" in Adif.line(q) && b == listOf(q), "the log: ${Adif.line(q)}")
    println("SSTV text: ${all - bad}/$all")
    if (bad > 0) kotlin.system.exitProcess(1)
}
