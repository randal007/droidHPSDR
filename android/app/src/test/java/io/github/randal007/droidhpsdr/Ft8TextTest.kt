// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/** Who an FT8 message is from, on the PC: cd android; ./gradlew ft8Test (FT8_LOG=<file, a message a line>: lists what it can't read). */
fun main() {
    var bad = 0
    fun t(text: String, want: Ft8Text?) {
        val got = Ft8Text.parse(text)
        if (got != want) { bad++; println("FAIL \"$text\": wanted $want, got $got") }
    }
    t("CQ K1ABC FN42", Ft8Text("K1ABC", "", "FN42", true))
    t("CQ DX JA1XYZ PM95", Ft8Text("JA1XYZ", "", "PM95", true))
    t("CQ POTA VE7NHW CN89", Ft8Text("VE7NHW", "", "CN89", true))
    t("CQ 290 K1ABC FN42", Ft8Text("K1ABC", "", "FN42", true))
    t("CQ <PJ4/K1ABC>", Ft8Text("PJ4/K1ABC", "", "", true))
    t("CQ LZ100XX", Ft8Text("LZ100XX", "", "", true))
    t("VE7NHW W9XYZ EN52", Ft8Text("W9XYZ", "VE7NHW", "EN52", false))
    t("W9XYZ K1ABC R FN42", Ft8Text("K1ABC", "W9XYZ", "FN42", false))
    t("VE7NHW W9XYZ R-08", Ft8Text("W9XYZ", "VE7NHW", "", false))
    t("VE7NHW W9XYZ RR73", Ft8Text("W9XYZ", "VE7NHW", "", false))
    t("<VE7NHW> PJ4/K1ABC 73", Ft8Text("PJ4/K1ABC", "VE7NHW", "", false))
    t("<...> 3DA0RU RR73", Ft8Text("3DA0RU", "", "", false))
    t("K1ABC <...> -12", null)
    t("K1ABC RR73; W9XYZ <KH1/KH7Z> -08", Ft8Text("KH1/KH7Z", "W9XYZ", "", false))
    t("K1ABC W9XYZ 2A EMA", Ft8Text("W9XYZ", "K1ABC", "", false))
    t("TNX BOB 73 GL", null)
    t("ANT 4EL YAGI", null)
    t("CQ", null)
    t("", null)
    // which band a slot was heard on: 20 m from 12:00:00, 40 m from 12:00:43 (second 13 of the slot 12:00:30)
    val noon = 1_797_854_400_000L                       // 2026-12-21 12:00:00 UTC
    val log = BandLog()
    log.note(20, noon); log.note(20, noon + 200); log.note(40, noon + 43_000)
    fun band(slot: Int, ms: Long, want: Int) { val g = log.of(slot, noon + ms); if (g != want) { bad++; println("FAIL slot $slot: $g m, not $want") } }
    band(120030, 47_000, 20)                            // decoded after the change
    band(120045, 62_000, 40)
    band(120015, 60_000, 20)                            // sent again by the server
    band(115945, 47_000, 20)                            // before anything's known
    val late = BandLog().apply { note(17, noon + 12 * 3_600_000L - 5000); note(15, noon + 12 * 3_600_000L + 5000) }
    if (late.of(235945, noon + 12 * 3_600_000L + 6000) != 17) { bad++; println("FAIL over midnight") }
    if (late.of(0, noon + 12 * 3_600_000L + 16_000) != 15) { bad++; println("FAIL after midnight") }
    // FT2's slots are 3.75 s: the one written 12:00:41 begins at 41.25, its signal's middle is at 42.9
    fun ft2(change: Long) = BandLog().apply { note(20, noon); note(40, noon + change) }.of(120041, noon + 46_000, 3.75)
    if (ft2(42_700) != 40 || ft2(43_000) != 20) { bad++; println("FAIL FT2 slots at a band change") }
    if (Ft8Mode.FT4.near(7_074_000)?.first != 40 || Ft8Mode.FT2.near(100_000_000) != null || ft8Mhz(7_047_500) != "7.0475" || ft8Mhz(14_080_000) != "14.080") { bad++; println("FAIL the modes' frequencies") }
    // the order of the lines over midnight: newest first
    val at = noon + 12 * 3_600_000L + 20_000
    val order = listOf(235945, 15, 235930, 0).sortedBy { slotAge(it, at) }
    if (order != listOf(15, 0, 235945, 235930)) { bad++; println("FAIL lines over midnight: $order") }
    System.getenv("FT8_LOG")?.let { f ->
        val lines = java.io.File(f).readLines().filter { it.isNotBlank() }
        val no = lines.filter { Ft8Text.parse(it) == null }
        println("${lines.size} messages, ${no.size} without a sender:")
        no.distinct().take(60).forEach { println("  $it") }
    }
    println(if (bad == 0) "FT8 text: all passed" else "FT8 text: $bad failed")
    if (bad > 0) kotlin.system.exitProcess(1)
}
