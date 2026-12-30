// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale

private val Violet = Color(0xFFB58CFF)
/** Each kind of signal has its colour, on the lamps and beside the waterfall. */
private val KINDS = listOf("DATA" to Acc, "ACK" to Grn, "IDLE" to Dim, "NACK" to Red, "BREAK" to Amb, "REQ" to Violet, "QRT" to Red)
private fun kind(k: String) = if (k == "CALL") WlC else KINDS.firstOrNull { it.first == k }?.second ?: Dim

/** The link's page (picture WL22, Randal 2026-12-26): you at the left, them at the right, the talk between, with everything VerityRF's own page has. */
@Composable
internal fun WinlinkLink(version: Int, now: Long, modifier: Modifier, back: () -> Unit, write: () -> Unit) {
    val live = Winlink.busy
    // after it: how it was; calling: the modem still has the last link's figures, they aren't this one's
    val n = Winlink.now.let { if (it.linked) it else if (Winlink.last.linked) Winlink.last else it.copy(txLevel = 0, txBps = 0, rxLevel = 0, rxBps = 0, snr = null, sent = 0, got = 0) }
    val drive = Tx.v.collectAsState().value[Tx.DRIVE]
    Column(modifier.padding(bottom = 7.dp)) {
        Top(n, live, now, back)
        Row(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 8.dp, vertical = 5.dp), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
            Side(WlC, Modifier.width(184.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("You", color = Amb, fontSize = 17.sp, fontWeight = FontWeight.Bold)
                    Text(Winlink.me, color = Dim, fontSize = 12.sp, maxLines = 1, modifier = Modifier.weight(1f))
                    Lamp("PTT", Winlink.ptt, Red); Lamp("TX", Winlink.onAir, Red)
                }
                Level("Sending level", n.txLevel, n.txBps, Amb)
                Pair2("Sent", WlText.size(n.sent))
                Pair2("Waiting to go", WlText.size(n.waiting))
                Pair2("Power", if (Winlink.watts > 0) "%.${if (Winlink.watts < 10) 1 else 0}f W".format(Locale.US, Winlink.watts) else "–")
                Pair2("SWR", if (Winlink.swr > 0) "%.1f".format(Locale.US, Winlink.swr) else "–", if (Winlink.swr > 2.5) Red else Txt)
                Row(Modifier.clickable { AppDrive.box = DriveApp.WINLINK }) { Pair2("ALC · drive", (if (Winlink.alc > -90) "%.1f dB".format(Locale.US, if (Winlink.alc > -0.05) 0.0 else Winlink.alc) else "–") + " · %.0f %%".format(Locale.US, drive), if (Winlink.alc > -90 && Winlink.alc < -3) Amb else Txt) }
                Spacer(Modifier.weight(1f))
                Text("LAST", color = Dim, fontSize = 9.5.sp)
                remember(version) { Winlink.events.takeLast(3) }.forEach { e ->
                    Text("${e.sign}  ${e.text}", color = when (e.sign) { '✕' -> Red; '↓' -> Acc; '↑' -> Amb; else -> Txt }, fontSize = 11.sp, lineHeight = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            Column(Modifier.weight(1f).fillMaxHeight()) {
                Talk(n.width, version, Modifier.weight(1f).fillMaxWidth())
                Going(n)
            }
            Side(Acc, Modifier.width(184.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(Winlink.with.ifEmpty { "Nobody" }, color = Acc, fontSize = 15.5.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    Lamp("RX", Winlink.now.linked && Winlink.now.busy && !Winlink.now.ptt, Grn)
                }
                Level("Receiving level", n.rxLevel, n.rxBps, Acc)
                Pair2("Received", WlText.size(n.got))
                Pair2("S/N", n.snr?.let { "%.1f dB".format(Locale.US, it) } ?: "–", if (n.snr == null) Dim else if (n.snr >= 6) Grn else if (n.snr >= 0) Amb else Red, 15)
                val l = remember(version, n.snr) { Winlink.snr.takeLast(120) }
                Curve(l, Modifier.fillMaxWidth().weight(1f))
                Text(if (l.isEmpty()) "low, average and high: here" else Winlink.snr.let { "low %.1f · avg %.1f · high %.1f".format(Locale.US, it.min(), it.average(), it.max()) }, color = Dim, fontSize = 10.sp, maxLines = 1)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    val p = Winlink.points
                    Points(p, Modifier.size(68.dp))
                    Column {
                        Text(p?.name ?: "–", color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
                        fun db(v: Int) = if (v <= -190) "–" else "$v".replace('-', '−')
                        for ((k, v) in listOf("in" to Winlink.now.level, "peak" to Winlink.now.peak, "floor" to Winlink.now.floor)) Text("$k ${db(v)} dB", color = Dim, fontSize = 11.sp, lineHeight = 14.sp)
                    }
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
            if (live) {
                Btn(if (Winlink.ending) "Ending…" else "Disconnect", Red, !Winlink.ending) { Winlink.stop(false) }
                Btn("Abort", Txt, false) { Winlink.stop(true) }
            } else {
                Btn("Back to the mail", Acc, true, tap = back)
                if (Winlink.with.isNotEmpty() && Winlink.weCalled) Btn("Call again", Grn, false) { Winlink.again() }
            }
            // the modem says BUSY for its own call and link too: the lamp is for somebody else's signal, or noise that looks like one
            Lamp("BUSY", Winlink.now.busy && !Winlink.now.linked && (!Winlink.calling || Winlink.ask?.kind == Winlink.BUSY), Amb, 26)
            SmallButton("Ignore BUSY", on = Winlink.ignoreBusy) { Winlink.ignoreBusy(!Winlink.ignoreBusy) }
            Lamp("CONNECTED", Winlink.now.linked, Grn, 26)
            Spacer(Modifier.weight(1f))
            val lit = Winlink.talk.lit(Winlink.now.t)
            for ((k, c) in KINDS) Lamp(k, k == lit && Winlink.now.linked, c, 26)
            Text(if (n.secs >= 1) "%.0f B/s".format(Locale.US, (n.sent + n.got) / n.secs) else "– B/s", color = Txt, fontSize = 12.sp, maxLines = 1, modifier = Modifier.padding(horizontal = 4.dp))
            Btn("Write", Acc, false, tap = write)
        }
    }
}

@Composable
private fun Top(n: WlNow, live: Boolean, now: Long, back: () -> Unit) {
    val freq by Radio.freq.collectAsState()
    Row(Modifier.fillMaxWidth().height(42.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = back).padding(horizontal = 6.dp))
        AppIcon("wl")
        Text(Winlink.with.ifEmpty { "Winlink" }, color = Txt, fontSize = 15.5.sp, fontWeight = FontWeight.Bold, maxLines = 1)
        if (Winlink.now.linked) Tag("● Linked", Grn) else if (live) Tag("Calling…", Amb) else Tag(Winlink.ended.ifEmpty { "No link" }, if (Winlink.ended == "Done") Grn else Dim)
        val note by Winlink.note.collectAsState()
        val said = live && note.first.isNotEmpty() && now - note.second < 6000
        Text(if (said) note.first else listOf(if (Winlink.with.isEmpty()) "" else if (Winlink.weCalled) "you called" else "they called", "${n.width} Hz", when (n.packed) { "TEXT" -> "text packed"; "FILES" -> "files packed"; else -> "" }).filter { it.isNotEmpty() }.joinToString(" · "),
            color = if (said) Amb else Dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        Text(if (Winlink.ready) "Pat ✓" else "Pat ✕", color = if (Winlink.ready) Grn else Red, fontSize = 12.sp)
        Tag(listOf(Adif.bandName(freq), "%.4f".format(Locale.US, freq / 1e6)).filter { it.isNotEmpty() }.joinToString(" · "), Acc)
        Text(WlText.clock(n.secs), color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun Side(c: Color, modifier: Modifier, content: @Composable ColumnScope.() -> Unit) = Column(modifier.fillMaxHeight().clip(RoundedCornerShape(12.dp)).background(Brush.verticalGradient(listOf(c.copy(alpha = 0.14f), c.copy(alpha = 0.03f))))
    .border(1.dp, c.copy(alpha = 0.4f), RoundedCornerShape(12.dp)).padding(horizontal = 10.dp, vertical = 7.dp), verticalArrangement = Arrangement.spacedBy(5.dp), content = content)

@Composable
private fun Lamp(t: String, on: Boolean, c: Color, h: Int = 21) = Box(Modifier.height(h.dp).clip(RoundedCornerShape(6.dp)).background(if (on) c.copy(alpha = 0.24f) else Color(0x12FFFFFF)).then(if (on) Modifier.border(1.dp, c.copy(alpha = 0.8f), RoundedCornerShape(6.dp)) else Modifier).padding(horizontal = 7.dp), contentAlignment = Alignment.Center) {
    Text(t, color = if (on) c else Color(0xFF5B667C), fontSize = 10.5.sp, fontWeight = FontWeight.Bold, maxLines = 1)
}

@Composable
private fun Pair2(k: String, v: String, c: Color = Txt, size: Int = 13) = Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
    Text(k, color = Dim, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
    Text(v, color = c, fontSize = size.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
}

/** The speed level: the number big, the bits a second, 17 blocks. */
@Composable
private fun Level(name: String, v: Int, bps: Int, c: Color) = Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
    Text(name, color = Dim, fontSize = 11.sp)
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(if (v > 0) "$v" else "–", color = Txt, fontSize = 24.sp, lineHeight = 26.sp, fontWeight = FontWeight.Bold)
        Text("of ${WlText.LEVELS}", color = Dim, fontSize = 11.5.sp, modifier = Modifier.weight(1f))
        Text(if (bps > 0) "%,d bit/s".format(Locale.US, bps).replace(',', ' ') else "", color = Txt, fontSize = 12.sp, maxLines = 1)
    }
    Canvas(Modifier.fillMaxWidth().height(11.dp)) {
        val w = size.width / WlText.LEVELS
        for (i in 0 until WlText.LEVELS) drawRoundRect(if (i < v) c else Color(0x1FFFFFFF), Offset(i * w, 0f), Size(w - 2.dp.toPx(), size.height), CornerRadius(2.dp.toPx()))
    }
}

@Composable
private fun Curve(l: List<Double>, modifier: Modifier) = Canvas(modifier) {
    if (l.size < 2) { drawLine(Color(0x22FFFFFF), Offset(0f, size.height - 1), Offset(size.width, size.height - 1), 1f); return@Canvas }
    val (a, b) = WlText.scale(l)
    val r = 3.dp.toPx()
    fun x(i: Int) = i / (l.size - 1f) * (size.width - r)
    fun y(v: Double) = (r + (1 - (v - a) / (b - a)) * (size.height - 2 * r)).toFloat()
    val p = Path().apply { moveTo(0f, y(l[0])); for (i in 1 until l.size) lineTo(x(i), y(l[i])) }
    drawPath(Path().apply { addPath(p); lineTo(x(l.size - 1), size.height); lineTo(0f, size.height); close() }, Violet.copy(alpha = 0.22f))
    drawPath(p, Violet, style = Stroke(1.6.dp.toPx(), join = StrokeJoin.Round))
    drawCircle(Violet, r, Offset(x(l.size - 1), y(l.last())))
}

/** The points of the last frame, round where they should be. */
@Composable
private fun Points(p: WlPoints?, modifier: Modifier) = Canvas(modifier.clip(RoundedCornerShape(7.dp)).background(Color(0x59000000))) {
    val m = size.width / 2
    val u = size.width / 3.4f
    drawLine(Color(0x33FFFFFF), Offset(m, 4f), Offset(m, size.height - 4), 1f)
    drawLine(Color(0x33FFFFFF), Offset(4f, m), Offset(size.width - 4, m), 1f)
    drawCircle(Color(0x33FFFFFF), u, Offset(m, m), style = Stroke(1f))
    if (p != null) for (i in 0 until p.xy.size / 2) drawCircle(Acc.copy(alpha = 0.8f), 1.1.dp.toPx(), Offset((m + p.xy[2 * i] * u).coerceIn(2f, size.width - 2), (m - p.xy[2 * i + 1] * u).coerceIn(2f, size.height - 2)))
}

/** The message that goes over now. */
@Composable
private fun Going(n: WlNow) {
    val p = Winlink.progress
    val c = if (p?.incoming != false) Color(0xFF2A9FD0) else Color(0xFFD98420)
    val part = if (p == null || p.of <= 0) 0f else (p.done.toFloat() / p.of).coerceIn(0f, 1f)
    Box(Modifier.fillMaxWidth().padding(top = 4.dp).height(24.dp).clip(RoundedCornerShape(7.dp)).background(Color(0xFF1A202C))) {
        if (part > 0) Box(Modifier.fillMaxHeight().fillMaxWidth(part).background(Brush.horizontalGradient(listOf(c.copy(alpha = 0.55f), c))))
        Row(Modifier.fillMaxSize().padding(horizontal = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(when {
                p != null -> "${if (p.incoming) "↓" else "↑"} ${p.title.ifEmpty { "A message" }}"
                n.linked && Winlink.now.linked -> "The two stations are talking"
                Winlink.busy -> "Calling ${Winlink.with}"
                Winlink.ended.isNotEmpty() -> Winlink.ended
                else -> "Nothing going on"
            }, color = if (p == null) Dim else Txt, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            if (p != null) Text("${WlText.size(p.done)} of ${WlText.size(p.of)}" + (Winlink.left()?.takeIf { p.done < p.of }?.let { " · ${WlText.left(it)}" } ?: ""), color = Color.White, fontSize = 12.sp, maxLines = 1)
        }
    }
}

private const val LOW = 100f
private const val HIGH = 2900f

/** The spectrum, and the waterfall with what each station sent beside it: ours at the left and orange, theirs at the right. The newest is at the top. */
@Composable
private fun Talk(width: Int, version: Int, modifier: Modifier) {
    val state = AudioWaterfallState.link
    val measure = rememberTextMeasurer()
    LaunchedEffect(Unit) { while (true) withFrameNanos { state.slide(it) } }
    val src = remember { android.graphics.Rect() }
    val dst = remember { android.graphics.RectF() }
    val paint = remember { android.graphics.Paint().apply { isFilterBitmap = true } }
    Canvas(modifier.clipToBounds()) {
        state.version.intValue
        @Suppress("UNUSED_EXPRESSION") version
        val tag = 62.dp.toPx()
        val x0 = tag + 4.dp.toPx()
        val w = size.width - 2 * x0
        val top = 30.dp.toPx()
        val h = size.height - top - 15.dp.toPx()
        fun x(hz: Float) = x0 + (hz - LOW) / (HIGH - LOW) * w
        spectrum(state, x0, w, top, ::x)
        val a = x(1500f - width / 2f)
        val b = x(1500f + width / 2f)
        val dash = PathEffect.dashPathEffect(floatArrayOf(6f, 6f))
        for (e in listOf(a, b)) drawLine(Acc.copy(alpha = 0.7f), Offset(e, 0f), Offset(e, top), 1.5f, pathEffect = dash)

        val rows = state.rows
        val one = h / rows
        val first = state.top
        val part = (state.shown - first).toFloat()
        fun y(row: Long) = top + (first - row + part - 1) * one
        clipRect(x0, top, x0 + w, top + h) {
            drawRect(Color(state.floor), Offset(x0, top), Size(w, h))
            if (first >= 0) {
                val l = state.lineOf(first)
                src.set((LOW / 3000 * 512).toInt(), l, (HIGH / 3000 * 512).toInt(), l + rows + 1)
                dst.set(x0, y(first), x0 + w, y(first) + (rows + 1) * one)
                drawIntoCanvas { it.nativeCanvas.drawBitmap(state.bitmap, src, dst, paint) }
            }
        }
        if (first < 0) return@Canvas
        val newest = state.timeOf(first) ?: return@Canvas
        // where a moment is on it; above the top: it's still going on
        fun at(t: Double): Float {
            if (t >= newest) return top
            val r = state.rowAt(t, first, rows + 1)
            return if (r < 0) (top + (newest - t) / state.seconds * h).toFloat() else y(r)
        }
        val free = floatArrayOf(-99f, -99f)       // each side's last tag: they don't lie over each other
        for (e in Winlink.talk.list.asReversed()) {
            if (e.from > newest) continue
            val up = at(e.to).coerceAtLeast(top)
            val low = at(e.from)
            if (up > top + h) break
            if (e.mine) clipRect(x0, top, x0 + w, top + h) { drawRect(WlC, Offset(x0, up), Size(w, maxOf(low - up, one)), blendMode = BlendMode.Color) }
            val high = maxOf(low - up, 14.dp.toPx())
            val from = minOf((up + low) / 2 - high / 2, top + h - high).coerceAtLeast(top)
            val s = if (e.mine) 0 else 1
            if (from < free[s] || up + 6.dp.toPx() > top + h) continue
            free[s] = from + high + 1.dp.toPx()
            label(measure, if (e.mine) "${e.what} ▸" else "◂ ${e.what}", if (e.red) Red else if (e.mine && e.what == "DATA") Amb else kind(e.what), Rect(Offset(if (e.mine) 0f else size.width - tag, from), Size(tag, high)), e.mine)
        }
        for (f in listOf(500, 1000, 1500, 2000, 2500)) {
            val t = measure.measure("$f", TextStyle(color = Dim, fontSize = 10.sp))
            drawText(t, topLeft = Offset(x(f.toFloat()) - t.size.width / 2, top + h + 1.dp.toPx()))
        }
    }
}

private fun DrawScope.label(m: TextMeasurer, text: String, c: Color, r: Rect, left: Boolean) {
    val e = 3.dp.toPx()
    drawRoundRect(c.copy(alpha = 0.15f), r.topLeft, r.size, CornerRadius(5.dp.toPx()))
    drawRoundRect(c, Offset(if (left) r.right - e else r.left, r.top), Size(e, r.height), CornerRadius(e / 2))
    val t = m.measure(text, TextStyle(color = c, fontSize = 10.5.sp, fontWeight = FontWeight.Bold))
    drawText(t, topLeft = Offset(r.center.x - t.size.width / 2, r.center.y - t.size.height / 2))
}

private fun DrawScope.spectrum(state: AudioWaterfallState, x0: Float, w: Float, h: Float, x: (Float) -> Float) {
    val line = Path()
    val n = 160
    for (i in 0..n) {
        val hz = LOW + (HIGH - LOW) * i / n
        val y = h - 2 - state.strength(hz) * (h - 4)
        if (i == 0) line.moveTo(x(hz), y) else line.lineTo(x(hz), y)
    }
    drawPath(Path().apply { addPath(line); lineTo(x0 + w, h); lineTo(x0, h); close() }, Acc.copy(alpha = 0.22f))
    drawPath(line, Acc, style = Stroke(1.3.dp.toPx(), join = StrokeJoin.Round))
    val floor = h - 2 - 0.12f * (h - 4)         // the noise's place in the colours (AudioWaterfall.kt colour())
    drawLine(Color(0x99FFB341), Offset(x0, floor), Offset(x0 + w, floor), 1f, pathEffect = PathEffect.dashPathEffect(floatArrayOf(5f, 7f)))
}
