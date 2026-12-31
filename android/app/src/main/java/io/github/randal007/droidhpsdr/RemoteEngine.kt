// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.util.Log
import java.io.BufferedReader
import java.io.InputStreamReader
import java.io.OutputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetSocketAddress
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.net.Socket
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/**
 * The remote engine (remote section 2b, docs/REMOTE-PLAN.md): the radio runs on droidhpsdr-server,
 * this sends the screens' calls there and answers their questions from a copy the server keeps up to
 * date. The messages: the comment at the top of server/link.c.
 *
 * Nothing here blocks the screens: calls go into a queue a writer thread sends; questions are answered
 * from the copy. Only connect() and start() wait (the service's start thread calls them), and xvtrSet()
 * and midiAssign() a moment for their answer.
 *
 * No jumping back: every call has a number, and every status says the last one the server has done.
 * A value the phone just set (frequency, mode, filter...) is shown as set until the server has done that
 * call, so an older status still on its way can't move it back.
 */
class RemoteEngine private constructor(
    private val sock: Socket,
    private val reader: BufferedReader,
    private val out: OutputStream,
    /** which address answered, for the screen (home WiFi / Tailscale) */
    val via: String,
    /** the session key (section 7a): every line and hi this phone sends is signed with it */
    private val session: ByteArray,
) : Engine {

    /** Why the server said no: version, key, busy, bad; or fake (the server didn't know the key). */
    class Refused(val code: String, val words: String) : Exception("$code: $words")

    companion object {
        const val DROPPED = "The link to the server dropped"
        const val PROTO = 23   // server/link.h LINK_PROTO
        /** Milliseconds that only go forward (not the wall clock, which the phone's time sync may set back: then no
         *  "here" would go out and the server would end a transmission; code review). For lastStatusAt too. */
        fun nowMs(): Long = System.nanoTime() / 1_000_000
        /** At least one line this often: the server ends any transmission after a second without one (section 6). */
        const val HERE_MS = 250L
        const val PORT = 50100
        private const val TAG = "droidHPSDR"
        /** Where it logs: logcat; the PC test (RemoteEngineTest.kt) prints instead. */
        var log: (String) -> Unit = { Log.i(TAG, it) }
        /** Where a finished waterfall row goes (dBm per point, points, Hz at point 0's left edge, Hz per point):
         *  the phone's own droid_rows_push() (Remote.kt), so it's drawn like a row in Direct. */
        @Volatile var onRow: ((FloatArray, Int, Double, Double) -> Unit)? = null
        /** The same for the TX spectrum while transmitting ('T': relative dB, 0 = full drive): Native.txRowPush. */
        @Volatile var onTxRow: ((FloatArray, Int, Double, Double) -> Unit)? = null
        /** The sound (section 4): each Opus packet as it comes (number, bytes, where in them, how many), and
         *  playing on or off (the PHONE chip, the link gone): the phone's remote_sound.c (Remote.kt). */
        @Volatile var onSound: ((Long, ByteArray, Int, Int) -> Unit)? = null
        @Volatile var onSoundOn: ((Boolean) -> Unit)? = null
        /** Remote voice (section 7d): the phone's mic, Native.remoteMic / remoteMicNext (Remote.kt); a stand-in on
         *  the PC test. start(): true = the mic opened (false: silence, PTT still keys). next(): an Opus packet's
         *  length, 0 = none yet, -1 = stopped. */
        interface MicSource { fun start(): Boolean; fun next(buf: ByteArray, timeoutMs: Int): Int; fun stop()
            /** the phone's sound off (on = true) during an over with the HL2+ jack as the mic (link 8) */
            fun mute(on: Boolean) {} }
        @Volatile var mic: MicSource? = null
        /** The sidetone of a CW keyer on the phone (9 B): ready with pitch and level, key, close (Remote.kt: cw_side.c). */
        interface SideTone { fun ready(hz: Int, level: Int); fun key(down: Boolean); fun close() }
        @Volatile var sideTone: SideTone? = null
        /** The mic couldn't open (silence goes out): the screen says so (Remote.kt). */
        @Volatile var onMicTrouble: (() -> Unit)? = null
        /** Transmit.PTT (not referenced: Transmit is Android only) */
        private const val PTT_FIELD = 2
        /** Transmit.MIC_LOCAL: 0 = the HL2+ jack at the radio, 1 = this phone's mic */
        private const val MIC_LOCAL_FIELD = 10

        private fun hex(b: ByteArray) = b.joinToString("") { "%02x".format(it) }

        fun enc(s: String): String {
            val sb = StringBuilder()
            for (b in s.toByteArray()) {
                val v = b.toInt() and 0xff
                if (v <= 0x20 || v == '%'.code || v >= 0x7f) sb.append("%%%02X".format(v)) else sb.append(v.toChar())
            }
            return sb.toString()
        }

        fun dec(s: String): String {
            val o = java.io.ByteArrayOutputStream()
            var i = 0
            val b = s.toByteArray()
            while (i < b.size) {
                if (b[i] == '%'.code.toByte() && i + 3 <= b.size) {
                    o.write(String(b, i + 1, 2).toInt(16)); i += 3
                } else { o.write(b[i].toInt()); i++ }
            }
            return o.toString("UTF-8")
        }

        /** A signer for one thread: the first 16 bytes of HMAC-SHA256(session, msg) as 32 hex digits. */
        internal class Signer(session: ByteArray) {
            private val m = Mac.getInstance("HmacSHA256").apply { init(SecretKeySpec(session, "HmacSHA256")) }
            fun sig(msg: String): String = hex(m.doFinal(msg.toByteArray()).copyOf(16))
            fun raw(b: ByteArray, off: Int, len: Int): ByteArray { m.update(b, off, len); return m.doFinal().copyOf(16) }
        }

        private fun mac(key: String, what: String, a: String, b: String): String {
            val m = Mac.getInstance("HmacSHA256")
            m.init(SecretKeySpec(key.toByteArray(), "HmacSHA256"))
            return hex(m.doFinal("$what $a $b".toByteArray()))
        }

        /** The key as the user typed it: spaces gone, capitals. 16 letters A-Z, 2-7, or null. */
        fun cleanKey(k: String): String? = k.replace(" ", "").uppercase().takeIf { it.matches(Regex("[A-Z2-7]{16}")) }

        /**
         * Connects and checks the key both ways. Blocking: not on the main thread. [name] must stay the
         * same for this phone (the server lets the same phone take over a connection that dropped).
         */
        fun connect(host: String, port: Int, key: String, name: String, via: String, timeoutMs: Int = 4000): RemoteEngine {
            val k = cleanKey(key) ?: throw Refused("key", "the pairing key is 16 letters: droidhpsdr-server --show-key")
            val s = Socket()
            try {
                s.connect(InetSocketAddress(host, port), timeoutMs)
                s.soTimeout = timeoutMs
                s.tcpNoDelay = true
                val r = BufferedReader(InputStreamReader(s.getInputStream(), Charsets.UTF_8), 1 shl 16)
                val o = s.getOutputStream()
                val hi = (r.readLine() ?: throw Refused("bad", "the server hung up")).split(" ")
                if (hi.size != 3 || hi[0] != "droidhpsdr") throw Refused("bad", "that address isn't a DroidHPSDR server")
                val nonceS = hi[2]
                val nonceC = hex(ByteArray(16).also { SecureRandom().nextBytes(it) })
                o.write("hello $PROTO $nonceC ${mac(k, "phone", nonceS, nonceC)} ${enc(name)}\n".toByteArray())
                o.flush()
                val w = (r.readLine() ?: throw Refused("bad", "the server hung up")).split(" ")
                if (w[0] == "refused") throw Refused(w.getOrElse(1) { "?" }, dec(w.getOrElse(2) { "" }))
                if (w.size < 2 || w[0] != "welcome" ||
                    !MessageDigest.isEqual(w[1].toByteArray(), mac(k, "server", nonceC, nonceS).toByteArray())) {
                    throw Refused("fake", "the server doesn't know the key: it isn't yours")
                }
                s.soTimeout = 0
                // 7a: the session key, new every connection and never sent (server/link.c)
                val m = Mac.getInstance("HmacSHA256")
                m.init(SecretKeySpec(k.toByteArray(), "HmacSHA256"))
                val session = m.doFinal("session $nonceS $nonceC".toByteArray())
                return RemoteEngine(s, r, o, via, session).also { it.begin() }
            } catch (e: Exception) {
                runCatching { s.close() }
                throw e
            }
        }
    }

    // ---- the copy of the server's state ----
    @Volatile private var st = DoubleArray(27)
    /** The server's link check of its own link to the HL2 (netcheck.c, NetCheck's order); empty until it comes. */
    @Volatile var net = DoubleArray(0)
        private set
    /** When the last status line came, and the longest wait between two of them in the last 10 s (the "server" dot). */
    @Volatile var lastStatusAt = 0L
        private set
    private val gaps = LongArray(32)    // hold-ups over 200 ms: when, how long (pairs; the reader writes)
    private var gapN = 0
    val statusGapMs: Long get() = synchronized(gaps) {
        val now = nowMs()
        var m = 0L
        for (i in 0 until minOf(gapN, 16)) if (now - gaps[2 * i] < 10_000 && gaps[2 * i + 1] > m) m = gaps[2 * i + 1]
        m
    }
    @Volatile private var ack = 0L
    @Volatile var radioState = ""; private set
    @Volatile var radioWords = ""; private set
    private val lists = ConcurrentHashMap<String, String>()
    @Volatile private var dsp: DoubleArray? = null
    @Volatile private var tx: DoubleArray? = null
    @Volatile private var cat: DoubleArray? = null
    @Volatile private var tci: DoubleArray? = null
    @Volatile private var learned = IntArray(7)
    @Volatile private var refused = 0
    private var refused0 = -1
    private val spots = StringBuilder()
    private val done = ConcurrentHashMap<Long, String>()
    /** calls someone waits on in answer(): never pruned from [done] (code review: AmpView's 60 s wait) */
    private val waited = ConcurrentHashMap.newKeySet<Long>()
    private val lock = Object()

    /** Set when the link is gone (hung up, broken, or 3 s without a word): the reason. */
    @Volatile var gone: String? = null; private set
    /** There and back, from the last ping and its pong: the delay shown on screen. */
    @Volatile var rttMs = 0L; private set
    private var pingSent = 0L

    // ---- what the phone has set and the server hasn't done yet (status index -> value, call number) ----
    private val pending = ConcurrentHashMap<Int, Pair<Double, Long>>()
    @Volatile private var phoneAudio = false

    private var seq = 0L
    private val queue = LinkedBlockingQueue<String>()

    private fun begin() {
        Thread({ readLoop() }, "remote-read").apply { isDaemon = true }.start()
        Thread({ writeLoop() }, "remote-write").apply { isDaemon = true }.start()
    }

    private fun lost(why: String) {
        synchronized(lock) {
            if (gone != null) return
            gone = why
            lock.notifyAll()
        }
        cwKey.close()
        udp?.close()
        onSoundOn?.invoke(false)
        log("remote: link gone: $why")
        runCatching { sock.close() }
        queue.offer("")   // wakes the writer so it ends
    }

    private fun nums(w: List<String>, from: Int) = DoubleArray(w.size - from) { num(w[from + it]) }

    /** The server prints with C's %g: "inf", "-inf" and "nan" too, which Kotlin's toDouble() doesn't read. */
    private fun num(t: String): Double = when (t) {
        "inf" -> Double.POSITIVE_INFINITY
        "-inf" -> Double.NEGATIVE_INFINITY
        "nan", "-nan" -> Double.NaN
        else -> t.toDoubleOrNull() ?: 0.0
    }

    private fun readLoop() {
        try {
            sock.soTimeout = 3000   // status comes 10 times a second: 3 s of nothing = the link is gone
            while (gone == null) {
                val l = reader.readLine() ?: run { lost("the server hung up"); return }
                val w = l.split(" ")
                when (w[0]) {
                    "status" -> {
                        if (w.size >= 2 + 27) { st = nums(w, 2); ack = w[1].toLong() }   // in this order: status() reads them the other way round
                        val now = nowMs()
                        val gap = if (lastStatusAt != 0L) now - lastStatusAt else 0L
                        if (gap > 200) synchronized(gaps) { val i = gapN++ % 16; gaps[2 * i] = now; gaps[2 * i + 1] = gap }
                        lastStatusAt = now
                        pending.entries.removeIf { it.value.second <= ack }
                    }
                    "radio" -> { radioState = w.getOrElse(1) { "" }; radioWords = dec(w.getOrElse(2) { "" }) }
                    "list" -> if (w.size >= 3) lists["${w[1]}/${w[2]}"] = dec(w.getOrElse(3) { "" })
                    "done" -> {
                        done[w[1].toLong()] = dec(w.getOrElse(2) { "" })
                        if (done.size > 64) done.keys.filter { it < w[1].toLong() - 32 && it !in waited }.forEach { done.remove(it) }
                    }
                    "dsp" -> dsp = nums(w, 1)
                    "tx" -> tx = nums(w, 1)
                    "cat" -> cat = nums(w, 1)
                    "tci" -> tci = nums(w, 1)
                    "net" -> net = nums(w, 1)
                    "midilearned" -> learned = IntArray(w.size - 1) { w[it + 1].toInt() }
                    "midirefused" -> { val r = w[1].toInt(); if (refused0 < 0 || r < refused0) refused0 = r; refused = r - refused0 }   // since we connected
                    "spots" -> synchronized(spots) { spots.append(dec(w.getOrElse(1) { "" })) }
                    "ft8" -> synchronized(ft8Lines) { if (ft8Lines.length < 262144) ft8Lines.append(dec(w.getOrElse(1) { "" })) }
                    "js8" -> synchronized(js8Lines) { if (js8Lines.length < 4_000_000) js8Lines.append(dec(w.getOrElse(1) { "" })).append('\n') }
                    "wspr" -> synchronized(wsprLines) { if (wsprLines.length < 1_000_000) wsprLines.append(dec(w.getOrElse(1) { "" })).append('\n') }
                    "app" -> synchronized(appLines) {
                        if (w.getOrElse(1) { "" } != appOf) { appOf = w.getOrElse(1) { "" }; appLines.setLength(0) }
                        if (appLines.length < 4_000_000) appLines.append(dec(w.getOrElse(2) { "" })).append('\n')
                    }
                    "ft8t" -> ft8Tx = dec(w.getOrElse(1) { "" })
                    "finder" -> finder = dec(w.getOrElse(1) { "" })
                    "rade" -> rade = w.drop(1).joinToString(" ")
                    "ft8s" -> ft8St = w.getOrElse(1) { ft8St }
                    "awf" -> synchronized(awfBuf) {
                        val b = try { java.util.Base64.getDecoder().decode(w.getOrElse(1) { "" }) } catch (_: IllegalArgumentException) { ByteArray(0) }
                        if (awfBuf.size() > 200 * 520) awfBuf.reset()   // a screen that stopped taking: the latest 16 s at most
                        awfBuf.write(b)
                    }
                    "pong" -> if (pingSent != 0L) { rttMs = nowMs() - pingSent; pingSent = 0 }
                    "udp" -> if (udp == null) startRows()
                }
                synchronized(lock) { lock.notifyAll() }
            }
        } catch (e: java.net.SocketTimeoutException) {
            lost("no word from the server for 3 s")
        } catch (e: Exception) {
            lost(e.message ?: e.toString())
        }
    }

    private fun writeLoop() {
        try {
            var lastPing = 0L
            var lastSent = 0L
            // 7a: each line signed over its number, counting from 1; the server lets the phone go on any mismatch
            val signer = Signer(session)
            var n = 0L
            fun line(sb: StringBuilder, l: String) { sb.append(l).append(' ').append(signer.sig("${++n} $l")).append('\n') }
            while (gone == null) {
                val l = queue.poll(HERE_MS, TimeUnit.MILLISECONDS)
                val now = nowMs()
                val sb = StringBuilder()
                if (l != null && l.isNotEmpty()) line(sb, l)
                while (true) { val m = queue.poll() ?: break; if (m.isNotEmpty()) line(sb, m) }
                if (now - lastPing >= 2000) { line(sb, "ping"); lastPing = now; pingSent = now }
                // transmit safety (remote section 6): the server ends any transmission after a second without a line
                if (sb.isEmpty() && now - lastSent >= HERE_MS) line(sb, "here")
                if (sb.isNotEmpty()) { out.write(sb.toString().toByteArray()); out.flush(); lastSent = now }
            }
        } catch (e: Exception) {
            lost(e.message ?: e.toString())
        }
    }

    /** Sends one call; returns its number. */
    private fun send(name: String, vararg args: Any): Long = synchronized(queue) {
        val n = ++seq
        queue.offer(buildString {
            append(n).append(' ').append(name)
            for (a in args) append(' ').append(if (a is Boolean) (if (a) 1 else 0) else a)
        })
        n
    }

    /** Sends a call that sets a status value: shown as set until the server has done it. */
    private fun sendSet(index: IntArray, values: DoubleArray, name: String, vararg args: Any) {
        synchronized(queue) {
            val n = send(name, *args)
            for (i in index.indices) pending[index[i]] = values[i] to n
        }
    }

    /** Waits for a call's answer; null when none came within [ms]. */
    private fun answer(n: Long, ms: Long): String? {
        val end = nowMs() + ms
        waited.add(n)
        try {
            synchronized(lock) {
                while (true) {
                    done.remove(n)?.let { return it }
                    val left = end - nowMs()
                    if (gone != null || left <= 0) return null
                    lock.wait(left)
                }
            }
        } finally { waited.remove(n); done.remove(n) }
        @Suppress("UNREACHABLE_CODE") return null   // the loop only leaves by return (Kotlin can't see it through try)
    }

    fun close() {
        lost("disconnected")
    }

    // ---- the waterfall: rows by UDP (server/rows.c says how they're packed) ----

    @Volatile private var udp: DatagramSocket? = null
    /** Rows put together and handed on, and the bytes they came in (UDP and IP headers too): for the screen. */
    @Volatile var rowsGot = 0L; private set
    @Volatile var rowBytes = 0L; private set
    /** Sound packets that came (server/audio_net.c). */
    @Volatile var soundGot = 0L; private set

    /** The waterfall's quality: points across the screen, rows a second (REMOTE-PLAN section 3d). */
    fun rowsQuality(points: Int, fps: Int) = send("rowsQuality", points, fps)

    private fun startRows() {
        val u = runCatching { DatagramSocket().apply { connect(sock.inetAddress, sock.port); soTimeout = 500 } }.getOrNull() ?: return
        udp = u
        if (gone != null) { u.close(); return }
        Thread({ rowsLoop(u) }, "remote-rows").apply { isDaemon = true }.start()
    }

    private fun rowsLoop(u: DatagramSocket) {
        // 7a: "hi <n> <sig>", n counting up (the server drops an old one: a replay)
        val signer = Signer(session)
        var hiN = 0L
        var hiAt = 0L
        val buf = ByteArray(2048)
        val pkt = DatagramPacket(buf, buf.size)
        val inf = java.util.zip.Inflater()
        val raw = ByteArray(4096)
        val rows = Assembler(-140f) { r, w, f, h -> onRow?.invoke(r, w, f, h); rowsGot++ }
        val txRows = Assembler(-200f) { r, w, f, h -> onTxRow?.invoke(r, w, f, h) }   // below the TX view: nothing drawn
        while (gone == null) {
            val now = nowMs()
            if (now - hiAt >= 2000) {
                val hi = "hi ${++hiN}".let { "$it ${signer.sig(it)}" }.toByteArray()
                runCatching { u.send(DatagramPacket(hi, hi.size)) }; hiAt = now
            }
            try { u.receive(pkt) } catch (e: java.net.SocketTimeoutException) { continue } catch (e: Exception) {
                // an ICMP "unreachable" for one hi (a WiFi roam, a network change) shows up here: carry on, the
                // next hi gets through. Only a closed socket (the link gone) ends it.
                if (gone != null || u.isClosed) break
                Thread.sleep(200)
                continue
            }
            val n = pkt.length
            if (n > 6 && buf[0] == 'A'.code.toByte() && buf[1].toInt() == 1) {   // a sound packet: 'A', 1, seq, Opus
                val s = ByteBuffer.wrap(buf, 0, n).order(ByteOrder.LITTLE_ENDIAN).getInt(2).toLong() and 0xffffffffL
                soundGot++
                onSound?.invoke(s, buf, 6, n - 6)
                continue
            }
            if (n < 31 || buf[1].toInt() != 1) continue
            val a = when (buf[0]) { 'R'.code.toByte() -> rows; 'T'.code.toByte() -> txRows; else -> continue }
            rowBytes += n + 28
            a.take(buf, n, inf, raw)
        }
        inf.end()
        u.close()
    }

    /** One kind of row ('R' waterfall, 'T' TX spectrum: server/rows.c) put together from its packets. A lost
     *  packet's piece comes from the row before when it has the same shape, else [fill]. */
    private class Assembler(val fill: Float, val out: (FloatArray, Int, Double, Double) -> Unit) {
        var seq = -1L; var parts = 0; var got = 0
        var row = FloatArray(0); var width = 0; var fmin = 0.0; var hzpp = 0.0
        var last = FloatArray(0)

        fun finish() {
            if (got == 0) return
            if (got < parts) {
                val same = last.size == width
                for (i in 0 until width) if (row[i].isNaN()) row[i] = if (same) last[i] else fill
            }
            out(row, width, fmin, hzpp)
            last = row.copyOf(width)
            got = 0
        }

        fun take(buf: ByteArray, n: Int, inf: java.util.zip.Inflater, raw: ByteArray) {
            val b = ByteBuffer.wrap(buf, 0, n).order(ByteOrder.LITTLE_ENDIAN)
            val s = b.getInt(2).toLong() and 0xffffffffL
            val part = buf[6].toInt() and 0xff
            val np = buf[7].toInt() and 0xff
            val first = b.getShort(8).toInt() and 0xffff
            val k = b.getShort(10).toInt() and 0xffff
            val w = b.getShort(12).toInt() and 0xffff
            if (k > raw.size || first + k > w || part >= np) return
            if (s < seq) return                       // an old row's straggler
            if (s > seq) {                            // a new row: hand on what came of the last one
                finish()
                seq = s; parts = np; got = 0; width = w
                fmin = b.getDouble(14); hzpp = b.getDouble(22)
                if (row.size < w) row = FloatArray(w)
                java.util.Arrays.fill(row, 0, w, Float.NaN)
            }
            inf.reset()
            inf.setInput(buf, 30, n - 30)
            val m = try { inf.inflate(raw, 0, k) } catch (e: Exception) { return }
            if (m != k || !row[first].isNaN()) return
            var v = 0
            for (i in 0 until k) {
                v = if (i == 0) raw[0].toInt() and 0xff else (v + (raw[i].toInt() and 0xff)) and 0xff
                row[first + i] = (v - 200).toFloat()
            }
            if (++got == parts) finish()
        }
    }

    // ---- Engine ----

    /** Starts the server's radio (its own settings: connecting changes nothing) and waits for it. */
    override fun start(
        freq: Long, mode: Int, lnaDb: Double, codec: Boolean,
        sampleRate: Int, pixels: Int, fps: Int, ip: String?, propsDir: String,
    ): String {
        send("start")
        val end = nowMs() + 30_000
        synchronized(lock) {
            while (true) {
                gone?.let { return "$DROPPED: $it" }
                if (radioState == "running" && st[0] != 0.0) return ""
                if (radioState == "error" || radioState == "waiting") return radioWords
                val left = end - nowMs()
                if (left <= 0) return "The server didn't start the radio within 30 s"
                lock.wait(left)
            }
        }
    }

    /** Hangs up: the server then stops the radio and lets go of the HL2 (no phone = no radio). Never
     *  waits, so the service's main thread can call it. */
    override fun stop() = close()

    override fun setFrequency(hz: Long) = sendSet(intArrayOf(1), doubleArrayOf(hz.toDouble()), "setFrequency", hz)
    override fun setMode(mode: Int) = sendSet(intArrayOf(2), doubleArrayOf(mode.toDouble()), "setMode", mode)
    override fun setFilter(low: Int, high: Int) =
        sendSet(intArrayOf(3, 4), doubleArrayOf(low.toDouble(), high.toDouble()), "setFilter", low, high)
    override fun setVolumeDb(db: Double) = sendSet(intArrayOf(10), doubleArrayOf(db), "setVolumeDb", db)
    override fun setLnaDb(db: Double) = sendSet(intArrayOf(9), doubleArrayOf(db), "setLnaDb", db)
    /** The phone's sound comes over the link in section 4; until then the switch just stays as set. */
    override fun setPhoneAudio(on: Boolean) {
        phoneAudio = on
        if (gone == null) onSoundOn?.invoke(on)
        send("setPhoneAudio", on)
    }
    /** The HL2+ speaker in the shack while this phone is connected (the server's default: off). */
    fun shackSpeaker(on: Boolean) = send("shackSpeaker", on)
    override fun setZoom(zoom: Int) { send("setZoom", zoom) }
    override fun setDisplay(fps: Int, window: Int, detector: Int, fftSize: Int) { send("setDisplay", fps, window, detector, fftSize) }
    override fun setRowDelayMs(ms: Int) { send("setRowDelayMs", ms) }

    override fun status(out: DoubleArray) {
        // what's still pending first, the server's values after: one done meanwhile is then in st already
        // (the other way round, an old value showed for a moment while tuning: host test "no jumping back")
        val set = pending.entries.filter { it.value.second > ack }.map { it.key to it.value.first }
        val s = st.copyOf()
        if (gone != null) s[0] = 0.0
        for ((i, v) in set) if (i < s.size) s[i] = v
        s[12] = if (phoneAudio) 1.0 else 0.0
        System.arraycopy(s, 0, out, 0, minOf(s.size, out.size))
    }

    override fun filterPreset(index: Int) { send("filterPreset", index) }
    override fun band(band: Int) { send("band", band) }
    override fun bandstack(entry: Int) { send("bandstack", entry) }
    override fun vfoOp(op: Int) { send("vfoOp", op) }
    override fun rit(on: Boolean, hz: Long) =
        sendSet(intArrayOf(15, 16), doubleArrayOf(if (on) 1.0 else 0.0, hz.toDouble()), "rit", on, hz)
    override fun ctun(on: Boolean) = sendSet(intArrayOf(17), doubleArrayOf(if (on) 1.0 else 0.0), "ctun", on)
    override fun lock(on: Boolean) = sendSet(intArrayOf(18), doubleArrayOf(if (on) 1.0 else 0.0), "lock", on)
    override fun step(hz: Int) = sendSet(intArrayOf(20), doubleArrayOf(hz.toDouble()), "step", hz)
    override fun agc(agc: Int) = sendSet(intArrayOf(24), doubleArrayOf(agc.toDouble()), "agc", agc)
    override fun memory(store: Boolean, slot: Int) { send("memory", store, slot) }
    override fun save() { send("save") }

    override fun dspSet(field: Int, value: Double) { send("dspSet", field, value) }
    override fun dspGet(out: DoubleArray): Int = copy(dsp, out)
    override fun txSet(field: Int, value: Double) {
        if (field == PTT_FIELD) { ptt(value != 0.0); return }   // 7c: PTT rides in the mic packets, not beside them
        if (field == MIC_LOCAL_FIELD) jackMic = value == 0.0   // link 8: the HL2+ jack: the packets carry only the PTT
        send("txSet", field, value)
    }

    // ---- remote voice (sections 7c/7d): the mic and its PTT, by UDP ----
    private val micLock = Any()
    @Volatile private var micDown = false
    @Volatile private var micHeldAt = 0L
    private var micThread: Thread? = null
    private var micSeq = 0L   // from 1 each connection: the server takes only a number newer than the last
    /** false while the mic couldn't open (silence goes out, PTT still keys): for the screen. */
    @Volatile var micOk = true; private set
    /** The HL2+ jack is the mic (link 8): the phone's mic stays shut and its packets carry only the PTT. */
    @Volatile private var jackMic = false
    /** Mic packets sent (for the tests and the screen). */
    @Volatile var micSent = 0L; private set

    /** The screen's PTT: down (and its repeats every 250 ms) or up. */
    private fun ptt(down: Boolean) = synchronized(micLock) {
        if (!down) { micDown = false; return@synchronized }
        micHeldAt = nowMs()
        if (micDown) return@synchronized
        val src = mic ?: return@synchronized
        micDown = true
        // the last over's release still going out: that thread carries on with this over (one mic, one thread;
        // code review: a second thread stopped the mic under this one)
        if (micThread?.isAlive == true) return@synchronized
        micThread = Thread({ micRun(src) }, "remote-mic").apply { isDaemon = true; start() }
    }

    private fun micRun(src: MicSource) {
        try { micOvers(src) } catch (e: Exception) {
            log("remote mic: stopped by $e")
        } finally {
            runCatching { src.mute(false) }   // whatever ended it, the phone's sound comes back
            // whatever ended it: the next press starts a new thread (code review: a thread that died kept PTT dead)
            synchronized(micLock) { if (micThread == Thread.currentThread()) { micThread = null; micDown = false } }
        }
    }

    private fun micOvers(src: MicSource) {
        val signer = Signer(session)
        val u = udp ?: runCatching { DatagramSocket().apply { connect(sock.inetAddress, sock.port) } }.getOrNull()
        val buf = ByteArray(400)
        fun packet(ptt: Boolean, n: Int) {
            val seq = ++micSeq
            val p = ByteArray(7 + n + 16)
            p[0] = 'M'.code.toByte(); p[1] = 1; p[2] = if (ptt) 1 else 0
            for (i in 0 until 4) p[3 + i] = (seq shr (8 * i)).toByte()
            System.arraycopy(buf, 0, p, 7, n)
            System.arraycopy(signer.raw(p, 0, 7 + n), 0, p, 7 + n, 16)
            runCatching { u?.send(DatagramPacket(p, p.size)) }
            micSent++
        }
        fun open() {
            micOk = src.start()
            if (!micOk) { log("remote mic: couldn't open the mic: silence goes out, PTT still keys"); onMicTrouble?.invoke() }
        }
        while (true) {
            // a switch between the HL2+ jack and the phone's mic during an over carries on the over: no release in
            // between, so the radio stays keyed (code review)
            var switched = false
            if (jackMic) {
                // the HL2+ jack: no sound from here, just "PTT held" every 40 ms (the server lets go after 0.5 s without);
                // the phone stays silent meanwhile, or the hand mic beside it would send the band (code review)
                src.mute(true)
                try {
                    while (micDown && gone == null) {
                        if (!jackMic) { switched = true; break }
                        if (nowMs() - micHeldAt > 1500) { log("remote mic: no PTT repeat for 1.5 s: letting go"); micDown = false; break }
                        packet(true, 0)
                        runCatching { Thread.sleep(40) }
                    }
                } finally {
                    if (!switched) repeat(3) { packet(false, 0); runCatching { Thread.sleep(20) } }
                    if (!switched) src.mute(false)   // switched: the phone's mic opens next and keeps it silent
                }
                if (switched) continue
                synchronized(micLock) { if (!micDown || gone != null) return }
                continue
            }
            open()
            var lastFrame = nowMs()
            var started = false   // the first frame can take a while (a Bluetooth headset): 1 s for it, then 0.2 s
            try {
                while (micDown && gone == null) {
                    if (jackMic) { switched = true; break }   // the server no longer plays this mic
                    // the screen repeats PTT every 250 ms while the finger is down: 1.5 s without = the finger is gone
                    if (nowMs() - micHeldAt > 1500) { log("remote mic: no PTT repeat for 1.5 s: letting go"); micDown = false; break }
                    val n = src.next(buf, 100)
                    if (n > 0) { packet(true, n); lastFrame = nowMs(); started = true }
                    else if (n < 0) runCatching { Thread.sleep(20) }   // it stopped (it couldn't start): don't spin
                    // the mic stopped giving sound (a Bluetooth headset gone, the route changed): open it again,
                    // or silence (code review)
                    if (nowMs() - lastFrame > (if (started) 200 else 1000)) {
                        log("remote mic: nothing from the mic for ${if (started) "0.2" else "1"} s: opening it again")
                        src.stop(); open(); lastFrame = nowMs(); started = false
                    }
                }
            } finally {
                if (switched) src.mute(true)   // to the HL2+ jack: stays silent across the mic closing
                src.stop()
                if (switched) src.mute(true)
                if (!switched) {
                    while (true) { val n = src.next(buf, 0); if (n <= 0) break; packet(true, n) }   // what's still queued
                    repeat(3) { packet(false, 0); runCatching { Thread.sleep(20) } }   // let go (one may be lost)
                }
            }
            if (switched) continue
            synchronized(micLock) {
                if (!micDown || gone != null) return   // else pressed again meanwhile: the next over (micRun clears up)
            }
        }
    }
    override fun txGet(out: DoubleArray): Int = copy(tx, out)
    /** AmpView (PureSignal in Remote): the server's frame, all its dots (link 17; server/ps_frame.c says how it's
     *  packed: about 49 KB), fetched off the screen's thread while AmpView asks. Four a second on the air, but one at a time and
     *  never more than a third of the time under way: on a slow link they get rarer and the rest of it stays quick. */
    @Volatile private var psd: FloatArray? = null
    @Volatile private var psdNext = 0L
    private val psdBusy = java.util.concurrent.atomic.AtomicBoolean(false)
    override fun psDisp(out: FloatArray): Int {
        val slow = if ((tx?.getOrNull(Tx.ON_AIR) ?: 0.0) != 0.0) 0 else 750   // in receive nothing in it changes: once a second
        if (nowMs() >= psdNext + slow && psdBusy.compareAndSet(false, true)) {
            Thread({
                val asked = nowMs()
                // the answer, or the link gone: the server answers every call in order, and a waited-for answer is never
                // pruned from done (code review), so waiting can't strand one
                try { psd = PsD.unpack(answer(send("psDisp"), 60_000)) }
                finally { psdNext = maxOf(asked + 250, nowMs() + 2 * (nowMs() - asked)); psdBusy.set(false) }
            }, "psDisp").start()
        }
        val d = psd ?: return 0
        if (out.size < d.size) return 0
        System.arraycopy(d, 0, out, 0, d.size)
        return d.size
    }

    private fun copy(src: DoubleArray?, out: DoubleArray): Int {
        val s = src ?: return 0
        val n = minOf(s.size, out.size)
        System.arraycopy(s, 0, out, 0, n)
        return n
    }

    override fun filters(mode: Int): String = lists["filters/$mode"] ?: ""
    override fun bands(): String = lists["bands/-"] ?: ""
    override fun bandstackEntries(band: Int): String = lists["bandstack/$band"] ?: ""
    override fun memories(): String = lists["memories/-"] ?: ""

    override fun hl2Set(field: Int, value: Double) { send("hl2Set", field, value) }
    override fun catSet(field: Int, value: Double) { send("catSet", field, value) }
    override fun catGet(out: DoubleArray) { copy(cat, out) }
    override fun tciSet(field: Int, value: Double) { send("tciSet", field, value) }
    override fun tciGet(out: DoubleArray) { copy(tci, out) }
    override fun spotsTake(): String = synchronized(spots) { spots.toString().also { spots.setLength(0) } }

    // the FT8 app (link 9): the server decodes; its decodes, status and waterfall rows come by themselves while it's on
    private val ft8Lines = StringBuilder()
    @Volatile private var ft8St = "0,0,0,0,-200,0"
    private val awfBuf = java.io.ByteArrayOutputStream()
    override fun ft8On(on: Boolean) { send("ft8On", on) }
    override fun ft8Settings(depth: Int, fmin: Int, fmax: Int, rxHz: Int, mycall: String, hiscall: String, hisgrid: String) {
        fun e(t: String) = if (t.isEmpty()) "%00" else enc(t)
        send("ft8Settings", depth, fmin, fmax, rxHz, e(mycall), e(hiscall), e(hisgrid))
    }
    override fun ft8Take(): String = synchronized(ft8Lines) { ft8Lines.toString().also { ft8Lines.setLength(0) } }
    override fun ft8Status(): String = ft8St
    @Volatile private var finder = ""
    override fun finderOn(on: Boolean) { send("finderOn", on) }
    override fun finderList(): String = finder
    @Volatile private var rade = "0"
    override fun radeState(): String = rade
    override fun radeCmd(cmd: String) { send("radeCmd", enc(cmd)) }
    @Volatile private var ft8Tx = ""         // the FT8 transmitter (link 10): it runs on the server
    override fun ft8Cmd(cmd: String) { send("ft8Cmd", enc(cmd)) }
    override fun ft8TxState(): String = ft8Tx
    // the JS8 app (link 11): it runs on the server, its files are there too
    private val js8Lines = StringBuilder()
    override fun js8On(on: Boolean) { send("js8On", on) }
    override fun js8Cmd(cmd: String) { send("js8Cmd", enc(cmd)) }
    override fun js8Take(): String = synchronized(js8Lines) { js8Lines.toString().also { js8Lines.setLength(0) } }
    // the WSPR app (link 12): on the server too
    private val wsprLines = StringBuilder()
    override fun wsprOn(on: Boolean) { send("wsprOn", on) }
    override fun wsprCmd(cmd: String) { send("wsprCmd", enc(cmd)) }
    override fun wsprTake(): String = synchronized(wsprLines) { wsprLines.toString().also { wsprLines.setLength(0) } }
    // the newer apps (link 13)
    private val appLines = StringBuilder()
    private var appOf = ""
    override fun appOn(id: String?, on: Boolean) { send("appOn", id ?: return, on) }   // the server closes it by itself when we go
    override fun appCmd(id: String, cmd: String) { send("appCmd", id, enc(cmd)) }
    override fun appTake(id: String): String = synchronized(appLines) { if (id == appOf) appLines.toString().also { appLines.setLength(0) } else "" }
    override fun awfTake(): ByteArray = synchronized(awfBuf) { awfBuf.toByteArray().also { awfBuf.reset() } }

    override fun xvtrSet(slot: Int, title: String, min: Long, max: Long, lo: Long, error: Long, gain: Int, disablePa: Boolean, paCal: Double): Boolean =
        answer(send("xvtrSet", slot, if (title.isEmpty()) "%00" else enc(title),
            min, max, lo, error, gain, disablePa, paCal), 2000) == "1"
    override fun xvtrGet(): String = lists["xvtr/-"] ?: ""
    override fun ocSet(field: Int, band: Int, value: Int) { send("ocSet", field, band, value) }
    override fun ocGet(): String = lists["oc/-"] ?: ""

    override fun midiSet(field: Int, value: Double) { if (field == 1) cwKey.pairs = value != 0.0; send("midiSet", field, value) }   // MIDIF_PAIRS
    override fun midiOpen(slot: Int) { send("midiOpen", slot); cwKey.open(slot) }
    override fun midiGone(slot: Int) { cwKey.gone(slot); send("midiGone", slot) }

    // a CW keyer among the controllers (section 9 B): its key and PTT go by UDP with their times, beside the bytes
    // below, in which the server passes over them
    private val keySigner by lazy { Signer(session) }
    private var keySeq = 0
    /** Its packets sent (for the tests). */
    @Volatile var keySent = 0L; private set
    private val tone = object : CwKey.Tone {
        private fun v(i: Int, d: Double) = (tx?.getOrNull(i) ?: d).toInt()
        override fun ready() { sideTone?.ready(v(Tx.CW_PITCH, 700.0), v(Tx.CW_SIDE_LEVEL, 50.0)) }
        override fun key(down: Boolean) { sideTone?.key(down) }
        override fun close() { sideTone?.close() }
    }
    private val cwKey = CwKey({ midiList() }, { st[2].toInt() == Modes.CWU || st[2].toInt() == Modes.CWL }, { tone }) { p ->   // under its lock
        val n = ++keySeq
        for (i in 0 until 4) p[3 + i] = (n shr (8 * i)).toByte()
        val b = p + keySigner.raw(p, 0, p.size)
        runCatching { udp?.send(DatagramPacket(b, b.size)) }
        keySent++
    }
    override fun midiBytes(slot: Int, msg: ByteArray, offset: Int, count: Int, nanos: Long) {
        cwKey.bytes(slot, msg, offset, count, nanos)
        var o = offset
        var left = count
        while (left > 0) {   // the server takes 512 bytes a call
            val n = minOf(left, 512)
            send("midiBytes", slot, hex(msg.copyOfRange(o, o + n)))
            o += n; left -= n
        }
    }
    override fun midiRefused(): Int = refused
    override fun midiAssign(v: IntArray): Boolean = answer(send("midiAssign", *v.toTypedArray()), 2000) == "1"
    override fun midiDelete(event: Int, channel: Int, note: Int) { send("midiDelete", event, channel, note) }
    override fun midiClear() { send("midiClear") }
    override fun midiList(): String = lists["midilist/-"] ?: ""
    override fun midiActions(): String = lists["midiactions/-"] ?: ""
    override fun midiLearn(on: Boolean) { cwKey.learn(on); send("midiLearn", on) }
    override fun midiLearned(out: IntArray) { System.arraycopy(learned, 0, out, 0, minOf(learned.size, out.size)) }

    override fun bandRxAnt(band: Int): Int =
        lists["ant/-"]?.split(",")?.getOrNull(band)?.toIntOrNull() ?: 0
    override fun setBandRxAnt(band: Int, ant: Int) { send("setBandRxAnt", band, ant) }
    override fun ritStep(hz: Int) = sendSet(intArrayOf(26), doubleArrayOf(hz.toDouble()), "ritStep", hz)
    override fun channels60m(): String = lists["ch60/-"] ?: ""
    override fun hl2Info(): String = lists["hl2info/-"] ?: "0|0||0"
    /** Not in Engine: Direct's are the phone's own. The SDR Device sheet's HL2 settings as the server has them
     *  (codec|board|hpf|ppm|adc|force|splitOff|region60|iaru), "" until they come. */
    fun hl2Settings(): String = lists["hl2set/-"] ?: ""
    /** The server's own last output (48 KB) for a bug report (Report.kt); null when it didn't come. Waits: not on the UI thread. */
    fun serverLog(): String? = answer(send("serverLog"), 4000)
}
