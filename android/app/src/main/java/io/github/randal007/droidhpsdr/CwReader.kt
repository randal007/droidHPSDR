// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import java.io.IOException
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import java.util.concurrent.Executors
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * The CW reader (docs/APPS-PLAN.md): every Morse station in the passband as text. The receiver is in the native core (apps/cwread, its lines in
 * cw_app.h), on the phone in Direct, on the server in Remote; stations and callsigns are CwText.kt's. It leaves the radio alone: mode, filter,
 * pitch and dial stay what they are, so somebody working CW can have it open; only "Hear 3 kHz", which one asks for, changes them, and
 * puts them back. It never transmits. It runs while its screen is open, or its line on the main screen. Main thread, but the files.
 */
internal object CwReader {
    data class Opts(val size: Int = 1, val line: Boolean = false, val keep: Boolean = false)
    val opts = MutableStateFlow(Opts())
    val note = MutableStateFlow("" to 0L)
    /** Something changed: the screen follows. */
    val version = mutableIntStateOf(0)
    val store = CwStore { engine.appCmd(ID, it) }
    /** The station whose text shows; null: the one the receiver listens to by itself. */
    var shown by mutableStateOf<String?>(null)
        private set
    /** Hears all of 3 kHz in USB-D for now. */
    var wide by mutableStateOf(false)
        private set

    private var prefs: SharedPreferences? = null
    private var file: File? = null
    private val disk = Executors.newSingleThreadExecutor()
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private var users = 0                          // the screen, the line on the main screen
    private var startedAt = 0L
    private var held = false                       // the one shown is the one the receiver was told to stay with
    private var picking = 0L                       // a tone was tapped: the station that's picked next is the one to show
    private var lastMain: String? = null
    private var target = 0L                        // where "Hear 3 kHz" goes, until it's there

    fun init(ctx: Context) {
        val p = ctx.getSharedPreferences("cwread", Context.MODE_PRIVATE)
        prefs = p
        file = File(ctx.filesDir, "cw.txt")
        opts.value = Opts(p.getInt("size", 1), p.getBoolean("line", false), p.getBoolean("keep", false))
        store.place(p.getString("place", "") ?: "")
        store.onText = { st, l, from -> if (opts.value.keep) unsaved.getOrPut(st.key) { Part(l.at, l.hz, store.nr) }.let { p -> l.text.substring(from).let { p.text.append(it); if (' ' in it) p.word = store.nr } } }
    }
    fun set(o: Opts) {
        if (opts.value.keep != o.keep) write(true)
        opts.value = o
        prefs?.edit()?.putInt("size", o.size)?.putBoolean("line", o.line)?.putBoolean("keep", o.keep)?.apply()
    }
    fun say(t: String) { note.value = t to System.currentTimeMillis() }

    fun open() {
        if (users++ > 0) return
        // from the main screen's line to the app, and back: the text goes on (another app may have been open between)
        if (going) { going = false; main.removeCallbacks(end) }
        begin()
    }
    private fun begin() {
        startedAt = System.currentTimeMillis()
        engine.appOn(ID, true)
        store.begin(startedAt)
    }
    fun close() {
        if (--users > 0) return
        users = 0
        hearWide(false)
        going = true
        main.postDelayed(end, 6000)
    }
    private var going = false
    private val end = Runnable {
        going = false
        engine.appOn(ID, false)
        poll()
        main.postDelayed(::ended, 800)              // it reads what it has to the end first
    }
    private fun ended() {
        if (users > 0 || going) return
        poll()
        write(true)
        shown = null; held = false
        store.stations.forEach { it.live = false; it.main = false; it.picked = false; it.tail = ""; it.tailSure = "" }
        version.intValue++
    }
    /** Remote connected or gone (any thread). */
    fun engineChanged() {
        if (engine !== Native) Native.appOn(null, false)
        main.post { if (going) { main.removeCallbacks(end); end.run() }; if (users > 0) begin() }
    }

    /** Several times a second while it's open. */
    fun poll() {
        val ms = System.currentTimeMillis()
        if (wide) { AppRadio.setUp(); if (AppRadio.live()) target = 0 }
        var some = false
        for (l in engine.appTake(ID).split('\n')) if (l.isNotEmpty()) { store.line(l.split('\t'), ms); some = true }
        val was = store.now
        store.tick(ms)
        store.stations.firstOrNull { it.main }?.let { lastMain = it.key }
        if (picking > 0) store.stations.firstOrNull { it.picked }?.let { if (shown != it.key) { shown = it.key; some = true }; if (ms - picking > 1200) picking = 0 }
        // the receiver has let go of the one picked (another band, out of the filter): so does the screen. One that was gone when it was tapped stays, to be read
        if (shown != null && store.now?.sending == false) store.stations.firstOrNull { it.key == shown }.let { if (it?.picked == true) held = true else if (held || it == null) { shown = null; held = false; some = true } }
        if (some || was !== store.now) version.intValue++
        write(false)
    }
    /** Whose text shows. */
    fun current(): CwStation? = store.stations.let { l -> shown?.let { k -> l.firstOrNull { it.key == k } } ?: l.firstOrNull { it.main } ?: l.firstOrNull { it.key == lastMain } }
    /** It runs and says so. After a few seconds without a word something is wrong. */
    fun silent() = Radio.running && store.now == null && System.currentTimeMillis() - startedAt > 6000

