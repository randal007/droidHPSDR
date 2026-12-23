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

        // the waterfall by UDP: rows put back together and handed on, the simulator's 14.1 MHz carrier in them
        var lastRow: Triple<FloatArray, Double, Double>? = null
        RemoteEngine.onRow = { db, w, f, h -> lastRow = Triple(db.copyOf(w), f, h) }
        e.setFrequency(14074000); e.setZoom(2); e.rowsQuality(2048, 30)
        ck("waterfall rows come by UDP", until(6000) { e.rowsGot >= 10 }, e.rowsGot)
        ck("...at the new frequency, two screens wide", until(5000) { lastRow?.let { it.second > 13.8e6 && it.first.size == 4096 } == true },
            lastRow?.let { "${it.second.toLong()} ${it.first.size}" })
        val (row, f0, hz) = lastRow!!
        val top = row.indices.maxByOrNull { row[it] }!!
        val f = f0 + (top + 0.5) * hz
        ck("...the 14.1 MHz carrier where it is, well above the noise", Math.abs(f - 14.1e6) < 3000 && row[top] > -100, "${f.toLong()} ${row[top]}")
        val g0 = e.rowsGot; Thread.sleep(2000)
        ck("...about 30 rows a second", (e.rowsGot - g0) in 45..70, (e.rowsGot - g0) / 2.0)
        RemoteEngine.onRow = null

        // the sound: Opus packets by UDP while PHONE is on, handed on with their numbers; playing switched with it
        val nums = java.util.concurrent.ConcurrentLinkedQueue<Long>()
        var soundOn: Boolean? = null
        RemoteEngine.onSound = { sq, d, o, n -> if (n in 1..400 && o == 6 && d.size >= o + n) nums.add(sq) }
        RemoteEngine.onSoundOn = { soundOn = it }
        e.setPhoneAudio(true)
        ck("PHONE on: the player is switched on", soundOn == true)
        ck("...sound packets come and are handed on", until(6000) { nums.size >= 50 }, nums.size)
        val n0 = nums.size; Thread.sleep(2000)
        val got = nums.toList()
        ck("...50 a second, numbered in order", (got.size - n0) in 90..110 && got.zipWithNext().all { (a, b) -> b == a + 1 },
            "${(got.size - n0) / 2.0}/s")
        e.setPhoneAudio(false)
        ck("PHONE off: the player is switched off", soundOn == false)
        Thread.sleep(600); val m0 = nums.size; Thread.sleep(1000)
        ck("...and the sound stops", nums.size - m0 <= 1, nums.size - m0)
        e.setPhoneAudio(true)
        RemoteEngine.onSound = null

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

        // the FT8 transmitter (link 10): commands over, its state back; Transmit is off here, so nothing can go out
        e.ft8Cmd("opts\tVE7XYZ\tCN89\t1\t6\t1500\t0\t\t0"); e.ft8On(true); e.ft8Cmd("call\t120015\t900\t-7\tCQ K1ABC FN42"); e.ft8Cmd("off")
        fun ft(i: Int) = e.ft8TxState().split('\t').getOrNull(i)
        ck("FT8 transmit: a call goes over, its state comes back", until(3000) { ft(7) == "K1ABC VE7XYZ CN89" && ft(0) == "0" && ft(3) == "K1ABC" }, e.ft8TxState())
        e.ft8On(false)
        ck("...FT8 closed: nobody left to call", until(3000) { ft(3) == "" && ft(7) == "" }, e.ft8TxState())
        val js = StringBuilder()
        e.js8Cmd("set\tcall\tVE7XYZ"); e.js8On(true); e.js8Cmd("snap"); e.js8Cmd("preview\t3\tW1ABC HELLO")
        ck("JS8: what it says comes over, and a preview", until(5000) { js.append(e.js8Take()); "snapend\n" in js && "\np\t3\t1\t" in js }, js.takeLast(200).toString())
        e.js8On(false)
        val ws = StringBuilder()
        e.wsprOn(true); e.wsprCmd("set\tVE7XYZ\tCN89\t1500\t500\t-1")
        ck("WSPR: what it says comes over", until(3000) { ws.append(e.wsprTake()); "t\t0\t0\t0\t500\t27\t" in ws }, ws)
        e.wsprOn(false)
        val ap = StringBuilder()
        e.appOn("psk", true); e.appCmd("psk", "hz\t1234")
        ck("a newer app: what it says comes over", until(3000) { ap.append(e.appTake("psk")); "s\t0\t1234\t" in ap }, ap)
        e.appOn("psk", false)

        // remote voice (7d): PTT held for a second goes out as signed mic packets (a stand-in mic: 1-byte Opus
        // frames every 20 ms); the remote test checks the server took them, saw PTT and the release (receive only:
        // it can't key)
        var micStarted = false; var micStopped = false
        RemoteEngine.mic = object : RemoteEngine.Companion.MicSource {
            @Volatile var on = false
            override fun start(): Boolean { on = true; micStarted = true; return true }
            override fun next(buf: ByteArray, timeoutMs: Int): Int {
                if (!on) return -1
                Thread.sleep(20); buf[0] = 0xF8.toByte(); return 1
            }
            override fun stop() { on = false; micStopped = true }
        }
        val pttEnd = System.currentTimeMillis() + 1000
        while (System.currentTimeMillis() < pttEnd) { e.txSet(2, 1.0); Thread.sleep(250) }
        e.txSet(2, 0.0)
        ck("PTT in remote: the mic runs while it's held, and mic packets go out", until(2000) { micStopped } && micStarted && e.micSent >= 40, e.micSent)
        Thread.sleep(300)
        println("MICTEST sent ${e.micSent}")

        // the link drops without a goodbye, the same phone comes back: it takes over, the radio keeps running
        val e2 = RemoteEngine.connect(host, port, key, "kt test ABCD", "home WiFi")
        cur = e2
        ck("the same phone again takes over; the radio keeps running", until { e.gone != null } && until { s(0) == 1.0 && s(1) == 7200000.0 }, s(1))
        e = e2
        soundOn = true
        e.stop()
        ck("stop: the link closes", e.gone != null)
        ck("...and the player is switched off", soundOn == false)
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
