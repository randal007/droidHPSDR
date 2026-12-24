// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import kotlin.math.abs
import kotlin.system.exitProcess

/** JS8's words on the PC: ./gradlew js8Test */
fun main() {
    var bad = 0
    var n = 0
    fun ck(name: String, got: Any?, want: Any?) { n++; if (got != want) { bad++; println("FAIL $name: $got, not $want") } }
    // what the core says
    val b = Js8Book()
    fun take(s: String) = b.take(s.split('\t'), 1_000_000)
    take("snap"); ck("a snapshot begins", b.snapping, true)
    take("m\t5\t999000\t-12\t0.3\t1510\t65\t0\tW1ABC\tVE7XYZ\tW1ABC: VE7XYZ HELLO\t0\t0\t0")
    take("m\t6\t999500\t-3\t0.3\t1510\t66\t1\tW1ABC\tVE7XYZ\tW1ABC: VE7XYZ HOW\t0\t0\t0"); take("snapend")
    val r = b.rows[5]!!
    ck("a row", listOf(r.tx, r.toMe, r.snr, r.hz, r.from, r.body), listOf(true, true, -12, 1510, "W1ABC", "VE7XYZ HELLO"))
    ck("...arriving", b.rows[6]!!.partial, true)
    take("m\t6\t999500\t-3\t0.3\t1510\t64\t1\tW1ABC\tVE7XYZ\tW1ABC: VE7XYZ HOW COPY?\t0\t0\t0"); ck("...and whole: the same row", listOf(b.rows.size, b.rows[6]!!.partial, b.rows[6]!!.text), listOf(2, false, "W1ABC: VE7XYZ HOW COPY?"))
    ck("a bubble leaves out who it's to", Js8Text.bubble(b.rows[6]!!, "W1ABC", "VE7XYZ"), "HOW COPY?")
    ck("...and in a group's chat the group", Js8Text.bubble(Js8Row(1, 0, "K1ABC: @ALLCALL CQ CQ CQ FN42", from = "K1ABC", to = "@ALLCALL"), "@ALLCALL", "VE7XYZ"), "CQ CQ CQ FN42")
    take("s\tW1ABC\tFN42\t998000\t-12\t1510\t4\t5\t990000\t-15\t"); val s = b.stations["W1ABC"]!!
    ck("a station", listOf(s.grid, s.heardMe, s.reported, Js8Text.SPEEDS[Js8Text.speedOf(s.submode)].name), listOf("FN42", true, -15, "Slow"))
    take("sx\tW1ABC"); ck("...gone", b.stations.size, 0)
    take("a\ton=1 auto=1 hb=0 hbnext=123 setup=-1/5"); ck("the switches", listOf(b.on("auto"), b.on("hb"), b.num("hbnext"), b.switches["setup"]), listOf(true, false, 123L, "-1/5"))
    take("c\t1002500\t-80"); ck("the clock", b.clock to b.drift, 2500L to -80L)
    take("b\t3\t5\tW1ABC\tVE7XYZ\tK2XYZ>W1ABC\t0\tHELLO"); ck("the inbox", b.mail[3]?.let { listOf(it.path, it.read, it.text) }, listOf("K2XYZ>W1ABC", false, "HELLO"))
    take("h\t4\t5\tVE7XYZ\tK2XYZ\t\t1\t0\t0\tHI"); ck("held", b.held[4]?.let { listOf(it.to, it.read, it.text) }, listOf("K2XYZ", true, "HI"))
    take("t\t2\t1\t3\t0\t1500\t0\t1\tVE7XYZ: HB"); ck("sending", b.sending, Js8Sending(2, 1, 3, 0, 1500, 0, true, "VE7XYZ: HB"))
    take("hc\tW1ABC\tFN42\t1\t2\t3\t-5\t.\t0\t\t0\t"); take("hq\t9\t20m\t1\t2\t4\t1"); take("hl\t9\t1\t1\t0\tHI"); take("hend\tW1ABC")
    ck("a station's page", b.past?.let { listOf(it.reported, it.talks.size, it.talks[0].text[0].tx, it.whole) }, listOf(null, 1, true, true))
    ck("a notice isn't kept here", take("n\thello"), false)
    // what's typed, and where it goes
    ck("in a chat their call goes in front", Js8Text.air("W1ABC", " HELLO "), "W1ABC HELLO")
    ck("...once", Js8Text.air("W1ABC", "W1ABC MSG HI"), "W1ABC MSG HI")
    ck("...a relay is one too", Js8Text.air("W1ABC", "W1ABC>K2XYZ HI"), "W1ABC>K2XYZ HI")
    ck("...not W1AB's", Js8Text.air("W1AB", "W1ABC HI"), "W1AB W1ABC HI")
    ck("...not for a group or a CQ", listOf(Js8Text.air("W1ABC", "@ALLCALL HI"), Js8Text.air("W1ABC", "CQ CQ CQ")), listOf("@ALLCALL HI", "CQ CQ CQ"))
    ck("...nor to everybody", Js8Text.air("", "HELLO"), "HELLO")
    ck("can they hear: the ? by itself", listOf(Js8Text.air("W1ABC", "W1ABC QUERY CALL K2XYZ"), Js8Text.air("", "@ALLCALL QUERY CALL K2XYZ?")), listOf("W1ABC QUERY CALL K2XYZ?", "@ALLCALL QUERY CALL K2XYZ?"))
    ck("capitals", Js8Text.clean("Hé, ok?\n"), "H, OK?")
    // alerts
    ck("a word", Js8Text.alert("W1ABC: @ALLCALL (POTA), US-1", "W1ABC", "sota pota"), "POTA")
    ck("...whole words only", Js8Text.alert("W1ABC: POTATO", "W1ABC", "POTA"), "")
    ck("...a call, portable or not", Js8Text.alert("HELLO", "W1ABC/P", "W1ABC"), "W1ABC")
    // inbox
    ck("who wrote it", Js8Text.signature("HELLO BOB FROM K2XYZ NEXT MSG ID 4 +2"), "K2XYZ" to 4)
    ck("...nobody", Js8Text.signature("I'M AWAY FROM HOME"), null)
    // APRS
    var id = 3
    fun prep(t: String) = Aprs.prepare(t) { ++id }
    ck("an SMS gets a number", prep(Aprs.head("SMS") + "@6045551234 HI").let { listOf(it.text, it.id, it.dest) }, listOf("@APRSIS CMD :SMS      :@6045551234 HI{04}", "04", "@6045551234"))
    ck("Winlink doesn't", prep(Aprs.head("WLNK-1") + "SP A@B.CA TEST").let { it.text to it.id }, "@APRSIS CMD :WLNK-1   :SP A@B.CA TEST" to "")
    ck("67 characters, and the number on top", listOf(prep(Aprs.head("SMS") + "A".repeat(67)).error, prep(Aprs.head("SMS") + "A".repeat(68)).text), listOf("", ""))
    ck("nothing in it", prep(Aprs.head("SMS")).error.isNotEmpty(), true)
    ck("an addressee cut short", prep("@APRSIS CMD :SMS:HI").error.isNotEmpty(), true)
    ck("anything else as it is", prep("W1ABC HI").text, "W1ABC HI")
    ck("a park", Aprs.pota("CA-1234", 7_078_000, "DATA", "JS8"), "@APRSIS CMD :APSPOT   :! POTA CA-1234 7.078 DATA JS8")
    ck("...is remembered", prep(Aprs.pota("CA-1234", 7_078_000, "DATA", "")).pota, "CA-1234")
    ck("a summit", Aprs.sota("VE7/LM-001", 7_185_500, "SSB", "VE7XYZ", ""), "@APRSIS CMD :APRS2SOTA:VE7/LM-001 7.1855 SSB VE7XYZ")
    ck("frequencies", listOf(Aprs.hz("7185.5"), Aprs.hz("144.2"), Aprs.hz("5"), Aprs.hz("x")), listOf(7_185_500L, 144_200_000L, 5_000_000L, null))
    ck("a position", Aprs.position(49.2817, -123.12, "HI"), "=4916.9 N/12307.2 WG HI")
    ck("...59.96 minutes is the next degree", Aprs.position(48.99999, 9.99999, "").take(18), "=4900.0 N/01000.0 ")
    ck("a grid", listOf(Aprs.grid(49.2817, -123.12, 6), Aprs.grid(49.2817, -123.12, 10).length, Aprs.grid(-33.9, 151.2, 4)), listOf("CN89KG", 10, "QF56"))
    ck("...there and back", Aprs.place("CN89KG")?.let { abs(it.first - 49.27) < 0.02 && abs(it.second + 123.125) < 0.05 }, true)
    ck("from a gateway", listOf(Aprs.sender("THANKS DE N0CALL"), Aprs.sender("NO SENDER")), listOf("N0CALL", null))
    ck("...a text from a phone", Aprs.smsFrom("@6045551234 HI DE SMS", "SMS"), "@6045551234")
    // the log
    val q = Qso("W1ABC", "FN42", "-12", "-15", 1_700_000_000, 1_700_000_300, 14_079_500, 20, "JS8", "VE7XYZ", "CN89", "Bob", "nice", "CA-1234", "VE7/LM-001", "VE7OP")
    ck("the log: there and back", Adif.read(Adif.head() + Adif.line(q)), listOf(q))
    ck("...as ADIF has it", "<MODE:4>MFSK <SUBMODE:3>JS8" in Adif.line(q), true)
    // what the list shows
    val kinds = linkedMapOf("talk" to Js8Row(1, 0, "K1ABC: W9ZZZ HI"), "heartbeat" to Js8Row(2, 0, "", flags = 8), "report" to Js8Row(3, 0, "", flags = 16), "cq" to Js8Row(4, 0, "", flags = 32), "to me" to Js8Row(5, 0, "", flags = 64 + 16),
        "group" to Js8Row(6, 0, "", flags = 128, to = "@POTA"), "other group" to Js8Row(9, 0, "", flags = 128, to = "@SKYWARN"), "mine" to Js8Row(7, 0, "", flags = 1), "note" to Js8Row(8, 0, "", info = true))
    fun seen(w: Js8Text.Show, hears: Boolean = false) = kinds.filter { Js8Text.shows(it.value, w, hears, listOf("@ALLCALL", "@POTA")) }.keys.joinToString()
    ck("shows all", seen(Js8Text.Show.ALL), kinds.keys.joinToString())
    ck("...no heartbeats", seen(Js8Text.Show.NO_HB), "talk, cq, to me, group, other group, mine, note")
    ck("...CQ", seen(Js8Text.Show.CQ), "cq, to me, mine")
    ck("...hears me: not", seen(Js8Text.Show.HEARS_ME), "to me, mine")
    ck("...hears me", seen(Js8Text.Show.HEARS_ME, true), "talk, heartbeat, report, cq, to me, group, other group, mine")
    ck("...for me", seen(Js8Text.Show.FOR_ME), "to me, group, mine")
    // frequencies typed
    ck("kHz, MHz", listOf("14085", "14085.5", "14.085", "7,0355", "474.2", "", ".", "0", "99", "144.174").map { t -> OwnFreqs.hz(t) { it in 100_000L..61_440_000L } }, listOf(14_085_000L, 14_085_500L, 14_085_000L, 7_035_500L, 474_200L, null, null, null, null, null))
    ck("the newest first, each once, eight at most", OwnFreqs.plus((1L..8L).toList(), 9), listOf(9L, 1, 2, 3, 4, 5, 6, 7)); ck("...again", OwnFreqs.plus(listOf(1, 2, 3), 3), listOf(3L, 1, 2))
    ck("CB isn't 10 m", listOf(Ft8Mode.FT8.near(27_265_000)?.first, Ft8Mode.FT4.near(27_265_000)?.first, Ft8Mode.FT8.near(28_074_000)?.first, Ft8Mode.FT8.near(27_900_000)?.first), listOf(11, null, 10, 11))
    val cb = Qso("K1ABC", "", "", "", 1_700_000_000, 1_700_000_100, 0, 11)
    ck("an 11 m contact without a frequency keeps its band", Adif.read(Adif.head() + Adif.line(cb)).map { it.band }, listOf(11))
    ck("...with one it's worked out from that", Adif.line(cb.copy(hz = 27_265_000)).let { ("<BAND" in it) to Adif.read(Adif.head() + it).map { q -> q.band } }, false to listOf(11))
    val h = Js8Book(); fun hear(vararg l: String) = l.forEach { h.take(it.split('|'), 0) }
    hear("m|1|1000|-10|0.1|1200|0|0|K1ABC|W9ZZZ|K1ABC: W9ZZZ HI|0|0|0", "s|K1ABC|FN42|2000|-10|1200|0|1|2000||")
    ck("it hears you: also what it sent just before", h.hearsMe.toSet(), setOf(1))
    hear("sx|K1ABC", "s|K1ABC|FN42|3000|-10|1200|0|0|0||", "m|2|4000|-10|0.1|1200|0|0|K1ABC|W9ZZZ|K1ABC: W9ZZZ 73|0|0|0")
    ck("...on another frequency it hasn't: only the old one", h.hearsMe.toSet(), setOf(1)); h.clear(); ck("...cleared", h.hearsMe.size, 0)
    hear("k|1000|1200|0|0", "k|3000|1210|0|2", "k|4000|1205|0|1", "k|4000|1205|1|0", "k|20000|1200|0|3")
    ck("decode marks: one for each signal, the best it got", h.marks.map { it.toList() }, listOf(listOf(1000L, 1200L, 0L, 2L), listOf(4000L, 1205L, 1L, 0L), listOf(20000L, 1200L, 0L, 3L)))
    h.marks.clear()
    hear("k|30000|1200|2|1", "k|31000|1200|2|3", "k|35000|1200|2|0", "k|42000|1200|2|1")
    ck("...Turbo: each of its frames, 6 s apart", h.marks.map { it[0] to it[3] }, listOf(30000L to 3L, 35000L to 0L, 42000L to 1L))
    println("JS8 text: ${n - bad}/$n")
    if (bad > 0) exitProcess(1)
}