    // ---- which one

    /** A tap on the waterfall: whatever is there. */
    fun pick(tone: Int) {
        if (store.now?.sending == true) { say("You're sending: it rests"); return }
        picking = System.currentTimeMillis()
        engine.appCmd(ID, "pick\t$tone")
    }
    /** A tap on a station. One that's gone: only its text. */
    fun pick(st: CwStation) {
        shown = st.key
        held = false
        picking = 0
        if (st.live) engine.appCmd(ID, "pick\t${st.tone}")
        version.intValue++
    }
    fun auto() { shown = null; picking = 0; engine.appCmd(ID, "pick\t0"); version.intValue++ }
    fun clear() { store.clear(); shown = null; lastMain = null; engine.appCmd(ID, "pick\t0"); version.intValue++ }

    // ---- the radio, only when asked

    /** All of 3 kHz at once: USB-D, the dial 1 kHz lower, so what was heard stays in the middle. */
    fun hearWide(on: Boolean) {
        if (on == wide) return
        if (on && !may()) return
        wide = on
        if (on) { val f = (Radio.freq.value - if (Radio.status.value.mode.let { it == Modes.DIGU || it == Modes.USB }) 0 else 1000).coerceAtLeast(0); target = f; AppRadio.open(near = 1, ritOff = true) { listOf(target.takeIf { it > 0 } ?: Radio.freq.value) }; if (AppRadio.live()) target = 0 }
        else AppRadio.close()
    }
    private fun may(): Boolean {
        when {
            !Radio.running -> say("The radio isn't running")
            Radio.status.value.locked -> say("The dial is locked")
            Tx.v.value[Tx.ON_AIR] != 0.0 -> say("Not while you're sending")
            else -> return true
        }
        return false
    }
    /** The dial on that station: it's heard on your pitch, and you'd answer on its frequency. In CWU unless it's a CW mode already. */
    fun zeroBeat(st: CwStation) {
        if (!may()) return
        if (!Radio.canTune(st.hz)) return
        hearWide(false)                             // puts the mode it found back, and RIT
        val rit = Radio.status.value.let { if (it.ritOn) it.rit else 0 }
        if (!isCwMode(Radio.status.value.mode)) Radio.setMode(Modes.CWU)
        Radio.tune((st.hz - rit).toDouble(), exact = true)
        say("On ${khz(st.hz)} kHz: it's on your pitch")
    }
    fun khz(hz: Long): String = "%.2f".format(Locale.US, hz / 1000.0)

    // ---- the file

    /** [nr]: the first piece in it; [word]: the one with its last space. */
    private class Part(var at: Long, val hz: Long, var nr: Long, var word: Long = nr, val text: StringBuilder = StringBuilder())
    private val unsaved = LinkedHashMap<String, Part>()
    private fun write(all: Boolean) {
        if (unsaved.isEmpty()) { if (all) keepPlace(); return }
        val out = StringBuilder()
        val i = unsaved.entries.iterator()
        while (i.hasNext()) {
            val (k, p) = i.next()
            val st = store.stations.firstOrNull { it.key == k }
            if (!all && st != null && st.live && st.idle < 12) {
                val to = if (p.text.length < 300) -1 else p.text.lastIndexOf(' ')          // a long one in pieces, but whole words
                if (to <= 0) continue
                out.append(line(p, st, p.text.substring(0, to)))
                p.text.delete(0, to + 1); p.at = st.last; p.nr = p.word
                continue
            }
            if (p.text.isNotBlank()) out.append(line(p, st, p.text.toString()))
            i.remove()
        }
        val f = file ?: return
        val to = place()
        if (out.isEmpty()) { if (all) keepPlace() } else disk.execute {
            try {
                if (f.length() > 4_000_000) File(f.path + ".tmp").let { t -> t.writeText(f.readText().takeLast(2_000_000).substringAfter('\n')); t.renameTo(f) }
                f.appendText(out.toString())
                keep(to)                                // only once it's in there
            } catch (e: IOException) { main.post { say("The text couldn't be kept: ${e.message}") } }
        }
    }
    private fun line(p: Part, st: CwStation?, t: String) = CwText.fileLine(UTC.format(Instant.ofEpochMilli(p.at).atZone(ZoneOffset.UTC)), p.hz, st?.call ?: "", t)
    private fun place(): String = store.place(unsaved.entries.groupBy({ it.key.substringBeforeLast(':') }, { it.value.nr }).mapValues { it.value.min() })
    private fun keep(place: String) { prefs?.edit()?.putString("place", place)?.apply() }
    private fun keepPlace() { val to = place(); disk.execute { keep(to) } }      // after what's still being written
    fun kept(): File? = file?.takeIf { it.exists() }
    fun forgetKept(done: () -> Unit) { unsaved.clear(); val f = file ?: return; keepPlace(); disk.execute { f.delete(); main.post(done) } }
    /** All that a station sent, for sharing. */
    fun text(st: CwStation): String = st.lines.joinToString("") { CwText.fileLine(UTC.format(Instant.ofEpochMilli(it.at).atZone(ZoneOffset.UTC)), it.hz, st.call, it.text.toString()) }

    private val UTC = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm", Locale.UK)
    private const val ID = "cw"
}
