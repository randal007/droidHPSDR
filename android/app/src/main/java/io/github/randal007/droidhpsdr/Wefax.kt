// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.ContentValues
import android.content.Context
import android.content.SharedPreferences
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.util.Log
import android.util.LruCache
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import kotlinx.coroutines.flow.MutableStateFlow
import java.io.File
import java.io.IOException
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import java.util.concurrent.Executors
import java.util.zip.Deflater
import java.util.zip.GZIPInputStream
import java.util.zip.GZIPOutputStream
import kotlin.math.abs

/** What the phone does with a kept chart (wefax_jni.c). */
internal object WefaxNative {
    init { System.loadLibrary("droidhpsdr") }
    /** How sure (0: nothing found), shift, slant. asked: one long line is enough. */
    external fun straight(g: ByteArray, rows: Int, asked: Boolean, slant: Double): DoubleArray
    external fun clean(g: ByteArray, w: Int, h: Int, threads: Int): Boolean
    /** 0..1000. */
    external fun cleaned(): Int
}

/** A chart as a picture on the screen: its lines, cut at shift and slant. */
internal class WefaxPaper {
    var b: Bitmap = Bitmap.createBitmap(WefaxText.W, 256, Bitmap.Config.ARGB_8888).apply { eraseColor(-1) }; private set
    var rows = 0; private set
    private val px = IntArray(WefaxText.W * 16)
    fun take(o: WefaxPaper) { b = o.b; rows = o.rows }
    /** Lines from .. rows, from its points. */
    fun draw(g: ByteArray, rows: Int, shift: Double, slant: Double, from: Int = 0) {
        if (rows > b.height || rows < b.height / 4) {
            val n = Bitmap.createBitmap(WefaxText.W, if (from == 0) maxOf(1, rows) else minOf(WefaxText.ROWS, rows + 512), Bitmap.Config.ARGB_8888)
            n.eraseColor(-1)
            if (from > 0) android.graphics.Canvas(n).drawBitmap(b, 0f, 0f, null)
            b = n
        }
        this.rows = rows
        val n = rows.toLong() * WefaxText.W
        var r = from
        while (r < rows) {
            val k = minOf(16, rows - r)
            for (i in 0 until k) { val o = i * WefaxText.W; WefaxText.line(g, n, r + i, shift, slant) { x, v -> px[o + x] = -0x1000000 or v * 0x10101 } }
            b.setPixels(px, 0, WefaxText.W, 0, r, WefaxText.W, k)
            r += k
        }
        b.setHasMipMap(true)                               // the whole chart small: its thin lines stay
    }
}

/**
 * WeFax (docs/APPS-PLAN.md): OpenX6100's app (Hany El Imam) redrawn for the phone, with a receiver of our own in the native core
 * (apps/wefax, its commands and lines in wefax_app.h), on the phone in Direct, on the server in Remote. This side keeps the charts, straightens and
 * cleans them, and has the stations and their times. It never transmits. Main thread; files and the long work on their own.
 */
internal object Wefax {
    /** clean: the neural network over each finished chart. lpm, ioc: 0 = by itself. */
    data class Opts(val clean: Boolean = true, val shades: Boolean = false, val start: Boolean = true, val stop: Boolean = true, val join: Boolean = true, val lpm: Int = 0, val ioc: Int = 0)
    /** rx: 0 listening, 1 a start tone, 2 phasing, 3 receiving. db: null no signal; off: Hz, null not known. */
    data class State(val rx: Int = 0, val db: Int? = null, val off: Int? = null, val tone: Int = 0, val muted: Boolean = false)
    /** The one coming in. mine: shift and slant were set by hand. */
    class Live(val id: String, val utc: Long, val hz: Long, val how: Char) {
        val lines = WefaxLines()
        var lpm = 120; var ioc = 576; var shift = 0.0; var slant = 0.0; var sure = 0; var mine = false
        val paper = WefaxPaper()
        var asked = 0L
    }
    /** A chart to tune to when it starts. */
    data class Book(val utc: Long, val hz: Long, val name: String)

    val opts = MutableStateFlow(Opts())
    var state by mutableStateOf(State()); private set
    val note = MutableStateFlow("" to 0L)
    /** The newest first. */
    val charts = MutableStateFlow<List<WefaxChart>>(emptyList())
    var live by mutableStateOf<Live?>(null); private set
    /** Goes up with every change of the live one's picture. */
    val version = mutableIntStateOf(0)
    val stations = MutableStateFlow<List<WefaxStation>>(emptyList())
    /** The list is one of your own. */
    var own by mutableStateOf(false); private set
    val books = MutableStateFlow<List<Book>>(emptyList())
    /** Cleaning: which chart (""), how far. */
    var cleaning by mutableStateOf(""); private set
    var cleaned by mutableFloatStateOf(0f); private set

