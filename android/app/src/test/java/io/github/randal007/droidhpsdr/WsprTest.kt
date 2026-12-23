// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.net.ServerSocket
import java.net.Socket
import java.net.URLDecoder
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** WSPR's words, and WSPRnet with a made-up server on the PC (nothing goes to the real one): cd android; ./gradlew wsprTest */
fun main() {
    var bad = 0
    var all = 0
    fun check(ok: Boolean, what: String) { all++; if (!ok) { bad++; println("FAIL $what") } }
    // 2026-12-23 18:20 UTC
    val s = WsprText.line("s\t1798050000\t14095600\t-21\t0.3\t1520.4\tK1ABC\tFN42\t37".split('\t'))!!
    check(s == WsprSpot(1798050000, 14095600, -21, 0.3, 1520.4, "K1ABC", "FN42", 37), "a decode's line")
    check(WsprText.line(listOf("s", "x")) == null && WsprText.end("e\t1798050000\t14095600\t9\t80\t1\t0".split('\t')) == WsprSlot(1798050000, 14095600, 9, true, false), "a slot's end")
    val form = WsprText.report(s, "VE7XYZ", "CN89ab", "droidHPSDR")!!
    check(form == "function=wspr&rcall=VE7XYZ&rgrid=CN89ab&rqrg=14.095600&date=261223&time=1820&sig=-21&dt=0.3&drift=0&tqrg=14.097120&tcall=K1ABC&tgrid=FN42&dbm=37&version=droidHPSDR&mode=2", "WSPRnet's form: $form")
    check("tcall=PJ4%2FK1ABC&" in WsprText.report(s.copy(call = "<PJ4/K1ABC>"), "VE7XYZ", "CN89", "d")!!, "a call in brackets, with a stroke")
    check(WsprText.report(s.copy(call = "<...>"), "VE7XYZ", "CN89", "d") == null, "a call nobody knows: not reported")
    check(WsprText.report(s, "", "CN89", "d") == null && WsprText.report(s, "VE7XYZ", "", "d") == null, "no call or grid of ours: nothing")
    check(WsprText.listening(14095600, 1500, 20, 23, "VE7XYZ", "CN89", "d") == "function=wsprstat&rcall=VE7XYZ&rgrid=CN89&rqrg=14.095600&tpct=20&tqrg=14.097100&dbm=23&version=d&mode=2", "nothing heard")
    check(WsprText.fileLine(s) == "261223 1820  0  -21   0.3   14.097120  K1ABC  FN42 37    0    0    0\n", "wspr_spots.txt: ${WsprText.fileLine(s)}")
    check(listOf(0, 10, 20, 23, 27, 30, 33, 37, 50, 60).map(WsprText::power) == listOf("1 mW", "10 mW", "100 mW", "200 mW", "500 mW", "1 W", "2 W", "5 W", "100 W", "1 kW"), "powers ${listOf(0, 10, 20, 23, 27, 30, 33, 37, 50, 60).map(WsprText::power)}")
    check(WsprText.mw(200.0) == "200 mW" && WsprText.mw(2000.0) == "2 W" && WsprText.mw(2500.0) == "2.5 W", "watts")
    check(WsprText.BANDS.map { WsprText.mhz(it.hz) } == listOf(1, 3, 5, 7, 10, 14, 18, 21, 24, 28, 50) && WsprText.bandName(14074000) == "20 m" && WsprText.bandName(9000000) == "", "bands")
    check(WsprText.wrong("VE7XYZ", "CN89") == "" && WsprText.wrong("VE7XYZ/P", "CN89") != "" && WsprText.wrong("", "CN89") != "" && WsprText.wrong("VE7XYZ", "") != "", "what a beacon can say")
    check(WsprText.clockOff(listOf(2.1, 2.0, 1.9, 2.3, 0.1)) == 2.0 && WsprText.clockOff(listOf(0.1, 0.5, -0.4, 1.2)) == null && WsprText.clockOff(listOf(2.0, 2.0)) == null, "the clock")
    val q = URLDecoder.decode(WsprText.question("VE7XYZ", 14), "UTF-8")
    check("band = 14 AND tx_sign = 'VE7XYZ' GROUP BY" in q && ' ' !in WsprText.question("VE7XYZ", 14), "the question: $q")
    check(WsprText.answer("K1ABC\tFN42ab\t-12\t1798050000\nVE7XYZ\tCN89\t10\t1\nrubbish\nDL1ABC\tJO62\tx\t1\nG4ABC\tIO91\t-25\t1798049000\n", "VE7XYZ") ==
        listOf(HeardYou("K1ABC", "FN42AB", -12, 1798050000), HeardYou("G4ABC", "IO91", -25, 1798049000)), "who heard you")
    check(WsprNet.read("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6;x=1\r\n world\r\n0\r\n\r\n") == (200 to "hello world"), "an answer in pieces")
    check(WsprNet.read("rubbish").first < 0, "not an answer")

    // WSPRnet: takes the first, refuses the second, is broken for the third, and takes it the next time
    val srv = ServerSocket(0)
    val asked = LinkedBlockingQueue<String>()
    val answers = LinkedBlockingQueue(listOf("200 OK|1 out of 1 spot(s) added", "200 OK|0 out of 1", "503 Busy|", "200 OK|1 out of 1 spot(s) added", "200 OK|K1ABC\tFN42\t-9\t1798050000\n", "500 No|"))
    Thread {
        while (true) srv.accept().use { c ->
            val i = c.getInputStream()
            val h = StringBuilder()
            while (!h.endsWith("\r\n\r\n")) h.append(i.read().toChar())
            val n = Regex("Content-Length: (\\d+)").find(h)?.groupValues?.get(1)?.toInt() ?: 0
            asked.add(h.lines().first() + "|" + String(i.readNBytes(n)))
            val (st, body) = answers.take().split('|')
            c.getOutputStream().write("HTTP/1.0 $st\r\nServer: x\r\n\r\n$body".toByteArray())
        }
    }.apply { isDaemon = true; start() }
    var up = true
    val hosts = LinkedBlockingQueue<String>()
    val states = LinkedBlockingQueue<Triple<WsprNet.State, Int, Int>>()
    val who = LinkedBlockingQueue<Pair<String, List<HeardYou>?>>()
    val net = WsprNet({ h -> hosts.add(h); if (!up) throw NoInternet(); Socket("127.0.0.1", srv.localPort) }, { a, b, c -> states.add(Triple(a, b, c)) }, { c, _, l -> who.add(c to l) }, gapMs = 10)
    fun st() = states.poll(5, TimeUnit.SECONDS)
    net.add(form); net.add(form.replace("K1ABC", "K2ABC")); net.add(form.replace("K1ABC", "K3ABC"))
    Thread.sleep(200)
    check(asked.isEmpty(), "nothing goes before the slot has ended")
    net.send()
    check(st() == Triple(WsprNet.State.OK, 1, 2) && st() == Triple(WsprNet.State.REFUSED, 1, 1) && st() == Triple(WsprNet.State.DOWN, 1, 1), "one taken, one refused, one kept")
    check(asked.take() == "POST /post/ HTTP/1.0|$form" && "K2ABC" in asked.take() && "K3ABC" in asked.take() && hosts.all { it == "wsprnet.org" }, "to WSPRnet")
    Thread.sleep(100); check(asked.isEmpty(), "not again before the next slot")
    net.send(); check(st() == Triple(WsprNet.State.OK, 2, 0) && "K3ABC" in asked.take(), "...then it goes; the refused one doesn't")
    hosts.clear(); net.heard("VE7XYZ", 14)
    check(who.poll(5, TimeUnit.SECONDS) == ("VE7XYZ" to listOf(HeardYou("K1ABC", "FN42", -9, 1798050000))) && asked.take().startsWith("GET /?query=SELECT") && hosts.take() == "db1.wspr.live", "who heard you, from wspr.live")
    net.heard("VE7XYZ", 14); check(who.poll(5, TimeUnit.SECONDS) == ("VE7XYZ" to null), "no answer isn't 'nobody'")
    up = false; net.add(form); net.send(); check(st() == Triple(WsprNet.State.NO_INTERNET, 2, 1), "no internet: kept")
    net.drop(); check(net.waiting() == 0, "switched off: forgotten")
    repeat(300) { net.add("$it") }; check(net.waiting() == WsprNet.KEEP, "never more than ${WsprNet.KEEP}")
    println("WSPR: ${all - bad}/$all")
    if (bad > 0) kotlin.system.exitProcess(1)
}
