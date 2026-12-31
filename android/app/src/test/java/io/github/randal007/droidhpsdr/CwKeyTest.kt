// droidHPSDR - GPL v3 or later.
// The phone's side of a CW keyer in Remote (CwKey.kt, RemoteEngine.kt) on the PC. Alone: its packets. With "host port key":
// keys the Morse on stdin's line ("ms down ms up ...") through a real server; the host test cwnet measures it at the radio.
package io.github.randal007.droidhpsdr

import java.nio.ByteBuffer
import java.nio.ByteOrder

private var bad = 0
private var n = 0
private fun ck(name: String, ok: Boolean, info: Any? = null) { n++; if (!ok) bad++; println((if (ok) "PASS " else "FAIL ") + name + (if (info != null) "   [$info]" else "")) }
private fun until(ms: Long = 5000, f: () -> Boolean): Boolean { val e = System.nanoTime() + ms * 1_000_000; while (System.nanoTime() < e) { if (f()) return true; Thread.sleep(5) }; return f() }

private const val W = "|-1|-1|-1|-1|-1|-1|-1|-1|-1|-1|-1|-1|"
private fun b(vararg v: Int) = ByteArray(v.size) { v[it].toByte() }

private fun packets() {
    val out = ArrayList<ByteArray>()
    val heard = ArrayList<String>()
    val tone = object : CwKey.Tone { override fun ready() {}; override fun key(down: Boolean) { heard += if (down) "on" else "off" }; override fun close() { heard += "close" } }
    val k = CwKey({ "1|9|18|1|125|0|0${W}PTT (CW Keyer)\n1|-1|17|1|124|0|0${W}CW Key (Keyer)\n2|0|5|1|124|1|0${W}CW Key (Keyer)\n2|1|40|1|124|0|0${W}CW Key (Keyer)\n1|0|20|1|1|0|0${W}Lock" }, { true }, { tone }) { synchronized(out) { out += it } }
    fun last() = ByteBuffer.wrap(synchronized(out) { out.last() }).order(ByteOrder.LITTLE_ENDIAN)
    fun number() = last().getInt(15)
    k.bytes(0, b(0x99, 18, 100), 0, 3, 0); ck("a controller not there: nothing", synchronized(out) { out.isEmpty() })
    k.open(0); Thread.sleep(100); ck("a keyer there: packets before the first press", synchronized(out) { out.size } in 1..2)
    val t = System.nanoTime() - 7_000_000
    k.bytes(0, b(0xF8, 0x99, 18), 0, 3, t); k.bytes(0, b(0xFE, 100), 0, 2, t)
    ck("a note in pieces, a clock tick in it: PTT, its first press", number() == 1 && last().get(2).toInt() == 5)
    ck("...with the time it came, not the time it's sent", last().getInt(20) in 7000..30000 && last().get(24).toInt() == 3, last().getInt(20))
    k.bytes(0, b(0x99, 17, 100, 17, 0), 0, 5, 0)
    ck("the status byte left out; velocity 0 is the release; any channel", number() == 3 && last().get(2).toInt() == 5 && heard == listOf("on", "off"), heard)
    k.bytes(0, b(0x90, 18, 100, 0x90, 20, 100, 0x90, 99, 9, 0xB1, 5, 0), 0, 12, 0); ck("another channel, another note, another control: nothing", number() == 3)
    k.bytes(0, b(0xB0, 5, 0), 0, 3, 0); ck("an inverted control: 0 is down", number() == 4 && last().get(2).toInt() == 7)
    k.pairs = true; ck("\"Ignore controller pairs\" switched on: what is down is let go", number() == 6 && last().get(2).toInt() == 4 && heard.last() == "off")
    k.bytes(0, b(0xB1, 40, 9), 0, 3, 0); ck("...and 32-63 don't key", number() == 6); k.pairs = false; k.bytes(0, b(0x99, 18, 9, 17, 9), 0, 5, 0)
    k.gone(0); ck("it's pulled out: key and PTT up", number() == 10 && last().get(2).toInt() == 8 && heard.last { it != "close" } == "off", number())
    k.open(0); repeat(20) { k.bytes(0, b(0x90, 17, 100, 0x80, 17, 0), 0, 6, 0) }
    ck("the last 12 in every packet", last().get(19).toInt() == 12 && synchronized(out) { out.last().size } == 20 + 60)
    k.learn(true); val c = number(); k.bytes(0, b(0x90, 17, 100), 0, 3, 0); ck("nothing while a control is learnt", number() == c); k.learn(false)
    k.close(); ck("closed: the sidetone too", until { heard.last() == "close" })
}

fun main(a: Array<String>) {
    if (a.size < 3) packets() else {
        RemoteEngine.log = { println("  $it") }
        var ready = 0; val keyed = ArrayList<Boolean>()
        RemoteEngine.sideTone = object : RemoteEngine.Companion.SideTone { override fun ready(hz: Int, level: Int) { ready = hz }; override fun key(down: Boolean) { keyed += down }; override fun close() {} }
        val e = RemoteEngine.connect(a[0], a[1].toInt(), a[2], "cw kt", "home WiFi")
        ck("the radio starts", e.start(14050000, 4, 20.0, true, 48000, 512, 20, null, "") == "")
        e.txSet(0, 1.0); e.setMode(4); e.setFrequency(14050000); e.txSet(4, 100.0); e.midiSet(0, 1.0); e.midiOpen(0)
        val s = DoubleArray(27)
        ck("CW, and the keyer's notes known", until { e.status(s); s[2] == 4.0 && "CW Key (Keyer)" in e.midiList() && "PTT (CW Keyer)" in e.midiList() })
        Thread.sleep(1500); println("GO"); System.out.flush()
        val ms = readln().trim().split(" ").map { it.toDouble() }
        val t0 = System.nanoTime()
        fun at(t: Double, vararg v: Int) {
            val due = t0 + (t * 1e6).toLong()
            while (System.nanoTime() < due) Thread.sleep(0, 200_000)
            e.midiBytes(0, b(*v), 0, v.size, due)   // the time Android's MIDI gives it
        }
        at(0.0, 0x90, 18, 64)
        ms.forEachIndexed { i, t -> at(50 + t, if (i % 2 == 0) 0x90 else 0x80, 17, 64) }
        at(50 + ms.last() + 100, 0x80, 18, 0)
        Thread.sleep(800)
        ck("the phone's sidetone: at the server's pitch, every press and release", ready in 100..1000 && keyed.size == ms.size && keyed.withIndex().all { it.value == (it.index % 2 == 0) }, "$ready Hz, ${keyed.size}")
        println("DONE"); System.out.flush(); readlnOrNull(); e.close()
    }
    println("CWKEY: ${n - bad}/$n")
    kotlin.system.exitProcess(if (bad > 0) 1 else 0)
}
