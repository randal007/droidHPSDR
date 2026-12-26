// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/** Full auto's decisions, on the PC: cd android; ./gradlew ft8AutoTest */
fun main() {
    var bad = 0; var n = 0
    fun ck(what: String, got: Any?, want: Any?) { n++; if (got != want) { bad++; println("FAIL $what: wanted $want, got $got") } }
    fun c(text: String, snr: Int = -5, km: Double? = 1000.0, cont: String = "NA", new: Boolean = false, band: Boolean = false, any: Boolean = band) = Ft8Text.parse(text)!!.let {
        Cand(it.from, 900, snr, 0, text, Ft8Pick.word(text), Ft8Pick.done(text), it.to == "VE7XYZ", km, cont, new, band, any) }
    val r = AutoRules()
    // what a CQ asks for
    ck("CQ", Ft8Pick.word("CQ K1ABC FN42"), ""); ck("CQ DX", Ft8Pick.word("CQ DX JA1XYZ PM95"), "DX"); ck("no CQ", Ft8Pick.word("K1ABC W9XYZ -05"), null)
    ck("done", listOf("K1ABC W9XYZ RR73", "K1ABC W9XYZ 73", "K1ABC W9XYZ -05").map(Ft8Pick::done), listOf(true, true, false))
    ck("calls me", listOf("VE7XYZ W9XYZ EN52", "VE7XYZ W9XYZ -05", "VE7XYZ W9XYZ", "VE7XYZ W9XYZ RR73", "VE7XYZ W9XYZ 73").map(Ft8Pick::callsMe), listOf(true, true, true, false, false))
    ck("DX from here", Ft8Pick.meant("DX", "NA", "NA"), false); ck("DX from there", Ft8Pick.meant("DX", "NA", "AS"), true); ck("DX, not known", Ft8Pick.meant("DX", "", "AS"), false)
    ck("CQ EU", Ft8Pick.meant("EU", "NA", "EU"), false); ck("CQ NA", Ft8Pick.meant("NA", "NA", "EU"), true)
    ck("POTA, 290, JA, TEST", listOf("POTA", "290", "JA", "TEST").map { Ft8Pick.meant(it, "NA", "NA") }, listOf(true, true, false, false))
    // who may be called
    fun may(x: Cand, q: AutoRules = r) = Ft8Pick.may(x, q, "NA")
    ck("weak", may(c("CQ K1ABC FN42", -17)), false); ck("strong enough", may(c("CQ K1ABC FN42", -16)), true)
    ck("worked here", may(c("CQ K1ABC FN42", band = true)), false); ck("worked elsewhere", may(c("CQ K1ABC FN42", any = true)), true)
    ck("worked anywhere", may(c("CQ K1ABC FN42", any = true), r.copy(worked = WorkedRule.ANY)), false); ck("worked, call", may(c("CQ K1ABC FN42", band = true), r.copy(worked = WorkedRule.CALL)), true)
    ck("continent", listOf("EU", "AS").map { may(c("CQ G1ABC IO91", cont = it), r.copy(continents = setOf("EU"))) }, listOf(true, false))
    ck("never", may(c("CQ PJ4/K1ABC"), r.copy(never = setOf("K1ABC"))), false); ck("not a CQ", may(c("W9XYZ K1ABC RR73")), false)
    val tail = r.copy(tail = true)
    ck("just finished", may(c("W9XYZ K1ABC RR73"), tail), true); ck("...worked", may(c("W9XYZ K1ABC 73", band = true), tail), false)
    ck("...still in it", may(c("W9XYZ K1ABC R-05"), tail), false); ck("...a CQ not for you", may(c("CQ EU G1ABC IO91", cont = "EU"), tail), false)
    // the first
    val l = listOf(c("CQ K1ABC FN42", 5, 4000.0, any = true), c("CQ JA1XYZ PM95", -12, 7500.0, "AS", new = true), c("CQ VK3XYZ QF22", -15, 12000.0, "OC"), c("CQ W7ABC CN87", -3, 200.0))
    ck("new", Ft8Pick.best(l, r)?.call, "JA1XYZ"); ck("no new country", Ft8Pick.best(l - l[1], r)?.call, "W7ABC")
    ck("strongest", Ft8Pick.best(l, r.copy(first = CallFirst.STRONG))?.call, "K1ABC"); ck("farthest", Ft8Pick.best(l, r.copy(first = CallFirst.FAR))?.call, "VK3XYZ")
    ck("quieter", Ft8Pick.quieter(listOf(0 to 12, 1 to 5, 0 to 10, 1 to 6)), 1); ck("one half only", Ft8Pick.quieter(listOf(0 to 12)), null)

    // the run
    val off = Ft8Auto.Core(false, 0, "", false, 0, 0)
    fun core(step: Int, dx: String = "", hold: Boolean = false, stops: Int = 0, why: Int = 0) = Ft8Auto.Core(true, step, dx, hold, stops, why)
    fun Ft8Auto.go(t: Long, s: Ft8Auto.Core, f: List<Cand> = emptyList(), wait: String = "", q: AutoRules = r): String = when (val a = next(t, 15000, s, q, wait, f, "NA")) {
        is Ft8Auto.Act.Call -> a.c.call; is Ft8Auto.Act.End -> "end ${a.why}"; else -> a.toString() }
    val k = listOf(c("CQ K1ABC FN42")); val j = listOf(c("CQ JA1XYZ PM95", cont = "AS"))
    Ft8Auto(AutoMode.HUNT, 0, 0).run {
        ck("nobody", go(0, off), "None"); ck("a CQ", go(15000, off, k), "K1ABC"); ck("on its way", go(15200, off, k), "None")
        ck("calling: stays with it", go(45000, core(1, "K1ABC"), j), "None"); ck("someone calls me meanwhile", go(46000, core(1, "K1ABC"), listOf(c("VE7XYZ W9XYZ EN52"))), "W9XYZ")
        ck("in a QSO", go(60000, core(2, "W9XYZ"), k + listOf(c("VE7XYZ N4ABC EM55"))), "None")
        logged("W9XYZ", 90000); ck("done, next", go(90000, off.copy(stops = 1, why = 20), k), "K1ABC")
        ck("given up", go(200000, off.copy(stops = 2, why = 21), k), "None"); ck("left alone", go(215000, off.copy(stops = 2, why = 21), k), "None")
        ck("after half an hour", go(200000 + Ft8Auto.LEAVE + 1, off.copy(stops = 2, why = 21), k), "K1ABC")
        ck("never CQ", go(1_990_000 + 600_000, off.copy(stops = 2, why = 21)), "None")
        ck("the time is up", go(3_600_000, off.copy(stops = 2, why = 21), j), "end 0")
    }
    Ft8Auto(AutoMode.HUNT, 0, 5).run {
        ck("old stops don't count", go(0, off.copy(stops = 5, why = 27)), "None")
        go(15000, off.copy(stops = 5), k); ck("it answers someone else: another", go(45000, core(1, "K1ABC", hold = true, stops = 5), j), "JA1XYZ")
        ck("hold, nobody else", go(60000, core(1, "JA1XYZ", hold = true, stops = 5)), "None"); ck("...given up later", go(151000, core(1, "JA1XYZ", hold = true, stops = 5)), "Clear")
        ck("PTT", go(200000, off.copy(stops = 6, why = 29)), "end 29")
    }
    Ft8Auto(AutoMode.HUNT, 0, 0).run { asked("W9XYZ", 15000); ck("you called one yourself: nobody else meanwhile", go(15200, off, k), "None"); ck("...it's calling", go(17000, core(1, "W9XYZ"), k), "None") }
    Ft8Auto(AutoMode.CQ, 0, 0).run {
        ck("CQ at once", go(0, off, j), "Cq"); ck("CQ: hunts nobody", go(15000, core(6), j), "None"); ck("an answer: the core's", go(15000, core(6), listOf(c("VE7XYZ W9XYZ EN52"))), "None")
        ck("in the QSO past the time", go(3_700_000, core(3, "W9XYZ")), "None"); ck("...then ends", go(3_760_000, core(6)), "end 0")
    }
    Ft8Auto(AutoMode.BOTH, 0, 0).run {
        ck("quiet for one slot", go(15000, off), "None"); ck("for two", go(30000, off), "Cq"); ck("a CQ heard while calling CQ", go(60000, core(6), k), "K1ABC")
        ck("not yet again", go(75000, off.copy(stops = 1, why = 21), j.map { it.copy(snr = -20) }), "None"); ck("CQ again", go(106000, off.copy(stops = 1, why = 21)), "Cq")
        logged("A", 0); logged("B", 0); ck("two QSOs are enough", go(120000, core(6), q = r.copy(qsos = 2)), "end 0")
    }
    Ft8Auto(AutoMode.OFF, 0, 0).run {
        ck("off: does nothing", go(0, off, k), "None"); ck("wait: busy", go(0, off, listOf(c("W9XYZ KH6ABC -05")), "KH6ABC"), "None")
        ck("wait: done with them", go(30000, off, listOf(c("W9XYZ KH6ABC RR73", -22)), "KH6ABC"), "KH6ABC"); ck("off has no end", over(99_999_999, r), false)
    }
    Ft8Auto(AutoMode.HUNT, 0, 0).run {
        logged("A", 0); go(15000, off, k); go(200000, off.copy(stops = 1, why = 21)); mode = AutoMode.BOTH
        ck("another kind: the QSOs stay, who was given up too", qsos to go(215000, off.copy(stops = 1, why = 21), k), 1 to "None"); ck("...and it calls CQ now", go(231000, off.copy(stops = 1, why = 21)), "Cq")
        ck("PTT while it only listens", go(260000, off.copy(stops = 2, why = 29)), "end 29")
    }
    ck("a quiet half", Ft8Pick.quieter(listOf(0 to 6, 1 to 0, 0 to 6)), 1)
    // the times
    val noon = 1_797_854_400_000L
    ck("FT4's second slot", slotStart(120007, noon + 9000, 7.5) - noon, 7500L); ck("over midnight", slotStart(235945, noon + 43_200_000 + 6000, 15.0) - noon, 43_185_000L)
    ck("in time", listOf(14_400L, 14_500L, 21_000L, 21_100L).map { Ft8Auto.inTime(noon, 15000, noon + it) }, listOf(false, true, true, false))
    println(if (bad == 0) "FT8 full auto: all $n passed" else "FT8 full auto: $bad of $n failed")
    if (bad > 0) kotlin.system.exitProcess(1)
}
