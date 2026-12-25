// droidHPSDR - GPL v3 or later.
//
// ☰ → Spots, the part without Android in it (tested on the PC: src/test): reading DX cluster and
// Reverse Beacon Network lines, keeping the spots, the telnet connection, and which mode a spot is in.
//
// The rules are deskHPSDR's (dxcluster.c, rbn.c and the spots part of rx_panadapter.c,
// (C) 2024-2026 Heiko Amft DL1BZ, GPL-3.0-or-later). Different here: deskHPSDR keeps 64 spots for
// all bands together, which the Reverse Beacon Network fills within seconds; and its connections run
// on its main loop, which on the phone also has PTT to look after, so here each has its own thread.
package io.github.randal007.droidhpsdr

import java.io.IOException
import java.net.Socket
import kotlin.math.abs
import kotlin.math.roundToLong

/** Where a spot came from; a higher [priority] wins when two report the same station. */
internal enum class SpotSource(val label: String, val priority: Int) {
    RBN("Reverse Beacon", 1), CLUSTER("DX cluster", 2), TCI("TCI program", 3)
}

/** A station somebody heard. The times are milliseconds on a clock that only goes forward. */
internal data class Spot(
    val call: String, val hz: Long, val source: SpotSource, val by: String, val comment: String,
    val added: Long, val heard: Long, val expires: Long,
)

/** One "DX de ..." line. */
internal data class DxLine(val call: String, val hz: Long, val by: String, val comment: String) {
    private val words get() = comment.uppercase().split(WORD_END)

    /** The Reverse Beacon Network's mode: "CW" or "RTTY", null for anything else (rbn.c takes no other). */
    val rbnMode get() = words.firstOrNull { it == "CW" || it == "RTTY" }
    val cq get() = "CQ" in words

    companion object {
        private val WORD_END = Regex("[^A-Z0-9]+")
        private val LINE = Regex("""DX de ([^:\s]+)[\s:]+(\d{1,9}(?:\.\d+)?)\s+(\S+)\s*(.*)""")
        private val TIME = Regex("""\s*\b\d{4}Z\b.*$""")
        private val SPACES = Regex("""\s+""")

        /** "DX de W3LPL-#:  14036.4  3B8XF   CW 22 dB 28 WPM CQ   1832Z" */
        fun parse(line: String): DxLine? {
            val m = LINE.find(line.filter { it >= ' ' }) ?: return null
            val (by, khz, call, rest) = m.destructured
            val hz = (khz.toDouble() * 1000.0).roundToLong()
            if (hz <= 0) return null
            return DxLine(call.uppercase().take(15), hz, by.removeSuffix("-#"), rest.replace(TIME, "").replace(SPACES, " ").trim().take(60))
        }
    }
}

/** The spots. Any thread. */
internal class SpotStore(private val max: Int = 4000) {
    private val byCall = HashMap<String, MutableList<Spot>>()
    private var count = 0

    @Synchronized
    fun add(d: DxLine, source: SpotSource, now: Long, lifeMs: Long) {
        // the Reverse Beacon Network reports a station again and again: a minute is enough
        val life = if (source == SpotSource.RBN) minOf(lifeMs, RBN_LIFE_MS) else lifeMs
        val list = byCall.getOrPut(d.call) { ArrayList(1) }
        val i = list.indexOfFirst { abs(it.hz - d.hz) <= SAME_HZ && it.expires > now }
        if (i < 0) {
            list += Spot(d.call, d.hz, source, d.by, d.comment, now, now, now + life)
            if (++count > max) trim(now)
            return
        }
        val old = list[i]
        if (source == SpotSource.RBN) {   // it must not keep other spots alive, nor its own all the time
            if (old.source.priority > source.priority) return
            if (now - old.heard < RBN_AGAIN_MS) return
        }
        val better = source.priority >= old.source.priority
        list[i] = old.copy(hz = d.hz, source = if (better) source else old.source, by = if (better) d.by else old.by,
            comment = if (better) d.comment else old.comment, heard = now, expires = now + life)
    }

    @Synchronized fun remove(call: String) { byCall.remove(call)?.let { count -= it.size } }
    @Synchronized fun remove(source: SpotSource) = prune { it.source == source }
    @Synchronized fun clear() { byCall.clear(); count = 0 }

    /** All spots, by frequency. */
    @Synchronized
    fun list(now: Long): List<Spot> {
        prune { it.expires <= now }
        return byCall.values.flatten().sortedBy { it.hz }
    }

    private fun prune(gone: (Spot) -> Boolean) {
        val it = byCall.values.iterator()
        while (it.hasNext()) {
            val l = it.next()
            val n = l.size
            l.removeAll(gone)
            count -= n - l.size
            if (l.isEmpty()) it.remove()
        }
    }

    /** Too many: what has expired, and then a tenth: the ones that would go first anyway. */
    private fun trim(now: Long) {
        prune { it.expires <= now }
        if (count <= max) return
        val cut = byCall.values.flatten().map { it.expires }.sorted()[max / 10]
        prune { it.expires <= cut }
    }

