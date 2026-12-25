// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.math.abs

private fun check(ok: Boolean, what: String) { if (!ok) throw AssertionError(what) }
private fun assertEquals(want: Any?, got: Any?) = check(want == got, "wanted $want, got $got")
private fun assertTrue(ok: Boolean) = check(ok, "should be true")
private fun assertTrue(what: String, ok: Boolean) = check(ok, what)
private fun assertFalse(no: Boolean) = check(!no, "should be false")
private fun assertNull(v: Any?) = check(v == null, "should be nothing: $v")
private fun assertNull(what: String, v: Any?) = check(v == null, "$what: should be nothing: $v")

fun main() {
    val t = SpotFeedTest()
    // every public function without arguments is a test
    val all = SpotFeedTest::class.java.declaredMethods.filter { java.lang.reflect.Modifier.isPublic(it.modifiers) && it.parameterCount == 0 }
    var bad = 0
    for (f in all) runCatching { f.invoke(t) }.onFailure { bad++; println("FAIL ${f.name}"); (it.cause ?: it).printStackTrace(System.out) }
    if (all.isEmpty()) bad++
    println("Spots: ${all.size - bad}/${all.size}")
    if (bad > 0) kotlin.system.exitProcess(1)
}

/** The Spots engine on the PC, with a made-up cluster server: cd android; ./gradlew spotTest */
class SpotFeedTest {
    private val rbnLine = "DX de W3LPL-#:    14036.4  3B8XF          CW    22 dB  28 WPM  CQ      1832Z"
    private val dxLine = "DX de N7UA:       14010.5  VK9LX        up 2, big pileup               1833Z CN87"
    private fun d(call: String, hz: Long, comment: String = "") = DxLine(call, hz, "X", comment)
    private fun spot(hz: Long, comment: String = "") = Spot("K1ABC", hz, SpotSource.CLUSTER, "", comment, 0, 0, 1)
    private fun until(ms: Long = 4000, ok: () -> Boolean): Boolean {
        val end = System.currentTimeMillis() + ms
        while (System.currentTimeMillis() < end) { if (ok()) return true; Thread.sleep(10) }
        return ok()
    }

    fun lines() {
        assertEquals(DxLine("3B8XF", 14_036_400, "W3LPL", "CW 22 dB 28 WPM CQ"), DxLine.parse(rbnLine))
        assertEquals(DxLine("VK9LX", 14_010_500, "N7UA", "up 2, big pileup"), DxLine.parse(dxLine + "\u0007\u0007"))
        assertEquals(7_030_000L, DxLine.parse("DX de K1ABC:7030 w1aw")!!.hz)
        assertEquals("W1AW", DxLine.parse("DX de K1ABC:7030 w1aw")!!.call)
        for (bad in listOf("", "hello", "DX de ", "DX de K1ABC:", "DX de K1ABC: abc W1AW", "DX de K1ABC: 0 W1AW", "DX de K1ABC: -5 W1AW", "DX de K1ABC: 14000.0", "DX de K1ABC: 99999999999999 W1AW"))
            assertNull(bad, DxLine.parse(bad))
        assertEquals("CW", DxLine.parse(rbnLine)!!.rbnMode)
        assertTrue(DxLine.parse(rbnLine)!!.cq)
        assertFalse(DxLine.parse(rbnLine.replace("CQ", "DE"))!!.cq)
        assertNull(DxLine.parse(rbnLine.replace("CW", "FT8"))!!.rbnMode)
    }

    fun oneStationOneSpot() {
        val s = SpotStore()
        s.add(d("A1A", 14_000_000, "old"), SpotSource.CLUSTER, 0, 900_000)
        s.add(d("A1A", 14_000_400, "new"), SpotSource.CLUSTER, 1000, 900_000)
        s.add(d("A1A", 14_010_000), SpotSource.CLUSTER, 1000, 900_000)
        val l = s.list(2000)
        assertEquals(listOf(14_000_400L, 14_010_000L), l.map { it.hz })
        assertEquals("new", l[0].comment)
        assertEquals(0L, l[0].added)
        assertEquals(1, s.list(900_500).count { it.hz == 14_000_400L })
        assertEquals(0, s.list(901_000).size)
    }

