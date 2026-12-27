// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.isSpecified
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt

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

    /** How strong it is at audio frequency [hz] now, 0..1 of the colours (the last few rows together). */
    internal fun strength(hz: Float): Float {
        val n = minOf(count, 5L).toInt()
        if (n == 0) return 0f
        val k = ((hz - low) / (high - low) * bins).toInt().coerceIn(0, bins - 1)
        var s = 0
        for (i in 1..n) s += levels[((count - i) % keep).toInt() * bins + k].toInt() and 0xff
        return s / (255f * n)
    }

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
        fun push(rows: ByteArray) { shared.push(rows); long.push(rows); wspr.push(rows); link.push(rows) }
        /** Winlink's link page: 31 seconds, what both stations said. */
        val link by lazy { AudioWaterfallState(560, 31.0) }
        /** WSPR's 375 Hz, half a minute of them. */
        val wspr by lazy { AudioWaterfallState(460, 30.0, true) }
    }
}

/** A mark on the waterfall: at a time (UTC, s) and audio frequency, so wide (JS8's decodes). */
class WaterfallMark(val time: Double, val hz: Int, val width: Int, val color: Color)

/** A bar under a finger: which one, and where it is meanwhile. */
private class Held(val tx: Boolean, val hz: Float)

/** The next of [id]'s touches; null: it's lifted, or somebody else's. */
private suspend fun AwaitPointerEventScope.next(id: PointerId): PointerInputChange? =
    awaitPointerEvent().changes.firstOrNull { it.id == id }?.takeIf { it.pressed && !it.isConsumed }

/** The waterfall, with the RX (blue) and TX (red outline) frequencies marked; a tap gives the audio frequency.
 *  onRx, onTx: that bar can be dragged (Randal, 2026-12-26); they get its new place, its left edge, when the finger lifts, and until then only the
 *  bar moves. It's held at the bar or up to 24 dp beside it; where the two lie over each other the upper half is RX's, the lower TX's, as their tabs are. A drag that starts
 *  elsewhere brings the blue one to the finger, a long press the red one (onHold: the long press is that instead). rxIn, txIn: where they may be. rxTag: on the
 *  blue one's tab. rxSays, txSays: the frequency beside it, from its left edge. inner: lines that go with the blue bar, Hz from its left edge. strip: only so much of its height, at the top, is the waterfall itself; it runs on below, as fast, behind what's over it (JS8, FT8), and takes taps only there. slot: seconds, a dashed line where each starts ([shift]: that clock's own offset, s). edges: frequencies with a line down. */
