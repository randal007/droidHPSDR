// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.Socket

/**
 * WSPRnet for the WSPR app, on a thread of its own: what was heard goes up after each slot, one at a time; who heard you
 * comes from wspr.live. When WSPRnet can't be reached it all waits for the next slot, up to [KEEP] of them; what it
 * refuses isn't sent again (OpenX6100's src/wspr_net.c, VE7NHW). Plain HTTP, as WSJT-X's own; this phone does it in
 * Remote too. Nothing of Android in here (./gradlew wsprTest).
 */
internal class WsprNet(
    private val connect: (String) -> Socket,
    /** Any of its threads: how it went, and how many WSPRnet has taken and how many wait. */
    private val onState: (State, Int, Int) -> Unit,
    /** Who heard [call] on that band; null = no answer. */
    private val onHeard: (call: String, mhz: Int, List<HeardYou>?) -> Unit,
    private val gapMs: Long = 200,
) {
    enum class State { OK, NO_INTERNET, DOWN, REFUSED }

    private val lock = Object()
    private val queue = ArrayDeque<String>()
    private var popped = 0                    // so a queue emptied meanwhile isn't emptied of its next one
    private var now = false
    private var ask: Pair<String, Int>? = null
    private var running = false
    private var sent = 0
    private var state = State.OK

    /** One more to report, at the next [send]. */
    fun add(form: String) = synchronized(lock) { if (queue.size >= KEEP) { queue.removeFirst(); popped++ }; queue.addLast(form) }
    fun waiting() = synchronized(lock) { queue.size }
    fun send() = synchronized(lock) { if (queue.isNotEmpty()) { now = true; wake() } }
    fun heard(call: String, mhz: Int) = synchronized(lock) { ask = call to mhz; wake() }
    /** Switched off: nothing goes up any more. */
    fun drop() = synchronized(lock) { popped += queue.size; queue.clear(); now = false; state = State.OK }

    private fun wake() {
        if (!running) { running = true; Thread({ run() }, "wsprnet").apply { isDaemon = true }.start() }
        lock.notifyAll()
    }

    private fun run() {
        while (true) {
            var form: String? = null
            var who: Pair<String, Int>? = null
            var was = 0
            synchronized(lock) {
                while (!now && ask == null) lock.wait(60_000)
                if (now) { form = queue.firstOrNull(); was = popped; if (form == null) now = false }
                if (form == null) { who = ask; ask = null }
            }
            form?.let { f ->
                val (st, body) = talk(NET, "POST /post/ HTTP/1.0\r\nHost: $NET\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: ${f.length}\r\n\r\n$f")
                val spot = f.startsWith("function=wspr&")
                synchronized(lock) {
                    if (st < 0 || st >= 500) { state = if (st == NOWHERE) State.NO_INTERNET else State.DOWN; now = false }
                    else {
                        if (popped == was) { queue.removeFirst(); popped++ }
                        if (st == 200 && (!spot || "added" in body)) { state = State.OK; if (spot) sent++ } else state = State.REFUSED
                    }
                    onState(state, sent, queue.size)
                }
                Thread.sleep(gapMs)
            }
            who?.let { (call, mhz) ->
                val (st, body) = talk(LIVE, "GET ${WsprText.question(call, mhz)} HTTP/1.0\r\nHost: $LIVE\r\n\r\n")
                onHeard(call, mhz, if (st == 200) WsprText.answer(body, call) else null)
            }
        }
    }

    private fun talk(host: String, request: String): Pair<Int, String> = try {
        connect(host).use { s ->
            s.soTimeout = 10_000
            s.getOutputStream().apply { write(request.toByteArray()); flush() }
            val o = ByteArrayOutputStream()
            val b = ByteArray(4096)
            val end = System.nanoTime() + 20_000_000_000
            while (o.size() < 64_000) { val n = s.getInputStream().read(b); if (n < 0) break; o.write(b, 0, n); if (System.nanoTime() > end) throw IOException("slow") }
            read(o.toString("UTF-8"))
        }
    } catch (_: NoInternet) { NOWHERE to "" } catch (_: Exception) { DOWN to "" }        // whatever the network throws: not reached

    companion object {
        const val NET = "wsprnet.org"
        const val LIVE = "db1.wspr.live"
        const val KEEP = 200
        private const val DOWN = -1
        private const val NOWHERE = -2

        /** The status and the text of an answer, put together again if it came in pieces. */
        fun read(t: String): Pair<Int, String> {
            val st = Regex("^HTTP/\\S+ (\\d{3})").find(t)?.groupValues?.get(1)?.toInt() ?: return DOWN to ""
            val at = t.indexOf("\r\n\r\n")
            if (at < 0) return st to ""
            var body = t.substring(at + 4)
            if (Regex("(?i)transfer-encoding:\\s*chunked").containsMatchIn(t.substring(0, at))) {
                val b = StringBuilder()
                var i = 0
                while (true) {
                    val e = body.indexOf("\r\n", i)
                    val n = if (e < 0) 0 else body.substring(i, e).substringBefore(';').trim().toIntOrNull(16) ?: 0
                    if (n <= 0) break
                    b.append(body, e + 2, minOf(body.length, e + 2 + n))
                    i = e + 2 + n + 2
                    if (i >= body.length) break
                }
                body = b.toString()
            }
            return st to body
        }
    }
}
