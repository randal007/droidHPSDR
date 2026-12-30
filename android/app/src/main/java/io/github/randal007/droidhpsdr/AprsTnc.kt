// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.flow.MutableStateFlow
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.Executors

/**
 * APRS over VARA HF's packets (docs/APPS-PLAN.md): the radio and the modem for APRSdroid, which has the map, the messages and the rest. To it this is a TNC:
 * "TNC (KISS)" over TCP/IP, 127.0.0.1:8001, only on this phone. The packets go to the core as app lines (apps/aprs/aprs_app.c), so Direct and Remote are the same.
 * It goes on while APRSdroid is in front: its poll is a clock of its own, not the screen's. Nothing is sent until you allow it, each time it's opened, and then only
 * packets with your own callsign: APRSdroid can pass on other people's too. Main thread, but for the port's.
 */
internal object AprsTnc {
    private const val ID = "aprs"
    const val PORT = 8001
    private const val MOST = 300

    enum class Went { HEARD, WAITS, SENT, NOT }
    class Line(val at: Long, val ax: Ax, val snr: Double?, went: Went) {
        val says = AprsText.says(ax)
        /** Whose it is; ax.from only passed it on, if that's another. */
        val who = says.by.ifEmpty { ax.from }
        val id = ++made
        var went by mutableStateOf(went)            // a row in the list follows it
            internal set
    }
    /** That one is going out now. */
    fun onAir(l: Line) = onAir && l.went == Went.WAITS && lines.firstOrNull { it.went == Went.WAITS } === l
    /** Heard and sent, the newest last. */
    val lines = ArrayList<Line>()
    /** Where a station said it is, the last time. */
    val places = HashMap<String, Pair<Double, Double>>()
    /** Our overs, seconds of the radio's side, for the waterfall; an end of 0: it's going on. */
    val overs = ArrayList<DoubleArray>()
    var heard by mutableIntStateOf(0)
        private set
    var sent by mutableIntStateOf(0)
        private set
    /** When APRSdroid's last packet came. */
    var lastFrom by mutableStateOf(0L)
        private set
    /** Something changed: the screen follows. */
    val version = mutableIntStateOf(0)
    val note = MutableStateFlow("" to 0L)
    fun say(t: String) { note.value = t to System.currentTimeMillis() }

    var ready by mutableStateOf(false)
        private set
    var trouble by mutableStateOf("")
        private set
    /** Programs on the port: the APRS app is there. */
    var programs by mutableIntStateOf(0)
        private set
    var waiting by mutableIntStateOf(0)
        private set
    /** You allowed it to send. */
    var may by mutableStateOf(false)
        private set
    var now by mutableStateOf(WlNow())
        private set
    /** A packet is on the air: the core's word. The modem's own PTT stays on to the end of one that was cut off. */
    var onAir by mutableStateOf(false)
        private set

    private var isOpen = false
    private var openedAt = 0L
    private var next = 0
    private var made = 0L
    private val out = HashMap<String, Line>()      // what the core hasn't told the end of
    private val main = Handler(Looper.getMainLooper())
    private fun changed() { version.intValue++ }
    private fun cmd(t: String) = engine.appCmd(ID, t)
    private val me get() = Ax.base(Spots.call.value)

    fun open() {
        if (isOpen) return
        isOpen = true
        AppRadio.open(near = 20, own = ID, ritOff = true) { AprsText.DIALS }
        begin()
        port.start()
        main.post(clock)
    }
    private fun begin() {
        ready = false; trouble = ""; may = false; waiting = 0; now = WlNow(); onAir = false
        overs.clear()
        out.values.forEach { it.went = Went.NOT }
        out.clear()
        openedAt = SystemClock.elapsedRealtime()
        engine.appOn(ID, true)
        changed()
    }
    fun close() {
        if (!isOpen) return
        isOpen = false
        main.removeCallbacks(clock)
        port.stop()
        engine.appOn(ID, false)                    // off the air at once
        may = false; ready = false; programs = 0; waiting = 0; onAir = false
        out.values.forEach { it.went = Went.NOT }
        out.clear()
        AppTx.ask = null
        AppRadio.close()
    }
    /** Remote connected or gone (any thread): it may not send any more, until you say so again. */
    fun engineChanged() {
        if (engine !== Native) Native.appOn(null, false)
        main.post { if (isOpen) { AppTx.ask = null; val was = may; begin(); if (was) say("The connection changed: TX is off") } }
    }

    /** Lets APRSdroid's packets out, or not. */
    fun send(on: Boolean) {
        if (!on) { may = false; cmd("may\t0"); return }
        if (!ready) { say(trouble.ifEmpty { "Not ready yet" }); return }
        AppTx.ready(::say) { if (isOpen && ready) { may = true; cmd("may\t1") } }
    }
    var clears by mutableStateOf(0)
        private set
    fun clear() { lines.removeAll { it.went != Went.WAITS }; clears++; changed() }

    private val clock = object : Runnable {
        override fun run() {
            if (!isOpen) return
            poll()
            main.postDelayed(this, 120)
        }
    }
    private fun poll() {
        AppRadio.setUp()
        engine.awfTake().let { if (it.isNotEmpty()) AudioWaterfallState.push(it) }
        for (l in engine.appTake(ID).split('\n')) if (l.isNotEmpty()) line(l.split('\t'))
        if (!ready && trouble.isEmpty() && SystemClock.elapsedRealtime() - openedAt > 12_000) trouble = when { !Radio.running -> ""; engine !== Native -> "No answer from the server: does it have the newest version?"; else -> "The modem doesn't answer" }
    }