    var open = false; private set
    private lateinit var prefs: SharedPreferences
    private lateinit var app: Context
    private lateinit var dir: File
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private val disk = Executors.newSingleThreadExecutor { Thread(it, "wefax-files").apply { isDaemon = true } }
    private val work = Executors.newSingleThreadExecutor { r -> Thread({ android.os.Process.setThreadPriority(5); r.run() }, "wefax-work").apply { isDaemon = true } }

    fun init(ctx: Context) {
        app = ctx.applicationContext
        prefs = ctx.getSharedPreferences("wefax", Context.MODE_PRIVATE)
        dir = File(ctx.filesDir, "wefax")
        opts.value = Opts(prefs.getBoolean("clean", true), prefs.getBoolean("shades", false), prefs.getBoolean("start", true), prefs.getBoolean("stop", true), prefs.getBoolean("join", true), prefs.getInt("lpm", 0), prefs.getInt("ioc", 0))
        disk.execute {
            val l = dir.listFiles { f -> f.name.endsWith(".txt") && f.name != MINE }.orEmpty().mapNotNull { f ->
                val id = f.name.removeSuffix(".txt")
                try { WefaxChart.of(id, f.readText())?.takeIf { raw(id).exists() }?.let { it.copy(cleaned = it.cleaned && clean(id).exists()) } } catch (_: IOException) { null }
            }
            main.post { charts.value = (charts.value + l).distinctBy { it.id }.sortedByDescending { it.utc } }
            list()
        }
    }

    fun say(t: String) { note.value = t to System.currentTimeMillis() }
    private fun cmd(vararg p: Any) = engine.appCmd("wefax", p.joinToString("\t"))
    fun set(o: Opts) {
        opts.value = o
        prefs.edit().putBoolean("clean", o.clean).putBoolean("shades", o.shades).putBoolean("start", o.start).putBoolean("stop", o.stop).putBoolean("join", o.join).putInt("lpm", o.lpm).putInt("ioc", o.ioc).apply()
        if (open) tell()
    }
    private fun tell() {
        val o = opts.value
        for ((k, v) in listOf("start" to o.start, "stop" to o.stop, "join" to o.join, "shades" to o.shades)) cmd("set", k, if (v) 1 else 0)
        cmd("set", "lpm", o.lpm); cmd("set", "ioc", o.ioc)
    }

    // ---- the stations
    private const val MINE = "stations.txt"
    private fun list() {                                   // on "disk"
        val f = File(dir, MINE)
        val mine = try { if (f.exists()) WefaxText.stations(f.readText()) else emptyList() } catch (_: IOException) { emptyList() }
        val l = mine.ifEmpty { app.assets.open("wefax/stations.txt").use { WefaxText.stations(it.readBytes().toString(Charsets.UTF_8)) } }
        main.post { stations.value = l; own = mine.isNotEmpty() }
    }
    /** A list of your own instead of ours; null: ours again. */
    fun bring(uri: Uri?) = disk.execute {
        val f = File(dir, MINE)
        try {
            if (uri == null) f.delete() else {
                val b = (app.contentResolver.openInputStream(uri) ?: throw IOException("no file")).use { i -> i.readNBytes(4_000_000) }
                val l = WefaxText.stations(b.toString(Charsets.UTF_8))
                if (l.isEmpty()) { main.post { say("No stations in that file") }; return@execute }
                dir.mkdirs()
                f.writeBytes(b)
                main.post { say("${l.size} stations") }
            }
            list()
        } catch (e: Exception) { main.post { say("Not brought in: ${e.message}") } }       // whatever its owner throws
    }
    /** Where My station is, if its grid is set. */
    fun home() = Aprs.place(Station.grid.value.trim())
    fun here(minute: Int) = WefaxText.at(stations.value, Radio.freq.value, minute)

