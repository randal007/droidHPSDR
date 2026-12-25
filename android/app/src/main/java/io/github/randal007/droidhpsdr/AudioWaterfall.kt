// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.isSpecified
import androidx.compose.ui.unit.sp
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor

/** The waterfall itself, over the lists of JS8, FT8, FT4 and FT2 (it was 56 and 60; Randal, 2026-12-24: "a little bigger"). */
internal val STRIP = 80.dp

/** What lies over the waterfall in JS8, FT8, FT4 and FT2: 45 % see-through (Randal, 2026-12-24: first J1b's 30 %, then "one more", J1c). */
internal val OverWaterfall = Color(0xFF060A12).copy(alpha = 0.55f)

/**
 * The apps' waterfall of the receiver's sound, 0..3000 Hz (apps/common/audio_wf.c): one for all of them (FT8, JS8; PSK
 * and the rest later; WSPR has a narrow one, [narrow]), so another app shows what was heard before it opened. New rows come about 12 a second; the
 * picture slides between them with every frame of the screen, so it moves evenly (Randal, 2026-12-23).
 */
class AudioWaterfallState(private val keep: Int = 320, val seconds: Double = 15.4, private val narrow: Boolean = false) {
    /** The audio frequencies at its two sides. */
    val low = if (narrow) 1312.5f else 0f
    val high = if (narrow) 1687.5f else 3000f
    private val bins = 512
    private val times = DoubleArray(keep)
    private var count = 0L                 // rows ever pushed
    private val line = IntArray(bins)
    private val levels = ByteArray(keep * bins)            // each row's place in the colours, for when others are picked (Display, Look)
    private var theme = Radio.wfTheme.value
    private var table = Themes.table(theme)
    /** The colour of nothing heard. */
    internal val floor get() = table[0]
    // every row twice, [keep] apart: whatever part shows is one piece of the picture. The newest is the highest up
    internal val bitmap: Bitmap = Bitmap.createBitmap(bins, 2 * keep, Bitmap.Config.ARGB_8888).apply { eraseColor(table[0]) }
    private var noise = Float.NaN          // the noise's level, followed slowly: the colours don't jump
    internal var shown = 0.0               // how far the picture has slid, in rows
        private set
    internal val version = mutableIntStateOf(0)   // the drawing follows this
    private var perSecond = 12.5           // rows, as they come
    private var last = 0L

    /** Rows as Engine.awfTake() gives them: 8 bytes of time (little-endian double), then 512 levels (0.5 dB a step).
     *  A narrow row's time is negative; the other kind isn't for us. */
    fun push(packed: ByteArray) {
        val per = 8 + bins
        val bb = ByteBuffer.wrap(packed).order(ByteOrder.LITTLE_ENDIAN)
        var o = 0
        while (o + per <= packed.size) {
            val t = abs(bb.getDouble(o))
            if ((bb.getDouble(o) < 0) != narrow) { o += per; continue }
            if (count > 0) {
                val d = t - times[((count - 1) % keep).toInt()]
                if (d in 0.02..0.5) perSecond += 0.05 * (1 / d - perSecond)
            }
            val i = (count % keep).toInt()
            times[i] = t
            colour(packed, o + 8, i * bins)
            paint(i)
            count++
            o += per
        }
    }

    /** Row [i] of [levels] into the picture. */
    private fun paint(i: Int) {
        for (k in 0 until bins) line[k] = table[levels[i * bins + k].toInt() and 0xff]
        bitmap.setPixels(line, 0, bins, 0, keep - 1 - i, bins, 1)
        bitmap.setPixels(line, 0, bins, 0, 2 * keep - 1 - i, bins, 1)
    }

    /** Other waterfall colours were picked: the old rows get them too. */
    private fun recolour() {
        theme = Radio.wfTheme.value
        table = Themes.table(theme)
        bitmap.eraseColor(table[0])
        for (i in 0 until minOf(count, keep.toLong()).toInt()) paint(i)
        version.intValue++
    }

