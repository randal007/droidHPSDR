// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/** The keyboard modes' contact, macros and Next button (TextQso.kt), by OpenX6100's rules, and their log: cd android; ./gradlew textTest */
fun main() {
    var bad = 0
    var all = 0
    fun check(ok: Boolean, what: String) { all++; if (!ok) { bad++; println("FAIL $what") } }
    var t = 1000L
    fun new() = TextQso { t }.apply { me = "VE7XYZ" }

    var q = new()
    q.feed("CQ CQ CQ de K1ABC K1ABC pse k\n")
    check(q.dx == "K1ABC", "the call after DE: ${q.dx}")
    q.feed("W1AW DE K2XX K2XX\n"); check(q.dx == "K1ABC", "two others on the frequency don't take it over")
    q.feed("VE7XYZ de K1ABC ur rst 579 579 name is john john hr qth is new york city, loc fn30 hw?\n")
    check(q.name == "John" && q.qth == "New York", "name and place: ${q.name}, ${q.qth}")
    check(q.rstRcvd == "579", "the report, said twice: ${q.rstRcvd}")
    q.feed("my name jim qth boston "); check(q.name == "John" && q.qth == "New York", "the first ones stay")
    q = new(); q.feed("de VE7XYZ de VE7XYZ/P \n"); check(q.dx == "", "our own call isn't taken: ${q.dx}")
    q = new(); q.feed("de SP/K1ABC k\n"); check(q.dx == "SP/K1ABC", "a call with a stroke")
    q = new(); q.feed("ur name? op? qth? k\n"); check(q.name == "" && q.qth == "", "asking isn't telling")
    q = new(); q.feed("tnx fer qso gud op fer now\n"); check(q.name == "", "OP as talk")
    q = new(); q.feed("op jan k "); check(q.name == "Jan", "OP and a name"); q.feed("name is peter k "); check(q.name == "Peter", "NAME after OP counts more")
    q = new(); q.feed("QTH POZNAN POZNAN 599 "); check(q.qth == "Poznan", "said twice: ${q.qth}")
    q = new(); q.feed("QTH ZIELONA GORA\n"); check(q.qth == "Zielona Gora", "two words")
    q = new(); q.pickUp = false; q.feed("de K1ABC name john\n"); check(q.dx == "" && q.name == "", "pick-up off")
    q = new(); q.feed("sunny here in vancouver today\n"); check(q.words == listOf("Today", "Vancouver", "Sunny"), "words to pick from: ${q.words}")

    // after it's logged
    q = new(); q.setDx("K1ABC"); q.setName("John"); q.setLogged(); t += 60
    q.feed("73 de K1ABC sk\n"); check(q.logged && q.name == "John", "its own 73 right after isn't a new contact")
    t += 700; q.feed("cq de K1ABC k\n"); check(!q.logged && q.name == "" && q.began == t, "the same call later is")
    q.setLogged(); q.setDx("k1abc"); check(!q.logged, "typed: at once"); q.setLogged(); q.feed("cq de W9XYZ k\n"); check(q.dx == "W9XYZ", "logged: the next one is taken")

    q = new(); q.setDx("K1ABC"); q.feed("W1AW de K2XX ur 559 559 k\n"); check(q.rstRcvd == "599", "a report to somebody else"); q.setRcvd(4); q.feed("VE7XYZ ur 579 579 k\n"); check(q.rstRcvd == "549", "a report you set stays")
    // contest numbers
    q = new(); q.loadSerial(12); q.setDx("K1ABC")
    check(q.fill("<CALL> 599 <CNTR> <CNTR>", "", "", "") == ("K1ABC 599 012 012" to null), "number: ${q.fill("<CALL> 599 <CNTR> <CNTR>", "", "", "")}")
    q.sending("<CNTR>"); q.feed("VE7XYZ 599 034 034 K1ABC\n"); check(q.serialSent == 12 && q.serialRcvd == "034", "exchange: ${q.serialRcvd}")
    q.serialUsed(12); check(q.serialNext == 13 && "<CNTR>".let { q.fill(it, "", "", "").first } == "012", "the next one 13, this one keeps 12")
    q = new(); q.loadSerial(5); q.setDx("K1ABC"); q.feed("TEST K1ABC 599 14 CQ\n"); q.sending("<CNTR>"); check(q.serialRcvd == "", "a zone, not to us: ${q.serialRcvd}")
    q.feed("VE7XYZ TU 5NN 7\n"); check(q.serialRcvd == "7", "once, after our call: ${q.serialRcvd}"); q.feed("DE K9ZZZ 599 88 88\n"); check(q.serialRcvd == "88", "a double one replaces a single")
    q = new(); q.setDx("K1ABC"); q.feed("599 034 034 K1ABC\n"); q.sending("599 <CNTR>"); check(q.serialRcvd == "034", "theirs came first")
    q.setSerialRcvd("9"); q.feed("599 77 77 k\n"); check(q.serialRcvd == "9", "typed stays")
    q = new(); q.loadSerial(5); q.setDx("A1AA"); q.sending("<CNTR>"); q.setSerialNext(50); q.serialUsed(5); check(q.serialNext == 50, "set by hand stands")

    check(listOf("K1ABC", "VE7XYZ", "3DA0AB", "9A1A", "E71X", "SP/K1ABC", "K1ABC/QRP", "II1000AB").all(TextQso::looksCall) && listOf("TEE9FE", "599", "579K", "FN30", "14MHZ", "A", "1A").none(TextQso::looksCall), "what looks like a call")
    // macros
    q = new(); check(q.fill("<CALL> de <MYCALL>", "", "", "").second == "<CALL>", "nobody yet"); q.setDx("K1ABC"); q.setSent(7)
    check(q.fill("<CALL> de <MYCALL> <RST> <MYNAME> <MYQTH> <MYLOC> <X> <3", "Randy", "Here", "CN89") == ("K1ABC de VE7XYZ 579 Randy Here CN89 <X> <3" to null), "filled in: ${q.fill("<CALL> de <MYCALL> <RST> <MYNAME> <MYQTH> <MYLOC> <X> <3", "Randy", "Here", "CN89")}")
    val m = TextKind.PSK.macros
    val n = TextNext()
    fun next(dx: String) = n.pick(dx, m)?.name
    check(next("") == "CQ", "next: CQ"); n.sent("CQ", ""); check(next("K1ABC") == "Report", "answered: report"); n.sent("Report", "K1ABC"); check(next("K1ABC") == "73", "then 73"); n.sent("73", "K1ABC"); check(next("K1ABC") == "CQ", "then CQ")
    check(next("W9XYZ") == "Answer", "somebody else's CQ: answer"); n.sent("Answer", "W9XYZ"); check(next("W9XYZ") == "TNX", "then TNX"); n.sent("Info", "W9XYZ"); check(next("W9XYZ") == "TNX", "Info isn't a step"); n.sent("TNX", "W9XYZ"); check(next("W9XYZ") == "73", "then 73")
    check(TextKind.RTTY.macros.let { r -> n.pick("K1ABC", r.filter { it.name != "Answer" })?.name } == "Report", "no Answer macro: Report") ; check(n.isCq(TextMacro("CQ TEST", "x")) && n.isCq(TextMacro("Call", "cq cq de")) && !n.isCq(TextMacro("CQX", "TNX")), "what's a CQ")

    // the log
    val o = Qso("K1ABC", "", "599", "579", 1798050000, 1798050300, 14071500, 20, "OLIVIA", "VE7XYZ", "CN89", name = "John", qth = "Boston", sub = "OLIVIA 32/1000", stx = 12, srx = "034")
    check("<MODE:6>OLIVIA <SUBMODE:14>OLIVIA 32/1000 " in Adif.line(o) && "<STX:2>12 <SRX:3>034 " in Adif.line(o) && "<QTH:6>Boston " in Adif.line(o), "ADIF: ${Adif.line(o)}")
    val p = o.copy(mode = "PSK31", sub = "", stx = 0, srx = "")
    check("<MODE:3>PSK <SUBMODE:5>PSK31 " in Adif.line(p) && "STX" !in Adif.line(p), "ADIF: ${Adif.line(p)}")
    val r = o.copy(mode = "RTTY", sub = "")
    check(Adif.read(Adif.head() + Adif.line(o) + Adif.line(p) + Adif.line(r)) == listOf(o, p, r), "read back: ${Adif.read(Adif.head() + Adif.line(o) + Adif.line(p) + Adif.line(r))}")
    val x = Adif.read("<CALL:5>W9XYZ <QSO_DATE:8>20261201<TIME_ON:4>0102<MODE:3>SSB<BAND:3>40m<DXCC:3>291 <LOTW_QSL_RCVD:1>Y <MY_SIG:3>WCA<MY_SIG_INFO:3>abc<eor>").single()
    check(x.extra == "<DXCC:3>291 <LOTW_QSL_RCVD:1>Y <MY_SIG:3>WCA <MY_SIG_INFO:3>abc " && Adif.read(Adif.line(x)).single() == x, "another program's fields stay: ${x.extra}")
    check(Adif.typed("2026-12-23 18:05") == 1798049100L && Adif.typed(1798049100L) == "2026-12-23 18:05" && Adif.typed("yesterday") == null, "a typed time: ${Adif.typed("2026-12-23 18:05")}")
    check(Adif.find(listOf(o, p, r, x), "john bos", "", 0).size == 3 && Adif.find(listOf(o, p, r, x), "", "RTTY", 0) == listOf(r) && Adif.find(listOf(o, p, x), "w9", "", 40) == listOf(x) && Adif.find(listOf(x), "", "", 20).isEmpty(), "searching the log")
    println("text modes: ${all - bad} of $all")
    if (bad > 0) kotlin.system.exitProcess(1)
}