    private fun line(f: List<String>) {
        when (f[0]) {
            "m" -> { ready = f.getOrNull(1) == "1"; trouble = if (ready) "" else "The modem couldn't start: ${f.getOrElse(2) { "" }}" }
            "v" -> WlNow.of(f)?.let { n ->
                val last = overs.lastOrNull()?.takeIf { it[1] == 0.0 }
                if (onAir && last == null) { overs.add(doubleArrayOf(n.t, 0.0)); while (overs.size > 20) overs.removeAt(0) }
                if (!onAir && last != null) last[1] = n.t
                now = n
            }
            "t" -> onAir = f.getOrNull(1) == "1"       // its "v" comes right behind it
            "q" -> waiting = f.getOrNull(1)?.toIntOrNull() ?: 0
            "k" -> {
                val x = f.getOrNull(3)?.let(Kiss::unhex) ?: return
                if (x.size < 2 || x[0].toInt() != 0) return        // VARA's own other kinds: no APRS program reads them
                val p = x.copyOfRange(1, x.size)
                port.give(Kiss.frame(p))
                Ax.of(p)?.let { keep(Line((f[1].toDoubleOrNull() ?: 0.0).toLong(), it, f[2].toDoubleOrNull(), Went.HEARD)); heard++ }
            }
            "s" -> { out.remove(f.getOrNull(1))?.went = if (f.getOrNull(2) == "1") { sent++; Went.SENT } else Went.NOT; changed() }
            "e" -> {
                may = false
                AppTx.why(f.getOrNull(1)?.toIntOrNull() ?: 0, 1500, "APRS").let { if (it.isNotEmpty()) say("$it. TX is off") }
            }
        }
    }
    private fun keep(l: Line) {
        lines.add(l)
        if (l.says.lat != null && l.says.lon != null && l.says.kind != AprsKind.OBJECT) places[l.who] = l.says.lat to l.says.lon      // an object is somewhere else than who tells of it
        while (lines.size > MOST) lines.removeAt(0)
        changed()
    }

    /** A packet from APRSdroid. */
    private fun from(x: ByteArray) {
        if (!isOpen) return
        val p = Ax.of(x) ?: return
        lastFrom = System.currentTimeMillis()
        val l = Line(System.currentTimeMillis() / 1000, p, null, Went.NOT)
        keep(l)
        when {
            me.isEmpty() -> say("Your callsign is missing: Apps → My station")
            Ax.base(p.from) != me -> say("Not sent: it's from ${p.from}, and you're $me")
            !may -> say("Not sent: TX is off, tap TX enable")
            else -> {
                l.went = Went.WAITS
                val id = "${++next}"
                out[id] = l
                cmd("send\t$id\t${Kiss.hex(x)}")
            }
        }
    }

    // ---- the TNC
    private val port = object {
        private inner class Client(val s: Socket) {
            val writer = Executors.newSingleThreadExecutor { Thread(it, "aprs-port-out").apply { isDaemon = true } }
            fun give(x: ByteArray) { try { writer.execute { try { s.getOutputStream().write(x) } catch (_: IOException) { end() } } } catch (_: java.util.concurrent.RejectedExecutionException) {} }
            fun end() { try { s.close() } catch (_: IOException) {}; writer.shutdownNow(); if (clients.remove(this)) count() }
        }
        private val clients = CopyOnWriteArrayList<Client>()
        @Volatile private var server: ServerSocket? = null
        private fun count() { main.post { programs = if (isOpen) clients.size else 0 } }
        private val alive = object : Runnable { override fun run() { give(Kiss.ALIVE); main.postDelayed(this, 30_000) } }

        fun start() {
            val s = ServerSocket()
            server = s
            Thread({
                try {
                    s.reuseAddress = true
                    s.bind(InetSocketAddress(InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1)), PORT), 4)
                } catch (e: IOException) {
                    Log.e("droidHPSDR", "aprs: port $PORT: $e")
                    main.post { if (server === s) say("Another program on this phone has port $PORT: the APRS app can't connect") }
                    return@Thread
                }
                while (true) {
                    val c = try { Client(s.accept()) } catch (_: IOException) { break }
                    clients.add(c)
                    if (server !== s) { c.end(); break }
                    count()
                    Thread({
                        val r = Kiss.Reader()
                        val b = ByteArray(2048)
                        try { while (true) { val n = c.s.getInputStream().read(b); if (n < 0) break; for (x in r.feed(b, n)) main.post { from(x) } } } catch (_: IOException) {}
                        c.end()
                    }, "aprs-port-in").apply { isDaemon = true }.start()
                }
            }, "aprs-port").apply { isDaemon = true }.start()
            main.postDelayed(alive, 30_000)
        }
        fun stop() {
            main.removeCallbacks(alive)
            val s = server
            server = null
            try { s?.close() } catch (_: IOException) {}
            clients.toList().forEach { it.end() }
        }
        fun give(x: ByteArray) = clients.forEach { it.give(x) }
    }
}