    fun reverseBeaconRules() {
        val s = SpotStore()
        s.add(d("A1A", 14_000_000), SpotSource.RBN, 0, 900_000)
        s.add(d("A1A", 14_000_000), SpotSource.RBN, 29_000, 900_000)      // too soon to count
        assertEquals(1, s.list(59_999).size)
        assertEquals(0, s.list(60_000).size)                               // a minute, whatever the setting
        s.add(d("B1B", 14_000_000), SpotSource.RBN, 100_000, 900_000)
        s.add(d("B1B", 14_000_000), SpotSource.RBN, 131_000, 900_000)     // refreshed
        assertEquals(1, s.list(190_999).size)
        s.add(d("C1C", 14_000_000, "nice"), SpotSource.CLUSTER, 200_000, 60_000)
        s.add(d("C1C", 14_000_000), SpotSource.RBN, 250_000, 60_000)      // doesn't keep it alive
        assertEquals("nice", s.list(259_999).single().comment)
        assertEquals(0, s.list(260_000).size)
        s.add(d("D1D", 14_000_000), SpotSource.RBN, 300_000, 900_000)
        s.add(d("D1D", 14_000_000, "nice"), SpotSource.CLUSTER, 301_000, 900_000)   // takes it over
        assertEquals(SpotSource.CLUSTER, s.list(400_000).single().source)
        s.remove(SpotSource.RBN); assertEquals(1, s.list(400_000).size)
        s.remove(SpotSource.CLUSTER); assertEquals(0, s.list(400_000).size)
    }

    fun neverTooMany() {
        val s = SpotStore(100)
        repeat(5000) { s.add(d("C$it", 14_000_000L + it * 1000), SpotSource.CLUSTER, it.toLong(), 1_000_000) }
        val l = s.list(5000)
        assertTrue("${l.size}", l.size in 50..100)
        assertTrue(l.any { it.call == "C4999" })
        assertEquals(l.sortedBy { it.hz }, l)
        s.remove("C4999"); assertEquals(l.size - 1, s.list(5000).size)
        s.clear(); assertEquals(0, s.list(5000).size)
        repeat(90) { s.add(d("C$it", 14_000_000), SpotSource.CLUSTER, 0, 1_000_000) }
        assertEquals(90, s.list(0).size)   // the count starts over too
    }

    fun telnet() {
        val sent = ArrayList<Byte>()
        val t = Telnet { sent.addAll(it.toList()) }
        fun b(vararg v: Int) = ByteArray(v.size) { v[it].toByte() }
        // hi, IAC WILL ECHO, IAC DO TTYPE, a subnegotiation, IAC IAC; one byte at a time
        val all = b('h'.code, 'i'.code, 255, 251, 1, 255, 253, 24, 255, 250, 24, 1, 'x'.code, 255, 240, '!'.code, 255, 255, 255, 241, '.'.code)
        val out = all.map { t.feed(byteArrayOf(it), 1) }.joinToString("")
        assertEquals("hi!ÿ.", out)
        assertEquals(b(255, 253, 1, 255, 252, 24).toList(), sent)
        sent.clear()
        t.feed(b(255, 251, 86, 255, 252, 1, 255, 254, 1), 9)
        assertEquals(b(255, 254, 86).toList(), sent)
    }