    // ---- the radio
    fun tune(dial: Long, name: String = ""): Boolean {
        if (Radio.status.value.locked) { say("The dial is locked"); return false }
        if (!Radio.running) { say("The radio isn't running"); return false }
        Radio.tune(dial.toDouble(), exact = true)
        if (Radio.status.value.mode != Modes.DIGU) { Radio.setMode(Modes.DIGU); Radio.filterPreset(AppRadio.WIDE) }
        if (name.isNotEmpty()) say(name)
        prefs.edit().putLong("dial", dial).apply()
        return true
    }
    fun nudge(hz: Int) { if (Radio.status.value.locked) say("The dial is locked") else Radio.tune((Radio.freq.value + hz).toDouble(), exact = true) }
    fun book(b: Book) { books.value = (books.value.filter { it != b && abs(it.utc - b.utc) >= 60 } + b).sortedBy { it.utc }; say("At ${CLOCK.format(at(b.utc))} it goes to ${WefaxText.khz(b.hz)} kHz, if WeFax is open") }
    fun unbook(b: Book) { books.value = books.value - b }
    private fun booked(now: Long) {
        val b = books.value.firstOrNull() ?: return
        if (now / 1000 < b.utc - 45) return
        if (now / 1000 > b.utc + 300) { unbook(b); say("Missed: ${b.name}"); return }
        if (!AppRadio.live() || Tx.v.value[Tx.ON_AIR] != 0.0) return
        unbook(b)
        if (abs(Radio.freq.value - (b.hz - WefaxText.CENTRE)) > 300) tune(b.hz - WefaxText.CENTRE, "Now: ${b.name}")
    }

    fun begin() {
        state = State()
        if (live != null) asking = System.currentTimeMillis()
        engine.appOn("wefax", true)
        tell()
        cmd("all")
    }
    fun open() {
        if (open) return
        open = true
        landed = false
        stayed = here(0) != null
        begin()
        AppRadio.open(near = 700, f = ::dials)
    }
    private fun dials() = stations.value.flatMap { s -> s.freqs.map { it.dial } }
    /** On a chart station already: it stays there. Else where you were the last time. */
    private var landed = false
    private fun land() {
        if (landed || !AppRadio.live() || stations.value.isEmpty()) return
        landed = true
        val last = prefs.getLong("dial", 0)
        if (last > 0 && !stayed) tune(last)
    }
    private var stayed = false
    fun close() {
        if (!open) return
        open = false
        engine.appOn("wefax", false)
        AppRadio.close()
        live?.let { over(it) }
        state = State()
    }
    /** Remote connected or gone (any thread). */
    fun engineChanged() {
        if (engine !== Native) Native.appOn(null, false)
        main.post { waiting.clear(); if (open) begin() }
    }
    fun now() = cmd("now")
    fun end(keep: Boolean) { live?.let { if (!keep) dropped = it.id }; cmd(if (keep) "keep" else "drop") }
    private var dropped = ""
    private var asking = 0L                                // connected again in the middle of one: is it still there?

    // ---- what comes in
    /** Finished on the other side, its lines still on their way here. */
    private class Coming(val c: WefaxChart, val lines: WefaxLines) { var asked = 0L; var had = -1; var tries = 0 }
    private val waiting = LinkedHashMap<String, Coming>()
    private fun seen() = prefs.getString("seen", "")!!.split(' ')

    fun poll() {
        AppRadio.setUp()
        land()
        val now = System.currentTimeMillis()
        booked(now)
        for (l in engine.appTake("wefax").split('\n')) if (l.isNotEmpty()) {
            val f = l.split('\t')
            fun s(i: Int) = f.getOrElse(i) { "" }
            fun n(i: Int) = s(i).toIntOrNull() ?: 0
            fun d(i: Int) = s(i).toDoubleOrNull() ?: 0.0
            when (f[0]) {
                "s" -> state = State(n(1), n(2).takeIf { it > -99 }, n(3).takeIf { it != 999 }, n(4), n(5) == 1)
                "p" -> {
                    if (live?.id != s(1)) { live?.let { over(it) }; live = Live(s(1), s(5).toLongOrNull() ?: 0, s(6).toLongOrNull() ?: 0, s(4).firstOrNull() ?: 's') }
                    asking = 0
                    live?.let { it.lpm = n(2); it.ioc = n(3) }
                    version.intValue++
                }
                "m" -> live?.takeIf { it.id == s(1) }?.let { v ->
                    v.lpm = n(2); v.ioc = n(3); v.sure = n(6)
                    if (!v.mine) { v.shift = d(4); v.slant = if (v.sure == 0) slantOf(v.hz) ?: d(5) else d(5); redraw() }
                }
                "l" -> {
                    val v = live?.takeIf { it.id == s(1) }
                    val row = n(2)
                    if (v != null) { if (v.lines.put(row, s(3))) { v.paper.draw(v.lines.g, v.lines.rows, v.shift, v.slant, WefaxText.touched(row, v.shift, v.slant)); version.intValue++ } }
                    else waiting[s(1)]?.lines?.put(row, s(3))
                }
                "k" -> finished(f)
                "x" -> gone(s(1))
            }
        }
        live?.let { v ->                                   // lines that got lost on the way, or came before this phone was here
            val m = v.lines.missing(v.lines.rows)
            if (v.id !in waiting && (m < v.lines.rows || v.lines.rows == 0 && now - v.asked > 5000) && now - v.asked > 3000) { v.asked = now; cmd("get", v.id, m) }
            if (asking != 0L && now - asking > 6000) { asking = 0; over(v) }       // the other side knows nothing of it: keep what's here
        }
        for (c in waiting.values.toList()) {
            val m = c.lines.missing(c.c.rows)
            if (m == c.c.rows) save(c)
            else if (now - c.asked > 4000) { if (m == c.had && c.asked != 0L && c.tries++ > 5) { save(c); continue }; if (m != c.had) c.tries = 0; c.had = m; c.asked = now; cmd("get", c.c.id, m); break }
            else break                                     // one after the other
        }
    }
    private fun redraw(from: Int = 0) { live?.let { it.paper.draw(it.lines.g, it.lines.rows, it.shift, it.slant, from) }; version.intValue++ }
    /** By hand, the one coming in. */
    fun straighten(shift: Double, slant: Double) { live?.let { it.mine = true; it.shift = shift; it.slant = slant; redraw() } }

