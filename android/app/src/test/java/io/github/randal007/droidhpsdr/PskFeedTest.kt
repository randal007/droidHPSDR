// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** PSK Reporter's feed on the PC against a made-up server: cd android; ./gradlew pskTest */
fun main() {
    var bad = 0
    var all = 0
    fun check(ok: Boolean, what: String) { all++; if (!ok) { bad++; println("FAIL $what") } }
    fun js(sc: String, rc: String, rl: String, rp: Int = -12, b: String = "20m", md: String = "FT8") =
        """{"sq":1,"f":14075076,"md":"$md","rp":$rp,"t":1794157439,"sc":"$sc","sl":"CN89","rc":"$rc","rl":"$rl","sa":1,"ra":2,"b":"$b"}"""
    fun r(j: String) = PskFeed.report(j, "K1ABC", "20m", "FT8")
    check(r(js("K1ABC", "W9XYZ", "en52ab")) == HeardYou("W9XYZ", "EN52AB", -12, 1794157439), "a report")
    check(r(js("K1ABC", "PJ4.W9XYZ", "FK52AB34"))?.let { it.call to it.grid } == ("PJ4/W9XYZ" to "FK52AB"), "a call with a stroke, a long grid")
    check(r(js("K2ABC", "W9XYZ", "EN52")) == null, "someone else's")
    check(r(js("K1ABC", "K1ABC", "FN42")) == null, "yourself")
    check(r(js("K1ABC", "W9XYZ", "")) == null, "no grid")
    check(r(js("K1ABC", "W9XYZ", "EN52", b = "40m")) == null, "another band")
    check(r("{}") == null && r("") == null, "nothing in it")

    // the server: takes CONNECT and SUBSCRIBE, sends two reports in one go cut in an odd place, answers pings, hangs up
    val srv = ServerSocket(0)
    val asked = LinkedBlockingQueue<String>()
    val pings = LinkedBlockingQueue<Int>()
    fun pub(j: String): ByteArray { val t = "pskr/x".toByteArray(); val b = byteArrayOf(0, t.size.toByte()) + t + j.toByteArray(); return byteArrayOf(0x30, (b.size and 127 or 128).toByte(), (b.size shr 7).toByte()) + b }
    Thread {
        repeat(2) { round ->
            srv.accept().use { s ->
                val i = s.getInputStream(); val o = s.getOutputStream()
                fun pkt(): Pair<Int, ByteArray> { val h = i.read(); val n = i.read(); return h to i.readNBytes(maxOf(n, 0)) }
                check(pkt().let { it.first == 0x10 && String(it.second, 2, 4) == "MQTT" }, "hello")
                o.write(byteArrayOf(0x20, 2, 0, 0)); o.flush()
                val q = pkt()
                asked.add(String(q.second, 4, q.second.size - 5))
                o.write(byteArrayOf(0x90.toByte(), 3, 0, 1, 0))
                val both = pub(js("K1ABC", "W${round}XYZ", "EN52")) + pub(js("K1ABC", "G4ABC", "IO91"))
                o.write(both, 0, 77); o.flush(); Thread.sleep(150)
                o.write(both, 77, both.size - 77); o.flush()
                if (pkt().first == 0xC0) pings.add(round)
                o.write(byteArrayOf(0xD0.toByte(), 0)); o.flush()
            }
        }
    }.apply { isDaemon = true; start() }
    val got = LinkedBlockingQueue<HeardYou>()
    val states = LinkedBlockingQueue<LinkState>()
    val f = PskFeed("k", "k1abc", "20m", "FT8", { Socket("127.0.0.1", srv.localPort) }, { states.add(it) }, { got.add(it) }, retryMs = 200, pingMs = 300)
    f.start()
    val calls = List(4) { got.poll(8, TimeUnit.SECONDS)?.call }
    check(calls == listOf("W0XYZ", "G4ABC", "W1XYZ", "G4ABC"), "reports, and again after it broke: $calls")
    check(asked.peek() == "pskr/filter/v2/20m/FT8/K1ABC/#", "asks for ${asked.peek()}")
    check(pings.poll(5, TimeUnit.SECONDS) == 0, "pings")
    f.stop()
    val st = states.toList()
    check(st.take(4) == listOf(LinkState.CONNECTING, LinkState.CONNECTED, LinkState.FAILED, LinkState.CONNECTING), "states $st")
    Thread.sleep(400)
    check(states.size == st.size, "says nothing after stop")
    println("PSK Reporter: ${all - bad}/$all")
    kotlin.system.exitProcess(if (bad > 0) 1 else 0)
}
