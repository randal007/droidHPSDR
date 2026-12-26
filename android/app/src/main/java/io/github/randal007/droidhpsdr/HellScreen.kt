// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.graphics.Bitmap
import android.graphics.Canvas as BitmapCanvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.Typeface
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

/*
 * Hellschreiber's part of the keyboard modes' screen (Randal's pick HE1, 2026-12-26: like the PSK31 page): the received paper where the
 * others have text, ours in yellow, and its settings. A callsign the phone could read is coloured, as in the text of the others, and can be tapped.
 */

private val DarkPaper = Color(0xFF080D17)
private val WhitePaper = Color(0xFFF4F1E8)
private class Inks(val paper: Int, val ink: Int, val ours: Int, val call: Int, val dx: Int, val me: Int)
private val DARK = Inks(DarkPaper.toArgb(), Color(0xFFF0F4FA).toArgb(), TextSentC.toArgb(), Acc.toArgb(), Grn.toArgb(), Red.toArgb())
private val WHITE = Inks(WhitePaper.toArgb(), Color(0xFF16161A).toArgb(), Color(0xFFB03C0A).toArgb(), Color(0xFF0B62B8).toArgb(), Color(0xFF0D7A3E).toArgb(), Color(0xFFC01830).toArgb())

/** A line of the paper as a picture, a pixel for every sample. */
private fun picture(p: HellPaper, l: HellPaper.Line, h: HellOpts, dx: String, me: String, twice: Boolean = h.twice): Bitmap {
    val inks = if (h.white) WHITE else DARK
    val w = (l.to - l.from).toInt().coerceAtLeast(1)
    val high = if (twice && !l.strip.picture) 56 else 28
    val px = IntArray(w * high)
    val calls = if (l.strip.sent) emptyList() else p.calls.filter { it.to > l.from && it.from < l.to }
    val none = 63 * h.clean / 100
    for (x in 0 until w) {
        val col = l.from + x
        val c = calls.lastOrNull { col >= it.from && col < it.to }?.text
        val ink = when { l.strip.sent -> inks.ours; c == null -> inks.ink; c == me -> inks.me; c == dx -> inks.dx; else -> inks.call }
        for (r in 0 until high) {
            val v = ((p.dark(l, col, r, twice) - none) * 256 / (63 - none)).coerceIn(0, 256)
            px[(high - 1 - r) * w + x] = mix(inks.paper, ink, v)
        }
    }
    return Bitmap.createBitmap(px, w, high, Bitmap.Config.ARGB_8888)
}
private fun mix(a: Int, b: Int, v: Int): Int {
    fun c(s: Int) = ((a shr s and 255) * (256 - v) + (b shr s and 255) * v shr 8) shl s
    return (255 shl 24) or c(16) or c(8) or c(0)
}
private val SMOOTH = Paint(Paint.FILTER_BITMAP_FLAG)

/** The paper: the newest line is at the bottom, growing; two fingers make it larger or smaller. */
@Composable
internal fun HellPaperView(m: TextMode, o: TextMode.Opts, modifier: Modifier) {
    val h = o.hell
    val p = m.paper
    val version by m.version
    val list = rememberLazyListState()
    var follow by remember { mutableStateOf(true) }
    val now by rememberUpdatedState(o)
    Digi.changed.intValue
    val dx = Digi.qso.dx
    val me = Spots.call.collectAsState().value.trim().uppercase()
    BoxWithConstraints(modifier.background(if (h.white) WhitePaper else DarkPaper).pointerInput(Unit) {
        awaitEachGesture {
            var size = 0f
            do {
                val e = awaitPointerEvent(PointerEventPass.Initial)
                if (e.changes.count { it.pressed } >= 2) {
                    if (size == 0f) size = now.hell.rows.toFloat()
                    size = (size * e.calculateZoom()).coerceIn(HellOpts.ROWS.first.toFloat(), HellOpts.ROWS.last.toFloat())
                    if (size.roundToInt() != now.hell.rows) m.set(now.copy(hell = now.hell.copy(rows = size.roundToInt())))
                    e.changes.forEach { it.consume() }
                }
            } while (e.changes.any { it.pressed })
        }
    }) {
        val across = (maxWidth - 24.dp) / h.rows.dp
        val lines = remember(version, across) { p.fit(across.toDouble()); p.lines.filter { it.to > it.from } }
        LaunchedEffect(list) { snapshotFlow { list.isScrollInProgress to list.canScrollForward }.collect { (moving, more) -> if (moving) follow = !more else if (!more) follow = true } }
        LaunchedEffect(lines.size, follow, h.rows, h.twice, h.under) { if (follow && lines.isNotEmpty()) list.scrollToItem(lines.size - 1, 100_000) }
        if (lines.isEmpty()) Text("Tap the middle of a signal on the waterfall. What it sends is drawn here, for you to read; a callsign the phone could read too is coloured: tap it.",
            color = Dim, fontSize = 12.5.sp, modifier = Modifier.padding(16.dp))
        LazyColumn(Modifier.fillMaxSize().padding(horizontal = 12.dp), state = list) {
            items(lines, key = { it.from }) { l ->
                val v = remember(version) { l.v }
                val pic = remember(v, l.to, h.white, h.twice, h.clean, dx, me) { picture(p, l, h, dx, me) }
                val part = ((l.to - l.from).toFloat() / p.per(l.strip)).coerceIn(0.002f, 1f)
                Column(Modifier.fillMaxWidth().pointerInput(l.from) {
                    detectTapGestures { at -> p.callAt(l.from + (at.x / size.width * p.per(l.strip)).toLong())?.let { if (!l.strip.sent) Digi.work(it) } }
                }.padding(vertical = 3.5.dp)) {
                    Canvas(Modifier.fillMaxWidth(part).height((h.rows * pic.height / 28).dp)) {
                        drawIntoCanvas { it.nativeCanvas.drawBitmap(pic, null, Rect(0, 0, size.width.roundToInt(), size.height.roundToInt()), SMOOTH) }
                    }
                    if (h.under && !l.strip.picture && !l.strip.sent) Text(remember(version) { p.read(l) }, color = if (h.white) Color(0xFF1D6B45) else Color(0xFF8FD8B0), fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Clip)
                }
            }
        }
        if (!follow) Text("▼ newest", color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp).clip(RoundedCornerShape(8.dp)).background(Color(0xE6101827))
            .clickable { follow = true }.padding(horizontal = 12.dp, vertical = 7.dp))
    }
}

