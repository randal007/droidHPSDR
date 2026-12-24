// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/** JTTY's words, Next, numbers and logging (JttyText.kt): cd android; ./gradlew jttyTest */
fun main() {
    var bad = 0
    var all = 0
    fun check(ok: Boolean, what: String) { all++; if (!ok) { bad++; println("FAIL $what") } }
    var t = 1000L
    var id = 0
    val log = ArrayList<JttyQso.Entry>()
    val lost = ArrayList<String>()
    fun new(nr: Int = 7) = JttyQso { t }.apply { me = "VE7XYZ"; setSerial(nr); onLog = { log.add(it) }; onLost = { lost.add(it) }; log.clear(); lost.clear() }
    fun JttyQso.hear(text: String, hz: Int = 1500, done: Boolean = true, gap: Boolean = false) { t += 3; heard(JttyRow("r${id++}", t, hz, 5, text, done, gap)) }
    /** Sends a key, or what Next says, all the way; what went out. */
    fun JttyQso.send(k: Int = next(), end: Char = 'd'): String { val p = plan(k); if (p.text.isEmpty()) return "!" + p.no; val tag = "t${id++}"; sending(tag, p); state(tag, 'a', 1, 2, p.text); t += 4; state(tag, end, 2, 2, p.text); return p.text }

    // who says what
    fun said(x: String) = JttyText.said(x).let { "${it.from}>${it.to}${if (it.cq) " cq" else ""} ${it.exch}".trim() }
    for ((x, want) in listOf("CQ K1ABC CQ" to "K1ABC> cq", "TU K1ABC CQ" to "K1ABC> cq", "W9XYZ TU CQ K1ABC CQ" to "K1ABC>W9XYZ cq", "W9XYZ 599 012" to ">W9XYZ 012", "TU NOW W9XYZ 599 013" to ">W9XYZ 013", "W9XYZ AGN?" to ">W9XYZ",
        "W9XYZ" to "W9XYZ>", "599 012" to "> 012", "W9XYZ DE K1ABC 599 MA" to "K1ABC>W9XYZ MA", "CQ CQ DE K1ABC K1ABC" to "K1ABC> cq", "HELLO WORLD" to ">", "" to ">",
        "W9XYZ TU CQ K1ABC/P CQ" to "K1ABC/P>W9XYZ cq", "CQ K1ABC/P CQ" to "K1ABC/P> cq", "W9XYZ TU CQ" to ">W9XYZ cq", "W9XYZ TU CQ ... CQ" to ">W9XYZ cq", "K1ABC/P 599 012" to ">K1ABC/P 012", "K1ABC 599 ..." to ">K1ABC")) check(said(x) == want, "\"$x\": ${said(x)}")
    check(listOf("K1ABC", "VE7XYZ", "2E0AB", "9A1A", "W1A").all(JttyText::standard) && listOf("Q1ABC", "K1ABC/P", "3DA0AB", "II1000AB", "599", "001", "K1", "K1ABCD", "11A", "").none(JttyText::standard), "plain calls")
    check(JttyText.expand("%h de %M nr %E %x 5%", "VE7XYZ", "K1ABC", 7) == "K1ABC de VE7XYZ nr 599 007 %x 5%", JttyText.expand("%h de %M nr %E %x 5%", "VE7XYZ", "K1ABC", 7))

    // calling CQ
    var q = new()
    check(q.next() == 1 && q.send() == "CQ VE7XYZ CQ", "nobody: CQ")
    q.hear("CQ W1AW CQ", 1560); check(q.call == "", "another one's CQ close by isn't an answer: ${q.call}")
    q.hear("W9XYZ 599 012", 1420); check(q.call == "", "nor a number given to somebody else")
    q.hear("K1ABC", 1505, done = false); check(q.call == "", "not before it's whole")
    q.hear("K1ABC", 1505); check(q.call == "K1ABC", "one who answers is picked: ${q.call}")
    check(q.next() == 2 && q.send() == "K1ABC 599 007", "then the exchange"); check(q.next() == 7, "nothing back: AGN?")
    q.hear("AGN?", 1505); check(q.next() == 2 && q.send() == "K1ABC 599 007" && q.next() == 7, "it asks again: the same number")
    q.hear("599 034", 1505); check(q.contact("K1ABC")?.got == "034" && q.next() == 3, "its number: ${q.contact("K1ABC")?.got}")
    q.hear("W2XX", 1510); check(q.call == "K1ABC", "the one picked stays")
    check(q.send() == "K1ABC TU CQ VE7XYZ CQ" && log.map { listOf(it.call, it.nr, it.got) } == listOf(listOf("K1ABC", 7, "034")) && q.serial == 8 && q.call == "" && q.next() == 1, "TU logs it, the next number, CQ: $log ${q.serial}")
    q.hear("599 034"); check(q.call == "K1ABC" && q.next() == 3 && q.send() == "K1ABC TU CQ VE7XYZ CQ" && log.size == 1 && q.serial == 8 && q.call == "", "its number once more: TU again, not logged twice: ${q.next()} $log ${q.serial}")
    q.hear("K1ABC"); check(q.call == "", "one that's logged isn't picked by itself: ${q.call}"); q.pick(q.rows.last()); q.send(); q.hear("599 035"); check(q.contact("K1ABC")?.sent == 8, "the same one again is a new contact")

    q = new(); q.hear("CQ W1AW CQ", 1420); q.hear("K1ABC", 1424); check(q.call == "", "he answers another one's CQ, you haven't called: ${q.call}")
    q.send(1); q.hear("K1ABC", 1424); check(q.call == "", "nor when you have, on that one's frequency: ${q.call}"); q.hear("W2XX", 1560); check(q.call == "W2XX", "near yours he is: ${q.call}")

    // the TU doesn't go out
    q = new(); q.send(1); q.hear("K1ABC"); q.send(); q.hear("599 034")
    q.send(3, 'x'); check(log.isEmpty() && lost == listOf("K1ABC") && q.serial == 7 && q.call == "K1ABC" && q.next() == 3, "stopped: not logged, all as it was: ${q.serial} ${q.call} ${q.next()}")
    q.send(); check(log.size == 1 && q.serial == 8, "once more: logged")
    q = new(); q.send(1); q.hear("K1ABC"); q.send(2, 'n'); check(q.next() == 2 && q.last == "", "the exchange not sent: it's still to come")
    q = new(); q.send(1); q.hear("K1ABC"); q.plan(2).let { q.sending("z", it) }; q.lost(); check(q.next() == 2 && q.rows.last().let { it.done && it.state == 'n' }, "the core gone: the same")

    // TU NOW: the next one at once
    q = new(); q.send(1); q.hear("K1ABC"); q.send(); q.hear("599 034"); q.hear("W2XX", 1530); q.pick(q.rows.last()); check(q.call == "W2XX", "the other caller")
    check(q.send(6) == "TU NOW W2XX 599 008" && log.map { it.call } == listOf("K1ABC") && q.serial == 8 && q.call == "W2XX" && q.contact("W2XX")?.sent == 8, "TU NOW: the one before is logged, this one has the next number: $log ${q.serial}")
    q.hear("599 050", 1530); check(q.send() == "W2XX TU CQ VE7XYZ CQ" && log.last().let { it.call == "W2XX" && it.nr == 8 && it.got == "050" } && q.serial == 9, "and then it is: ${log.last()}")

    // answering a CQ
    q = new(); q.hear("W9XYZ TU CQ K1ABC CQ", 1350); check(q.call == "", "not picked by itself"); q.pick(q.rows.last()); check(q.call == "K1ABC", "whose CQ that is, not who was thanked: ${q.call}")
    check(q.next() == 4 && q.send() == "VE7XYZ" && q.hz == 1350, "your call, on its frequency: ${q.hz}"); check(q.next() == 4, "no answer: again")
    q.hear("W2XX 599 011", 1351); check(q.contact("K1ABC")?.got == "", "a number for somebody else isn't yours")
    q.hear("VE7XYZ 599 012", 1351); check(q.contact("K1ABC")?.got == "012" && q.next() == 8, "its number: ${q.contact("K1ABC")?.got} ${q.next()}")
    check(q.send() == "599 007" && log.map { listOf(it.call, it.nr, it.got) } == listOf(listOf("K1ABC", 7, "012")) && q.serial == 8 && q.call == "", "yours logs it: $log")
    q.hear("VE7XYZ AGN?", 1351); check(q.call == "K1ABC" && q.next() == 8 && q.send() == "599 007" && log.size == 1 && q.serial == 8 && q.call == "", "asked again after that: the same number, not logged twice: ${q.call} ${q.next()} $log ${q.serial}")
    q.hear("VE7XYZ 599 012", 1351); check(q.call == "K1ABC" && q.next() == 8 && q.send() == "599 007" && log.size == 1 && q.serial == 8, "its number again: it hasn't got yours: ${q.next()} $log")
    q.hear("VE7XYZ TU CQ K1ABC CQ", 1351); check(q.call == "" && q.next() == 1, "...which picks nobody: ${q.call}"); check(q.rows.last().let { q.stationOf(it) } == "K1ABC" && q.toMe(q.rows.last()), "its TU")

    // cut off, whole, a stroke
    q = new(); q.send(1); q.hear("W9XYZ", gap = true); check(q.call == "", "the start of something isn't an answer: ${q.call}")
    q.heard(JttyRow("g", t, 1500, 5, "W2XX", done = false)); q.deaf(); q.heard(JttyRow("g", t, 1500, 5, "W2XX", done = true)); check(q.rows.last().gap && q.call == "", "cut off by our over: never whole again")
    q = new(); q.hear("CQ W1AW CQ", 1300); q.hear("CQ ... CQ", 1300, gap = true); check(q.stationOf(q.rows.last()) == "", "a CQ whose call is lost isn't the last one's there"); q.hear("CQ K1ABC/P CQ", 1300); check(q.stationOf(q.rows.last()) == "K1ABC/P", "a stroke")

    // the dial
    q = new(); q.at(14_090_000); q.hear("CQ K1ABC CQ", 2000); q.hear("CQ W1AW CQ", 900); q.pick(q.rows[0]); q.send(); q.hear("VE7XYZ 599 012", 2000); q.at(14_091_000)
    check(q.rows.map { it.hz } == listOf(1000, 1000, 1000) && q.hz == 1000 && q.plan(q.next()).let { it.key == 8 && it.hz == 1000 }, "+1k: they're 1000 Hz lower, and so is your answer: ${q.rows.map { it.hz }} ${q.hz}")
    q.send(); check(log.single().hz == 14_092_000L, "...the log has where it was: $log")
    q.hz = 1500; q.pick(q.rows[0]); q.at(14_093_000); check(q.rows.isEmpty() && q.call == "" && q.hz == 1500, "out of the sound: gone, and your own stays: ${q.rows.size} ${q.hz}")
    q.hear("K1ABC"); q.at(14_093_000); check(q.rows.size == 1, "opened again there: still here"); q.at(7_078_000); check(q.rows.isEmpty() && q.contact("K1ABC") == null, "...on another band: empty")
    q = new(); q.at(14_090_000); q.send(1); q.hear("K1ABC"); q.send(); q.hear("599 034"); q.sending("m", q.plan(3)); q.at(7_078_000); q.state("m", 'x', 1, 2, ""); check(q.call == "" && q.serial == 7 && log.isEmpty(), "another band while the TU goes out: the number back, not the station: ${q.call} ${q.serial}")

    // logged, corrected
    q = new(); q.send(1); q.hear("K1ABC"); q.send(); q.hear("599 034"); q.send(); q.work("K1ABC"); q.setGot("35"); q.logNow()
    check(log.size == 2 && log[0].began == log[1].began && log[1].nr == 7 && log[1].got == "35" && q.serial == 8, "a number corrected: the same contact again, with yours: $log ${q.serial}")

    // whose is it
    q = new(); q.hear("CQ K1ABC CQ", 1300); q.hear("W9XYZ", 1303); q.hear("W9XYZ 599 044", 1300); check(q.stationOf(q.rows.last()) == "K1ABC", "said to W9XYZ, by the one who called CQ: ${q.stationOf(q.rows.last())}")
    q.hear("599 045", 1303); check(q.stationOf(q.rows.last()) == "W9XYZ", "a number alone: from the one who was spoken to: ${q.stationOf(q.rows.last())}")
    q.hear("599 046", 1700); check(q.stationOf(q.rows.last()) == "" && q.call == "", "nobody known there")
    q = new(); q.hear("VE7XYZ 599 099", 1700); q.hear("VE7XYZ DE W9XYZ 599 5", 1800); check(q.call == "W9XYZ" && q.contact("W9XYZ")?.got == "5", "called with a number at once: ${q.call}")

    // keys that can't
    q = new(); check(q.send(2).startsWith("!Pick") && q.send(8) == "599 007" && q.serial == 7, "no station: ${q.send(2)}"); q.work("k1abc/p"); check(q.send(2).startsWith("!K1ABC/P"), "a call with a stroke: ${q.send(2)}")
    q.me = "VE7XYZ/P"; check(q.send(1).startsWith("!VE7XYZ/P"), "your own with one")
    q = new(); q.work("K1ABC/P"); q.sending("f", JttyQso.Plan(0, "K1ABC/P", 7, 1500, "K1ABC/P 599 007")); q.state("f", 'd', 5, 5, ""); check(q.contact("K1ABC/P")?.sent == 7, "a number in typed text counts"); check(q.logNow() && log.single().call == "K1ABC/P" && q.serial == 8, "logged by hand: $log ${q.serial}")
    q = new(); check(!q.logNow(), "nobody to log"); q.setSerial(131071); q.send(1); q.hear("K1ABC"); q.send(); q.hear("599 1"); q.send(); check(q.serial == 1, "after the last number the first"); q.setSerial(0); check(q.serial == 1, "0 isn't one")
    q.moved(); check(q.rows.isEmpty() && q.contact("K1ABC") == null, "another band")
    q = new(); q.hear("CQ K1ABC", done = false); q.deaf(); check(q.rows.last().let { it.done && it.gap }, "cut by our own sending")
    repeat(400) { q.hear("CQ K1ABC CQ") }; check(q.rows.size == 300 && q.total == 401, "a long list: ${q.rows.size}")

    println("JTTY: ${all - bad} of $all passed")
    if (bad > 0) kotlin.system.exitProcess(1)
}