    private val hist = IntArray(256)
    /** The quietest third is the noise, near the bottom of the colours; 30 dB above it is the top (WSJT-X's looks about so).
     *  With a narrow filter (CW) only what it lets through counts, the loudest stretch as wide as it: beside it there's no noise. */
    private fun colour(b: ByteArray, at: Int, to: Int) {
        fun v(k: Int) = b[at + k].toInt() and 0xff
        val hz = Radio.status.value.let { it.filterHigh - it.filterLow }
        var from = 20
        var n = bins - 20
        if (!narrow && hz in 1..2700) {
            n = (hz * bins / 3000).coerceAtLeast(6)
            var sum = 0
            var most = -1
            for (k in 0 until bins) {
                sum += v(k)
                if (k >= n) sum -= v(k - n)
                if (k >= n - 1 && sum > most) { most = sum; from = k - n + 1 }
            }
        }
        hist.fill(0)
        for (k in from until from + n) hist[v(k)]++
        var acc = 0
        var floor = 0
        for (l in 0 until 256) { acc += hist[l]; if (acc >= n / 3) { floor = l; break } }
        noise = if (noise.isNaN() || abs(floor - noise) > 24) floor.toFloat() else noise + 0.08f * (floor - noise)
        for (k in 0 until bins) levels[to + k] = ((v(k) - (noise - 6)) / 66 * 255).toInt().coerceIn(0, 255).toByte()     // 3 dB under the noise, 33 dB
    }

    fun clear() {
        count = 0
        shown = 0.0
        noise = Float.NaN
        bitmap.eraseColor(table[0])
        version.intValue++
    }

    /** One frame of the screen: slides on at the speed the rows come, a little behind the newest, so there's always one to
     *  slide to. (Transmitting: the rows are your own signal, app_tx.c.) */
    internal fun slide(nanos: Long) {
        if (theme != Radio.wfTheme.value) recolour()      // here, not when rows come: the radio may be stopped
        val dt = ((nanos - last) / 1e9).coerceIn(0.0, 0.1)
        last = nanos
        val behind = count - shown
        if (behind <= 0.0) return
        if (behind > 3 * perSecond) shown = count - 2.0       // just opened, or it was hidden
        else shown = minOf(count.toDouble(), shown + dt * perSecond * (1 + 0.5 * (behind - 0.25 * perSecond) / perSecond).coerceIn(0.3, 2.5))
        version.intValue++
    }

    /** Rows for [seconds] of time. */
    internal val rows: Int get() = (seconds * perSecond).toInt().coerceIn(20, most)
    internal val most get() = keep - 60       // the rest: rows that came in and haven't slid in yet
    /** The highest row that shows (it may only partly), and the picture's line it's on. */
    internal val top: Long get() = ceil(shown).toLong() - 1
    internal fun lineOf(row: Long) = keep - 1 - (row % keep).toInt()
    internal fun timeOf(row: Long): Double? = if (row < 0 || row >= count || row < count - keep) null else times[(row % keep).toInt()]

    /** The row that came at [t], from [top] down, at most [n] of them; -1: none, it's in a gap (nothing comes while transmitting).
     *  What was decoded just after the last row before a gap goes there. */
    internal fun rowAt(t: Double, top: Long, n: Int): Long {
        var a = maxOf(top - n, count - keep, 0L)
        var b = top
        if (a > b || (timeOf(a) ?: return -1) > t) return -1
        while (a < b) { val m = (a + b + 1) / 2; if ((timeOf(m) ?: return -1) <= t) a = m else b = m - 1 }
        return if (t - (timeOf(a) ?: return -1) < 5) a else -1
    }

    companion object {
        /** The one all the apps show. */
        val shared by lazy { AudioWaterfallState() }
        /** JS8's and FT8's: a hundred seconds of them, behind the whole screen. */
        val long by lazy { AudioWaterfallState(1450) }
        /** Each picture takes what's its: another app shows what was heard before it opened. */
        fun push(rows: ByteArray) { shared.push(rows); long.push(rows); wspr.push(rows) }
        /** WSPR's 375 Hz, half a minute of them. */
        val wspr by lazy { AudioWaterfallState(460, 30.0, true) }
    }
}

/** A mark on the waterfall: at a time (UTC, s) and audio frequency, so wide (JS8's decodes). */
class WaterfallMark(val time: Double, val hz: Int, val width: Int, val color: Color)

/** The waterfall, with the RX (blue) and TX (red outline) frequencies marked; a tap or a long press gives the audio
 *  frequency. strip: only so much of its height, at the top, is the waterfall itself; it runs on below, as fast, behind what's over it (JS8, FT8), and takes taps only there. slot: seconds, a dashed line where each starts ([shift]: that clock's own offset, s). edges: frequencies with a line down. */
