// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.Socket
import java.net.SocketTimeoutException

/** A station that reported hearing you: its call and grid, how strong you were there, when (UTC seconds). */
internal data class HeardYou(val call: String, val grid: String, val snr: Int, val at: Long)

/**
 * Who hears you, live from PSK Reporter: its MQTT feed (mqtt.pskreporter.info, as GridTracker uses it), reports of one
 * callsign on one band in one mode, as they come in; it has no history. A small MQTT 3.1.1 client: one subscription,
 * QoS 0; how it works is OpenX6100's src/psk_reporter.c (VE7NHW). Connects again [retryMs] after it breaks, until
 * [stop]. Used once: another band or call makes a new one. Nothing of Android in here (./gradlew pskTest).
 */
internal class PskFeed(
    val key: String,
    call: String, private val band: String, private val mode: String,
    private val connect: () -> Socket,
    private val onState: (LinkState) -> Unit,
    private val onReport: (HeardYou) -> Unit,
    private val retryMs: Long = 90_000, private val pingMs: Long = 30_000, private val quietMs: Long = 100_000,
) {
    private val me = call.uppercase()
    private val lock = Object()
    @Volatile private var stopped = false
    private var socket: Socket? = null

    fun start() = Thread({ run() }, "psk-$band").apply { isDaemon = true }.start()

    fun stop() = synchronized(lock) {
        stopped = true
        runCatching { socket?.close() }
        lock.notifyAll()
    }

    /** Never after [stop]. */
    private fun tell(f: () -> Unit) = synchronized(lock) { if (!stopped) f() }

    private fun run() {
        while (!stopped) {
            tell { onState(LinkState.CONNECTING) }
            val why = try {
                val s = connect()
                synchronized(lock) { if (stopped) s.close() else socket = s }
                if (!stopped) s.use { talk(it) }
                LinkState.FAILED
            } catch (_: NoInternet) {
                LinkState.NO_INTERNET
            } catch (_: Exception) {
                LinkState.FAILED
            }
            synchronized(lock) {
                socket = null
                if (!stopped) { onState(why); lock.wait(retryMs) }
            }
        }
    }

    private fun packet(type: Int, body: ByteArray): ByteArray {
        val o = ByteArrayOutputStream()
        o.write(type)
        var n = body.size
        do { var b = n and 127; n = n shr 7; if (n > 0) b = b or 128; o.write(b) } while (n > 0)
        o.write(body)
        return o.toByteArray()
    }

    private fun ByteArrayOutputStream.text(s: String) { val b = s.toByteArray(); write(b.size shr 8); write(b.size and 255); write(b) }

    private fun talk(s: Socket) {
        s.soTimeout = 1000
        val out = s.getOutputStream()
        val hello = ByteArrayOutputStream().apply {
            text("MQTT"); write(4); write(2); write(0); write(60)        // 3.1.1, a clean session, 60 s keep-alive
            text("droidHPSDR_%08x".format(kotlin.random.Random.nextInt()))
        }
        out.write(packet(0x10, hello.toByteArray()))
        out.flush()
        val buf = ByteArray(65536)
        var len = 0
        var heard = System.nanoTime()
        var pinged = heard
        while (!stopped) {
            val n = try { s.getInputStream().read(buf, len, buf.size - len) } catch (_: SocketTimeoutException) { 0 }
            if (n < 0) throw IOException("closed")
            val now = System.nanoTime()
            if (n > 0) heard = now
            len += n
            var at = 0
            while (true) {                                                // whole packets
                var size = 0
                var i = at + 1
                var shift = 0
                while (i < len && i <= at + 4) { size = size or ((buf[i].toInt() and 127) shl shift); shift += 7; if (buf[i++] >= 0) { shift = -1; break } }
                if (shift != -1) { if (i > at + 4) throw IOException("not MQTT"); break }
                if (i + size > at + buf.size) throw IOException("too long")
                if (i + size > len) break
                take(buf, buf[at].toInt() and 255, i, size, out)
                at = i + size
            }
            if (at > 0) { System.arraycopy(buf, at, buf, 0, len - at); len -= at }
            if (now - heard > quietMs * 1_000_000) throw IOException("quiet")
            if (now - pinged > pingMs * 1_000_000) { out.write(packet(0xC0, ByteArray(0))); out.flush(); pinged = now }
        }
        runCatching { out.write(packet(0xE0, ByteArray(0))); out.flush() }
    }

    private fun take(b: ByteArray, head: Int, at: Int, size: Int, out: java.io.OutputStream) {
        when (head shr 4) {
            2 -> {                                                        // welcome: ask for the reports
                if (size < 2 || b[at + 1].toInt() != 0) throw IOException("refused")
                val ask = ByteArrayOutputStream().apply { write(0); write(1); text("pskr/filter/v2/$band/$mode/${me.replace('/', '.')}/#"); write(0) }
                out.write(packet(0x82, ask.toByteArray()))
                out.flush()
            }
            9 -> { if (size < 3 || b[at + 2].toInt() and 0x80 != 0) throw IOException("refused"); tell { onState(LinkState.CONNECTED) } }
            3 -> {
                if (size < 2) return
                val topic = ((b[at].toInt() and 255) shl 8) or (b[at + 1].toInt() and 255)
                val from = 2 + topic + if (head shr 1 and 3 != 0) 2 else 0
                if (from <= size) report(String(b, at + from, size - from), me, band, mode)?.let { r -> tell { onReport(r) } }
            }
        }
    }

    companion object {
        const val HOST = "mqtt.pskreporter.info"
        const val PORT = 1883
        private val GRID = Regex("[A-R]{2}[0-9]{2}([A-X]{2})?")

        /** {"sq":1,"f":14075076,"md":"FT8","rp":1,"t":1794157439,"sc":"sender","rc":"receiver","rl":"EN90GR","b":"20m"}
         *  to what we show; null if it isn't about you here, or you heard yourself. */
        fun report(json: String, me: String, band: String, mode: String): HeardYou? {
            fun text(k: String) = Regex("\"$k\"\\s*:\\s*\"([^\"]*)\"").find(json)?.groupValues?.get(1) ?: ""
            fun num(k: String) = Regex("\"$k\"\\s*:\\s*(-?[0-9]{1,15})").find(json)?.groupValues?.get(1)?.toLong()
            fun call(k: String) = text(k).uppercase().replace('.', '/').takeIf { it.length in 3..12 && it.all { c -> c in 'A'..'Z' || c in '0'..'9' || c == '/' } }
            val who = call("rc") ?: return null
            if (call("sc") != me || who == me) return null
            if (!text("b").equals(band, true) || !text("md").equals(mode, true)) return null
            val g = text("rl").uppercase().take(6).let { if (GRID.matches(it)) it else it.take(4) }
            if (!GRID.matches(g)) return null
            val snr = num("rp")?.takeIf { it in -60..60 } ?: return null
            return HeardYou(who, g, snr.toInt(), num("t") ?: return null)
        }
    }
}
