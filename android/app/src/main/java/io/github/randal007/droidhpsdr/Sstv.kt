// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.ContentValues
import android.content.Context
import android.content.SharedPreferences
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.ImageDecoder
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.util.Log
import android.util.LruCache
import androidx.compose.runtime.getValue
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

/**
 * SSTV (docs/APPS-PLAN.md): OpenX6100's app (Hany El Imam) redrawn for the phone. The receiver and the sound that's sent are in the native
 * core (apps/sstv, its commands and lines in sstv_app.h), on the phone in Direct, on the server in Remote; this side keeps the
 * pictures, puts the words on the ones to send, and has the contact. Opening it sends nothing. Main thread; files on their own.
 */
internal object Sstv {
    /** clean: 0 as received, 1 classic, 2 the neural one. restart: a new header during a picture starts afresh; join: pictures already under way; ident: your call after the picture. */
    data class Opts(val clean: Int = 2, val restart: Boolean = true, val join: Boolean = true, val ident: Boolean = true, val autoLog: Boolean = true)
    /** rx: 0 listening, 1 receiving, 2 looking for a picture; work: 1 decoding, 2 cleaning; tx: 1 asked for, 2 on the air. Parts: 0..1. */
    data class State(val rx: Int = 0, val mode: SstvMode? = null, val part: Float = 0f, val work: Int = 0, val workPart: Float = 0f, val tx: Int = 0, val txPart: Float = 0f, val muted: Boolean = false, val off: Int = 0, val ppm: Int = 0, val syncs: Int = 0)
    /** A picture that's kept: raw as it came, clean if it was cleaned; a sent one has raw only. */
    data class Pic(val id: String, val mode: SstvMode, val w: Int, val h: Int, val joined: Boolean, val utc: Long, val hz: Long, val call: String, val sent: Boolean, val raw: File?, val clean: File?) {
        fun file(asCame: Boolean) = if (asCame) raw ?: clean else clean ?: raw
    }
    /** What's being made to send. src: a picture's file, "" = none. zoom 1.. and x, y (-1..1): the part of it that shows. */
    data class Draft(val words: SstvWords = SstvText.WORDS[0], val ink: Int = 0, val mode: SstvMode = SstvMode.SCOTTIE1, val src: String = "", val zoom: Float = 1f, val x: Float = 0f, val y: Float = 0f, val whole: Boolean = false)

    private val INIT = Opts()
    val opts = MutableStateFlow(INIT)
    var state by mutableStateOf(State()); private set
    val note = MutableStateFlow("" to 0L)
    /** The newest first. */
    val pics = MutableStateFlow<List<Pic>>(emptyList())
    /** The one coming in, drawn line by line. */
    var live: Bitmap? = null; private set
    var liveId = ""; private set
    val liveVersion = mutableIntStateOf(0)
    var liveLine = 0; private set
    /** It was under way when it was found: how much is still to come isn't known. */
    var liveJoined = false; private set
    val draft = MutableStateFlow(Draft())
    /** The page for it is open: a picture coming in doesn't change its mode under your fingers. */
    var composing = false
    /** Your own words, after the ones it comes with. */
    val words = MutableStateFlow<List<SstvWords>>(emptyList())
    /** Pictures taken from the phone lately, the newest first. */
    val mine = MutableStateFlow<List<File>>(emptyList())
    /** On its way out: from the tap on Send until it's over. */
    var sending by mutableStateOf<Going?>(null); private set

    // the contact
    val qso = MutableStateFlow(SstvContact())

    var open = false; private set
    private lateinit var prefs: SharedPreferences
    private lateinit var app: Context
    private lateinit var dir: File
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private val disk = Executors.newSingleThreadExecutor { Thread(it, "sstv-files").apply { isDaemon = true } }

