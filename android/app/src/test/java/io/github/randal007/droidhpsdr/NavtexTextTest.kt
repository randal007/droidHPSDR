// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import kotlin.math.abs
import kotlin.random.Random

/** NAVTEX's messages, repeats, positions, stations and search (NavtexText.kt): cd android; ./gradlew navtexTest */
fun main() {
    var bad = 0
    var all = 0
    fun check(ok: Boolean, what: String) { all++; if (!ok) { bad++; println("FAIL $what") } }
    val T = 1_798_000_000_000L
    var nr = 0L
    var now = T
    /** Text as the receiver gives it: in pieces of at most 64, each ending where a line does, 140 ms a character. sure: one digit for all, or one each. */
    fun pieces(t: String, sure: String = "9", hz: Long = 518_000, on: Boolean = true, off: Boolean = true, run: String = "a1"): List<NavPiece> {
        val l = ArrayList<NavPiece>()
        var s = 0
        if (on) l.add(NavPiece(run, nr++, now, hz, '+', "", ""))
        while (s < t.length) {
            var e = s
            while (e < t.length && e - s < 64) if (t[e++] == '\n') break
            l.add(NavPiece(run, nr++, now, hz, '=', t.substring(s, e).replace('\n', '~'), if (sure.length == 1) sure.repeat(e - s) else sure.substring(s, e)))
            now += 140L * (e - s)
            s = e
        }
        if (off) l.add(NavPiece(run, nr++, now, hz, '-', "", ""))
        return l
    }
    val got = ArrayList<NavMsg>()
    var mk = NavtexMaker { got.add(it) }
    fun new() { got.clear(); mk = NavtexMaker { got.add(it) }; now += 3_600_000 }
    fun hear(t: String, sure: String = "9", hz: Long = 518_000, on: Boolean = true, off: Boolean = true) = pieces(t, sure, hz, on, off).forEach(mk::piece)
    val warn = "231410 UTC DEC 26\nPRINCE RUPERT COAST GUARD RADIO\nNAVWARN P1234/26\nSTRAIT OF GEORGIA. CABLE OPERATIONS BY M/V PACIFIC DAWN UNTIL 28 DEC\nBOUNDED BY 49-12.5N 123-45.2W, 49-10.1N 123-40.0W AND 49-05.8N 123-52.7W.\nWIDE BERTH OF 1 NM REQUESTED."

    // --- messages out of the text
    hear("\nZCZC HA42\n$warn\nNNNN\n")
    check(got.size == 1 && got[0].run { code == "HA42" && station == 'H' && kind == 'A' && number == 42 && text == warn && !noStart && !noEnd && !plain && grade == NavMsg.Grade.GOOD }, "a whole one: $got")
    check(abs(got[0].at - (T + 140)) < 300, "when it began: ${got[0].at - T}")
    hear("\nZCZC HE43\nGALE\nNNNN\n\nZCZC HB44\nSTORM WARNING\nNNNN\n"); check(got.map { it.code } == listOf("HA42", "HE43", "HB44"), "two in one transmission: ${got.map { it.code }}")
    for ((h, want) in listOf("ZCZC HA42" to "HA42", "ZCXC HA42" to "HA42", "ZCZC HAR2" to "HA42", "ZCZC HARW" to "HA42", "*CZC HA42" to "HA42", "ZCZC *A42" to "?A42", "XX ZCZC HA42" to "HA42", "ZCZCHA42" to "HA42", "ZCZC HA4*" to "HA??", "ZCZC HA42 ;" to "HA42")) {
        new(); hear("$h\n$warn\nNNNN\n"); check(got.size == 1 && got[0].code == want && got[0].text == warn, "header \"$h\": ${got.map { it.code }}")
    }
    for (h in listOf("ZXXC HA42", "ZCZC **42", "ZCZC THE WIND IS SOUTH", "ZCZC")) check(NavtexText.header(h) == null, "no header: $h")
    for (e in listOf("NNNN", "NNN", " NNNN", "NN*N", "*NNN", "NNNNZZ", "NNNX")) check(NavtexText.end(e), "end: $e")
    for (e in listOf("NN", "NOON", "N", "", "NORTH", "WINN", "ANNE", "NINE")) check(!NavtexText.end(e), "no end: $e")
    new(); hear("ZCZC DE07\nFORECAST ISSUED BY ENVIRONMENT CANADA\nVALID FROM\n231800 UTC DEC 26 TO 241800 UTC DEC 26\nWIND SE 35\nNNNN\n")
    check(got.size == 1 && "WIND SE 35" in got[0].text, "a line with a date in the middle doesn't end it: ${got.size}")
    new(); hear("ZCZC DE07\nFIRST ONE WITHOUT ITS END\n\nZCZC DE08\nSECOND\nNNNN\n"); check(got.map { it.code to it.noEnd } == listOf("DE07" to true, "DE08" to false), "NNNN lost: ${got.map { it.code to it.noEnd }}")
    new(); hear("BY M/V PACIFIC DAWN UNTIL 28 DEC\nBOUNDED BY 49-12.5N 123-45.2W, 49-10.1N\nWIDE BERTH REQUESTED.\nNNNN\n"); check(got.size == 1 && got[0].noStart && !got[0].noEnd && got[0].code == "", "tuned in in the middle: $got")
    new(); hear("XQ\n*\nK\nNNNN\n"); check(got.isEmpty(), "bits and pieces aren't a message: $got")
    new(); hear("QWX KLM RRT ABC DEF GHI JKL MNO PQR STU VWX YZA\nBCD EFG HIJ KLM NOP QRS TUV\n", "2"); mk.tick(now + 30_000); check(got.isEmpty(), "nor what can hardly be read: $got")
    new(); hear("190730 UTC JUN 26\nSECURITE\nSEA AREA NORTH. WIND NE 6. ROUGH SEAS EXPECTED\n\n190800 UTC JUN 26\nSEA AREA SOUTH. WIND NE 4. MODERATE SEAS. GOOD\n\n"); mk.tick(now + 25_000)
    check(got.size == 2 && got.all { it.plain && !it.noStart && !it.noEnd && it.code == "" }, "SITOR-B without ZCZC, by the dates: $got")
    new(); hear("ZCZC HA42\n231410 UTC DEC 26\nSTRAIT OF GEO"); check(got.isEmpty() && mk.now()?.text == "231410 UTC DEC 26\nSTRAIT OF GEO", "coming in: ${mk.now()}"); mk.tick(now + 5000); check(got.isEmpty(), "it may fade for a while")
    now += 9000; hear("RGIA IS CLOSED\nNNNN\n"); check(got.size == 1 && got[0].text.endsWith("STRAIT OF GEO${"*".repeat(64)}RGIA IS CLOSED") && got[0].lost > 40, "back within 20 s: the same message, and it says what's missing: ${got.map { it.text }}")
    new(); hear("ZCZC HA42\n231410 UTC DEC 26\nSTRAIT OF GEO"); mk.tick(now + 21_000); check(got.size == 1 && got[0].noEnd && !got[0].noStart, "gone: what there was, the end missing")
    new(); hear("ZCZC HA42\nSTRAIT OF GEO", off = false); hear("CKAGE ON 490\n", hz = 490_000, on = false); check(got.size == 1 && got[0].hz == 518_000L && "490" !in got[0].text, "another frequency ends it: $got")
    new(); hear("ZCZC HA42\n"); mk.tick(now + 21_000); check(got.isEmpty(), "a header and nothing else")
    new(); hear("ZCZC HZ00\nNNNN\n"); check(got.size == 1 && got[0].text == "", "an empty one is one")
    new(); hear("ZCZC HE01\n" + "SEAS 4 TO 6 METRES NEAR THE COAST OF VANCOUVER ISLAND\n".repeat(400) + "NNNN\n"); check(got.size > 1 && got.all { it.code == "HE01" && it.text.length <= NavtexMaker.MOST }, "one that never ends is cut: ${got.map { it.text.length }}")
    // the app goes in the middle, and gets the pieces again
    new(); val p = pieces("ZCZC HA41\nFIRST\nNNNN\n\nZCZC HA42\n$warn\nNNNN\n"); p.take(9).forEach(mk::piece); val from = mk.resume()!!
    val at = p.indexOfFirst { it.nr == from.second }; check(from.first == "a1" && p[at].text == "ZCZC HA42~", "where to go on from: the message that's coming in: ${p[at].text}")
    val again = ArrayList<NavMsg>(); NavtexMaker { again.add(it) }.let { m -> p.drop(at).forEach(m::piece); check(m.resume() == ("a1" to p.last().nr + 1), "then from the end: ${m.resume()}") }
    p.drop(9).forEach(mk::piece); p.forEach(mk::piece); check(got.size == 2 && again == listOf(got[1]), "the same message, with the same name; pieces that come twice count once: ${got.map { it.code }}")
    new(); pieces("ZCZC HA42\nABC", off = false).forEach(mk::piece); nr += 5; hear("ZCZC HA43\nDEF\nNNNN\n"); check(got.map { it.code } == listOf("HA42", "HA43"), "pieces missing in between: no guessing")

    // --- heard again
    val rnd = Random(3)
    /** As it comes in when it's weak: characters wrong (said to be doubtful), lost, one too many or too few. */
    fun weak(t: String, share: Double, slips: Int = 0): Pair<String, String> {
        val a = StringBuilder(); val s = StringBuilder()
        for (c in t) if (c == '\n' || rnd.nextDouble() > share) { a.append(c); s.append("789"[rnd.nextInt(3)]) } else { a.append(('A'..'Z').random(rnd)); s.append("0012"[rnd.nextInt(4)]) }
        repeat(slips) { val i = rnd.nextInt(20, a.length - 5); if (rnd.nextBoolean()) { a.deleteAt(i); s.deleteAt(i) } else { a.insert(i, 'X'); s.insert(i, '0') } }
        return "$a" to "$s"
    }
    fun msg(t: String, s: String = "9".repeat(t.length), code: String = "HA42", hz: Long = 518_000, id: String = "x") = NavMsg(id, hz, code.getOrNull(0), code.getOrNull(1), code.drop(2).toIntOrNull(), T, T, t, s, noStart = code.isEmpty())
    var before = 0.0; var after = 0.0; var wrong = 0; var no = 0
    repeat(40) { k ->
        val (a, x) = weak(warn, 0.15, k % 3); val (b, y) = weak(warn, 0.15, k % 2)
        val j = NavtexText.join(msg(a, x), msg(b, y, id = "y"))
        if (j == null) no++ else { before += msg(a, x).lost; after += j.lost; if (j.text.length == warn.length) wrong += warn.indices.count { warn[it] != j.text[it] && j.sure[it] > '3' }; check(j.id == "x" && j.copies == 2 && j.text.length == j.sure.length, "joined: the first one's name") }
    }
    check(no == 0 && after < before / 4 && wrong <= 12, "two weak ones make a better one: $no not joined, lost %.1f %% -> %.1f %%, $wrong wrong".format(before / 40, after / 40))
    val cut = warn.length / 2
    NavtexText.join(msg(warn.take(cut)).copy(noEnd = true), msg(warn.drop(cut - 60), code = "").copy(noEnd = false)).let { check(it?.text == warn && !it.noEnd && !it.noStart && it.code == "HA42", "the first half and the second make a whole: ${it?.text?.length} of ${warn.length}") }
    for (gap in listOf(20, 60, 140)) for (lost in listOf(12, 60, 110).filter { it <= gap }) {
        val part = warn.take(90) + "*".repeat(gap) + warn.drop(90 + lost); val q = "9".repeat(90) + "0".repeat(gap) + "9".repeat(warn.length - 90 - lost)
        for ((a, b) in listOf(msg(warn) to msg(part, q), msg(part, q) to msg(warn))) check(NavtexText.join(a, b)?.text == warn, "$lost characters away, said to be $gap: ${NavtexText.join(a, b)?.text}")
    }
    run {                                                                      // back in the middle of a number: its shift is lost
        val at = warn.indices.last { warn[it] in '0'..'9' }
        val part = StringBuilder(warn).also { it[at] = "PQWERTYUIO"[warn[at] - '0'] }.toString()
        check(part != warn, "a figure to change")
        val three = NavtexText.join(NavtexText.join(msg(warn), msg(warn))!!, msg(warn))!!
        for ((a, b) in listOf(msg(warn) to msg(part), msg(part) to msg(warn), three to msg(part))) check(NavtexText.join(a, b)?.shown() == msg(warn).shown(), "a letter for a figure: ${NavtexText.join(a, b)?.shown()}")
    }
    // the shift back to letters lost behind a figure: the letter is the one that was heard
    val pos = "NAVAREA XVI WARNING\nLIGHT UNLIT AT 49-12.5N 123-45.2W UNTIL FURTHER NOTICE\nSHIPS KEEP CLEAR"
    val worse = pos.replace("12.5N", "12.5,").replace("45.2W UNTIL", "45.22 UNTIL")
    for ((a, b) in listOf(msg(pos) to msg(worse), msg(worse) to msg(pos))) check(NavtexText.join(a, b)?.text == pos, "a figure for a letter: ${NavtexText.join(a, b)?.text}")
    val first = msg(warn).copy(id = "first")
    check(NavtexText.again(List(30) { msg("TEXT NUMBER $it WITH NOTHING IN COMMON WITH ANY OTHER", code = "", id = "f$it") } + first, msg(warn))?.first?.id == "first", "behind thirty fragments")
    check(NavtexText.join(msg(warn), msg(warn, code = "HA43")) == null, "another number is another message")
    check(NavtexText.join(msg(warn), msg(warn, hz = 490_000)) == null, "another frequency: another station")
    check(NavtexText.join(msg(warn), msg("240110 UTC DEC 26\nGALE WARNING HECATE STRAIT\nSOUTHEAST WINDS 40 KNOTS THIS EVENING\nSEAS BUILDING TO 6 METRES BY MIDNIGHT")) == null, "the same number for other text, a hundred messages later")
    check(NavtexText.join(msg(warn), msg("TEXT WITH NOTHING IN COMMON, FORTY LETTERS AND MORE OF THEM", code = "")) == null, "no header, other text")
    check(NavtexText.join(msg(warn), msg(warn, code = "?A42".replace('?', 'D'))) == null && NavtexText.join(msg(warn).copy(station = null), msg(warn))?.code == "HA42", "a header half read gets the rest")
    // which of the kept ones it is: as they come out of the text
    run {
        val kept = ArrayList<NavMsg>()
        fun keep(m: NavMsg) { val (o, both) = NavtexText.again(kept, m) ?: (null to m); kept.remove(o); kept.add(0, both) }
        val k = NavtexMaker(::keep)
        fun all(t: String, hz: Long = 518_000) { now += 14_400_000; pieces(t, hz = hz).forEach(k::piece); k.tick(now + 30_000) }
        val other = "231200 UTC DEC 26\nGALE WARNING HECATE STRAIT AND DIXON ENTRANCE\nSOUTHEAST 40 KNOTS"
        all("\nZCZC HA4*\n$warn\nNNNN\n"); all("\nZCZC HB07\n$other\nNNNN\n"); check(kept.map { it.code } == listOf("HB07", "HA??"), "two kept: ${kept.map { it.code }}")
        all("\nZCZC HA42\n$warn\nNNNN\n"); check(kept.map { it.code to it.copies } == listOf("HA42" to 2, "HB07" to 1), "a header half read, then whole: one message: ${kept.map { it.code to it.copies }}")
        all("\nZCZC *A42\n$warn\nNNNN\n"); all("\n$warn\nNNNN\n"); check(kept.map { it.code to it.copies } == listOf("HA42" to 4, "HB07" to 1), "...the other way round, and with no header: ${kept.map { it.code to it.copies }}")
        all("\nZCZC HA43\n$warn\nNNNN\n"); all("\nZCZC HA42\n$warn\nNNNN\n", 490_000); check(kept.size == 4, "another number, another frequency: new ones: ${kept.map { it.code }}")
        now += 4 * 86_400_000L; all("\nZCZC HA42\n$warn\nNNNN\n"); check(kept.size == 5, "after four days: a new one")
    }
    check(NavtexText.join(msg(""), msg("", id = "z"))?.copies == 2 && NavtexText.join(msg("", code = ""), msg("", code = "")) == null, "empty ones")
    System.nanoTime().let { t0 -> val l = warn.repeat(30).take(12_000); NavtexText.join(msg(l), msg(l.drop(200))); check((System.nanoTime() - t0) / 1e6 < 1500, "the longest: ${(System.nanoTime() - t0) / 1_000_000} ms") }

    // --- what's in it
    NavtexText.summary(msg(warn)).let { check(it.station == "PRINCE RUPERT COAST GUARD RADIO" && it.dated == "231410 UTC DEC 26" && it.title == "NAVWARN P1234/26" && it.more.startsWith("STRAIT OF"), "in the list: ${it.station}, ${it.title}, ${it.more}") }
    check(NavtexText.summary(msg("***\n.\n")).title == "" && NavtexText.summary(msg("")).station == "", "nothing to show")
    fun pos(t: String) = NavtexText.places(t).joinToString(" ") { "%.3f,%.3f".format(java.util.Locale.US, it.lat, it.lon) }
    for ((t, w) in listOf("49-12.5N 123-45.2W" to "49.208,-123.753", "40 25 31N - 18 15 30E" to "40.425,18.258", "4912.5N 12345.2W" to "49.208,-123.753", "IN 55N 130W AND" to "55.000,-130.000", "41 05.00K - 029 10.00D" to "41.083,29.167",
        "49-12.5N\n123-45.2W" to "49.208,-123.753", "33 40S 018 20E" to "-33.667,18.333", "49-75N 123-45W" to "", "95-10N 100-10W" to "", "231410 UTC" to "", "WIND 25 KNOTS" to "", "48-55.5N AND 125-32.3W" to "48.925,-125.538", "01-20N 103-58E" to "1.333,103.967",
        "49 12,5N 123 45,2W" to "49.208,-123.753", "49-12.5N 123-45.2W, 49-10.1N 123-40.0W" to "49.208,-123.753 49.168,-123.667", "4530N 01530E" to "45.500,15.500", "60-10.123N 005-01.5E" to "60.169,5.025")) check(pos(t) == w, "position $t: ${pos(t)}")
    fun mended(t: String) = NavtexText.read(msg(t)).text
    for ((t, w) in listOf("49-12.5N QWEARTMWW" to "49-12.5N 123-45.2W", "RO 12.5N 123 RTMW W" to "49 12.5N 123 45.2 W", "WE INFORM YOU THAT 49-12.5N 123-45.2W" to "WE INFORM YOU THAT 49-12.5N 123-45.2W", "TO WHOM IT MAY CONCERN" to "TO WHOM IT MAY CONCERN",
        "NEAR 49-12.5N 123-45.2W ON" to "NEAR 49-12.5N 123-45.2W ON")) check(mended(t) == w, "figures put back: $t -> ${mended(t)}")
    NavtexText.read(msg("AT 49-12.5N QWEARTMWW *X", "9".repeat(8) + "2" + "9".repeat(15))).let { r -> val L = NavtexText.Look.entries; check(r.look == listOf(0, 0, 0, 3, 3, 3, 3, 3, 1, 3, 3, 0, 4, 4, 4, 4, 4, 4, 4, 4, 3, 0, 2, 0).map { L[it] } && r.places.size == 1, "how each character looks: ${r.look}") }

    // --- stations
    val s = NavtexText.stations
    check(s.size > 330 && s.all { it.area in 1..21 && abs(it.lat) <= 90 && abs(it.lon) <= 180 && it.starts.all { m -> m in 0..1439 } }, "the list: ${s.size}")
    val van = 49.25 to -123.1
    check(NavtexText.area(van) == 12 && NavtexText.area(51.5 to 0.0) == 1 && NavtexText.area(null) == 0, "NAVAREAs: ${NavtexText.area(van)}")
    val h = s.single { it.hz == 518_000L && it.name == "Amphitrite Point" }; val d = s.single { it.name == "Digby Island" }
    check(h.letter == 'H' && h.starts == listOf(70, 310, 550, 790, 1030, 1270) && d.letter == 'D' && d.starts.first() == 30, "H at 0110, D at 0030: ${h.starts} ${d.starts}")
    check(h.wait(70) == 0 && h.wait(79) == 0 && h.wait(80) == 230 && h.next(80) == 310 && h.wait(1300) == 210 && h.next(1300) == 70, "its turn: ${h.wait(1300)}")
    for (x in s) if (x.letter != ' ' && x.starts.size == 6) check(x.starts.all { Math.floorMod(it - (x.letter - 'A') * 10, 240) == 0 } || x.name.startsWith("Chebogue"), "the letter's turn: ${x.name} ${x.letter} ${x.starts}")
    check(NavtexText.station(msg("231410 UTC DEC 26\nGALE", code = "HE12"), van)?.let { it.first == h && !it.second } == true, "H on 518 in western Canada: Amphitrite Point")
    check(NavtexText.station(msg("132320 UTC JAN 12\nMONDOLFO RADIO\nCOASTAL WARNING", code = "UA69"), van)?.let { it.first.name == "Mondolfo" && it.second } == true, "by its name, wherever you are")
    check(NavtexText.station(msg("GALE", code = "UA69"), null) == null && NavtexText.station(msg("GALE", code = "HA01", hz = 7_000_000), van) == null, "not to be told")
    check(NavtexText.khz(4_209_500) == "4209.5" && NavtexText.khz(518_000) == "518" && NavtexText.khz(8_416_750) == "8416.75" && NavtexText.channel(518_012) == 518_000L && NavtexText.channel(700_000) == 700_000L, "frequencies")

    // --- kept, given away
    for (m in listOf(msg(warn, "2".repeat(warn.length)).copy(copies = 3, noEnd = true, last = T + 5, new = false), msg("", code = ""), msg("A\nB\n\nC", code = "").copy(kept = true), msg(warn).copy(number = null, station = null))) check(NavtexText.load("x", NavtexText.save(m)) == m, "kept and read again: ${NavtexText.load("x", NavtexText.save(m))}")
    check(listOf("", "x", "NAVTEX 1\n", "NAVTEX 1\n518000\nHA42\n1 2 1\n.\n999\nAB", NavtexText.save(msg(warn)).take(200)).all { NavtexText.load("x", it) == null }, "damaged files")
    NavtexText.share(msg(warn).copy(noEnd = true), h) { "23 Dec 14:10 UTC" }.let { check(it.startsWith("NAVTEX HA42 · Navigational warning\nAmphitrite Point, Canada · 518 kHz · heard 23 Dec 14:10 UTC\nThe end is missing\n\n231410") , it.take(200)) }

    // --- the search
    val list = listOf(490_000L, 518_000L, 4_209_500L)
    var sc = NavtexScan(list, 517_000, false)
    var ms = T; var went = T
    check(sc.begin(ms) == 518_000L, "from the nearest")
    /** So many seconds after it went to this one. */
    fun go(secs: Double, there: Boolean, near: Int, hz: Long = sc.hz, heard: Double = secs): Long? { ms = went + (secs * 1000).toLong(); return sc.step(ms, hz, heard, there, near).also { if (it != null) went = ms } }
    check(go(1.0, false, 0) == null && go(3.6, false, 20) == 4_209_500L, "nothing there: the next after a few seconds")
    check(go(5.0, false, 80) == null && go(8.1, false, 80) == 490_000L, "something like it: a little longer")
    check(go(5.0, true, 100) == null && go(26.0, true, 100) == 518_000L, "a rhythm and no text: a marker, on")
    sc.characters(20); check(go(9.0, true, 100) == null && sc.found, "a station: stay"); check(go(300.0, true, 100) == null, "...to its end")
    check(go(301.0, false, 0) == null, "it may only have faded"); check(go(317.0, false, 0) == 4_209_500L && !sc.found, "gone: on")
    check(go(1.0, true, 100, 518_000, 50.0) == null && go(6.0, true, 100, 518_000, 50.0) == 490_000L, "one the radio doesn't go to is left out")
    sc = NavtexScan(list, 0, true); sc.begin(ms); went = ms; sc.characters(12); check(go(5.0, true, 100) == null && sc.over && go(50.0, false, 0) == null, "or stay there for good")
    sc = NavtexScan(list, 518_000, false); sc.begin(ms); went = ms; check(go(0.5, true, 100, heard = 400.0) == null, "started while on a station: it's given time too")
    println(if (bad == 0) "all $all checks passed" else "$bad of $all failed")
    if (bad > 0) throw AssertionError("$bad failed")
}
