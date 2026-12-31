// droidHPSDR - GPL v3 or later.
//
// A MIDI CW keyer plugged into the phone, in Remote (REMOTE-PLAN section 9 B): its PTT and key notes go to the server
// with the time each was pressed, so that server/key_net.c can play them with the same spacing, whatever the network
// does. No Android in here (the PC test runs it: CwKeyTest.kt, the host test "remote").
package io.github.randal007.droidhpsdr

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * [maps]: what the keyer's notes mean (Engine.midiList, the server's); [send]: a packet out, still without its signature
 * and number; [cw]: the radio is in a CW mode; [tone]: the phone's own sidetone (null: none).
 */
internal class CwKey(
    private val maps: () -> String,
    private val cw: () -> Boolean,
    private val tone: () -> Tone?,
    private val send: (ByteArray) -> Unit,
) {
    interface Tone {
        /** Ready to sound at once (called again and again while a keyer is there). */
        fun ready()
        fun key(down: Boolean)
        fun close()
    }

    companion object {
        const val PTT = "PTT (CW Keyer)"; const val KEY = "CW Key (Keyer)"   // midi_app.c's names (actions.c's)
        const val HEADER = 20; const val EVENTS = 12   // server/key_net.h
        private const val BUSY_MS = 20L; private const val AGAIN_MS = 8L; private const val IDLE_MS = 200L
    }

    /** A MIDI stream cut into messages: they may come in pieces, several at once, or with the status byte left out. */
    internal class Parser {
        private var status = 0; private var have = 0; private var d0 = 0
        fun take(b: Int, out: (event: Int, channel: Int, note: Int, value: Int) -> Unit) {
            if (b >= 0xF8) return                                      // clock and the like, anywhere
            if (b >= 0x80) { status = if (b < 0xF0) b else 0; have = 0; return }
            if (status == 0) return
            val type = status and 0xF0
            if (type == 0xC0 || type == 0xD0) return
            if (have == 0) { d0 = b; have = 1; return }
            have = 0
            when (type) {
                0x80 -> out(1, status and 15, d0, 0)
                0x90 -> out(1, status and 15, d0, b)
                0xB0 -> out(2, status and 15, d0, b)
            }
        }
    }

    private class Ev(val us: Long, val ptt: Boolean, val down: Boolean)
    private class Map(val event: Int, val channel: Int, val note: Int, val what: String, val invert: Boolean, val toggle: Boolean)

    private val lock = Object()
    /** "Ignore controller pairs": controllers 32-63 don't count (midi_app.c). */
    var pairs = false
        set(on) = synchronized(lock) { if (on && !field) letGo(); field = on }   // a release may be among what doesn't count now
    private val open = HashMap<Int, Parser>()
    private val events = ArrayDeque<Ev>()   // the last 12, newest first
    private var count = 0L                  // the newest one's number
    private var ptt = false; private var key = false
    private var overs = 0                   // PTT's presses, counted
    private var again = false               // one packet more, soon after a press
    private var learning = false
    private var ended = false
    private var said = false                // the tone is on
    private var mapText: String? = null; private var map = emptyList<Map>()
    private var thread: Thread? = null

    private fun nowUs() = System.nanoTime() / 1000

    private fun table(): List<Map> {
        val t = maps()
        if (t !== mapText && t != mapText) {
            map = t.lines().mapNotNull {
                val p = it.split('|', limit = 20)
                if (p.size < 20) null else Map(p[0].toInt(), p[1].toInt(), p[2].toInt(), p[19], p[5] == "1", p[6] == "1")
            }
        }
        mapText = t
        return map
    }

    fun open(slot: Int) = synchronized(lock) {
        open[slot] = Parser()
        if (thread == null && !ended) thread = Thread({ run() }, "remote-key").apply { isDaemon = true; priority = Thread.MAX_PRIORITY; start() }
        lock.notifyAll()
    }

    /** It went away: what it held is let go. */
    fun gone(slot: Int) = synchronized(lock) { if (open.remove(slot) != null) letGo() }

    fun learn(on: Boolean) = synchronized(lock) { learning = on; if (on) letGo() }

    private fun letGo() {
        if (key) event(nowUs(), false, false)
        if (ptt) event(nowUs(), true, false)
    }

    fun close() = synchronized(lock) { ended = true; lock.notifyAll() }

    /** What a controller sends, [nanos] = when (System.nanoTime()'s clock, 0 = now). On Android's MIDI threads. */
    fun bytes(slot: Int, msg: ByteArray, offset: Int, count: Int, nanos: Long) = synchronized(lock) {
        val p = open[slot]
        if (p == null || ended) return@synchronized
        val now = nowUs()
        val at = if (nanos <= 0 || nanos / 1000 > now || nanos / 1000 < now - 1_000_000) now else nanos / 1000
        for (i in offset until offset + count) p.take(msg[i].toInt() and 0xff) { ev, ch, note, v ->
            if (learning || (ev == 1 && ch == 15 && note == 0) || (ev == 2 && pairs && note in 32..63)) return@take
            // the first match counts, as in deskHPSDR's NewMidiEvent()
            val m = table().firstOrNull { it.event == ev && it.note == note && (it.channel == ch || it.channel == -1) } ?: return@take
            if (m.toggle || (m.what != PTT && m.what != KEY)) return@take
            event(at, m.what == PTT, (v != 0) != (ev == 2 && m.invert))
        }
    }

    private fun event(us: Long, isPtt: Boolean, down: Boolean) {
        if (isPtt && down && !ptt) overs++
        if (isPtt) ptt = down else { key = down; sound(down) }
        events.addFirst(Ev(us, isPtt, down))
        if (events.size > EVENTS) events.removeLast()
        count++
        again = true
        send(packet())          // at once, not when the thread wakes
        lock.notifyAll()        // ...and once more soon: the one just sent may get lost
    }

    private fun sound(down: Boolean) {
        if (down == said || (down && !cw())) return
        said = down
        tone()?.key(down)
    }

    /** server/key_net.h, but for the number (bytes 3-6), which goes in with the signature. */
    private fun packet(): ByteArray {
        val now = nowUs()
        val b = ByteBuffer.allocate(HEADER + 5 * events.size).order(ByteOrder.LITTLE_ENDIAN)
        b.put('K'.code.toByte()).put(1).put(((if (ptt) 1 else 0) or (if (key) 2 else 0) or (overs shl 2)).toByte()).putInt(0)
        b.putLong(now).putInt(count.toInt()).put(events.size.toByte())
        for (e in events) b.putInt((now - e.us).coerceIn(0, 0xffffffffL).toInt()).put(((if (e.down) 1 else 0) or (if (e.ptt) 2 else 0)).toByte())
        return b.array()
    }

    /** Packets while a keyer is there: 50 a second while it keys, so the server knows the key is still down; 5 a second
     *  otherwise, so it knows the link's unevenness before the first dit. */
    private fun run() {
        var toned = false
        try {
            synchronized(lock) {
                while (!ended) {
                    val here = open.isNotEmpty() && !learning && table().any { it.what == KEY }
                    val t = if (here && cw()) tone() else null
                    if (t != null) { t.ready(); toned = true } else if (toned) { tone()?.close(); toned = false; said = false }
                    val busy = ptt || key || (events.isNotEmpty() && nowUs() - events.first().us < 1_000_000)
                    if (here || busy) send(packet())
                    val until = System.nanoTime() / 1_000_000 + if (busy) BUSY_MS else if (here) IDLE_MS else 1000L
                    while (!ended && !again) {
                        val left = until - System.nanoTime() / 1_000_000
                        if (left <= 0) break
                        lock.wait(left)
                    }
                    if (again) { again = false; lock.wait(AGAIN_MS) }
                }
            }
        } finally { if (toned) tone()?.close() }
    }
}