    private fun finished(f: List<String>) {
        fun s(i: Int) = f.getOrElse(i) { "" }
        val id = s(1)
        val v = live?.takeIf { it.id == id }
        if (id in seen() || id in waiting) { if (v != null) live = null; return }
        val hz = s(6).toLongOrNull() ?: 0
        val utc = s(5).toLongOrNull() ?: 0
        val how = s(4).firstOrNull() ?: 's'
        val rows = (s(7).toIntOrNull() ?: 0).coerceIn(0, WefaxText.ROWS)
        if (rows == 0 || rows < 40 && v == null) return
        var c = named(WefaxChart(id, utc, hz, s(2).toIntOrNull() ?: 120, s(3).toIntOrNull() ?: 576, how, rows, s(8).toDoubleOrNull() ?: 0.0, s(9).toDoubleOrNull() ?: 0.0, s(10).toIntOrNull() ?: 0, "", "", "", s(11).firstOrNull() ?: 't'))
        if (v != null && v.mine) c = c.copy(shift = v.shift, slant = v.slant, mine = true)
        waiting[id] = Coming(c, v?.lines ?: WefaxLines())
    }
    private fun named(c: WefaxChart): WefaxChart {
        val at = WefaxText.at(stations.value, c.hz, WefaxText.minute(c.utc)) ?: return c
        return c.copy(call = at.second.call, place = at.first.place, title = WefaxText.which(at.second.entries, c.utc, c.how == 'j' || c.how == 'n')?.text ?: "")
    }
    /** The other side has forgotten it, or nothing came of it. */
    private fun gone(id: String) {
        waiting[id]?.let { save(it); return }
        val v = live?.takeIf { it.id == id } ?: return
        if (dropped == id) { live = null; say("Forgotten") } else over(v)
    }
    /** Nothing more will come of the live one: what's here is kept, if it's worth it. */
    private fun over(v: Live) {
        if (live === v) live = null
        asking = 0
        if (v.lines.rows >= 40 && v.id !in seen()) save(Coming(named(WefaxChart(v.id, v.utc, v.hz, v.lpm, v.ioc, v.how, v.lines.rows, v.shift, v.slant, v.sure, "", "", "", 'q', mine = v.mine)), v.lines))
        else if (v.id !in seen() && open) say("Too little of it came to keep")
    }

    // ---- the charts kept: <id>-r.gz the points as they came, <id>-c.gz cleaned, <id>-t.png small, <id>.txt what's known
    private fun raw(id: String) = File(dir, "$id-r.gz")
    private fun clean(id: String) = File(dir, "$id-c.gz")
    fun small(id: String) = File(dir, "$id-t.png")
    private fun write(f: File, g: ByteArray, n: Int): Boolean = try {
        dir.mkdirs()
        val t = File(f.path + ".new")
        object : GZIPOutputStream(t.outputStream(), 65536) { init { def.setLevel(Deflater.BEST_SPEED) } }.use { it.write(g, 0, n) }
        t.renameTo(f)
    } catch (e: IOException) { Log.e("droidHPSDR", "wefax: $e"); false }

