// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import android.util.Log
import kotlinx.coroutines.flow.MutableStateFlow
import java.security.SecureRandom

/**
 * Remote operation's settings and connection (remote section 2, docs/REMOTE-PLAN.md; pictures B1-B7 in
 * remote-round2): Direct or Remote, the server's two addresses (home first, then Tailscale), the pairing
 * key, and what the Remote page says (B5). RadioService connects through here when Remote is chosen.
 */
object Remote {
    /** One line for the Remote page (B5): colour, the words, the smaller words under them. */
    enum class Tone { BLUE, GREEN, AMBER, RED, GREY }
    data class Msg(val tone: Tone, val head: String, val body: String = "")

    private lateinit var prefs: SharedPreferences

    /** Remote chosen on the Discovery page (B1); Direct otherwise. */
    val selected = MutableStateFlow(false)
    val home = MutableStateFlow("")
    val away = MutableStateFlow("")
    val port = MutableStateFlow(RemoteEngine.PORT)
    val key = MutableStateFlow("")
    val msg = MutableStateFlow(Msg(Tone.GREY, "Not connected"))
    /** "home WiFi" or "Tailscale" while connected; "" otherwise. */
    val via = MutableStateFlow("")
    /** There and back to the server, ms (the main screen's REMOTE line, B6). */
    val rtt = MutableStateFlow(0L)
    /** The link dropped and the phone is getting it back by itself (B7). */
    val relinking = MutableStateFlow(false)
    /** The last connect() failed in a way worth trying again (no answer), not a refusal that needs the user. */
    @Volatile var retryable = false
        private set

    /** This phone's name for the server: its model and an id of its own, the same every time (the server
     *  lets the same phone take over a connection that dropped, and names it to a second phone). */
    lateinit var phoneName: String
        private set

    /** The waterfall over the link (picture J1, Randal 2026-12-13): points across the screen and rows a
     *  second. Full is Direct's; MB an hour measured on the simulator with two screens a row (zoomed in). */
    class Quality(val name: String, val points: Int, val fps: Int, val mbHour: Int)
    val QUALITIES = listOf(Quality("Light", 1024, 15, 70), Quality("Medium", 1024, 30, 130), Quality("Full", 2048, 30, 260))
    val quality = MutableStateFlow(2)

    fun setQuality(q: Int) {
        quality.value = q.coerceIn(0, QUALITIES.size - 1)
        prefs.edit().putInt("quality", quality.value).apply()
        engine?.let { applyQuality(it) }
    }

    private fun applyQuality(e: RemoteEngine) = QUALITIES[quality.value].let { e.rowsQuality(it.points, it.fps) }

    /** The HL2+ speaker in the shack while the phone is connected (Randal 2026-12-13: off unless turned on). */
    val shackSpeaker = MutableStateFlow(false)

    fun setShackSpeaker(on: Boolean) {
        shackSpeaker.value = on
        prefs.edit().putBoolean("shackSpeaker", on).apply()
        engine?.shackSpeaker(on)
    }

    /** Sound held back on the phone against stalls (remote_sound.c): off = automatic, on = never less than reserveMs.
     *  The phone's own, not deskHPSDR's "RX Audio Network Reserve": that one only works with Protocol 2 radios. */
    val reserveOn = MutableStateFlow(false)
    val reserveMs = MutableStateFlow(200)

    fun setReserve(on: Boolean, ms: Int) {
        reserveOn.value = on
        reserveMs.value = ms.coerceIn(RESERVE_MIN, RESERVE_MAX)
        prefs.edit().putBoolean("reserveOn", on).putInt("reserveMs", reserveMs.value).apply()
        applyReserve()
    }

    private fun applyReserve() = Native.remoteReserve(if (reserveOn.value) reserveMs.value else 0)

    const val RESERVE_MIN = 80
    const val RESERVE_MAX = 500