/** A letter the fonts don't have, drawn 14 rows high: its columns, the lowest row first. */
internal fun hellSign(c: Char): List<Int> {
    val paint = Paint().apply { typeface = Typeface.DEFAULT_BOLD; textSize = 12f; textScaleX = 0.85f; isAntiAlias = false; color = android.graphics.Color.BLACK }
    val w = (paint.measureText("$c").roundToInt() + 2).coerceIn(3, 24)
    val b = Bitmap.createBitmap(w, 14, Bitmap.Config.ARGB_8888)
    BitmapCanvas(b).drawText("$c", 1f, 11f, paint)
    val cols = (0 until w).map { x -> (0 until 14).fold(0) { a, y -> if (b.getPixel(x, y) ushr 24 > 100) a or (1 shl (13 - y)) else a } }
        .map { it or ((it shl 1) and 0x3fff) }         // no dot shorter than two of the 14
    return cols.dropWhile { it == 0 }.dropLastWhile { it == 0 }.ifEmpty { listOf(0) }
}

/** The paper as one picture, its newest part if it's very long. */
private fun whole(p: HellPaper, h: HellOpts, dx: String, me: String): Bitmap? {
    val row = 56
    val gap = 14
    fun tall(l: HellPaper.Line) = row * (if (h.twice && !l.strip.picture) 2 else 1) + gap
    var sum = 0
    val lines = p.lines.filter { it.to - it.from > 8 }.takeLastWhile { sum += tall(it); sum < 10_000 }
    if (lines.isEmpty()) return null
    val high = lines.map(::tall)
    val b = Bitmap.createBitmap(1640, high.sum() + 2 * 20, Bitmap.Config.ARGB_8888)
    val c = BitmapCanvas(b)
    c.drawColor(if (h.white) WHITE.paper else DARK.paper)
    var y = 20
    lines.forEachIndexed { i, l ->
        val pic = picture(p, l, h, dx, me)
        c.drawBitmap(pic, null, Rect(20, y, 20 + (1600.0 * (l.to - l.from) / p.per(l.strip)).roundToInt(), y + high[i] - gap), SMOOTH)
        y += high[i]
    }
    return b
}

// ---------------------------------------------------------------- the settings

@Composable
internal fun HellBox(m: TextMode, o: TextMode.Opts, log: () -> Unit, close: () -> Unit) {
    val h = o.hell
    val free = m.state.tx == 0
    var tab by rememberSaveable { mutableIntStateOf(0) }
    fun set(f: (HellOpts) -> HellOpts) = m.set(m.opts.value.let { it.copy(hell = f(it.hell)) })
    Page("Hell", close, 720, buttons = { SmallButton("Log") { log() }; SmallButton("Clear the paper") { m.clear(); close() } }) {
        Seg(listOf("Mode", "Receive", "Send", "Paper"), tab) { tab = it }
        if (!free && tab < 3) Note("While it's sending these can't be changed.")
        when (tab) {
            0 -> ModeTab(m, h, free, close, ::set)
            1 -> ReceiveTab(m, o, free, ::set)
            2 -> SendTab(m, h, free, ::set)
            else -> PaperTab(m, h, ::set)
        }
    }
}

