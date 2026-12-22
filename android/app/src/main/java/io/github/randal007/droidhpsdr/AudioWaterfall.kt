// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.sp
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.floor

/**
 * The apps' audio waterfall (docs/APPS-PLAN.md), shared by the apps that show the audio passband (FT8 now; JS8, PSK
 * and the rest later): the receiver's sound, 0..3000 Hz across, newest row at the top, one row every 0.16 s. The rows
 * come from apps/common/audio_wf.c, on the phone (Direct) or from the server (Remote): Engine.awfTake().
 */
class AudioWaterfallState(private val keep: Int = 96) {
    private val bins = 512
    private val levels = Array(keep) { ByteArray(bins) }
    private val times = DoubleArray(keep)
    private var count = 0L                 // rows ever pushed
    private val pixels = IntArray(bins * keep)
    internal val bitmap: Bitmap = Bitmap.createBitmap(bins, keep, Bitmap.Config.ARGB_8888)
    internal val version = mutableIntStateOf(0)   // the drawing follows this

    /** Rows as Engine.awfTake() gives them: 8 bytes of time (little-endian double), then 512 levels (0.5 dB a step). */
    fun push(packed: ByteArray) {
        val per = 8 + bins
        if (packed.size < per) return
        val bb = ByteBuffer.wrap(packed).order(ByteOrder.LITTLE_ENDIAN)
        var o = 0
        while (o + per <= packed.size) {
            val i = (count % keep).toInt()
            times[i] = bb.getDouble(o)
            System.arraycopy(packed, o + 8, levels[i], 0, bins)
            count++
            o += per
        }
        redraw()
    }

    fun clear() {
        count = 0
        redraw()
    }

    /** Rows ever pushed, and the time of the newest (UTC seconds; 0 = none). */
    val newest: Double get() = if (count == 0L) 0.0 else times[((count - 1) % keep).toInt()]

    private fun redraw() {
        // the level: the newest row's quietest third is the noise, put near the bottom of the colours; 30 dB above it
        // is the top (WSJT-X's waterfall looks about so)
        val rows = minOf(count, keep.toLong()).toInt()
        var floor = 0
        if (rows > 0) {
            val last = levels[((count - 1) % keep).toInt()]
            val hist = IntArray(256)
            for (b in 20 until bins) hist[last[b].toInt() and 0xff]++
            var acc = 0
            val want = (bins - 20) / 3
            for (v in 0 until 256) { acc += hist[v]; if (acc >= want) { floor = v; break } }
        }
        val lo = floor - 6     // 3 dB under the noise
        val span = 66          // 33 dB
        for (r in 0 until keep) {
            val have = r < rows
            val src = if (have) levels[((count - 1 - r) % keep).toInt()] else null
            val base = r * bins
            for (b in 0 until bins) {
                pixels[base + b] = if (src == null) 0xFF04103E.toInt() else palette(((src[b].toInt() and 0xff) - lo).toFloat() / span)
            }
        }
        bitmap.setPixels(pixels, 0, bins, 0, 0, bins, keep)
        version.intValue++
    }

    /** Where each slot (15 s on the clock) starts, as rows from the top, for the dashed lines. */
    internal fun slotRows(): List<Int> {
        val rows = minOf(count, keep.toLong()).toInt()
        val out = ArrayList<Int>()
        for (r in 0 until rows - 1) {
            val a = times[((count - 1 - r) % keep).toInt()]
            val b = times[((count - 2 - r) % keep).toInt()]
            if (floor(a / 15) != floor(b / 15)) out.add(r)
        }
        return out
    }

    private companion object {
        // the X6100's waterfall colours (the mock-ups' FT8 waterfall)
        val PAL = intArrayOf(0x04103E, 0x071A6E, 0x0D2F9E, 0x1747C8, 0x1FA84A, 0xCFD52A, 0xF2862A, 0xFF2D24)
        fun palette(v0: Float): Int {
            val v = v0.coerceIn(0f, 0.999f) * (PAL.size - 1)
            val i = v.toInt()
            val f = v - i
            val a = PAL[i]; val b = PAL[i + 1]
            fun ch(s: Int) = (((a shr s) and 0xff) + (((b shr s) and 0xff) - ((a shr s) and 0xff)) * f).toInt()
            return (0xFF shl 24) or (ch(16) shl 16) or (ch(8) shl 8) or ch(0)
        }
    }
}

/** The waterfall, with the RX (blue) and TX (red outline) frequencies marked; a tap or a long press gives the audio frequency. */
@Composable
fun AudioWaterfall(
    state: AudioWaterfallState, modifier: Modifier = Modifier, rxHz: Int = -1, txHz: Int = -1, width: Int = 50,
    axis: Boolean = true, onHold: ((Int) -> Unit)? = null, onTap: ((Int) -> Unit)? = null,
) {
    val v by state.version
    val text = rememberTextMeasurer()
    val tap by rememberUpdatedState(onTap)
    val hold by rememberUpdatedState(onHold)
    val image = remember(state) { state.bitmap.asImageBitmap() }
    Canvas(
        modifier.then(if (onTap == null) Modifier else Modifier.pointerInput(Unit) {
            fun hz(p: Offset) = (p.x / size.width * 3000).toInt().coerceIn(0, 3000)
            detectTapGestures(onLongPress = { hold?.invoke(hz(it)) }) { tap?.invoke(hz(it)) }
        }),
    ) {
        @Suppress("UNUSED_EXPRESSION") v   // redrawn on every new row
        val rowsShown = 96
        drawImage(image, srcOffset = IntOffset.Zero, srcSize = IntSize(512, rowsShown),
            dstOffset = IntOffset.Zero, dstSize = IntSize(size.width.toInt(), size.height.toInt()), filterQuality = FilterQuality.Low)
        val dash = PathEffect.dashPathEffect(floatArrayOf(6f, 8f))
        for (r in state.slotRows()) {
            val y = (r + 1) * size.height / rowsShown
            drawLine(Color(0x38FFFFFF), Offset(0f, y), Offset(size.width, y), 2f, pathEffect = dash)
        }
        fun x(hz: Int) = hz / 3000f * size.width
        if (rxHz >= 0) drawRect(Color(0x2E3FD0FF), Offset(x(rxHz), 0f), Size(x(width), size.height))
        if (rxHz >= 0) drawRect(Color(0xFF3FD0FF), Offset(x(rxHz), 0f), Size(x(width), size.height), style = Stroke(2f))
        if (txHz >= 0) drawRect(Color(0xFFFF4D4D), Offset(x(txHz), 1f), Size(x(width), size.height - 2f), style = Stroke(3f))
        if (axis) for (f in 500 until 3000 step 500) {
            drawText(text, "$f", Offset(x(f) + 3f, 2f), TextStyle(Color(0xC0DCE6F5), 9.5.sp))
        }
    }
}