    fun init(ctx: Context) {
        app = ctx.applicationContext
        prefs = ctx.getSharedPreferences("sstv", Context.MODE_PRIVATE)
        dir = File(ctx.filesDir, "sstv")
        opts.value = Opts(prefs.getInt("clean", INIT.clean), prefs.getBoolean("restart", true), prefs.getBoolean("join", true), prefs.getBoolean("ident", true), prefs.getBoolean("autoLog", true))
        words.value = prefs.getString("words", "")!!.split('\n').mapNotNull { l -> l.split('\t').takeIf { it.size == 5 }?.let { SstvWords(it[0], it[1], it[2], it[3], it[4] == "1") } }
        draft.value = Draft(ink = prefs.getInt("ink", 0).coerceIn(SstvText.INKS.indices), mode = SstvMode.of(prefs.getString("mode", "")!!) ?: SstvMode.SCOTTIE1, src = prefs.getString("src", "")!!, whole = prefs.getBoolean("whole", false))
        disk.execute {
            val l = load()
            val m = File(dir, "mine").listFiles().orEmpty().sortedByDescending { it.name }
            main.post { pics.value = (pics.value + l).distinctBy { it.id }; mine.value = m; if (draft.value.src.isNotEmpty() && !File(draft.value.src).exists()) set(draft.value.copy(src = "")) }
        }
    }

    fun say(t: String) { note.value = t to System.currentTimeMillis() }
    private fun cmd(vararg p: Any) = engine.appCmd("sstv", p.joinToString("\t"))

    fun set(o: Opts) {
        opts.value = o
        prefs.edit().putInt("clean", o.clean).putBoolean("restart", o.restart).putBoolean("join", o.join).putBoolean("ident", o.ident).putBoolean("autoLog", o.autoLog).apply()
        if (open) tell()
    }
    private fun tell() { val o = opts.value; cmd("set", "clean", o.clean); cmd("set", "restart", if (o.restart) 1 else 0); cmd("set", "join", if (o.join) 1 else 0) }

    // ---- the radio
    /** The sideband was picked by hand: until the frequency goes to another band. */
    private var byHand = 0
    private var side = 0
    private fun modeAt(hz: Long): Int = if (byHand != 0) byHand else if (SstvText.lower(hz)) Modes.DIGL else Modes.DIGU
    private var aimed = 0
    /** Before it opens: the sideband of what the mode finder heard, if it isn't the usual one there. */
    fun aim(lsb: Boolean, dial: Long) { aimed = if (lsb == SstvText.lower(dial)) 0 else if (lsb) Modes.DIGL else Modes.DIGU }
    fun flip() {
        if (state.tx != 0) { say("Stop sending first"); return }
        byHand = if (Radio.status.value.mode == Modes.DIGL) Modes.DIGU else Modes.DIGL
        Radio.setMode(byHand); Radio.filterPreset(AppRadio.WIDE)
    }
    fun tune(hz: Long) {
        if (state.tx != 0) { say("Stop sending first"); return }
        if (state.rx == 1 && kotlin.math.abs(hz - Radio.freq.value) > 300) end(true)       // the rest of it won't come
        Radio.tune(hz.toDouble(), exact = true)
    }
    private fun follow() {                         // the band changed: its sideband
        if (!AppRadio.live() || state.tx != 0) return
        val hz = Radio.freq.value
        val s = if (SstvText.lower(hz)) Modes.DIGL else Modes.DIGU
        if (s == side) return
        val first = side == 0
        side = s
        if (first) return
        byHand = 0
        if (Radio.status.value.mode != s) { Radio.setMode(s); Radio.filterPreset(AppRadio.WIDE) }
    }

    fun begin() {
        rows.clear()
        state = State()
        engine.appOn("sstv", true)
        tell()
        cmd("all")
    }
    fun open() {
        if (open) return
        open = true
        side = 0
        byHand = aimed; aimed = 0
        begin()
        AppRadio.open(near = 10_000, mode = ::modeAt, own = "sstv") { SstvText.bands(Radio.region.value).map { it.second } }
    }
    fun close() {
        if (!open) return
        open = false
        engine.appOn("sstv", false)
        state = State()
        live = null; liveId = ""
        sending = null
        AppTx.ask = null
        AppRadio.close()
    }
    /** Remote connected or gone (any thread). */
    fun engineChanged() {
        if (engine !== Native) Native.appOn(null, false)
        main.post { if (open) { AppTx.ask = null; sending = null; live = null; liveId = ""; begin() } }
    }

    fun now(m: SstvMode?) = cmd("now", m?.key ?: "auto")
    fun end(keep: Boolean) = cmd(if (keep) "keep" else "drop")

    // ---- what comes in
    private class Coming(val id: String, val mode: SstvMode, val w: Int, val h: Int, val joined: Boolean, val utc: Long, val kind: Char, val crc: String, val hz: Long) { val rows = SstvRows(w, h); var again = false }
    private val rows = HashMap<String, Coming>()
    private val called = HashMap<String, String>()             // an FSK ID that came before its picture was whole
    private fun seen() = prefs.getString("seen", "")!!.split(' ')