    fun whichMode() {
        fun m(hz: Long, c: String, k: SegKind?, now: Int = Modes.USB) = SpotMode.of(spot(hz, c), k, now)
        assertEquals(SpotTune(14_020_000, Modes.CWU), m(14_020_000, "", SegKind.CW))
        assertEquals(SpotTune(14_020_000, Modes.CWL), m(14_020_000, "", SegKind.CW, Modes.CWL))
        assertEquals(SpotTune(14_200_000, Modes.USB), m(14_200_000, "", SegKind.PHONE))
        assertEquals(SpotTune(7_150_000, Modes.LSB), m(7_150_000, "loud", SegKind.PHONE))
        assertEquals(SpotTune(7_150_000, Modes.LSB), m(7_150_000, "loud", SegKind.ALL))
        assertEquals(SpotTune(52_020_000, Modes.FM), m(52_020_000, "", SegKind.FM))
        assertEquals(SpotTune(7_074_000, Modes.DIGU), m(7_075_500, "", SegKind.ALL))
        assertEquals(SpotTune(7_077_000, Modes.LSB), m(7_077_000, "", SegKind.ALL))
        assertEquals(SpotTune(7_075_500, Modes.LSB), m(7_075_500, "SSB", SegKind.ALL))
        // the band bar's words (IARU's plans): FT8 on 40 m is in "All modes", and no section overlaps the next
        for ((hz, want) in listOf(7_030_000L to "CW", 7_045_000L to "Digital", 7_074_000L to "All modes", 7_200_000L to "All modes", 14_074_000L to "Digital", 14_200_000L to "All modes", 29_600_000L to "FM", 50_110_000L to "SSB", 50_313_000L to "Digital"))
            assertEquals(want, BandPlan.segmentAt(2, hz)?.kind?.label)
        for (r in 1..3) { val l = BandPlan.segments(r, 0, 60_000_000).sortedBy { it.loHz }; assertEquals(true, l.zipWithNext().all { (a, b) -> a.hiHz <= b.loHz } && l.all { it.loHz < it.hiHz }) }
        assertEquals(SpotTune(5_357_000, Modes.USB), m(5_357_000, "", SegKind.PHONE))
        assertEquals(SpotTune(5_357_000, Modes.USB), m(5_357_000, "", SegKind.CHANNEL))
        assertEquals(SpotTune(7_030_000, Modes.LSB), m(7_030_000, "SSB here", SegKind.CW))
        assertEquals(SpotTune(14_250_000, Modes.CWU), m(14_250_000, "CW 5 dB 20 WPM CQ", SegKind.PHONE))
        assertEquals(SpotTune(14_087_125, Modes.DIGL), m(14_085_000, "RTTY 12 dB 45 BPS CQ", SegKind.DIGITAL))
        assertEquals(SpotTune(14_074_000, Modes.DIGU), m(14_075_632, "FT8 -10 dB", null))
        assertEquals(SpotTune(14_070_500, Modes.DIGU), m(14_070_500, "", SegKind.DIGITAL))
        // FT8 and FT4 dials 2 kHz apart: the word decides
        assertEquals(SpotTune(3_573_000, Modes.DIGU), m(3_575_400, "FT8 -10 dB", null))
        assertEquals(SpotTune(3_575_000, Modes.DIGU), m(3_575_400, "FT4", null))
        assertEquals(SpotTune(7_047_500, Modes.DIGU), m(7_048_000, "FT4", null))
        assertEquals(SpotTune(14_078_600, Modes.DIGU), m(14_078_600, "JS8", null))
        assertEquals(SpotTune(29_600_000, Modes.FM), m(29_600_000, "FM", SegKind.PHONE))
        assertEquals(SpotTune(29_600_000, Modes.FM), m(29_600_000, "", SegKind.PHONE))
        assertEquals(SpotTune(14_200_000, Modes.USB), m(14_200_000, "tnx fm VE7", SegKind.PHONE))
        assertEquals(SpotTune(14_200_000, Modes.USB), m(14_200_000, "i am qrv", SegKind.PHONE))
        assertEquals(SpotTune(50_110_000, Modes.USB), m(50_110_000, "tnx fm EM12", SegKind.PHONE))
        assertEquals(SpotTune(50_095_000, Modes.CWU), m(50_095_000, "599 fm JA", SegKind.CW))
        assertEquals(SpotTune(52_525_000, Modes.FM), m(52_525_000, "FM", SegKind.PHONE))
        assertEquals(SpotTune(3_573_000, Modes.DIGU), m(3_575_400, "", SegKind.DIGITAL))
        assertEquals(SpotTune(14_074_000, Modes.DIGU), m(14_075_500, "digi", null))
        assertEquals(SpotTune(14_080_000, Modes.DIGU), m(14_081_000, "", SegKind.DIGITAL))
        assertEquals(SpotTune(3_885_000, Modes.AM), m(3_885_000, "AM net", SegKind.PHONE))
        assertEquals(SpotTune(3_885_000, Modes.SAM), m(3_885_000, "AM net", SegKind.PHONE, Modes.SAM))
        assertEquals(SpotTune(9_400_000, null), m(9_400_000, "", null))
    }