    companion object {
        const val SAME_HZ = 500L            // PAN_DXSPOT_DUPE_WINDOW_HZ
        const val RBN_LIFE_MS = 60_000L     // PAN_RBN_MAX_LIFETIME_MS
        const val RBN_AGAIN_MS = 30_000L    // PAN_RBN_REFRESH_GUARD_US
    }
}

/** Telnet's own commands taken out of what arrives; every option is turned down, except that the server may echo. */
internal class Telnet(private val reply: (ByteArray) -> Unit) {
    private var state = 0    // 0 text, 1 after IAC, 2 after WILL/WONT/DO/DONT, 3 in a subnegotiation, 4 IAC in there
    private var verb = 0

    fun feed(b: ByteArray, n: Int): String {
        val out = StringBuilder(n)
        for (k in 0 until n) {
            val c = b[k].toInt() and 0xFF
            when (state) {
                0 -> if (c == IAC) state = 1 else out.append(c.toChar())
                1 -> when (c) {
                    IAC -> { out.append(c.toChar()); state = 0 }
                    WILL, WONT, DO, DONT -> { verb = c; state = 2 }
                    SB -> state = 3
                    else -> state = 0
                }
                2 -> {
                    if (verb == WILL) reply(byteArrayOf(IAC.toByte(), (if (c == ECHO) DO else DONT).toByte(), c.toByte()))
                    if (verb == DO) reply(byteArrayOf(IAC.toByte(), WONT.toByte(), c.toByte()))
                    state = 0
                }
                3 -> if (c == IAC) state = 4
                else -> state = if (c == SE) 0 else 3
            }
        }
        return out.toString()
    }

    private companion object {
        const val IAC = 255; const val DONT = 254; const val DO = 253; const val WONT = 252; const val WILL = 251
        const val SB = 250; const val SE = 240; const val ECHO = 1
    }
}

internal enum class LinkState { OFF, NEEDS_CALL, CONNECTING, CONNECTED, NO_INTERNET, FAILED }

/** There is no internet connection to go out on (the radio's Ethernet has none). */
internal class NoInternet : IOException("no internet")

/**
 * One telnet connection: connects, sends the callsign, hands over what arrives, and tries again 30 s
 * after it breaks, until [stop]. Used once: new settings make a new one.
 */
internal class LineLink(
    val key: String,                              // what it connects to: a change means a new link
    private val login: String,
    private val quietMs: Int,                     // this long without a word: connect again
    private val connect: () -> Socket,
    private val onState: (LinkState) -> Unit,
    private val onText: (String) -> Unit,         // everything
    private val onLine: (String) -> Unit,         // whole lines
    private val retryMs: Long = 30_000,
) {
    private val lock = Object()
    @Volatile private var stopped = false
    private var socket: Socket? = null

    fun start() {
        Thread({ run() }, "spots-$key").apply { isDaemon = true; start() }
    }

    fun stop() {
        synchronized(lock) {
            stopped = true
            runCatching { socket?.close() }
            lock.notifyAll()
        }
    }

    /** A command for the cluster; blocks, so not from the screen's thread. */
    fun send(line: String): Boolean = runCatching { write("$line\r\n".toByteArray(Charsets.ISO_8859_1)) }.isSuccess

    private fun write(b: ByteArray) {
        val s = synchronized(lock) { socket } ?: throw IOException("not connected")
        val o = s.getOutputStream()
        synchronized(o) { o.write(b); o.flush() }
    }

    /** Never after [stop]: a link that was replaced has nothing more to say. */
    private fun tell(f: () -> Unit) = synchronized(lock) { if (!stopped) f() }

    private fun run() {
        while (!stopped) {
            tell { onState(LinkState.CONNECTING) }
            var why = LinkState.FAILED
            try {
                val s = connect()
                synchronized(lock) { if (stopped) s.close() else socket = s }
                if (!stopped) talk(s)
            } catch (_: NoInternet) {
                why = LinkState.NO_INTERNET
            } catch (_: IOException) {
            } catch (_: SecurityException) {   // the network permission
            } catch (_: IllegalArgumentException) {   // an address Java can't make sense of
            } finally {
                synchronized(lock) { runCatching { socket?.close() }; socket = null }
            }
            tell { onState(why) }
            val until = System.nanoTime() + retryMs * 1_000_000
            synchronized(lock) {
                while (!stopped) {
                    val ms = (until - System.nanoTime()) / 1_000_000
                    if (ms <= 0) break
                    lock.wait(ms)
                }
            }
        }
    }

    private fun talk(s: Socket) {
        s.soTimeout = quietMs
        s.keepAlive = true
        write("$login\r\n".toByteArray(Charsets.ISO_8859_1))
        tell { onState(LinkState.CONNECTED) }
        val telnet = Telnet { write(it) }
        val buf = ByteArray(8192)
        val line = StringBuilder()
        val input = s.getInputStream()
        while (!stopped) {
            val n = input.read(buf)
            if (n < 0) return
            val text = telnet.feed(buf, n)
            if (text.isEmpty()) continue
            tell { onText(text) }
            for (c in text) {
                if (c != '\r' && c != '\n') { if (line.length < 1000) line.append(c) }
                else if (line.isNotEmpty()) { val l = line.toString(); line.clear(); tell { onLine(l) } }
            }
        }
    }
}