@Composable
private fun ColumnScope.ModeTab(m: TextMode, h: HellOpts, free: Boolean, close: () -> Unit, set: ((HellOpts) -> HellOpts) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Btn("Snap to the station", Color(0xFFFF7A4A), false, Modifier.weight(1f)) { m.snap(); close() }
        Toggle("Swap black and white", h.reverse, Modifier.weight(1f), enabled = free && !HellKinds.of(h.kind).keyed, sub = "Reverse") { v -> set { it.copy(reverse = v) } }
    }
    if (HellKinds.of(h.kind).keyed) WhyNot("${HellKinds.of(h.kind).name} is keyed on and off: black and white can't be swapped")
    for (g in listOf(HellKinds.USUAL, HellKinds.SLOW, HellKinds.FAST, HellKinds.MORE)) {
        Head(g)
        Chips { HellKinds.all.filter { it.group == g }.forEach { k -> SmallButton(k.name, on = k.id == h.kind, enabled = free) { set { it.copy(kind = k.id, bw = 0) } } } }
    }
    val k = HellKinds.of(h.kind)
    Note("${k.name}: ${k.note} ${k.width} Hz wide, ${HellPaper.rate(k.cps)}.")
    if (k.id == "x5" || k.id == "x9" || k.id == "hell80") Note("Too fast for HF by the rules of some countries, the US among them: 6 m and up there.")
    if (k.group == HellKinds.MORE && k.shift == 0) Note("Usually sent on LSB: if the letters stand on their heads, Swap. It can also be read right in the waterfall.")
}

@Composable
private fun ColumnScope.ReceiveTab(m: TextMode, o: TextMode.Opts, free: Boolean, set: ((HellOpts) -> HellOpts) -> Unit) {
    val h = o.hell
    val k = HellKinds.of(h.kind)
    if (k.group != HellKinds.MORE || k.shift > 0) {
        Setting("Filter: narrower is quieter, and softer", (if (h.bw == 0) 0 else h.bw).toDouble(), 0f..(k.width * 2).coerceIn(100, 3000).toFloat(), if (k.width < 150) 2.0 else 10.0, { if (it < 1) "the mode's own" else "${it.roundToInt()} Hz" }, enabled = free) { v ->
            set { it.copy(bw = v.roundToInt().let { b -> if (b < k.width / 5) 0 else b }) } }
    }
    Head("HOW FAST IT FOLLOWS FADING")
    Seg(listOf("Slow", "Medium", "Fast"), h.agc, enabled = free) { v -> set { it.copy(agc = v) } }
    Setting("Their clock: straightens lines that climb or fall", h.trim, -2f..2f, 0.05, { if (abs(it) < 0.01) "as it should be" else "%+.2f %%".format(Locale.US, it) }, enabled = free) { v -> set { it.copy(trim = (v * 100).roundToInt() / 100.0) } }
    Setting("Squelch, over the noise (now ${m.state.level} dB)", o.sql.toDouble(), 0f..30f, 1.0, { if (it < 0.5) "off: you see everything" else "${it.roundToInt()} dB" }) { m.set(m.opts.value.copy(sql = it.roundToInt())) }
    Setting("Where on the waterfall", o.hz.toDouble(), 300f..2700f, 1.0, { "${it.roundToInt()} Hz" }, enabled = free) { m.set(m.opts.value.copy(hz = it.roundToInt())) }
}