    fun poll() {
        AppRadio.setUp()
        follow()
        sending?.let { g -> if (state.tx == 0 && g.way.stuck(System.currentTimeMillis())) { cmd("halt"); sending = null; say("Not sent: no answer from the radio's side") } }
        for (l in engine.appTake("sstv").split('\n')) if (l.isNotEmpty()) {
            val f = l.split('\t')
            fun s(i: Int) = f.getOrElse(i) { "" }
            fun n(i: Int) = s(i).toIntOrNull() ?: 0
            when (f[0]) {
                "s" -> state = State(n(1), SstvMode.of(s(2)), n(3) / 1000f, n(4), n(5) / 1000f, n(6), n(7) / 1000f, n(8) == 1, n(9), n(10), n(11))
                "p" -> {
                    val m = SstvMode.of(s(2)) ?: continue
                    if (liveId != s(1) || live == null) { live = Bitmap.createBitmap(m.w, m.h, Bitmap.Config.ARGB_8888).apply { eraseColor(0xFF10151F.toInt()) }; liveId = s(1); liveLine = 0 }
                    if (!composing && m != SstvMode.SCOTTIEDX && draft.value.mode != m) set(draft.value.copy(mode = m))      // they'll want the same back
                    liveJoined = s(5) == "j"
                    liveVersion.intValue++
                }
                "l" -> if (s(1) == liveId) live?.let { b -> line(b, n(2), s(3)); liveLine = maxOf(liveLine, n(2) + 1); liveVersion.intValue++ }
                "f" -> { val m = SstvMode.of(s(2)) ?: continue
                    val k = s(1) + s(7)
                    val twice = rows[k]?.again == true
                    rows[k] = Coming(s(1), m, n(3).coerceIn(1, 320), n(4).coerceIn(1, 256), s(5) == "j", s(6).toLongOrNull() ?: 0, s(7).firstOrNull() ?: 'r', s(8), s(9).toLongOrNull() ?: Radio.freq.value).apply { again = twice } }
                "g" -> rows[s(1) + s(2)]?.let { c -> c.rows.put(n(3), s(4)); if (n(3) == c.h - 1) finished(c) }
                "x" -> { if (s(1) == liveId) { live = null; liveId = ""; liveVersion.intValue++ }; say("That picture wasn't kept") }
                // not one that was deleted here; again when the link went before its cleaned version came
                "h" -> { val p = pics.value.firstOrNull { it.id == s(1) }; if (if (p == null) s(1) !in seen() else p.clean == null && n(2) == 1) cmd("get", s(1)) }
                "a" -> sending?.let { g -> if (g.way.ack(s(1), n(2), System.currentTimeMillis())) cmd("go", g.way.key, g.ident) }
                "i" -> who(s(1), s(2))
                "u" -> say("${s(1)} on the air: that mode isn't received")
                "n" -> { val a = SstvMode.of(s(2))?.title ?: ""; when (s(1)) { "none" -> say("No picture found in 10 seconds"); "nosync" -> say("No $a lines found: the picture may be wrong"); "looks" -> say("It looks like $a, taken as ${SstvMode.of(s(3))?.title}") } }
                "q" -> { say("Not sent: a part of the picture got lost on its way to the server"); sending = null }
                "e" -> ended(n(1))
            }
        }
    }
    private val px = IntArray(320)
    private fun line(b: Bitmap, row: Int, b64: String) {
        if (row !in 0 until b.height) return
        val one = SstvRows(b.width, 1)
        if (!one.put(0, b64)) return
        one.argb(0, px)
        b.setPixels(px, 0, b.width, 0, row, b.width, 1)
    }