@Composable
fun AudioWaterfall(
    state: AudioWaterfallState, modifier: Modifier = Modifier, rxHz: Int = -1, txHz: Int = -1, width: Int = 50,
    axis: Boolean = true, slot: Double = 15.0, shift: Double = 0.0, marks: List<WaterfallMark> = emptyList(), edges: List<Int> = emptyList(), strip: Dp = Dp.Unspecified,
    inner: List<Int> = emptyList(), rxTag: String = "RX", rxIn: IntRange = 0..3000, txIn: IntRange = 0..3000, rxSays: (Int) -> Int = { it }, txSays: (Int) -> Int = { it }, onRx: ((Int) -> Unit)? = null, onTx: ((Int) -> Unit)? = null,
    onHold: ((Int) -> Unit)? = null, onTap: ((Int) -> Unit)? = null,
) {
    val text = rememberTextMeasurer()
    val tap by rememberUpdatedState(onTap)
    val hold by rememberUpdatedState(onHold)
    val setRx by rememberUpdatedState(onRx)
    val setTx by rememberUpdatedState(onTx)
    val rxNow by rememberUpdatedState(rxHz)
    val txNow by rememberUpdatedState(txHz)
    val wideNow by rememberUpdatedState(width)
    val inRx by rememberUpdatedState(rxIn)
    val inTx by rememberUpdatedState(txIn)
    var held by remember(state) { mutableStateOf<Held?>(null) }
    val scope = rememberCoroutineScope()
    val haptic = LocalHapticFeedback.current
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
        modifier.clipToBounds().then(if (onTap == null && onRx == null && onTx == null) Modifier else Modifier.pointerInput(state) {
            fun at(p: Offset) = state.low + p.x / size.width * (state.high - state.low)
            fun hz(p: Offset) = at(p).toInt().coerceIn(state.low.toInt(), state.high.toInt())
            awaitEachGesture {
                val down = awaitFirstDown()
                val tall = if (strip.isSpecified) strip.toPx() else size.height.toFloat()
                if (down.position.y >= tall) return@awaitEachGesture
                val per = size.width / (state.high - state.low)
                // how far the finger is from a bar, pixels; far away: it can't be dragged, or isn't there
                fun off(bar: Int, can: Boolean) = if (!can || bar < 0) Float.MAX_VALUE else maxOf(bar - at(down.position), at(down.position) - bar - wideNow, 0f) * per
                val r = off(rxNow, setRx != null)
                val t = off(txNow, setTx != null)
                val near = minOf(r, t) <= 24.dp.toPx()
                var tx = if (!near) setRx == null else if (abs(r - t) > 8.dp.toPx()) t < r else down.position.y > tall / 2
                val can = setRx != null || setTx != null
                val slop = if (near) 5.dp.toPx() else viewConfiguration.touchSlop
                var p = down.position
                var up = false
                var strayed = false                  // up or down: a swipe, or a finger slid away, no tap
                val moved = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
                    while (true) {
                        val c = next(down.id) ?: break
                        p = c.position
                        if (abs(p.y - down.position.y) > viewConfiguration.touchSlop) strayed = true
                        if (abs(p.x - down.position.x) > slop) break
                    }
                    up = abs(p.x - down.position.x) <= slop
                    true
                } == true
                if (up) { if (!strayed && currentEvent.changes.none { it.isConsumed }) tap?.invoke(hz(p)); return@awaitEachGesture }
                if (strayed) return@awaitEachGesture
                if (!moved) {
                    val h = hold
                    if (h != null) { h(hz(p)); while (next(down.id) != null) Unit; return@awaitEachGesture }
                    if (!can) return@awaitEachGesture
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                    if (!near && setTx != null) tx = true
                }
                if (!can) return@awaitEachGesture
                val range = if (tx) inTx else inRx
                val from = if (near) (if (tx) txNow else rxNow).toFloat() else at(p) - wideNow / 2f
                val began = at(p)                    // from here on it goes with the finger: no jump at the start
                var now = from
                fun show() { now = (from + at(p) - began).coerceIn(range.first.toFloat(), range.last.toFloat()); held = Held(tx, now) }
                show()
                try {
                    while (true) {
                        val e = awaitPointerEvent()
                        val c = e.changes.firstOrNull { it.id == down.id } ?: break
                        if (c.isConsumed) break              // Android took the touch (its back swipe): nothing moves
                        p = c.position
                        show()
                        c.consume()
                        if (!c.pressed) { val to = now.roundToInt(); if (!near || to != from.roundToInt()) (if (tx) setTx else setRx)?.invoke(to); break }
                    }
                } finally {
                    // the new place comes back through the caller's state, a frame or two later
                    val mine = held
                    scope.launch { delay(120); if (held === mine) held = null }
                }
            }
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
        val drag = held
        val rx = if (drag?.tx == false) drag.hz else rxHz.toFloat()
        val tx = if (drag?.tx == true) drag.hz else txHz.toFloat()
        fun xf(hz: Float) = (hz - state.low) / (state.high - state.low) * size.width
        val blue = Color(0xFF3FD0FF)
        val red = Color(0xFFFF4D4D)
        if (rx >= 0) {
            drawRect(blue.copy(alpha = if (drag?.tx == false) 0.34f else 0.18f), Offset(xf(rx), 0f), Size(wide(width), size.height))
            drawRect(blue, Offset(xf(rx), 0f), Size(wide(width), size.height), style = Stroke(2f))
            for (e in inner) drawLine(Color(0x55FFFFFF), Offset(xf(rx + e), 0f), Offset(xf(rx + e), size.height), 2f)
        }
        if (tx >= 0) {
            if (drag?.tx == true) drawRect(red.copy(alpha = 0.3f), Offset(xf(tx), 1f), Size(wide(width), size.height - 2f))
            drawRect(red, Offset(xf(tx), 1f), Size(wide(width), size.height - 2f), style = Stroke(3f))
        }
        for ((f, t) in labels) drawText(t, topLeft = Offset(x(f) + 3f, 2f))
        // the tabs to hold them by, and while one is held, where it is
        val tall = if (strip.isSpecified) strip.toPx() else size.height
        fun tab(hz: Float, name: String, c: Color, y: Float) {
            val t = text.measure(name, TextStyle(Color(0xFF04121C), 9.sp, FontWeight.Bold))
            val w = maxOf(t.size.width + 6.dp.toPx(), 20.dp.toPx())
            val h = 13.dp.toPx()
            val x = (xf(hz) + wide(width) / 2 - w / 2).coerceIn(0f, size.width - w)
            drawRoundRect(c, Offset(x, y), Size(w, h), CornerRadius(4.dp.toPx()))
            drawText(t, topLeft = Offset(x + (w - t.size.width) / 2, y + (h - t.size.height) / 2))
        }
        if (onRx != null && rx >= 0) tab(rx, rxTag, blue, 15.dp.toPx())
        if (onTx != null && tx >= 0) tab(tx, "TX", red, tall - 15.dp.toPx())
        if (drag != null) {
            val t = text.measure("${if (drag.tx) "TX" else "RX"} ${(if (drag.tx) txSays else rxSays)(drag.hz.roundToInt())} Hz", TextStyle(Color.White, 14.sp, FontWeight.SemiBold))
            val pad = 7.dp.toPx()
            val w = t.size.width + 2 * pad
            val right = xf(drag.hz) + wide(width) + 12.dp.toPx()
            val x = if (right + w < size.width) right else xf(drag.hz) - 12.dp.toPx() - w
            val y = (tall - t.size.height) / 2
            drawRoundRect(Color(0xE6060A12), Offset(x, y - 3.dp.toPx()), Size(w, t.size.height + 6.dp.toPx()), CornerRadius(7.dp.toPx()))
            drawText(t, topLeft = Offset(x + pad, y))
        }
    }
}