@Composable
private fun ColumnScope.SendTab(m: TextMode, h: HellOpts, free: Boolean, set: ((HellOpts) -> HellOpts) -> Unit) {
    val me = Spots.call.collectAsState().value.trim().uppercase().ifEmpty { "CQ HELL" }
    val v by m.version
    val k = HellKinds.of(h.kind)
    LaunchedEffect(me) { m.look("$me ur 599") }
    Head("YOUR LETTERS")
    if (k.id == "psk105") WhyNot("PSK 105 has only six dots a column: it always sends the 7x7 letters")
    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
        (0 until 15).chunked(3).forEach { r -> Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { r.forEach { f ->
            val look = remember(v) { m.paper.looks[f] }
            Column(Modifier.weight(1f).clip(RoundedCornerShape(9.dp)).background(if (f == h.font) Acc.copy(alpha = 0.16f) else Color(0x0DFFFFFF)).border(1.dp, if (f == h.font) Acc.copy(alpha = 0.5f) else Color.Transparent, RoundedCornerShape(9.dp))
                .clickable(enabled = free && k.id != "psk105") { set { it.copy(font = f) } }.padding(horizontal = 9.dp, vertical = 5.dp)) {
                Text(look?.first ?: "…", color = if (f == h.font) Acc else Dim, fontSize = 10.sp, maxLines = 1)
                Canvas(Modifier.fillMaxWidth().height(22.dp)) {
                    val cols = look?.second ?: return@Canvas
                    val dot = size.height / 14
                    val w = minOf(dot * 4 / 3, size.width / cols.size)
                    cols.forEachIndexed { x, c -> for (y in 0 until 14) if (c shr y and 1 == 1) drawRect(Color(0xFFF0F4FA), androidx.compose.ui.geometry.Offset(x * w, (13 - y) * dot), androidx.compose.ui.geometry.Size(w + 0.4f, dot + 0.4f)) }
                }
            }
        } } }
    }
    Note("Letters the fonts don't have (ä, é, ñ) are drawn by the phone.")
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) { Head("WIDTH"); Seg(listOf("Normal", "Double", "Triple"), h.wide - 1, enabled = free) { v -> set { it.copy(wide = v + 1) } } }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) { Head("EDGES OF THE DOTS"); Seg(listOf("Hard", "Soft", "Softest"), h.edge, enabled = free && k.edges) { v -> set { it.copy(edge = v) } } }
    }
    if (!k.edges) WhyNot("${k.name}'s edges are what the mode needs")
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Toggle("Three dots first and last", h.dots, Modifier.weight(1f), enabled = free) { v -> set { it.copy(dots = v) } }
        Toggle("Dots while you think", h.idle, Modifier.weight(1f), enabled = free) { v -> set { it.copy(idle = v) } }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Toggle("Say the mode first", h.id, Modifier.weight(1f), enabled = free && k.id in RSID, sub = "RSID, 1.4 s") { v -> set { it.copy(id = v) } }
        Column(Modifier.weight(1f)) { SpotField("Feld Hell Club number", h.club, clean = { t -> t.filter { it.isLetterOrDigit() }.take(8) }) { t -> set { it.copy(club = t) } } }
    }
    Note("The club number goes out where a macro says <FHC>; without one, NONUM, as in the club's contests.")
}
private val RSID = setOf("feld", "fm105", "fm245", "psk105", "psk245", "hell80")

@Composable
private fun ColumnScope.PaperTab(m: TextMode, h: HellOpts, set: ((HellOpts) -> HellOpts) -> Unit) {
    val ctx = LocalContext.current
    var done by remember { mutableStateOf("") }
    val dx = Digi.qso.dx
    val me = Spots.call.collectAsState().value.trim().uppercase()
    val scope = rememberCoroutineScope()
    /** Draws it beside the screen's thread, then to: writes it. */
    fun paint(to: (Bitmap) -> String) {
        if (done == WORKING) return
        done = WORKING
        val p = m.paper.copy()
        scope.launch { done = withContext(Dispatchers.IO) {
            try { whole(p, h, dx, me)?.let(to) ?: "nothing on it yet" }
            catch (e: Exception) { "not saved: ${e.message}" }          // whatever the place it's sent to throws
            catch (e: OutOfMemoryError) { "too little memory for the picture" }
        } }
    }
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("image/png")) { uri ->
        if (uri != null) paint { b -> (ctx.contentResolver.openOutputStream(uri, "wt") ?: throw java.io.IOException("no file")).use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }; "saved" }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Toggle("White paper", h.white, Modifier.weight(1f)) { v -> set { it.copy(white = v) } }
        Toggle("Printed twice", h.twice, Modifier.weight(1f), sub = "as the machines did") { v -> set { it.copy(twice = v) } }
    }
    Note(if (h.twice) "Every line twice, one above the other: wherever the sender's lines begin, one of them is whole." else "The phone finds where the sender's lines begin. If it can't, half a letter shows above and half below: then print it twice.")
    Setting("Size (or two fingers on the paper)", h.rows.toDouble(), HellOpts.ROWS.first.toFloat()..HellOpts.ROWS.last.toFloat(), 1.0, { "${it.roundToInt()}" }) { v -> set { it.copy(rows = v.roundToInt()) } }
    Setting("Clean the paper", h.clean.toDouble(), 0f..80f, 5.0, { if (it < 1) "off: every grey shows" else "${it.roundToInt()} %" }) { v -> set { it.copy(clean = v.roundToInt()) } }
    Toggle("Write under it what the phone reads", h.under, Modifier.fillMaxWidth()) { v -> set { it.copy(under = v) } }
    Toggle("Keep what it reads in a file", Digi.saveText.collectAsState().value, Modifier.fillMaxWidth(), sub = "as text, for every keyboard mode") { Digi.setSaveText(it) }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        SmallButton("Share the paper") { paint { b ->
            val f = File(ctx.cacheDir, "hell-paper.png")
            f.outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
            if (shareFile(ctx, f, "image/png", "hell.png")) "" else "not shared"
        } }
        SmallButton("Save it as a picture") { save.launch("hell.png") }
        Text(done, color = Dim, fontSize = 11.5.sp)
    }
}
private const val WORKING = "drawing it…"
