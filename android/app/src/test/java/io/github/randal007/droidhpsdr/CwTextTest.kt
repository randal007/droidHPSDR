// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/** The CW reader's stations, callsigns and words (CwText.kt): cd android; ./gradlew cwTest */
fun main() {
    var bad = 0
    var all = 0
    fun check(ok: Boolean, what: String) { all++; if (!ok) { bad++; println("FAIL $what") } }
    val asked = ArrayList<String>()
    val T = 1_798_000_000_000L
    val st = CwStore { asked.add(it) }
    val new = StringBuilder()
    st.onText = { _, l, from -> new.append(l.text.substring(from)) }
    fun say(l: String, at: Long = T) = st.line(l.split('\t'), at)
    fun t(run: String, nr: Int, id: Int, text: String, at: Long = T, sure: String = "1".repeat(text.length)) = "t\t$run\t$nr\t$id\t$at\t7030700\t$text\t$sure"

    st.begin(T)
    check(asked == listOf("all"), "asks for all of it: $asked")
    say(t("a", 1, 1, "CQ DE ")); say(t("a", 0, 1, "CQ ")); check(st.stations.isEmpty(), "waits until everything has come")
    say("n\ta\t2"); check(st.stations.single().lines.single().text.toString() == "CQ CQ DE ", "in order: ${st.stations.map { it.lines.map { l -> "${l.text}" } }}")
    say("s\t0\t0\t3\t7030000\t0\t0\t1,1,0,700.4,22,9,1"); say("l\t1\tK1ABC \t111110")
    val a = st.stations.single()
    check(a.end(30).first == "CQ CQ DE K1ABC ", "its end: '${a.end(30)}'")
    check(a.live && a.main && a.wpm == 22 && a.hz == 7030700L && a.tail == "K1ABC ", "the state and the tail: ${a.hz} ${a.tail}")
    say(t("a", 2, 1, "K1ABC ")); check(a.tail == "" && a.call == "K1ABC", "what settles leaves the tail; who it is: ${a.call}")
    check(a.end(9).first == "DE K1ABC ", "its end: '${a.end(9)}'")
    say(t("a", 2, 1, "K1ABC ")); check(a.size == 15, "nothing twice")
    // a piece got lost on the link
    asked.clear(); say(t("a", 5, 1, "K")); check(asked == listOf("all\ta\t3") && a.size == 15, "a gap: asked again $asked"); check(a.tail == "", "...")
    say(t("a", 3, 1, "K1ABC ")); say(t("a", 4, 1, "K1ABC ")); say(t("a", 5, 1, "K")); say("n\ta\t6"); check(a.lines.last().text.toString() == "CQ CQ DE K1ABC K1ABC K1ABC K", "...and mended: ${a.lines.last().text}")
    check("$new" == "CQ CQ DE K1ABC K1ABC K1ABC K", "for the file, once: $new")
    // a pause: a new line. Another program (the server started again, or the phone's own) counts anew
    say(t("a", 6, 1, "73 ", T + 60_000), T + 60_000); check(a.lines.size == 2, "after a pause a new line")
    asked.clear(); st.begin(T + 70_000); say(t("b", 0, 1, "TEST W1XYZ W1XYZ ", T + 70_000), T + 70_000); say("n\tb\t1", T + 70_000)
    check(st.stations.size == 2 && st.stations[1].call == "W1XYZ" && a.size == 31, "another run's station 1 is another one: ${st.stations.map { it.key }}")
    say("s\t0\t0\t3\t7030000\t700\t1\t1,1,1,650,0,-3,4", T + 70_000); check(st.stations[1].hz == 7030050L && !a.live, "CWL: ${st.stations[1].hz}")
    st.tick(T + 80_000); check(st.now == null && st.stations.none { it.live }, "the link is gone")
    say("s\t1\t1\t0\t0\t0\t0\t", T + 80_000); check(st.now!!.muted && st.now!!.sending, "muted, sending")
    say("s"); say("t\tx"); say("l"); say("t\tb\t1\tq"); say("s\t0\t0\t0\t0\t0\t0\t,,;x;9,1"); say("n"); say("zz\t1"); check(true, "nonsense")
    st.clear(); check(st.stations.all { it.lines.isEmpty() }, "cleared")

    fun who(vararg t: String) = CwText.sender(t.map { CwLine(0, 0, 0, StringBuilder("$it "), StringBuilder("1".repeat(it.length + 1))) })
    check(who("CQ CQ DE K1ABC K1ABC K") == "K1ABC", "CQ"); check(who("K1ABC DE VE7XYZ = GM ES TNX") == "VE7XYZ", "DE")
    check(who("K1ABC DE VE7XYZ n", "VE7XYZ DE K1ABC = R R") == "K1ABC", "the last one"); check(who("TU 5NN 73 UR5NN 5NN TEST") == null, "none: ${who("TU 5NN 73 UR5NN 5NN TEST")}")
    check(who("CQ TEST W1XYZ") == "W1XYZ", "contest"); check(who("DEVE7XYZ K") == "VE7XYZ", "without the space"); check(who("RIG IC7300 PWR 100W") == null, "a rig: ${who("RIG IC7300 PWR 100W")}")
    check(who("CQ TEST W1XYZ W1XYZ TEST VE3XYZ 5NN 04 TU W1XYZ TEST") == "W1XYZ", "contest, with a caller"); check(who("CQ DE G4XYZ G4XYZ G4XY Z + K") == "G4XYZ", "a gap in it"); check(who("W1XYZ TEST W1XYZ TEST VE3XYZ") == "W1XYZ", "the one sent more")
    check(CwText.sender(listOf(CwLine(0, 0, 0, StringBuilder("CQ DE G4XY"), StringBuilder("1111111111")))) == null, "half a call so far")
    check(CwText.whole("G4XY", listOf(CwLine(0, 0, 0, StringBuilder("G4XYZ G4XY Z G4XYZ"), StringBuilder()))) == "G4XYZ", "tapped, a gap in it")
    check(who("DL/K1ABC/P DE 9A3XX/QRP") == "9A3XX/QRP", "strokes")
    for (c in listOf("K1ABC", "VE7XYZ", "9A3XX", "S55NF", "2E0ABC", "OY1CT", "3X1VT", "IK2J/QRP", "K1M", "YL2025X")) check(CwText.callIn(c) == c, "a call: $c")
    for (c in listOf("5NN", "R5NN", "73", "TEST", "UR5NN", "599", "RST", "QRP", "W100W", "IS", "S9", "2024", "FT8", "EA40M")) check(CwText.callIn(c) == null, "no call: $c")
    check(CwText.shown("K1ABC n = k") == "K1ABC <KN> = <SK>", "prosigns")
    for ((w, x) in listOf("QTH" to "place", "QRL?" to "busy?", "HW?" to "copy", "579" to "strength 7", "5NN" to "599", "<SK>" to "end", "ES" to "and", "73" to "best", "=" to "break", "TTN" to "009", "1A" to "11", "TNX." to "thanks")) check(CwText.explain(w)?.contains(x) == true, "$w: ${CwText.explain(w)}")
    for (w in listOf("K1ABC", "HELLO", "NET", "TEN", "TO", "", "?", "NOT", "2024")) check(CwText.explain(w) == null, "nothing to say about $w: ${CwText.explain(w)}")
    // the app was restarted: the server says all of it again; on the screen, but not into the file a second time
    val again = CwStore { }; val file = StringBuilder(); again.onText = { _, l, from -> file.append(l.text.substring(from)) }
    again.place("z:9,b:2"); check(again.place() == "z:9,b:2", "the place isn't lost before anything came: ${again.place()}")
    again.begin(T); for ((i, w) in listOf("CQ ", "DE ", "K1ABC ").withIndex()) again.line(t("b", i, 1, w).split('\t'), T); again.line("n\tb\t3".split('\t'), T)
    check(again.stations.single().size == 12 && file.toString() == "K1ABC ", "only what's new goes into the file: '$file'"); check(again.place() == "z:9,b:3", "how far: ${again.place()}")
    check(again.place(mapOf("b" to 1L)) == "z:9,b:1", "not past what isn't in the file yet: ${again.place(mapOf("b" to 1L))}")
    val many = CwStore { }; many.place("s:5,p1:1,p2:1,p3:1,p4:1,p5:1,p6:1"); many.begin(T); many.line("n\tp7\t1".split('\t'), T); many.line("n\ts\t6".split('\t'), T)
    check(many.place() == "p2:1,p3:1,p4:1,p5:1,p6:1,p7:1,s:6", "the one in use is never the one forgotten: ${many.place()}")
    println("CW reader's words: ${all - bad}/$all")
    if (bad > 0) kotlin.system.exitProcess(1)
}