    fun rows() {
        val x = floatArrayOf(100f, 110f, 120f, 130f, 400f)
        val r = SpotRows.place(x, FloatArray(5) { 60f }, 3, 2f)
        assertEquals(listOf(0, 1, 2, -1, 0), r.toList())
        val rnd = java.util.Random(1)
        val xs = FloatArray(200) { rnd.nextFloat() * 2000 }
        val ws = FloatArray(200) { 40 + rnd.nextFloat() * 60 }
        val p = SpotRows.place(xs, ws, 4, 2f)
        for (i in xs.indices) for (j in 0 until i) if (p[i] >= 0 && p[i] == p[j]) assertTrue(abs(xs[i] - xs[j]) >= (ws[i] + ws[j]) / 2 + 2f)
    }

    private class Got {
        val states = CopyOnWriteArrayList<LinkState>()
        val lines = CopyOnWriteArrayList<String>()
        val text = StringBuffer()
    }
    private fun link(g: Got, port: Int, quiet: Int = 5000, retry: Long = 150) = LineLink("k", "VE7TEST", quiet, { Socket("127.0.0.1", port) },
        { g.states += it }, { g.text.append(it) }, { g.lines += it }, retry)

    fun connection() {
        ServerSocket(0).use { srv ->
            val g = Got()
            val l = link(g, srv.localPort)
            assertFalse(l.send("early"))
            l.start()
            var c = srv.accept()
            var r = c.getInputStream().bufferedReader(Charsets.ISO_8859_1)
            assertEquals("VE7TEST", r.readLine())
            val o = c.getOutputStream()
            o.write("login: ".toByteArray()); o.flush()
            assertTrue(until { g.text.toString() == "login: " })       // seen though the line isn't finished
            o.write("\r\n".toByteArray()); o.write(rbnLine.substring(0, 20).toByteArray()); o.flush(); Thread.sleep(50)
            o.write((rbnLine.substring(20) + "\r\n\r\n" + dxLine + "\n").toByteArray()); o.flush()
            assertTrue(until { g.lines.size == 3 })
            assertEquals(listOf("login: ", rbnLine, dxLine), g.lines.toList())
            assertEquals(LinkState.CONNECTED, g.states.last())
            assertTrue(l.send("sh/dx 20")); assertEquals("sh/dx 20", r.readLine())
            // the server goes away: connects again by itself
            c.close()
            c = srv.accept()
            r = c.getInputStream().bufferedReader(Charsets.ISO_8859_1)
            assertEquals("VE7TEST", r.readLine())
            assertTrue(until { g.states.last() == LinkState.CONNECTED })
            assertTrue(LinkState.FAILED in g.states)
            // stopped: it closes, and says nothing more
            l.stop()
            assertNull(r.readLine())
            val n = g.states.size
            Thread.sleep(500)
            assertEquals(n, g.states.size)
            assertFalse(l.send("late"))
            c.close()
        }
    }

    fun quietServerAndNoServer() {
        ServerSocket(0).use { srv ->
            val g = Got()
            val l = link(g, srv.localPort, quiet = 200)
            l.start()
            val a = srv.accept(); val b = srv.accept()   // silence: the second connection is the retry
            l.stop(); a.close(); b.close()
        }
        val port = ServerSocket(0).use { it.localPort }
        val g = Got()
        val l = link(g, port)
        l.start()
        assertTrue(until { g.states.count { it == LinkState.FAILED } >= 2 })
        l.stop()
        val h = Got()
        val k = LineLink("k", "X", 1000, { throw NoInternet() }, { h.states += it }, {}, {}, 50)
        k.start()
        assertTrue(until { LinkState.NO_INTERNET in h.states })
        k.stop()
    }

    /** A contest: the whole Reverse Beacon Network at once. */
    fun fast() {
        val s = SpotStore()
        val t = System.nanoTime()
        repeat(60_000) {
            val l = "DX de W3LPL-#:    ${14000 + it % 300}.${it % 10}  K${it % 1500}ABC          CW    22 dB  28 WPM  CQ      1832Z"
            s.add(DxLine.parse(l)!!, SpotSource.RBN, it.toLong(), 900_000)
            if (it % 200 == 0) s.list(it.toLong())
        }
        val ms = (System.nanoTime() - t) / 1_000_000
        assertTrue("$ms ms", ms < 10_000)
    }
}