    private fun finished(c: Coming) {
        rows.remove(c.id + c.kind)
        if (!c.rows.whole(c.crc)) { if (!c.again) { cmd("get", c.id); rows[c.id + c.kind] = c.apply { again = true } }; return }      // a piece is missing: once more
        disk.execute {
            val b = Bitmap.createBitmap(c.w, c.h, Bitmap.Config.ARGB_8888)
            val p = IntArray(c.w)
            for (y in 0 until c.h) { c.rows.argb(y, p); b.setPixels(p, 0, c.w, 0, y, c.w, 1) }
            val f = File(dir, "${c.id}-${c.kind}.png")
            val ok = png(b, f)
            main.post {
                if (!ok) { say("The picture couldn't be saved"); return@post }
                cache.put(f.path, b)
                val was = pics.value.firstOrNull { it.id == c.id }
                val n = was?.let { if (c.kind == 'r') it.copy(raw = f) else it.copy(clean = f) }
                    ?: Pic(c.id, c.mode, c.w, c.h, c.joined, c.utc, c.hz, called.remove(c.id) ?: "", false, f.takeIf { c.kind == 'r' }, f.takeIf { c.kind != 'r' })
                keep(n)
                if (was == null) { prefs.edit().putString("seen", (seen() + c.id).takeLast(30).joinToString(" ")).apply(); if (note.value.second < System.currentTimeMillis() - 4000) say("${c.mode.title} picture saved") }
                if (c.id == liveId) { live = null; liveId = ""; liveVersion.intValue++ }                             // now the finished one shows
            }
        }
    }
    private fun who(id: String, call: String) {
        val c = SstvText.call(call)
        if (!SstvText.looksCall(c) || c == me()) return
        val p = pics.value.firstOrNull { it.id == id }
        if (p != null) keep(p.copy(call = c)) else called[id] = c
        say("The picture is from $c")
        if (qso.value.dx.isEmpty() || qso.value.logged) work(c)
    }

    // ---- the pictures kept: <id>-r.png, <id>-c.png (sent: <id>-t.png), and what's known about them in <id>.txt
    private fun png(b: Bitmap, f: File): Boolean = try {
        dir.mkdirs()
        val t = File(f.path + ".new")
        t.outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
        t.renameTo(f)
    } catch (e: IOException) { Log.e("droidHPSDR", "sstv: $e"); false }
    private fun keep(p: Pic) {
        pics.value = (listOf(p) + pics.value.filter { it.id != p.id }).sortedByDescending { it.utc }
        val t = listOf(p.mode.key, p.w, p.h, if (p.joined) 1 else 0, p.utc, p.hz, p.call, if (p.sent) 1 else 0).joinToString("\t")
        disk.execute { try { dir.mkdirs(); File(dir, "${p.id}.txt").writeText(t) } catch (e: IOException) { Log.e("droidHPSDR", "sstv: $e") } }
    }
    private fun load(): List<Pic> = dir.listFiles { f -> f.name.endsWith(".txt") }.orEmpty().mapNotNull { t ->
        try {
            val f = t.readText().split('\t')
            val id = t.name.removeSuffix(".txt")
            fun at(k: String) = File(dir, "$id-$k.png").takeIf { it.exists() }
            val sent = f[7] == "1"
            Pic(id, SstvMode.of(f[0])!!, f[1].toInt(), f[2].toInt(), f[3] == "1", f[4].toLong(), f[5].toLong(), f[6], sent, at(if (sent) "t" else "r"), at("c")).takeIf { it.raw != null || it.clean != null }
        } catch (e: Exception) { Log.e("droidHPSDR", "sstv: ${t.name}: $e"); null }       // one bad file doesn't hide the others
    }.sortedByDescending { it.utc }
    fun setCall(p: Pic, call: String) { pics.value.firstOrNull { it.id == p.id }?.let { keep(it.copy(call = call)) } }
    fun delete(l: List<Pic>) {
        val ids = l.map { it.id }.toSet()
        pics.value = pics.value.filter { it.id !in ids }
        if (l.any { p -> draft.value.src == p.raw?.path || draft.value.src == p.clean?.path }) set(draft.value.copy(src = "", zoom = 1f, x = 0f, y = 0f))
        disk.execute { for (p in l) { p.raw?.delete(); p.clean?.delete(); File(dir, "${p.id}.txt").delete() } }
    }

    val cache = LruCache<String, Bitmap>(80)
    /** Off the main thread. */
    fun read(path: String): Bitmap? = cache.get(path) ?: BitmapFactory.decodeFile(path)?.also { cache.put(path, it) }

