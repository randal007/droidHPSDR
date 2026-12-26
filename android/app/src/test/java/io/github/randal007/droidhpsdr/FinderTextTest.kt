// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/** The mode finder's list, names and aim (FinderText.kt): cd android; ./gradlew finderTest */
fun main() {
    var bad = 0
    var all = 0
    fun check(ok: Boolean, what: String) { all++; if (!ok) { bad++; println("FAIL $what") } }
    fun h(name: String, hz: Long, half: Long = 30, kind: String = "", sure: Boolean = true) = Heard(name, kind, sure, hz - half, hz + half, hz)

    val l = FinderText.read("FT8\t\t1\t14074407\t14076710\t14074407\nMFSK\t16\t0\t14090000\t14090250\t14090125\nbroken\n\nRTTY\t45/170r\t1\t1\tx\t3\n")
    check(l.size == 2 && l[0].name == "FT8" && l[0].hi == 14076710L, "the lines: $l")
    check(l[1].label == "MFSK16?" && h("Olivia", 1, kind = "8/250").label == "Olivia 8/250" && h("RTTY", 1, kind = "45/170").label == "RTTY", "their names")
    check(FinderText.rtty("45/170r") == Triple(45.45, 170, true) && FinderText.rtty("75/450") == Triple(75.0, 450, false) && FinderText.rtty("") == null, "RTTY's kind")
    check(FinderText.app(h("CW", 1)) == "" && FinderText.app(h("Hell", 1)) == "hell" && h("Hell", 1, kind = "FM 105").label == "Hell FM 105" && FinderText.app(h("PSK63", 1)) == null && FinderText.app(h("Olivia", 1, kind = "8/250")) == "oli" && FinderText.app(h("Olivia", 1, kind = "8/1000")) == null, "which app")

    check(FinderText.app(h("JTTY", 1)) == "jtty" && FinderText.app(h("SSTV", 1, kind = "Scottie 2")) == "sstv" && FinderText.app(h("RADE", 1, kind = "V2")) == "" && FinderText.app(h("VARA", 1, kind = "500")) == null && h("RADE", 1, kind = "V1").label == "RADE V1", "the newer ones")
    check(FinderText.rade(14_237_535) == 14_236_000L && FinderText.rade(14_237_462) == 14_236_000L && FinderText.rade(14_237_620) == 14_236_100L, "RADE's dial")
    check(FinderText.sstv(h("SSTV", 14_230_013), listOf(14_230_000)).dial == 14_230_000L && FinderText.sstv(h("SSTV", 14_231_813), listOf(14_230_000)).dial == 14_231_810L, "SSTV's dial")

    // where to
    check(FinderText.aim(l[0], listOf(7_074_000, 14_074_000)) == FinderAim(14_074_000, 0), "FT8 in its place")
    check(FinderText.aim(Heard("FT8", "", true, 14_073_950, 14_077_150, 14_073_950), listOf(14_074_000)).dial == 14_074_000L, "...also with stations a little outside")
    check(FinderText.aim(Heard("FT8", "", true, 14_076_900, 14_076_950, 14_076_900), listOf(14_074_000)).dial == 14_074_000L, "...and one alone at the top of it")
    check(FinderText.aim(Heard("FT8", "", true, 7_070_500, 7_077_000, 7_070_500), listOf(7_074_000)).dial == 7_074_000L, "...two groups that became one")
    check(FinderText.aim(Heard("FT8", "", true, 14_073_980, 14_074_033, 14_073_980), listOf(14_074_000)).dial == 14_073_500L, "one alone where the app doesn't listen: a dial of its own")
    check(FinderText.aim(Heard("FT8", "", true, 14_090_310, 14_092_000, 14_090_310), listOf(14_074_000)).dial == 14_090_000L, "FT8 elsewhere (an expedition)")
    check(FinderText.aim(h("PSK31", 14_070_950), listOf(14_070_000)) == FinderAim(14_070_000, 950), "PSK31 on the usual dial")
    val far = FinderText.aim(h("RTTY", 14_091_230, 110), listOf(14_083_000))
    check(far.dial + far.audio == 14_091_230L && far.audio in 1250..1750 && far.dial % 500 == 0L, "a signal elsewhere: in the middle of the sound: $far")
    val low = FinderText.aim(h("Olivia", 14_070_400, 500, "32/1000"), listOf(14_070_000))
    check(low.audio in 1250..1750, "too near the edge for the usual dial: $low")

    // the names on the waterfall: 100 kHz over 1000 pixels
    fun x(f: Long) = (f - 14_000_000) / 100f
    fun place(vararg s: Heard) = FinderText.place(s.toList(), 1000f, 2f, 3, ::x) { it.length * 8f + 10 }
    var t = place(h("CW", 14_020_000), h("PSK31", 14_070_000))
    check(t.size == 2 && t[0].text == "CW" && t[0].x0 < 200 && t[0].x1 > 200, "each over its signal")
    t = place(h("CW", 14_020_000), h("CW", 14_020_500), h("CW", 14_021_000), h("CW", 14_060_000))
    check(t.size == 2 && t[0].text == "CW ×3" && t[0].of.size == 3, "stations side by side share a label: ${t.map { it.text }}")
    t = place(h("PSK31", 14_070_000), h("RTTY", 14_073_000))
    check(t.size == 2 && t[0].row == 0 && t[1].row == 1, "two modes close together: the second a row down: ${t.map { "${it.x0}..${it.x1}" }}")
    t = place(h("PSK31", 14_070_000), h("RTTY", 14_072_500), h("CW", 14_076_500))
    check(t.map { it.row } == listOf(0, 1, 0), "the top row again as soon as there is room: ${t.map { it.row }}")
    t = place(h("PSK31", 14_070_000), h("RTTY", 14_070_500), h("PSK31", 14_071_000))
    check(t.size == 2 && t.any { it.text == "PSK31 ×2" } && t.any { it.text == "RTTY" }, "the same mode shares a bubble past another one: ${t.map { it.text }}")
    t = place(h("PSK31", 14_070_000), h("RTTY", 14_070_300), h("CW", 14_070_400), h("JS8", 14_070_500))
    check(t.size == 3 && t.map { it.row }.sorted() == listOf(0, 1, 2), "all rows taken: only the line")
    t = place(h("Olivia", 14_000_100, 125, "8/250"), h("RTTY", 14_099_900, 110))
    check(t.size == 2 && t[0].x0 >= 0 && t[1].x1 <= 1000, "at the edges: all of the label: ${t.map { "${it.x0}..${it.x1}" }}")
    t = place(Heard("FT8", "", true, 13_990_000, 14_003_000, 13_990_000), h("CW", 13_950_000), h("CW", 14_150_000))
    check(t.size == 1 && t[0].text == "FT8" && t[0].x0 == 0f, "what's outside isn't there, half of it is: ${t.map { it.text }}")
    t = place(Heard("FT8", "", true, 13_000_000, 15_000_000, 13_000_000))
    check(t.size == 1 && t[0].x0 == 483f && t[0].x1 == 517f, "wider than the screen: in the middle, no wider than its text")
    println("FINDER: ${all - bad}/$all")
    if (bad > 0) kotlin.system.exitProcess(1)
}