@Composable
fun AudioWaterfall(
    state: AudioWaterfallState, modifier: Modifier = Modifier, rxHz: Int = -1, txHz: Int = -1, width: Int = 50,
    axis: Boolean = true, slot: Double = 15.0, shift: Double = 0.0, marks: List<WaterfallMark> = emptyList(), edges: List<Int> = emptyList(), strip: Dp = Dp.Unspecified,
    onHold: ((Int) -> Unit)? = null, onTap: ((Int) -> Unit)? = null,
) {
    val text = rememberTextMeasurer()
    val tap by rememberUpdatedState(onTap)
    val hold by rememberUpdatedState(onHold)
    val src = remember { android.graphics.Rect() }
    val dst = remember { android.graphics.RectF() }
    val paint = remember { android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG) }
    val labels = remember(axis, state) { if (!axis) emptyList() else (if (state.high < 3000) 1350..1650 step 50 else 500 until 3000 step 500).map { it to text.measure("$it", TextStyle(Color(0xC0DCE6F5), 9.5.sp)) } }
    LaunchedEffect(state) {
        var asked = 0L
        while (true) withFrameNanos { t ->
            if (t - asked > 50_000_000) { asked = t; engine.awfTake().let { if (it.isNotEmpty()) AudioWaterfallState.push(it) } }
            state.slide(t)
        }
    }
    Canvas(
        modifier.clipToBounds().then(if (onTap == null) Modifier else Modifier.pointerInput(state) {
            fun hz(p: Offset) = (state.low + p.x / size.width * (state.high - state.low)).toInt().coerceIn(state.low.toInt(), state.high.toInt())
            fun on(p: Offset) = !strip.isSpecified || p.y < strip.toPx()
            detectTapGestures(onLongPress = { if (on(it)) hold?.invoke(hz(it)) }) { if (on(it)) tap?.invoke(hz(it)) }
        }),
    ) {
        state.version.intValue               // drawn again as it slides
        val top = state.top
        val base = state.rows
        val h = (if (strip.isSpecified) strip.toPx() else size.height) / base
        val rows = if (strip.isSpecified) ceil(size.height / h).toInt().coerceAtMost(state.most) else base
        val part = (state.shown - top).toFloat()                 // how much of the top row has come in, 0..1
        fun y(row: Long) = (top - row + part - 1) * h
        if (top >= 0) {
            val l = state.lineOf(top)
            src.set(0, l, 512, l + rows + 1)
            dst.set(0f, y(top), size.width, y(top) + (rows + 1) * h)
            drawIntoCanvas { it.nativeCanvas.drawBitmap(state.bitmap, src, dst, paint) }
        } else drawRect(Color(state.floor))
        fun wide(hz: Int) = hz / (state.high - state.low) * size.width
        fun x(hz: Int) = (hz - state.low) / (state.high - state.low) * size.width
        for (e in edges) drawLine(Color(0x55FFFFFF), Offset(x(e), 0f), Offset(x(e), size.height), 2f)
        val dash = PathEffect.dashPathEffect(floatArrayOf(6f, 8f))
        var was = state.timeOf(top)
        for (r in top - 1 downTo top - rows) {
            val t = state.timeOf(r) ?: break
            val a = was
            if (a != null && floor((a + shift) / slot) != floor((t + shift) / slot)) drawLine(Color(0x38FFFFFF), Offset(0f, y(r)), Offset(size.width, y(r)), 2f, pathEffect = dash)
            was = t
        }
        if (marks.isNotEmpty() && top >= 0) {
            for (m in marks) {
                val r = state.rowAt(m.time, top, rows)
                if (r < 0) continue
                val yy = y(r)
                // |-----| as JS8Call draws them, the signal's width
                val tall = 9.dp.toPx()
                val thick = 1.7.dp.toPx()
                val w = wide(m.width)
                drawRect(m.color, Offset(x(m.hz) - thick / 2, yy), Size(thick, tall))
                drawRect(m.color, Offset(x(m.hz) + w - thick / 2, yy), Size(thick, tall))
                drawRect(m.color, Offset(x(m.hz), yy + (tall - thick) / 2), Size(w, thick))
            }
        }
        if (rxHz >= 0) drawRect(Color(0x2E3FD0FF), Offset(x(rxHz), 0f), Size(wide(width), size.height))
        if (rxHz >= 0) drawRect(Color(0xFF3FD0FF), Offset(x(rxHz), 0f), Size(wide(width), size.height), style = Stroke(2f))
        if (txHz >= 0) drawRect(Color(0xFFFF4D4D), Offset(x(txHz), 1f), Size(wide(width), size.height - 2f), style = Stroke(3f))
        for ((f, t) in labels) drawText(t, topLeft = Offset(x(f) + 3f, 2f))
    }
}
