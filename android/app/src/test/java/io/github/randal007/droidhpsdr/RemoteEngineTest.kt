// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/**
 * The phone's remote engine on the PC, against droidhpsdr-server on deskHPSDR's simulator.
 * Run by tools/host-test/remote_test.py (inside its own network): java -cp ... RemoteEngineTestKt HOST PORT KEY
 * (the classpath: cd android; ./gradlew remoteTestClasspath).
 */
fun main(args: Array<String>) {
    RemoteEngine.log = { println("   log: $it") }
    val (host, port, key) = Triple(args[0], args[1].toInt(), args[2])
    var bad = 0
    var n = 0
    fun ck(what: String, ok: Boolean, info: Any? = "") {
        n++
        if (!ok) bad++
        println((if (ok) "PASS " else "FAIL ") + "phone: " + what + (if (info != "") "   [$info]" else ""))
    }
    fun until(ms: Long = 5000, ok: () -> Boolean): Boolean {
        val end = System.currentTimeMillis() + ms
        while (System.currentTimeMillis() < end) { if (ok()) return true; Thread.sleep(20) }
        return ok()
    }
    val st = DoubleArray(27)
    lateinit var cur: RemoteEngine   // not Engines: that would load the phone's native library
    fun s(i: Int): Double { cur.status(st); return st[i] }

    try {
        val r = runCatching { RemoteEngine.connect(host, port, "AAAA AAAA AAAA AAAA", "kt test", "home WiFi") }
        ck("a wrong key is refused", (r.exceptionOrNull() as? RemoteEngine.Refused)?.code == "key", r.exceptionOrNull())
        ck("a key that isn't 16 letters is refused before connecting",
            (runCatching { RemoteEngine.connect(host, port, "short", "kt test", "x") }.exceptionOrNull() as? RemoteEngine.Refused)?.code == "key")

        var e = RemoteEngine.connect(host, port, key, "kt test ABCD", "home WiFi")
        cur = e
        ck("the right key connects", e.gone == null)
        val err = e.start(0, 0, 0.0, false, 0, 0, 0, null, "")
        ck("start: the server's radio runs", err == "" && s(0) == 1.0, err)
        ck("the lists: bands, filters, IO board info", e.bands().isNotBlank() && e.filters(1).isNotBlank() && e.hl2Info().isNotBlank())
        val dv = DoubleArray(256)
        ck("dsp and tx values", until { e.dspGet(dv) > 0 } && e.txGet(DoubleArray(256)) > 0)
        ck("the server's link check of its HL2 (the radio dot)", until { e.net.size == 30 && e.net[22] == 1.0 })
        ck("status lines come steadily (the server dot)", until { e.lastStatusAt > 0 } && e.statusGapMs < 1000)

        e.setFrequency(7074000)
        ck("setFrequency shows at once (before the server answers)", s(1) == 7074000.0)
        Thread.sleep(400)
        ck("...and the server has it", until { s(1) == 7074000.0 })

        // no jumping back: tune A then B quickly; once B shows, A never comes back
        e.setFrequency(7100000); e.setFrequency(7200000)
        var back = false
        val end = System.currentTimeMillis() + 1500
        while (System.currentTimeMillis() < end) { if (s(1) != 7200000.0) back = true; Thread.sleep(5) }
        ck("no jumping back while the server catches up", !back)

        e.setMode(0)
        ck("setMode LSB", until { s(2) == 0.0 })
        e.txSet(0, 1.0)
        Thread.sleep(500)
        val tv = DoubleArray(256); e.txGet(tv)
        ck("Transmit enabled stays off: receive only", tv[0] == 0.0)
        ck("xvtrSet answers (a transverter band)", e.xvtrSet(0, "2m TV", 144000000, 148000000, 116000000, 0, 0, true, 53.0))
        ck("...and the list shows it", until(3000) { e.xvtrGet().contains("2m TV") }, e.xvtrGet().take(80))
        ck("xvtrSet with no title removes it", e.xvtrSet(0, "", 0, 0, 0, 0, 0, true, 53.0) && until(3000) { !e.xvtrGet().contains("2m TV") })

        // the link drops without a goodbye, the same phone comes back: it takes over, the radio keeps running
        val e2 = RemoteEngine.connect(host, port, key, "kt test ABCD", "home WiFi")
        cur = e2
        ck("the same phone again takes over; the radio keeps running", until { e.gone != null } && until { s(0) == 1.0 && s(1) == 7200000.0 }, s(1))
        e = e2
        e.stop()
        ck("stop: the link closes", e.gone != null)
        Thread.sleep(500)
        e = RemoteEngine.connect(host, port, key, "kt test ABCD", "home WiFi")
        cur = e
        ck("connect again: the radio is stopped (the server let go)", until { e.radioState == "stopped" }, e.radioState)
        e.close()
    } catch (t: Throwable) {
        bad++
        println("FAIL phone: $t")
        t.printStackTrace(System.out)
    }
    println("PHONE: ${n - bad}/$n")
    kotlin.system.exitProcess(if (bad > 0) 1 else 0)
}
