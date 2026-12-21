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
    System.getenv("FT8_LOG")?.let { f ->
        val lines = java.io.File(f).readLines().filter { it.isNotBlank() }
        val no = lines.filter { Ft8Text.parse(it) == null }
        println("${lines.size} messages, ${no.size} without a sender:")
        no.distinct().take(60).forEach { println("  $it") }
    }
    println(if (bad == 0) "FT8 text: all passed" else "FT8 text: $bad failed")
    if (bad > 0) kotlin.system.exitProcess(1)
}