    fun init(ctx: Context) {
        RemoteEngine.onRow = { db, w, f, h -> Native.rowsPush(db, w, f, h) }   // rows drawn like Direct's
        RemoteEngine.onTxRow = { db, w, f, h -> Native.txRowPush(db, w, f, h) }   // the TX spectrum, as Direct's
        RemoteEngine.onSound = { s, d, o, n -> Native.remoteSoundPacket(s, d, o, n) }
        RemoteEngine.onSoundOn = { Native.remoteSound(it) }
        RemoteEngine.mic = object : RemoteEngine.Companion.MicSource {   // remote voice (7d): remote_mic.c
            override fun start() = Native.remoteMic(true)
            override fun next(buf: ByteArray, timeoutMs: Int) = Native.remoteMicNext(buf, timeoutMs)
            override fun stop() { Native.remoteMic(false) }
            override fun mute(on: Boolean) = Native.remoteMute(on)
        }
        RemoteEngine.sideTone = object : RemoteEngine.Companion.SideTone {   // a CW keyer on the phone (9 B): cw_side.c
            override fun ready(hz: Int, level: Int) = Native.cwSideReady(hz, level)
            override fun key(down: Boolean) = Native.cwSideKey(down)
            override fun close() = Native.cwSideClose()
        }
        val app = ctx.applicationContext
        RemoteEngine.onMicTrouble = {
            Tx.note.value = (if (Tx.hasMicPermission(app)) "The phone's mic couldn't open: silence goes out"
                             else "Remote voice needs the microphone permission") to System.currentTimeMillis()
        }
        if (::prefs.isInitialized) return
        prefs = ctx.getSharedPreferences("remote", Context.MODE_PRIVATE)
        selected.value = prefs.getBoolean("on", false)
        home.value = prefs.getString("home", "") ?: ""
        quality.value = prefs.getInt("quality", 2).coerceIn(0, QUALITIES.size - 1)
        shackSpeaker.value = prefs.getBoolean("shackSpeaker", false)
        reserveOn.value = prefs.getBoolean("reserveOn", false)
        reserveMs.value = prefs.getInt("reserveMs", 200).coerceIn(RESERVE_MIN, RESERVE_MAX)
        applyReserve()
        away.value = prefs.getString("away", "") ?: ""
        port.value = prefs.getInt("port", RemoteEngine.PORT)
        key.value = prefs.getString("key", "") ?: ""
        val id = prefs.getString("id", null) ?: buildString {
            val r = SecureRandom()
            repeat(4) { append("ABCDEFGHJKLMNPQRSTUVWXYZ23456789"[r.nextInt(32)]) }
        }.also { prefs.edit().putString("id", it).apply() }
        phoneName = "${Build.MODEL} $id"
    }

    fun select(on: Boolean) { selected.value = on; prefs.edit().putBoolean("on", on).apply() }
    fun setHome(v: String) { home.value = v.trim(); prefs.edit().putString("home", home.value).apply() }
    fun setAway(v: String) { away.value = v.trim(); prefs.edit().putString("away", away.value).apply() }
    fun setPort(v: Int) { port.value = v; prefs.edit().putInt("port", v).apply() }
    fun setKey(v: String) { key.value = v.replace(" ", "").uppercase(); prefs.edit().putString("key", key.value).apply() }

    /** The test setting (step 2b4) and the scanned code (2c2): "host[,tailscale-host][:port]:KEY". */
    fun setFromCode(code: String): Boolean {
        val parts = code.trim().removePrefix("droidhpsdr:").split(":")
        if (parts.size < 2) return false
        val k = RemoteEngine.cleanKey(parts.last()) ?: return false
        val hosts = parts[0].split(",")
        setHome(hosts[0])
        setAway(hosts.getOrElse(1) { "" })
        setPort(if (parts.size >= 3) parts[1].toIntOrNull() ?: RemoteEngine.PORT else RemoteEngine.PORT)
        setKey(k)
        select(true)
        return true
    }

    val engine: RemoteEngine? get() = Engines.current as? RemoteEngine