    private fun save(w: Coming) {
        val c = w.c
        waiting.remove(c.id)
        if (live?.id == c.id) live = null
        prefs.edit().putString("seen", (seen() + c.id).takeLast(40).joinToString(" ")).apply()
        val n = c.rows * WefaxText.W
        val g = w.lines.g.let { if (it.size == n) it else ByteArray(n) { i -> if (i < it.size) it[i] else -1 } }
        val known = slantOf(c.hz)
        work.execute {
            if (!write(raw(c.id), g, n)) { main.post { say("The chart couldn't be saved") }; return@execute }
            var d = c
            if (!c.mine && c.sure == 0) {                  // nothing to go by while it came in: with the whole of it there's more
                val a = WefaxNative.straight(g, c.rows, false, known ?: c.slant)
                d = c.copy(shift = a[1], slant = a[2], sure = if (a[0] > 0) 1 else 0)
            }
            main.post {
                loaded.put(d.id + "r", g)
                keep(d)
                if (d.mine || d.sure == 2) remember(d)
                say("Chart kept: ${d.title.ifEmpty { "${d.rows} lines" }}")
                if (opts.value.clean) cleanUp(d)
            }
        }
    }
    private fun keep(c: WefaxChart) {
        charts.value = (listOf(c) + charts.value.filter { it.id != c.id }).sortedByDescending { it.utc }
        disk.execute { try { dir.mkdirs(); File(dir, "${c.id}.txt").writeText(c.line()) } catch (e: IOException) { Log.e("droidHPSDR", "wefax: $e") } }
        work.execute {                                     // its small picture, as it's seen
            val g = read(c, false) ?: return@execute
            val (w, h, p) = WefaxText.page(g, c.rows, seenShift(c, false), seenSlant(c, false), c, 4)
            try { small(c.id).outputStream().use { WefaxText.png(w, h, p, it) } } catch (e: IOException) { Log.e("droidHPSDR", "wefax: $e") }
            main.post { thumbs.remove(c.id); thumbed.intValue++ }
        }
    }
    /** The cleaned one is a stream of its own, from the lines as they were cut when it was made. */
    fun seenShift(c: WefaxChart, asCame: Boolean) = if (c.cleaned && !asCame) c.shift - c.cShift else c.shift
    fun seenSlant(c: WefaxChart, asCame: Boolean) = if (c.cleaned && !asCame) c.slant - c.cSlant else c.slant

    /** The network over it, in its time; the original stays. */
    fun cleanUp(c: WefaxChart) {
        if (cleaning.isEmpty()) { cleaning = c.id; cleaned = 0f }
        work.execute {
            val now = charts.value.firstOrNull { it.id == c.id }
            val g = now?.let { read(it, true) }
            if (g == null) { main.post { if (cleaning == c.id) cleaning = "" }; return@execute }     // deleted meanwhile
            main.post { cleaning = c.id }
            val p = WefaxText.cut(g, now.rows, now.shift, now.slant).third
            val ok = WefaxNative.clean(p, WefaxText.W, now.rows, 3) && write(clean(c.id), p, p.size)
            main.post {
                cleaning = ""
                val n = charts.value.firstOrNull { it.id == c.id } ?: return@post
                if (ok) { loaded.put(c.id + "c", p); keep(n.copy(cleaned = true, cShift = now.shift, cSlant = now.slant)) } else say("The chart couldn't be cleaned")
            }
        }
    }
    fun follow() { cleaned = WefaxNative.cleaned() / 1000f }
    /** What stands upright in it, found: shift and slant for ok, null for nothing. */
    fun byItself(v: Live?, c: WefaxChart?, slant: Double, ok: (Pair<Double, Double>?) -> Unit) {
        val rows = v?.lines?.rows ?: c!!.rows
        val live = v?.lines?.g?.copyOf(rows * WefaxText.W)
        work.execute {
            val g = live ?: read(c!!, true)
            val a = g?.let { WefaxNative.straight(it, rows, true, slant) }
            main.post { ok(if (a == null || a[0] <= 0) null else a[1] to a[2]) }
        }
    }
    /** What was changed by hand: how it lies, its name. */
    fun change(id: String, how: (WefaxChart) -> WefaxChart) { val c = charts.value.firstOrNull { it.id == id } ?: return; val n = how(c); keep(n); if (n.mine && n.slant != c.slant) remember(n) }
    fun delete(l: List<WefaxChart>) {
        val ids = l.map { it.id }.toSet()
        charts.value = charts.value.filter { it.id !in ids }
        work.execute { for (id in ids) { raw(id).delete(); clean(id).delete(); small(id).delete() }; disk.execute { for (id in ids) File(dir, "$id.txt").delete() } }
    }
    /** Bytes they take. Not on the main thread. */
    fun size() = dir.listFiles().orEmpty().sumOf { it.length() }