/** What a tap on a spot sets: the dial frequency, and the mode (null: leave it). */
internal data class SpotTune(val hz: Long, val mode: Int?)

internal object SpotMode {
    private val WORD_END = Regex("[^A-Z0-9]+")
    private val DIGITAL = setOf("FT8", "FT4", "FT2", "JS8", "PSK", "PSK31", "PSK63", "JT65", "JT9", "Q65", "MSK144", "OLIVIA", "VARA", "VARAC", "WSPR")
    // a spot in FT8 or FT4 can be up to 3 kHz above the frequency the program's dial belongs on
    private val FT8 = longArrayOf(1840, 3573, 5357, 7074, 10136, 14074, 18100, 21074, 24915, 28074, 50313).map { it * 1000 }
    private val FT4 = longArrayOf(3575, 10140, 14080, 18104, 21140, 24919, 28180, 50318).map { it * 1000 } + 7_047_500L
    private val FM = 29_510_000L..29_700_000L
    private val FM_TOO = listOf(29_000_000L..29_510_000L, 51_000_000L..54_000_000L)
    private val AM = listOf(1_880_000L..1_990_000L, 3_870_000L..3_890_000L, 7_285_000L..7_300_000L, 14_284_000L..14_288_000L,
        29_000_000L..29_200_000L, 50_390_000L..50_410_000L)
    private const val RTTY_MARK = 2125L    // Hz: an RTTY spot is its mark tone, which the lower sideband hears this far below the dial

    /** From the spot's own words (the Reverse Beacon Network always says), else from the band plan ([kind] there). */
    fun of(s: Spot, kind: SegKind?, modeNow: Int): SpotTune {
        val w = s.comment.uppercase().split(WORD_END)
        val ssb = if (s.hz < 10_000_000 && s.hz !in 5_200_000..5_500_000) Modes.LSB else Modes.USB
        val cw = if (modeNow == Modes.CWL) Modes.CWL else Modes.CWU
        return when {
            "RADE" in w || "FREEDV" in w || "RADEV2" in w -> SpotTune(s.hz, Modes.RADE2)
            "RADEV1" in w -> SpotTune(s.hz, Modes.RADE1)
            "RTTY" in w -> SpotTune(s.hz + RTTY_MARK, Modes.DIGL)
            "FT8" in w -> dial(s.hz, FT8)
            "FT4" in w -> dial(s.hz, FT4)
            "DIGI" in w -> dial(s.hz, FT8, FT4)
            w.any { it in DIGITAL } -> SpotTune(s.hz, Modes.DIGU)
            "CW" in w -> SpotTune(s.hz, cw)
            "USB" in w -> SpotTune(s.hz, Modes.USB)
            "LSB" in w -> SpotTune(s.hz, Modes.LSB)
            "SSB" in w || "PHONE" in w -> SpotTune(s.hz, ssb)
            // "fm" is also "from", and "am" a verb: only where those modes are used
            s.hz in FM || ("FM" in w && FM_TOO.any { s.hz in it }) -> SpotTune(s.hz, Modes.FM)
            "AM" in w && AM.any { s.hz in it } -> SpotTune(s.hz, if (modeNow == Modes.SAM) Modes.SAM else Modes.AM)
            kind == SegKind.CW -> SpotTune(s.hz, cw)
            kind == SegKind.DIGITAL -> dial(s.hz, FT8, FT4)
            kind == SegKind.ALL && (FT8 + FT4).any { s.hz - it in 0 until 3000 } -> dial(s.hz, FT8, FT4)   // 7.074 and 5.357 are in "All modes"
            kind == SegKind.PHONE || kind == SegKind.ALL -> SpotTune(s.hz, ssb)
            kind == SegKind.FM -> SpotTune(s.hz, Modes.FM)
            kind == SegKind.CHANNEL -> SpotTune(s.hz, Modes.USB)
            else -> SpotTune(s.hz, null)
        }
    }

    /** The first of [dials] that has one for it: FT8's before FT4's, which on 80 m is only 2 kHz away. */
    private fun dial(hz: Long, vararg dials: List<Long>) =
        SpotTune(dials.firstNotNullOfOrNull { l -> l.filter { hz - it in 0..3000 }.maxOrNull() } ?: hz, Modes.DIGU)
}

/** Which tags fit where: [rows] rows, none over another. */
internal object SpotRows {
    /** For spots at [x] (in order of importance) with tags [w] wide: each one's row, or -1 where there's no room. */
    fun place(x: FloatArray, w: FloatArray, rows: Int, gap: Float): IntArray {
        val taken = Array(rows) { ArrayList<Int>() }
        return IntArray(x.size) { i ->
            val r = taken.indexOfFirst { t -> t.none { abs(x[it] - x[i]) < (w[it] + w[i]) / 2 + gap } }
            if (r >= 0) taken[r] += i
            r
        }
    }
}