    private val STAMP = DateTimeFormatter.ofPattern("yyyyMMdd-HHmmss", Locale.US)
    fun name(p: Pic) = "sstv-${STAMP.format(Instant.ofEpochSecond(p.utc).atZone(ZoneOffset.UTC))}${if (p.call.isEmpty()) "" else "-" + p.call.replace('/', '_')}.png"
    /** To the phone's gallery: Pictures/SSTV. */
    fun export(l: List<Pic>, asCame: Boolean) = disk.execute {
        var n = 0
        for (p in l) try {
            val f = p.file(asCame) ?: continue
            val v = ContentValues().apply {
                put(MediaStore.Images.Media.DISPLAY_NAME, name(p)); put(MediaStore.Images.Media.MIME_TYPE, "image/png"); put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/SSTV")
                put(MediaStore.Images.Media.DATE_TAKEN, p.utc * 1000)
            }
            val u = app.contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, v) ?: continue
            (app.contentResolver.openOutputStream(u) ?: continue).use { o -> f.inputStream().use { it.copyTo(o) } }
            n++
        } catch (e: Exception) { Log.e("droidHPSDR", "sstv: $e") }       // the gallery's own trouble: said below
        main.post { say(if (n == l.size) "Saved in the phone's gallery: Pictures/SSTV" else "Not saved: ${l.size - n} of ${l.size}") }
    }
    fun share(ctx: Context, p: Pic, asCame: Boolean) { p.file(asCame)?.let { if (!shareFile(ctx, it, "image/png", name(p))) say("Not shared") } }

    // ---- a picture to send
    fun set(d: Draft) {
        val was = draft.value
        draft.value = d
        if (d.ink != was.ink || d.mode != was.mode || d.src != was.src || d.whole != was.whole) prefs.edit().putInt("ink", d.ink).putString("mode", d.mode.key).putString("src", d.src).putBoolean("whole", d.whole).apply()
    }
    fun source(path: String) = set(draft.value.copy(src = path, zoom = 1f, x = 0f, y = 0f))
    /** One picked on the phone, or the camera's: a copy of our own, small enough. */
    fun take(uri: Uri) = disk.execute {
        try {
            val b = ImageDecoder.decodeBitmap(ImageDecoder.createSource(app.contentResolver, uri)) { d, info, _ ->
                d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                val big = maxOf(info.size.width, info.size.height)
                if (big > 1280) d.setTargetSize(maxOf(1, info.size.width * 1280 / big), maxOf(1, info.size.height * 1280 / big))
            }
            stock(b)
        } catch (e: Exception) { main.post { say("That picture can't be read") } }       // whatever its owner throws
    }
    fun take(b: Bitmap) = disk.execute { stock(b) }
    private fun stock(b: Bitmap) {
        try {
            val d = File(dir, "mine").apply { mkdirs() }
            val f = File(d, "${System.currentTimeMillis()}.jpg")
            f.outputStream().use { b.compress(Bitmap.CompressFormat.JPEG, 92, it) }
            val all = d.listFiles().orEmpty().sortedByDescending { it.name }
            all.drop(30).filter { it.path != draft.value.src }.forEach { it.delete() }
            main.post { mine.value = all.take(30); source(f.path) }
        } catch (e: IOException) { main.post { say("That picture can't be kept: ${e.message}") } }
    }

    fun setWords(l: List<SstvWords>) {
        fun one(t: String) = t.replace('\t', ' ').replace('\n', ' ')
        words.value = l
        prefs.edit().putString("words", l.joinToString("\n") { "${one(it.name)}\t${one(it.top)}\t${one(it.mid)}\t${one(it.bottom)}\t${if (it.inset) 1 else 0}" }).apply()
    }
    fun me() = Spots.call.value.trim().uppercase()
    fun tokens(): Map<String, String> = qso.value.let { q -> mapOf("<CALL>" to q.dx, "<RST>" to q.sent, "<MYCALL>" to me(), "<MYNAME>" to Station.name.value, "<MYQTH>" to Station.qth.value, "<MYLOC>" to Station.grid.value,
        "<UTC>" to "%tR".format(java.util.Calendar.getInstance(java.util.TimeZone.getTimeZone("UTC")))) }

    /** The picture itself, the mode's size: what shows is what's sent. src: draft.src, read; inset: the picture that goes back in the corner. */
    fun draw(d: Draft, src: Bitmap?, inset: Bitmap?): Bitmap {
        val w = d.mode.w
        val h = d.mode.h
        val s = w / 320f
        val b = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val c = Canvas(b)
        val p = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
        if (src == null) {
            p.shader = LinearGradient(0f, 0f, w.toFloat(), h.toFloat(), intArrayOf(0xFF0B2A6B.toInt(), 0xFF1D6FA5.toInt(), 0xFF7A2E6E.toInt()), null, Shader.TileMode.CLAMP)
            c.drawRect(0f, 0f, w.toFloat(), h.toFloat(), p)
            p.shader = null
        } else {
            c.drawColor(0xFF000000.toInt())
            val (sw, sh) = size(d, src)
            val x = (w - sw) / 2 * (1 - d.x)
            val y = (h - sh) / 2 * (1 - d.y)
            // Halved until it's near the size: one big step would leave out most of its points, and shimmer
            var q: Bitmap = src
            while (q.width > sw * 2 && q.width > 8 && q.height > 8) q = Bitmap.createScaledBitmap(q, q.width / 2, q.height / 2, true)
            c.drawBitmap(q, null, RectF(x, y, x + sw, y + sh), p)
        }
        val ink = SstvText.INKS[d.ink]
        val t = SstvText.fill(d.words, tokens()).first
        val pic = if (d.words.inset) inset else null
        val text = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.DEFAULT_BOLD; strokeJoin = Paint.Join.ROUND }
        fun put(line: String, size: Float, x: Float, base: Float, color: Int, right: Boolean = false, mid: Boolean = false) {
            if (line.isEmpty()) return
            text.textSize = size * s
            val wide = text.measureText(line)
            val room = w - 14 * s
            if (wide > room) text.textSize *= room / wide
            text.textAlign = if (right) Paint.Align.RIGHT else if (mid) Paint.Align.CENTER else Paint.Align.LEFT
            text.style = Paint.Style.STROKE; text.strokeWidth = text.textSize * 0.2f; text.color = SstvText.edge(color)
            c.drawText(line, x, base, text)
            text.style = Paint.Style.FILL; text.color = color
            c.drawText(line, x, base, text)
        }
        put(t.top, 36f, 8 * s, 38 * s, ink.top)
        text.textSize = 36 * s
        val l = SstvText.wrap(t.mid, { text.measureText(it) }, w - 14 * s)
        val at = if (pic != null) 100 * s else h * 0.5f + 12 * s - (l.size - 1) * 21 * s
        l.forEachIndexed { i, x -> put(x, 36f, w / 2f, at + i * 42 * s, ink.mid, mid = true) }
        if (pic != null) {                             // OpenX6100's "replay": theirs, small, at the lower left
            val iw = 112 * s
            val ih = iw * pic.height / pic.width
            val y = h - ih - 12 * s
            p.color = 0xFF000000.toInt()
            c.drawRect(12 * s - 3, y - 3, 12 * s + iw + 3, y + ih + 3, p)
            c.drawBitmap(pic, null, RectF(12 * s, y, 12 * s + iw, y + ih), p)
        }
        put(t.bottom, if (pic != null) 26f else 34f, w - 8 * s, h - 12 * s, ink.bottom, right = true)
        if (d.mode != SstvMode.ROBOT8) return b
        val g = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)         // it's sent without colour
        Canvas(g).drawBitmap(b, 0f, 0f, Paint().apply { colorFilter = ColorMatrixColorFilter(ColorMatrix().apply { setSaturation(0f) }) })
        return g
    }
    /** How big the source is drawn, in the picture's points. */
    fun size(d: Draft, src: Bitmap): Pair<Float, Float> {
        val a = d.mode.w.toFloat() / src.width
        val b = d.mode.h.toFloat() / src.height
        val k = (if (d.whole) minOf(a, b) else maxOf(a, b)) * d.zoom
        return src.width * k to src.height * k
    }

    /** way: how much of it the core has. */
    class Going(val b: Bitmap, val d: Draft, val dx: String, val began: Long, val ident: String, val way: SstvHandover) { val secs = SstvText.seconds(d.mode, ident) }
    private var halted = false
    private var last: Going? = null
    val canRepeat get() = last != null
    fun ident() = if (opts.value.ident) me() else ""

    fun hint(token: String) = when (token) {
        "<MYCALL>", "<MYNAME>", "<MYQTH>", "<MYLOC>" -> "$token is empty: Apps → My station"
        "<CALL>" -> "Who to? Type their call first"
        else -> "$token is empty: QSO"
    }
    /** True: it's on its way (or the question whether transmit may be switched on is on the screen). */
    fun send(b: Bitmap, d: Draft): Boolean {
        SstvText.fill(d.words, tokens()).second?.let { say(hint(it)); return false }
        return go(b, d, if ("<CALL>" in d.words.top + d.words.mid + d.words.bottom) qso.value.dx else "")
    }
    fun repeat() { last?.let { go(it.b, it.d, it.dx) } }
    private fun go(b: Bitmap, d: Draft, dx: String): Boolean {
        val m = d.mode
        if (state.tx != 0 || sending != null) { say("Stop sending first"); return false }
        val limit = Tx.v.value[Tx.TIMEOUT]
        if (!SstvText.fits(m, ident(), limit)) { say("${m.title} takes ${SstvText.time(SstvText.seconds(m, ident()))}, longer than the TX timeout: a quicker mode, or ☰ → TX"); return false }
        AppTx.ready(::say) {
            if (!open || sending != null) return@ready
            val p = IntArray(m.w * m.h)
            b.getPixels(p, 0, m.w, 0, 0, m.w, m.h)
            val rgb = ByteArray(p.size * 3)
            for (i in p.indices) { rgb[3 * i] = (p[i] shr 16).toByte(); rgb[3 * i + 1] = (p[i] shr 8).toByte(); rgb[3 * i + 2] = p[i].toByte() }
            val key = (System.currentTimeMillis() % 100_000_000).toString(36)
            val now = System.currentTimeMillis()
            halted = false
            sending = Going(b, d, dx, now / 1000, ident(), SstvHandover(key, m.h, now))
            for (c in SstvText.upload(key, m, rgb)) engine.appCmd("sstv", c)          // "go" when all of it is there: poll()
        }
        return true
    }
    fun halt() {
        cmd("halt")
        if (sending?.way?.went == false) { sending = null; say("Stopped") } else halted = true       // "go" was never sent
    }

    private fun ended(why: Int) {
        val g = sending
        sending = null
        if (why != 20 || halted) {
            say(when { halted -> "Stopped"; why == 23 -> "Not sent: the radio is neither in USB-D nor LSB-D"; why == 25 -> "Not sent: 1100 to 2300 Hz doesn't fit the TX filter (☰ → TX)"; why == 32 -> "Not sent: something else is transmitting"; else -> AppTx.why(why, 0, "the picture") })
            return
        }
        g ?: return
        last = g
        say("Sent: ${g.d.mode.title}${if (g.dx.isEmpty()) "" else " to ${g.dx}"}")
        val id = "t" + g.began.toString(36)
        val hz = Radio.freq.value
        disk.execute {
            val f = File(dir, "$id-t.png")
            if (png(g.b, f)) main.post { cache.put(f.path, g.b); keep(Pic(id, g.d.mode, g.d.mode.w, g.d.mode.h, false, g.began, hz, g.dx, true, f, null)) }
        }
        if (g.dx.isNotEmpty() && g.dx == qso.value.dx) {
            val t = g.d.words.top + g.d.words.mid + g.d.words.bottom
            if ("<RST>" in t || qso.value.sent.isNotEmpty() && qso.value.sent in t) qso.value = qso.value.copy(reported = true)
            if (g.d.words.name == "73" && opts.value.autoLog && !qso.value.logged) logNow()
        }
    }

    // ---- the contact
    /** Somebody new: a picture's FSK ID, or Reply. */
    fun work(call: String) {
        val c = SstvText.call(call)
        if (c == qso.value.dx) return
        qso.value = SstvContact(c, began = System.currentTimeMillis() / 1000)
    }
    fun typed(call: String) { qso.value = qso.value.typed(SstvText.call(call), System.currentTimeMillis() / 1000) }
    fun logNow() {
        val q = qso.value
        if (q.dx.isEmpty()) { say("No station to log yet"); return }
        val now = System.currentTimeMillis() / 1000
        val hz = Radio.freq.value
        val new = Ft8Log.log(Qso(q.dx, "", q.sent, q.rcvd, if (q.began in now - 86_400..now) q.began else now, now, hz, Adif.band(hz), "SSTV", me(), Station.grid.value, name = q.name))
        qso.value = q.copy(logged = true)
        say("${if (new) "Logged" else "Changed in the log:"} ${q.dx}  ${q.sent} / ${q.rcvd}  ${q.name}".trim())
    }
}

internal val SstvC = Color(0xFFFF5F7A)