    private val loaded = object : LruCache<String, ByteArray>(24_000_000) { override fun sizeOf(key: String, value: ByteArray) = value.size }
    /** Its points. Not on the main thread. */
    fun read(c: WefaxChart, asCame: Boolean): ByteArray? {
        val k = c.id + if (c.cleaned && !asCame) "c" else "r"
        return loaded.get(k) ?: try {
            val g = GZIPInputStream((if (c.cleaned && !asCame) clean(c.id) else raw(c.id)).inputStream(), 65536).use { it.readBytes() }
            if (g.size < c.rows * WefaxText.W) null else g.also { loaded.put(k, it) }
        } catch (e: IOException) { Log.e("droidHPSDR", "wefax: $e"); null }
    }
    private val thumbs = object : LruCache<String, Bitmap>(32 shl 20) { override fun sizeOf(k: String, v: Bitmap) = v.byteCount }
    val thumbed = mutableIntStateOf(0)
    fun thumb(id: String): Bitmap? = thumbs.get(id) ?: BitmapFactory.decodeFile(small(id).path)?.also { thumbs.put(id, it) }

    // ---- how a station's lines lean here: its clock against this radio's (its chart leans the same the next time)
    private fun key(hz: Long) = WefaxText.at(stations.value, hz, 0)?.first?.key
    private fun slantOf(hz: Long): Double? = key(hz)?.let { k -> prefs.getFloat("slant $k", Float.NaN).takeIf { !it.isNaN() }?.toDouble() }
    private fun remember(c: WefaxChart) { key(c.hz)?.let { prefs.edit().putFloat("slant $it", c.slant.toFloat()).apply() } }

    // ---- out of here
    private val STAMP = DateTimeFormatter.ofPattern("yyyyMMdd-HHmmss", Locale.US)
    private val CLOCK = DateTimeFormatter.ofPattern("HH:mm", Locale.UK)
    private fun at(s: Long) = Instant.ofEpochSecond(s).atZone(ZoneOffset.UTC)
    fun name(c: WefaxChart) = "wefax-${STAMP.format(at(c.utc))}${listOf(WefaxText.plain(c.call.ifEmpty { c.place }), WefaxText.plain(c.title)).filter { it.isNotEmpty() }.joinToString("") { "-$it" }}.png"
    private fun file(c: WefaxChart, asCame: Boolean): File? {
        val g = read(c, asCame) ?: return null
        val (w, h, p) = WefaxText.page(g, c.rows, seenShift(c, asCame), seenSlant(c, asCame), c)
        return File(app.cacheDir, "wefax.png").apply { outputStream().buffered().use { WefaxText.png(w, h, p, it) } }
    }
    /** To the phone's gallery: Pictures/WeFax. */
    fun export(l: List<WefaxChart>, asCame: Boolean = false) {
        say("Saving...")
        work.execute {
            var n = 0
            for (c in l) try {
                val f = file(c, asCame) ?: continue
                val v = ContentValues().apply {
                    put(MediaStore.Images.Media.DISPLAY_NAME, name(c)); put(MediaStore.Images.Media.MIME_TYPE, "image/png"); put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/WeFax")
                    put(MediaStore.Images.Media.DATE_TAKEN, c.utc * 1000)
                }
                val u = app.contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, v) ?: continue
                (app.contentResolver.openOutputStream(u) ?: continue).use { o -> f.inputStream().use { it.copyTo(o) } }
                n++
            } catch (e: Exception) { Log.e("droidHPSDR", "wefax: $e") }       // the gallery's own trouble: said below
            main.post { say(if (n == l.size) "Saved in the phone's gallery: Pictures/WeFax" else "Not saved: ${l.size - n} of ${l.size}") }
        }
    }
    fun share(ctx: Context, c: WefaxChart, asCame: Boolean) = work.execute {
        val f = try { file(c, asCame) } catch (_: IOException) { null }
        main.post { if (f == null || !shareFile(ctx, f, "image/png", name(c))) say("Not shared") }
    }
}

internal val WefaxC = Color(0xFF5C9DFF)
