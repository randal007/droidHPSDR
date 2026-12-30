// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.time.ZoneId
import kotlin.system.exitProcess

/** Winlink's messages, lines and words: ./gradlew winlinkTest */
fun main() {
    var bad = 0
    var n = 0
    fun ck(what: String, ok: Boolean, info: Any? = "") { n++; if (!ok) bad++; println("${if (ok) "PASS" else "FAIL"} $what${if (ok) "" else "   [$info]"}") }

    val now0 = 1_798_388_938L
    // JSON, both ways
    val odd = "a \"quote\" \\ back\nnew\tline é 雪 \uD83D\uDE00 \u0001"
    val j = WlJson.write(mapOf("t" to odd, "n" to 12L, "l" to listOf("x", 1.5, null, true), "m" to emptyMap<String, Any>()))
    ck("JSON is plain ASCII without a tab", j.all { it in ' '..'~' }, j)
    val back = WlJson.obj(j)!!
    ck("...and comes back as it was", back.s("t") == odd && back.n("n") == 12L && back.l("l") == listOf("x", 1.5, null, true) && back["m"] == emptyMap<String, Any>(), back)
    ck("Go's JSON", WlJson.obj("""{"k":"mail","to":["K1ABC"],"files":[],"date":1798388938,"body":"a\u003cb\r\n","ok":false} """)?.let { it.s("body") == "a<b\r\n" && it.n("date") == 1798388938L && !it.b("ok") } == true)
    for (t in listOf("", "{", "{\"a\"", "{\"a\":}", "[1,", "{\"a\":1}x", "\"", "{\"a\":\"\\u12\"}", "nul", "[".repeat(5000))) ck("not JSON: ${t.take(12)}", WlJson.obj(t) == null)

    // messages
    val m = WlMail("ABCDEF123456", WlBox.OUT, "VE7XYZ", listOf("K1ABC", "someone@example.org"), emptyList(), "Net", "Hi\n73", 1_798_388_938, listOf(WlFile("a.txt", "aGVsbG8=")), p2p = true)
    ck("a message is kept as it was", WlMail.read(m.text())?.let { it.copy(files = m.files) == m && it.files[0].name == "a.txt" && it.files[0].data == "aGVsbG8=" } == true, m.text())
    ck("an attachment's size", m.files[0].size == 5 && WlFile("x", "aGVsbG8h").size == 6 && WlFile("x", "").size == 0)
    ck("one that came is new and in the Inbox", WlMail.of(WlJson.obj("""{"k":"mail","mid":"X1","from":"SMTP:a@b.org","to":["VE7XYZ"],"subject":"s","body":"b","date":5,"files":[{"name":"n","data":"QQ=="}]}""")!!, WlBox.IN)?.let { it.unread && it.box == WlBox.IN && it.from == "a@b.org" && it.files[0].size == 1 } == true)
    ck("a number that would be another file's name isn't taken", WlMail.of(mapOf("mid" to "../x"), WlBox.IN) == null)
    ck("a broken file isn't a message", WlMail.read("{\"mid\":\"A\"") == null && WlMail.read("[]") == null)
    val mid = WlText.mid(java.util.Random(1))
    ck("message numbers", mid.length == 12 && WlText.MID.matches(mid), mid)
    val p = WlText.pieces("x".repeat(5000))
    ck("a long command goes in pieces", p.size == 3 && p[0].startsWith("mail\t1\t") && p[1].startsWith("mail\t1\t") && p[2].startsWith("mail\t0\t") && p.sumOf { it.substringAfterLast('\t').length } == 5000)
    ck("a short one in one", WlText.pieces("{}") == listOf("mail\t0\t{}"))

    // addresses
    ck("addresses", WlText.addresses("ve7abc, someone@Example.org;k1abc  ve7abc") == (listOf("VE7ABC", "someone@Example.org", "K1ABC") to null), WlText.addresses("ve7abc, someone@Example.org;k1abc  ve7abc"))
    ck("a tactical address", WlText.addresses("REDCROSS-1").second == null, WlText.addresses("REDCROSS-1"))
    for (t in listOf("a@b", "123", "x", "bad!call", "@b.org")) ck("not an address: $t", WlText.addresses(t).second != null)
    for (t in listOf("W7ABC-10", "VE7XYZ", "2E0ABC", "9A1AA", "K1A")) ck("a call: $t", WlText.isCall(t))
    for (t in listOf("HELLO", "7", "", "W7ABC 10", "../W7A", "VE7XYZ/P")) ck("not a call: $t", !WlText.isCall(t))
    val got = m.copy(box = WlBox.IN, from = "K1ABC")
    ck("a reply", WlText.reply(got, "VE7XYZ").let { it.first == "K1ABC" && it.second == "Re: Net" } && WlText.reply(got.copy(subject = "Re: Net"), "VE7XYZ").second == "Re: Net")
    ck("another word to who got yours", WlText.reply(m, "VE7XYZ").first == "K1ABC, someone@example.org")
    ck("forwarded", WlText.forward(got).let { it.first == "Fw: Net" && it.second.contains("from K1ABC") && it.second.endsWith("Hi\n73") })

    // the core's lines
    val v = WlNow.of("v\t1798388938.82\tlinked\tK1ABC\t1\t1\t(15)  5872 bps TX\t(11)  2682 bps RX\t11.7\t40\t12000\t9000\t1798388865\t2300\tOFF\t1\t-200\t-50\t-49".split('\t'))
    ck("the line of now", v == WlNow(1798388938.82, "linked", "K1ABC", true, true, 15, 5872, 11, 2682, 11.7, 40, 12000, 9000, 1798388865.0, 2300, "OFF", -200, -50, -49), v)
    ck("...how long the link is", v != null && v.linked && Math.abs(v.secs - 73.82) < .01)
    ck("...with nothing in it", WlNow.of("v\t5\tidle\t\t0\t0\t\t\t\t0\t0\t0\t0\t2300\tOFF\t0\t-50\t-50\t-49".split('\t'))?.let { it.snr == null && !it.linked && it.secs == 0.0 && it.txLevel == 0 } == true)
    ck("half a line isn't one", WlNow.of("v\t5\tidle".split('\t')) == null)
    val t = WlTalk()
    for (l in listOf("l\t100.00\t1\tDATA\t4.40\t0", "l\t105.30\t0\tACK\t1.50\t0", "l\t105.60\t1\tDATA\t4.40\t0", "l\t111.00\t0\tNACK\t1.50\t1", "l\t111.20\t1\tACK\t0.34\t0", "l\t115.40\t0\tDATA\t1.50\t0", "l\t200.00\t0\tDATA\t1.50\t0")) t.add(l.split('\t'))
    ck("ours: from its start", t.list[0].let { it.from == 100.0 && it.to == 104.4 && it.mine })
    ck("theirs: from the end of ours to when it was understood", t.list[1].let { Math.abs(it.from - 104.5) < .01 && it.to == 105.3 && !it.mine } && t.list[5].let { Math.abs(it.from - 111.64) < .01 && it.to == 115.4 }, t.list[5].from)
    ck("...out of the blue: only its end", t.list[6].let { it.from == 199.5 && it.to == 200.0 }, t.list[6].from)
    ck("the light goes out", t.lit(200.5) == "DATA" && t.lit(203.0) == null)
    ck("a red one", t.list[3].red)
    t.add("l\t210.00\t1\tACK\t0.50\t0".split('\t'), false); ck("before there's a link it's a call", t.list.last().what == "CALL")
    val g = WlPoints.of("g\t11\tOFDM\t2\tc0804080".split('\t'))
    ck("points", g != null && g.name == "QPSK" && g.level == 11 && g.xy.toList() == listOf(1f, 0f, -1f, 0f), g?.xy?.toList())
    ck("their names", listOf("PSK" to 1, "PSK" to 3, "OFDM" to 4, "FSK" to 1).map { (f, b) -> WlPoints.of(listOf("g", "1", f, "$b", ""))?.name } == listOf("BPSK", "8PSK", "16QAM", "FSK"))
    ck("a gateway", WlStation.of(WlJson.read("""["W7ABC-10","CN87",412,170,14103500,"2300","VARA"]""")) == WlStation("W7ABC-10", "CN87", 412, 170, 14_103_500, 2300))
    ck("...its width", WlText.width("500") == 500 && WlText.width("2750") == 2750 && WlText.width("") == 2300)

    // the gateways' list by radio
    val calls = (0 until 60).map { "W${it % 10}${'A' + it / 10}${'A' + it % 26}Q" + if (it % 3 == 0) "-10" else "" }
    val known = calls.flatMapIndexed { i, c -> listOf(WlStation(c, "CN87", 100 + i, 10, 7_100_000L + i * 1000, 2300), WlStation(c, "CN87", 100 + i, 10, 14_100_000L + i * 1000, if (i % 2 == 0) 500 else 2750)) }
    fun mail(b: String, f: List<WlFile> = emptyList()) = WlMail("M1", WlBox.IN, "SERVICE", listOf("VE7XYZ"), emptyList(), "INQUIRY - PUB_VARA", b, now0, f)
    fun khz(h: Long) = "%.1f".format(java.util.Locale.US, h / 1e3)
    fun mhz(h: Long) = "%.4f".format(java.util.Locale.US, h / 1e6)
    val head = "VARA Public Gateways Frequency List\n27 Dec 2026 16:28 UTC, 1282 records\n\n"
    val new = WlStation("K7NEW-10", "DN17", 0, 0, 10_145_000, 500)
    val shapes = mapOf(
        "a line each, kHz, the middle" to (known + new).joinToString("\n") { "${it.call.padEnd(10)} ${it.grid}  ${khz(it.dial + 1500)}  VARA ${it.width}  00-23" },
        "a line each, MHz, the dial" to (known + new).joinToString("\r\n") { "${mhz(it.dial)} MHz | ${it.call} | ${it.grid}QX | ${it.width} Hz" },
        "Hz with bars" to (known + new).joinToString("\n") { "${it.call}|${it.grid}|${it.dial + 1500}|${it.width}|00-23|PUBLIC" },
        "the middle and the dial" to (known + new).joinToString("\n") { "${it.call} ${it.grid} ${khz(it.dial + 1500)} ${khz(it.dial)} ${it.width}" },
        "the call once, its frequencies under it" to (known + new).groupBy { it.call }.entries.joinToString("\n") { (c, l) -> "$c ${l[0].grid}\n" + l.joinToString("\n") { "    ${khz(it.dial + 1500)} VARA ${it.width}" } })
    for ((what, t) in shapes) {
        val l = WlList.read(mail(head + t), known, "CN89")
        ck("a list by radio: $what", l != null && l.size == 121 && known.all { k -> l.any { it.call == k.call && it.dial == k.dial && it.width == k.width } } && l.any { it.call == new.call && it.dial == new.dial && it.width == 500 && it.grid.startsWith("DN17") && it.km in 440..560 }, l?.size to l?.take(2))
    }
    val good = head + shapes.values.first()
    ck("...as an attachment", WlList.read(mail("See the file", listOf(WlFile("PUB_VARA.txt", java.util.Base64.getEncoder().encodeToString(good.toByteArray())))), known, "CN89")?.size == 121)
    ck("...one moved by 3 kHz isn't used", WlList.read(mail(head + known.joinToString("\n") { "${it.call} ${khz(it.dial + 3000)}" }), known, "CN89") == null)
    ck("...nor half a one, nor a letter, nor when nothing's known", WlList.read(mail(head + known.take(9).joinToString("\n") { "${it.call} ${khz(it.dial)}" }), known, "CN89") == null && WlList.read(mail("Hi, 7103.5 tonight? 73 W1AAQ"), known, "CN89") == null && WlList.read(mail(good), emptyList(), "CN89") == null)
    ck("...nor a piece of one, nor one for another mode", WlList.read(mail(head + known.take(50).joinToString("\n") { "${it.call} ${khz(it.dial)}" }), known, "CN89") == null && !WlList.answers(mail("").copy(subject = "INQUIRY - PUB_ARDOP", body = "ARDOP Public Gateways Frequency List")) && !WlList.answers(mail("Your password").copy(subject = "Your account")))
    val odd2 = WlList.read(mail(head + (known + new).joinToString("\n") { "${it.call} ${khz(it.dial + 1500)} 3600 VARA ${it.width} 1800 2400" }), known, "CN89")
    ck("a distance and an hour aren't frequencies; one nobody knows the place of comes last", odd2?.size == 121 && odd2.last().let { it.call == new.call && it.km == -1 }, odd2?.size to odd2?.last())
    val uneven = WlList.read(mail(head + known.withIndex().joinToString("\n") { (i, s) -> "${s.call} ${if (i % 9 == 0) "" else "CN87 "}${khz(s.dial + 1500)} 3600" } + "\nK7NEW 10146.5 3600\nK8NEW New York City 10146.5 3600"), known, "CN89")
    ck("...also when some lines miss a word, or have more than any known one", uneven?.size == 122 && uneven.none { it.dial in 3_500_000..4_000_000 } && uneven.any { it.call == "K7NEW" && it.dial == 10_145_000L } && uneven.any { it.call == "K8NEW" && it.dial == 10_145_000L }, uneven?.size)
    val short = WlList.read(mail(head + known.joinToString("\n") { "${it.call} CN87 ${khz(it.dial)} 3600" } + "\nK7NEW 10146.5 3600\nK8NEW New York 10146.5 3600\nK9NEW CN87 7101.5 10146.5 3600"), known, "CN89")
    ck("...a distance on a line shorter or longer than any known one isn't a frequency", short != null && short.none { it.dial in 3_500_000..4_000_000 && it.call.endsWith("NEW") } && listOf("K7NEW" to 1, "K8NEW" to 1, "K9NEW" to 2).all { (c, n) -> short.count { it.call == c } == n }, short?.filter { it.call.endsWith("NEW") })
    val more = WlList.read(mail(head + known.groupBy { it.call }.values.withIndex().joinToString("\n") { (i, g) -> if (i % 2 == 0) "${g[0].call} CN87 ${khz(g[0].dial)} ${khz(g[1].dial)}" else g.joinToString("\n") { "${it.call} CN87 ${khz(it.dial)}" } } + "\nK9NEW CN87 3596.0 7101.5 10146.5 14105.0"), known, "CN89")
    ck("...a new gateway with more frequencies on its line than anyone known", more?.count { it.call == "K9NEW" } == 4, more?.filter { it.call == "K9NEW" })
    ck("half in the message, half in a file", WlList.read(mail(head + known.take(60).joinToString("\n") { "${it.call} ${khz(it.dial)}" }, listOf(WlFile("2.txt", java.util.Base64.getEncoder().encodeToString(known.drop(60).joinToString("\n") { "${it.call} ${khz(it.dial)}" }.toByteArray())))), known, "CN89")?.size == 120)
    ck("the question and the answer", WlList.asks(WlMail("M2", WlBox.OUT, "VE7XYZ", listOf(WlList.TO), emptyList(), WlList.SUBJECT, WlList.ITEM + "\n", now0)) && WlList.asks(WlMail("M2", WlBox.SENT, "VE7XYZ", listOf("INQUIRY"), emptyList(), "REQUEST", "pub_vara", now0)) && WlList.answers(mail("")) && !WlList.answers(m) && !WlList.asks(m))
    ck("how far, which way", WlList.way("CN89", "CN87")?.let { it.first in 215..230 && it.second == 180 } == true && WlList.way("CN89", "") == null && WlList.way("CN89KG", "IO91WM")?.let { it.first in 7500..7650 && it.second in 25..40 } == true, WlList.way("CN89KG", "IO91WM"))

    // words
    val z = ZoneId.of("UTC")
    val now = 1_798_388_938L                         // Sun 27 Dec 2026, 16:28
    ck("today", WlText.day(now - 3600, now, z) == "15:28", WlText.day(now - 3600, now, z))
    ck("this week", WlText.day(now - 2 * 86_400, now, z) == "Fri", WlText.day(now - 2 * 86_400, now, z))
    ck("this year, and before", WlText.day(now - 20 * 86_400, now, z) == "7 Dec" && WlText.day(now - 400 * 86_400, now, z).endsWith("2025"), WlText.day(now - 400 * 86_400, now, z))
    ck("sizes", WlText.size(999) == "999 B" && WlText.size(9600) == "9.6 kB" && WlText.size(120_400) == "120 kB")
    ck("the clock", WlText.clock(72.4) == "1:12" && WlText.clock(3723.0) == "1:02:03")
    ck("time left", WlText.left(31.0) == "about 30 s left" && WlText.left(200.0) == "about 3 min left" && WlText.left(2.0) == "nearly there")
    ck("why it ended", WlText.why("Exchange failed: connection lost") == "the link was lost" && WlText.why("Unable to establish connection to remote: EOF") == "the link was lost" && WlText.why("Exchange failed: something odd") == "something odd")
    ck("Pat's words", WlText.news("Connecting to W7ABC-10 (varahf)...") == "Calling W7ABC-10" && WlText.news("Got connect (varahf:K1ABC)") == "A station calls: K1ABC" && WlText.news("whatever") == null)
    ck("where to", WlText.way(0) == "N" && WlText.way(350) == "N" && WlText.way(170) == "S" && WlText.way(100) == "E")
    ck("the curve's scale", WlText.scale(listOf(8.0, 9.0)).let { it.first < 8 && it.second > 9 && it.second - it.first >= 6 } && WlText.scale(emptyList()) == (0.0 to 10.0))
    println("WINLINK TEXT: ${n - bad}/$n")
    if (bad > 0) exitProcess(1)
}