    /**
     * Connects (home address first, then Tailscale) and makes the remote engine the one the screens use.
     * Blocking: the service's start thread. Returns "" when connected, else the words for the screen.
     */
    @Synchronized   // with disconnect(): switching to Direct during a connect waits for it, then hangs up
    fun connect(): String {
        engine?.let { if (it.gone == null) return "" }
        retryable = false
        val addrs = listOf(home.value to "home WiFi", away.value to "Tailscale").filter { it.first.isNotBlank() }
        if (addrs.isEmpty()) return fail(Msg(Tone.RED, "No server address", "type the shack PC's address, or scan its code"))
        if (RemoteEngine.cleanKey(key.value) == null) return fail(Msg(Tone.RED, "No pairing key", "scan the server's code, or type its 16 letters"))
        msg.value = Msg(Tone.BLUE, "Connecting to the shack PC…", if (addrs.size > 1) "home address first, then Tailscale" else addrs[0].first)
        var last: Msg? = null
        for ((addr, name) in addrs) {
            try {
                val e = RemoteEngine.connect(addr, port.value, key.value, phoneName, name)
                if (!selected.value) { e.stop(); return fail(Msg(Tone.GREY, "Not connected")) }   // Direct picked meanwhile
                applyQuality(e)
                if (shackSpeaker.value) e.shackSpeaker(true)
                Tx.remoteMic(e)   // link 8: the server starts on the phone's mic; the HL2+ jack if that's picked (code review)
                Engines.current = e
                Radio.engineSwitched()
                Tx.engineChanged(true)
                Hl2.engineChanged(true)
                appsEngineChanged()
                via.value = name
                msg.value = Msg(Tone.GREEN, "Connected · $name", "starting the radio")
                Log.i("droidHPSDR", "remote: connected to $addr ($name)")
                return ""
            } catch (r: RemoteEngine.Refused) {
                // a refusal is the server's own answer: no point trying the other address
                return fail(when (r.code) {
                    "key" -> Msg(Tone.RED, "The key doesn't match", "the server got a new key: scan its code again")
                    "version" -> Msg(Tone.RED, "Versions don't match", r.words)
                    "busy" -> Msg(Tone.AMBER, "Another phone is using it", r.words)
                    "fake" -> Msg(Tone.RED, "Not your server", r.words)
                    else -> Msg(Tone.RED, "Not a DroidHPSDR server", r.words)
                })
            } catch (e: Exception) {
                Log.i("droidHPSDR", "remote: $addr: $e")
                last = Msg(Tone.RED, "Server not answering", "is the PC on? away from home: is Tailscale on, on both?")
                retryable = true
            }
        }
        return fail(last!!)
    }

    private fun fail(m: Msg): String {
        msg.value = m
        via.value = ""
        return m.head + (if (m.body.isNotEmpty()) ": " + m.body else "")
    }

    /** What the radio's state means on the page, while connected (called by the poll). */
    fun radioMsg(e: RemoteEngine): Msg = when (e.radioState) {
        "running" -> Msg(Tone.GREEN, "Connected · ${e.rttMs} ms · ${e.via}", hl2Words(e) + " · receive only")
        "waiting" -> Msg(Tone.AMBER, "deskHPSDR has the radio", "close deskHPSDR on the PC; the phone never takes it over")
        "error" -> Msg(Tone.AMBER, "The server can't find the HL2", e.radioWords.ifBlank { "power, cable, or the radio's address in the server's settings" })
        "starting" -> Msg(Tone.BLUE, "Connected · ${e.via}", "starting the radio")
        else -> Msg(Tone.GREY, "Connected · ${e.via}", "the radio is stopped")
    }

    private fun hl2Words(e: RemoteEngine): String {
        val p = e.hl2Info().split("|")
        return if (p.getOrNull(0) == "1") "HL2 with IO board" else "HL2"
    }

    /** Hangs up (the server then lets go of the HL2) and goes back to the phone's own engine. */
    @Synchronized
    fun disconnect() {
        relinking.value = false
        engine?.stop()
        Engines.current = Native
        Radio.engineSwitched()
        Tx.engineChanged(false)
        Hl2.engineChanged(false)
        appsEngineChanged()
        via.value = ""
        msg.value = Msg(Tone.GREY, "Not connected")
    }
}
