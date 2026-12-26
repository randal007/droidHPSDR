// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/** Hellschreiber's paper (HellText.kt): cd android; ./gradlew hellTest */
fun main() {
    var bad = 0
    var all = 0
    fun check(ok: Boolean, what: String) { all++; if (!ok) { bad++; println("FAIL $what") } }
    fun HellPaper.t(s: String) = take(s.split('\t'))
    /** n columns: ink in rows 6..19 but every 7th blank, and seven after every four "letters". */
    fun cols(from: Int, n: Int) = (from until from + n).joinToString("") { c -> (0 until 28).joinToString("") { if (c % 7 != 0 && c % 35 < 28 && it in 6..19) "/" else "A" } }

    val p = HellPaper(1000)
    p.fit(10.0)
    check(p.t("m\tfeld\t1\t2.667\t0") && !p.t("s\t1") && !p.t("r\thello"), "only its own lines")
    p.t("b\t0\t0"); p.t("p\t0\t0\t0\t${cols(0, 64)}"); p.t("p\t64\t0\t0\t${cols(64, 64)}")
    val per = p.per(p.lines[0].strip)
    check(per == 104 && p.lines.size == 2 && p.end == 128L, "it wraps: $per, ${p.lines.map { it.from to it.to }}")
    check(p.lines[0].to in 99L..104L && p.lines[1].from == p.lines[0].to && p.lines[1].to == 128L, "...at a gap: ${p.lines[0].to}")
    check(p.dark(p.lines[0], 3, 8, true) == 63 && p.dark(p.lines[0], 3, 2, true) == 0 && p.dark(p.lines[0], 3, 36, true) == 63 && p.dark(p.lines[0], 6, 36, true) == 0, "twice: the next column above")
    p.t("a\t0\t50\t-4")
    check(p.dark(p.lines[0], 3, 10, false) == 63 && p.dark(p.lines[0], 3, 9, false) == 0 && p.dark(p.lines[0], 60, 6, false) == 63, "lined up")
    val v = p.lines[0].v; p.t("a\t100\t120\t2"); check(p.lines[0].v == v || p.lines[0].to > 98, "only the lines it's about change")
    p.t("t\t10,5,90,75;17,5,90,49;24,5,90,65;30,5,90,66;36,5,90,67;41,5,100,32;50,5,40,42")
    check(p.calls.size == 1 && p.calls[0].text == "K1ABC" && p.callAt(20) == "K1ABC" && p.callAt(60) == null, "a callsign on it: ${p.calls.map { it.text }}")
    check(p.read(p.lines[0]) == "K1ABC ·", "what was read: ${p.read(p.lines[0])}")
    // ours, then theirs again; an empty strip leaves no line
    p.t("b\t128\t1"); p.t("b\t128\t1"); p.t("p\t128\t0\t1\t${cols(0, 30)}"); p.t("b\t158\t0"); p.t("p\t158\t3\t0\t${cols(0, 20)}")
    check(p.lines.map { it.strip.sent } == listOf(false, false, true, false) && p.lines.last().to == 178L, "ours between theirs: ${p.lines.map { "${it.from}-${it.to} ${it.strip.sent}" }}")
    check(p.dark(p.lines[2], 157, 36, true) == 0, "a strip doesn't run into the next")
    p.fit(5.0); check(p.lines.size >= 5 && p.lines.zipWithNext().all { (a, b) -> a.to == b.from } && p.lines[0].from == 0L && p.lines.last().to == 178L, "another size: all of it again")
    p.restart(); p.t("m\tfeld\t1\t2.667\t0"); p.t("b\t0\t0"); p.t("p\t0\t0\t0\t${cols(0, 10)}"); check(p.end == 188L && p.lines.last().from == 178L, "the core counts anew")
    repeat(40) { p.t("p\t${10 + it * 60}\t0\t0\t${cols(0, 60)}") }
    check(p.first == p.end - 1000 && p.lines[0].to > p.first && p.lines.size < 40 && p.letters.isEmpty() && p.calls.isEmpty(), "the oldest goes: ${p.lines.size}")
    p.clear(); check(p.lines.isEmpty() || p.lines.all { it.from == it.to }, "cleared"); p.t("p\t2410\t0\t0\t${cols(0, 60)}"); check(p.lines.sumOf { it.to - it.from } == 60L, "...and on: ${p.lines.sumOf { it.to - it.from }}")
    p.t("p\t2300\t0\t0\t${cols(0, 5)}"); check(p.lines.sumOf { it.to - it.from } == 65L, "a count that jumps back doesn't matter")
    p.t("k\t1\t10\t1"); check(p.reversed, "reversed"); p.t("k\t1\t90\t1"); check(!p.reversed, "...not when it reads well")
    p.t("l\t4\tHell\t1f,,0,3"); check(p.looks[4]?.first == "Hell" && p.looks[4]!!.second.toList() == listOf(31, 0, 3), "a font's look")

    val o = HellOpts(kind = "fm245", trim = -0.3, club = "1234", white = true, rows = 40)
    check(HellOpts.read(o.write()) == o && HellOpts.read("") == HellOpts() && HellOpts.read("kind=nix;rows=999;agc=x") == HellOpts(), "the settings, kept")
    check(HellKinds.all.size == 16 && HellKinds.heard("FM 105") == "fm105" && HellKinds.heard("") == "feld" && HellKinds.all.map { it.id }.toSet().size == 16, "the kinds")
    val s = HellSigns(); val new = ArrayList<Pair<Int, Char>>()
    val e = s.encode("Köln ö ä\t", { i, c -> new += i to c }); check(new == listOf(14 to 'Ö', 15 to 'Ä') && s.decode(e) == "KÖln Ö Ä" && e.length == 8, "letters of our own: $new")
    val many = (0 until 30).map { 'ऀ' + it }.joinToString("")
    val m1 = s.encode(many + "é") { _, _ -> }; check(m1.take(16).toSet().size == 16 && m1.substring(16) == "?".repeat(14) + "E", "no more than 18 on their way: ${m1.map { it.code }}")
    s.out(m1.take(16)); check(s.encode(many.takeLast(3)) { _, _ -> } == "\u0010\u0011\u0012", "what's out makes room")
    check(s.encode("500 µW 5 μV") { _, _ -> } == "500 uW 5 uV", "micro")
    s.free(); check(s.encode("ऀ") { _, _ -> }.single().code in 14..31 && s.encode("привет") { _, _ -> }.count { it == '?' } == 0 && s.encode("СО") { _, _ -> } == "CO", "...then the places are free again")
    check(HellKinds.all.filter { it.keyed }.map { it.id } == listOf("feld", "slow", "press", "x5", "x9") && HellKinds.of("duplo").edges && !HellKinds.of("fm105").edges, "what has another way round, what has edges")
    val g = HellPaper(1000); g.fit(10.0); g.t("b\t0\t0"); g.t("p\t0\t0\t0\t${cols(0, 60)}"); g.t("t\t10,5,90,75;17,5,90,49;24,5,30,65;30,5,90,66;36,5,90,67;41,5,100,32")
    check(g.calls.isEmpty(), "a guessed letter makes no callsign"); val c = g.copy(); g.t("p\t60\t0\t0\t${cols(0, 60)}"); check(c.end == 60L && c.lines.last().to == 60L && c.dark(c.lines[0], 3, 8, true) == 63 && g.end == 120L, "a copy stays as it was")
    val q = TextQso().apply { me = "VE7XYZ"; setDx("K1ABC") }
    check(q.fill("<CALL> 599 <FHC>", "", "", "", "").first == "K1ABC 599 NONUM" && q.fill("<FHC>", "", "", "", "77") == ("77" to null), "the club number")
    println("Hell: ${all - bad}/$all")
    if (bad > 0) throw IllegalStateException("$bad failed")
}
