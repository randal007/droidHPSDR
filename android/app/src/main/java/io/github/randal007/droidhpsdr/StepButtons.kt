// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.clickable
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.foundation.Canvas
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.isOutOfBounds
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.material3.Text
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/*
 * The step buttons (Randal, 2026-12-15, pictures ~/Pictures/droidhpsdr-mockups/stepbtn-round1..2):
 * O4, arrows on the STEP chip (always there), and O14, two short see-through capsules under the VFO box,
 * each lined up with one of its edges (☰ → Screen → "Step arrows under the VFO"). A tap moves the
 * frequency one step down or up, onto a round number of steps; held, it keeps stepping, faster after a while.
 */

/** Hz shown as the STEP chip shows it. */
internal fun stepLabel(step: Int) = if (step >= 1000) "${step / 1000} kHz" else "$step Hz"

/** A press: one step, and while held more from 0.4 s, every 120 ms, every 50 ms after about 2 s. [held] lights it.
 *  [inScroll] (the STEP chip, in the chip row that scrolls sideways; code review): the tap's step comes when the
 *  finger lifts, a swipe steps nothing, and once a hold is stepping the row doesn't scroll. Elsewhere (the capsules)
 *  the step comes on touch, so a tap that drifts off the small capsule still counts. */
@Composable
private fun Modifier.stepPress(dir: Int, inScroll: Boolean, held: (Boolean) -> Unit): Modifier {
    val scope = rememberCoroutineScope()
    return pointerInput(dir, inScroll) {
        awaitEachGesture {
            val down = awaitFirstDown()
            held(true)
            if (!inScroll) { down.consume(); Radio.stepBy(dir) }
            var repeating = false
            val job: Job = scope.launch {
                delay(400)
                repeating = true
                var n = 0
                while (true) {
                    Radio.stepBy(dir)
                    delay(if (++n < 15) 120 else 50)
                }
            }
            if (!inScroll) waitForUpOrCancellation()?.consume()
            else while (true) {
                val ev = awaitPointerEvent(PointerEventPass.Main)
                val ch = ev.changes.firstOrNull { it.id == down.id } ?: break
                if (ch.isOutOfBounds(size, extendedTouchPadding)) break   // slid off the arrow: cancelled, as a button does
                if (repeating) { ch.consume(); if (!ch.pressed) break; continue }   // a hold: the row stays put
                if (!ch.pressed) { if (!ch.isConsumed) { ch.consume(); job.cancel(); Radio.stepBy(dir) }; break }   // a tap
                // the Final pass of the same event: the row took it as a scroll, so no step
                if (awaitPointerEvent(PointerEventPass.Final).changes.firstOrNull { it.id == down.id }?.isConsumed == true) break
            }
            job.cancel()
            held(false)
        }
    }
}

/** A chevron, drawn (no icon library): dir -1 left, +1 right. */
@Composable
private fun Chevron(dir: Int, color: Color, size: Int = 20) {
    Canvas(Modifier.size(size.dp)) {
        val w = this.size.width; val h = this.size.height
        val p = Path().apply {
            if (dir < 0) { moveTo(w * 0.62f, h * 0.2f); lineTo(w * 0.33f, h * 0.5f); lineTo(w * 0.62f, h * 0.8f) }
            else { moveTo(w * 0.38f, h * 0.2f); lineTo(w * 0.67f, h * 0.5f); lineTo(w * 0.38f, h * 0.8f) }
        }
        drawPath(p, color, style = Stroke(width = 2.4.dp.toPx(), cap = StrokeCap.Round))
    }
}

/** O4: the STEP chip with an arrow at each end; the middle still picks the next step. */
@Composable
internal fun StepChip(modifier: Modifier = Modifier) {
    val step by Radio.step.collectAsState()
    var heldL by remember { mutableStateOf(false) }
    var heldR by remember { mutableStateOf(false) }
    Row(modifier.height(46.dp).glass(13), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(44.dp).fillMaxHeight().background(if (heldL) Acc.copy(alpha = 0.3f) else Color.Transparent)
            .stepPress(-1, inScroll = true) { heldL = it }, contentAlignment = Alignment.Center) { Chevron(-1, if (heldL) Acc else Txt) }
        Box(Modifier.width(1.dp).height(30.dp).background(Line))
        Column(
            Modifier.widthIn(min = 66.dp).fillMaxHeight().clickable {
                val steps = listOf(1, 10, 50, 100, 500, 1000)
                Radio.setStep(steps[(steps.indexOf(step) + 1) % steps.size])
            }.padding(horizontal = 8.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = androidx.compose.foundation.layout.Arrangement.Center,
        ) {
            Text("STEP", color = Dim, fontSize = 10.sp, letterSpacing = 0.4.sp)
            Text(stepLabel(step), color = Txt, fontSize = 15.sp, fontWeight = androidx.compose.ui.text.font.FontWeight.Medium)
        }
        Box(Modifier.width(1.dp).height(30.dp).background(Line))
        Box(Modifier.width(44.dp).fillMaxHeight().background(if (heldR) Acc.copy(alpha = 0.3f) else Color.Transparent)
            .stepPress(1, inScroll = true) { heldR = it }, contentAlignment = Alignment.Center) { Chevron(1, if (heldR) Acc else Txt) }
    }
}

/** O14: two short capsules under the VFO box, at its left and right edges ([pill] in the screen's Box, px). */
@Composable
internal fun StepTabs(pill: Rect) {
    val d = androidx.compose.ui.platform.LocalDensity.current
    val w = 64.dp; val gap = 6.dp
    val y = (pill.bottom + with(d) { gap.toPx() }).roundToInt()
    for (dir in intArrayOf(-1, 1)) {
        var held by remember { mutableStateOf(false) }
        val x = if (dir < 0) pill.left.roundToInt() else (pill.right - with(d) { w.toPx() }).roundToInt()
        val shape = RoundedCornerShape(17.dp)
        Box(
            Modifier.offset { IntOffset(x, y) }.size(w, 34.dp).clip(shape)
                // see-through dark glass (about 36 %), lit while held
                .background(if (held) Acc.copy(alpha = 0.35f) else Color(0x5C0A101E))
                .border(1.dp, if (held) Acc.copy(alpha = 0.9f) else Color(0x33FFFFFF), shape)
                .stepPress(dir, inScroll = false) { held = it },
            contentAlignment = Alignment.Center,
        ) { Chevron(dir, if (held) Acc else Color(0xE6FFFFFF)) }
    }
}
