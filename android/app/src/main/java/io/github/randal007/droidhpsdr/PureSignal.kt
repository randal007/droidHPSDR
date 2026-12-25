// droidHPSDR - GPL v3 or later.
//
// M7 step 4, PureSignal (Randal's picks from m7-round3, 2026-11-26): the
// PureSignal drawer from the right edge (S1, like the TX audio drawer) with
// everything of deskHPSDR's PS menu, AmpView as deskHPSDR draws it (S4: one
// graph, magnitude and phase together), and the rarely-changed settings
// (S6, without the sample-rate switch: deskHPSDR runs PS at the receivers'
// rate, and Thetis does 384 kHz on an HL2 too). The PS chip opens it. The
// radio side is android/native/app/puresignal.c (ps_menu.c's lines).
package io.github.randal007.droidhpsdr

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlin.math.atan2
import kotlin.math.roundToInt

/** deskHPSDR's AmpView data layout (droid_app.h PSD_*) */
internal object PsD {
    const val SAMPLES = 4096; const val POINTS = 512
    const val X = 3; const val YM = X + SAMPLES; const val YC = YM + SAMPLES; const val YS = YC + SAMPLES
    const val XM_COR = YS + SAMPLES; const val YM_COR = XM_COR + POINTS; const val XA_COR = YM_COR + POINTS
    const val YA_COR = XA_COR + POINTS; const val COUNT = YA_COR + POINTS

    /** The server's frame (server/ps_frame.c says how it's packed) as [Engine.psDisp] gives it; null: none, or not one. */
    fun unpack(s: String?): FloatArray? {
        val f = s?.split(',') ?: return null
        if (f.size != 12) return null
        val ns = f[0].toIntOrNull() ?: return null
        val cp = f[1].toIntOrNull() ?: return null
        if (ns !in 0..SAMPLES || cp !in 0..POINTS) return null
        val b = try { java.util.Base64.getDecoder().decode(f[11]) } catch (_: IllegalArgumentException) { return null }
        if (b.size != 2 * (4 * ns + 4 * cp)) return null
        val o = FloatArray(COUNT)
        o[0] = ns.toFloat(); o[1] = cp.toFloat(); o[2] = f[2].toFloatOrNull() ?: 0f
        val base = intArrayOf(X, YM, YC, YS, XM_COR, YM_COR, XA_COR, YA_COR)
        var k = 0
        for (a in base.indices) {
            val m = (f[3 + a].toFloatOrNull() ?: 0f) / 32767f
            for (i in 0 until if (a < 4) ns else cp) {
                o[base[a] + i] = m * ((b[k].toInt() and 255) or (b[k + 1].toInt() shl 8))
                k += 2
            }
        }
        // these two came times their x, as they're drawn
        for (i in 0 until ns) o[YM + i] = if (o[X + i] != 0f) o[YM + i] / o[X + i] else 0f
        for (i in 0 until cp) o[YM_COR + i] = if (o[XM_COR + i] != 0f) o[YM_COR + i] / o[XM_COR + i] else 0f
        return o
    }
}

private val FbBlue = Color(0xFF4A8CFF)
private val FbYellow = Color(0xFFFFD250)
private val PsRed = Color(0xFFFF4D4D)

private val live get() = Radio.running && !Radio.playback.value
private fun on(v: DoubleArray, f: Int) = v[f] != 0.0
private fun setOn(f: Int, b: Boolean) = Tx.set(f, if (b) 1.0 else 0.0)

/** ps_menu.c's colours for the feedback level: blue > 181, green > 128, yellow > 90, red below. */
internal fun psFeedbackColor(level: Int) = when {
    level > 181 -> FbBlue
    level > 128 -> Grn
    level > 90 -> FbYellow
    else -> PsRed
}

private val PS_STATES = listOf("RESET", "WAIT", "MOXDELAY", "SETUP", "COLLECT", "MOXCHECK", "CALC", "DELAY", "STAYON", "TURNON")

/** What the PS chip shows: Off, On, or the feedback level with ✓ while correcting. */
internal fun psLabel(v: DoubleArray): String {
    if (!on(v, Tx.PS_ENABLE)) return "Off"
    val fb = v[Tx.PS_FEEDBACK].toInt()
    return if (fb <= 0) "On" else "$fb" + if (on(v, Tx.PS_CORRECTING)) " ✓" else ""
}

@Composable
private fun StatusDot(on: Boolean, text: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Box(Modifier.size(9.dp).clip(CircleShape).background(if (on) Grn else PsRed))
        Text(text, color = Txt, fontSize = 12.sp)
    }
}

/** The feedback level on deskHPSDR's colours, 0..256, the "optimal 140..165" band framed. */
@Composable
private fun FeedbackBar(level: Int, modifier: Modifier = Modifier) {
    Canvas(modifier.fillMaxWidth().height(16.dp)) {
        val w = size.width; val h = size.height
        fun x(v: Int) = v / 256f * w
        listOf(Triple(0, 90, PsRed), Triple(90, 128, FbYellow), Triple(128, 181, Grn), Triple(181, 256, FbBlue)).forEach { (a, b, c) ->
            drawRect(c.copy(alpha = 0.16f), Offset(x(a), 0f), Size(x(b) - x(a), h))
        }
        if (level > 0) drawRect(psFeedbackColor(level).copy(alpha = 0.9f), Offset.Zero, Size(x(level.coerceAtMost(256)), h))
        drawRect(Color.White.copy(alpha = 0.8f), Offset(x(140), -1f), Size(x(165) - x(140), h + 2f), style = Stroke(1.5.dp.toPx()))
    }
}

/** Two Tone / Noise: they key the radio, so red-edged, red when on. */
@Composable
private fun KeyButton(t: String, on: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Box(
        modifier.height(40.dp).clip(RoundedCornerShape(11.dp))
            .background(if (on) PsRed.copy(alpha = 0.85f) else Color(0xFF0F1624))
            .border(1.dp, PsRed.copy(alpha = if (on) 0.9f else 0.6f), RoundedCornerShape(11.dp))
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { Text(t, color = if (on) Color.White else Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium) }
}

/** Two Tone or Noise, on and off: in the drawer and in AmpView (Randal, 2026-12-06: to watch it live). */
@Composable
private fun GeneratorButton(t: String, v: DoubleArray, field: Int, modifier: Modifier = Modifier) {
    KeyButton(t, on(v, field), modifier) {
        if (!live) Tx.note.value = "Start the radio first" to System.currentTimeMillis()
        else setOn(field, !on(v, field))
    }
}

// ---------------------------------------------------------------- the drawer (S1)

@Composable
internal fun PsDrawer(close: () -> Unit) {
    val v by Tx.v.collectAsState()
    var page by remember { mutableStateOf<String?>(null) }
    Box(Modifier.fillMaxSize().background(Color(0x55000000)).clickable(onClick = close)) {
        when (page) {
            "AMP" -> { AmpViewPage(v) { page = null }; return@Box }
            "SET" -> { PsSettingsPage(v) { page = null }; return@Box }
        }
        val en = live
        val remote = inRemote()
        val k = en   // Remote too since 2026-12-19, when the shack PC's own link to the HL2 is wired
        val st by Radio.status.collectAsState()
        val ps = on(v, Tx.PS_ENABLE)
        val fb = v[Tx.PS_FEEDBACK].toInt()
        Column(
            Modifier.align(Alignment.CenterEnd).fillMaxHeight().width(340.dp)
                .clip(RoundedCornerShape(topStart = 18.dp, bottomStart = 18.dp)).background(Color(0xF0090C16))
                .border(1.dp, Line, RoundedCornerShape(topStart = 18.dp, bottomStart = 18.dp))
                .clickable(enabled = false) {}.verticalScroll(rememberScrollState()).padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                SheetTitle("PureSignal")
                if (en && ps) StatusDot(on(v, Tx.PS_CORRECTING), "Correcting")
            }
            if (!en) Text("Start the radio to use PureSignal.", color = Amb, fontSize = 10.5.sp)
            val nc = rememberNetCheck(en)
            val wired = nc[NetCheck.LINK_OK] != 0.0
            if (en && !wired) Text(
                if (remote) "In Remote, PureSignal needs the shack PC's own link to the radio to be wired (Ethernet). " +
                    "This PC reaches the HL2 another way (WiFi or a tunnel), so it stays off: WiFi hands the packets " +
                    "over in bursts, and PureSignal needs a steady stream."
                else "PureSignal works only over the USB Ethernet link to the radio. On WiFi it stays off: WiFi " +
                    "hands the packets over in bursts, and PureSignal needs a steady stream. In Remote it works " +
                    "when the shack PC is wired to the radio.",
                color = Amb, fontSize = 10.5.sp,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Toggle("PureSignal", ps, Modifier.weight(1f), enabled = en && (wired || ps)) { setOn(Tx.PS_ENABLE, it) }
                SmallButton("OFF", enabled = k) { if (en && ps) Tx.set(Tx.PS_RESET, 1.0) }
                SmallButton("Restart", enabled = k) { if (en && ps) Tx.set(Tx.PS_RESUME, 1.0) }
            }
            Label(if (ps && fb > 0) "FEEDBACK LEVEL · $fb" else "FEEDBACK LEVEL · aim 140-165")
            FeedbackBar(if (ps) fb else 0)
            if (ps) Text(
                "state ${PS_STATES.getOrElse(v[Tx.PS_STATE].toInt()) { "?" }}   cal. ${v[Tx.PS_COR_COUNT].toInt()}   " +
                    "GetPk %.3f".format(v[Tx.PS_GETPK]),
                color = Dim, fontSize = 10.5.sp,
            )
            if (en && st.network != "Remote") LinkCheck(nc, wired)
            Label("CALIBRATE · keys the radio until switched off")
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                GeneratorButton("Two Tone", v, Tx.PS_TWOTONE, Modifier.weight(1f))
                GeneratorButton("Noise", v, Tx.PS_NOISE, Modifier.weight(1f))
                Toggle("Auto att.", on(v, Tx.PS_AUTO), Modifier.weight(1.2f), enabled = k) { setOn(Tx.PS_AUTO, it) }
            }
            val auto = on(v, Tx.PS_AUTO)
            Setting(if (auto) "TX ATT · per band · set by Auto att." else "TX ATT · per band", v[Tx.PS_ATT], -29f..31f, 1.0,
                { "%.0f dB".format(it) }, k && ps && !auto) { Tx.set(Tx.PS_ATT, it) }
            // Randal, 2026-12-06: the user picks deskHPSDR's way or Thetis's
            val voice = on(v, Tx.PS_VOICE_ATT)
            Label("AUTO ATT. ADJUSTS")
            Seg(listOf("Calibrating only", "Also on voice"), if (voice) 1 else 0, k && auto) { setOn(Tx.PS_VOICE_ATT, it == 1) }
            Text(
                if (!auto) "Turn Auto att. on to use this."
                else if (voice) "Also adjusts TX ATT while you talk, when the feedback leaves 128-181 or the ADC overloads, " +
                    "and moves it along with the drive. Not with OneShot or in CW."
                else "As deskHPSDR: adjusts TX ATT only during Two Tone or Noise. Run one again after changing band or drive.",
                color = Dim, fontSize = 10.sp,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Toggle("MON", on(v, Tx.PS_MON), Modifier.weight(1f), enabled = k, sub = "feedback") { setOn(Tx.PS_MON, it) }
                Toggle("OneShot", on(v, Tx.PS_ONESHOT), Modifier.weight(1f), enabled = k) { setOn(Tx.PS_ONESHOT, it) }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                SmallButton("AmpView ›", Modifier.weight(1f)) { page = "AMP" }
                SmallButton("Settings ›", Modifier.weight(1f)) { page = "SET" }
            }
            Text("MON shows the feedback on the TX spectrum while transmitting. Two Tone and Noise follow " +
                "Transmit enabled, the band edges and the TX timeout; they stop when you go back to receive.",
                color = Dim, fontSize = 10.sp)
        }
    }
}

/** netcheck.c's summary (droid_app.h NC_*): is the link to the radio steady enough for PureSignal? */
internal object NetCheck {
    const val LINK_OK = 0; const val REFUSED = 1; const val HAVE = 2; const val LEVEL = 3; const val RATE = 4
    const val GAP = 5; const val BURST = 6; const val SECS = 7; const val TX_SECS = 8; const val WORST_GAP = 9
    const val WORST_BURST = 10; const val LOST = 11; const val UNDERRUNS = 12; const val OVERRUNS = 13
    const val FIFO_MIN = 14; const val MARGINAL = 15; const val BAD = 16; const val WINDOWS = 17; const val OUTAGES = 18
    const val WORST_OUTAGE = 19; const val BOOST = 20; const val BOOST_NICE = 21
    // the last 10 s, for the main screen's link line (Display.kt LinkLine)
    const val R_HAVE = 22; const val R_GAP = 23; const val R_LOST = 24; const val R_DRY = 25; const val R_TX = 26
    const val R_FIFO = 27; const val R_DROP = 28; const val R_STALL = 29; const val COUNT = 30
    /** The test switch, as asked (not saved: off at every app start). */
    var boost = false
}

/** The link check of whoever runs the radio: the phone's own (Native) in Direct, the server's (its "net"
 *  numbers, of the PC's link to the HL2) in Remote, where LINK_OK = that link is wired (server/main.c). */
@Composable
private fun rememberNetCheck(live: Boolean): DoubleArray {
    var a by remember { mutableStateOf(DoubleArray(NetCheck.COUNT)) }
    LaunchedEffect(live) {
        while (true) {
            val b = DoubleArray(NetCheck.COUNT)
            val r = Engines.current as? RemoteEngine
            if (r != null) r.net.copyInto(b, 0, 0, minOf(r.net.size, b.size)) else Native.netCheck(b)
            a = b
            delay(1000)
        }
    }
    return a
}

private fun secs(s: Double) = if (s < 120) "%.0f s".format(s) else "%.0f min".format(s / 60)

/** The link check: every second of the stream from the radio, timed (netcheck.c, docs/HARDWARE.md). */
@Composable
private fun LinkCheck(nc: DoubleArray, wired: Boolean) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        Label(if (wired) "LINK CHECK · USB ETHERNET" else "LINK CHECK · WIFI")
        SmallButton("New check") { Native.netCheckReset() }
    }
    BoostSwitch(nc)   // above "Measuring…": a tap starts a new check, the switch stays put
    if (nc[NetCheck.HAVE] == 0.0) {
        Text("Measuring…", color = Dim, fontSize = 10.5.sp)
        return
    }
    val bad = nc[NetCheck.BAD].toInt()
    val uneven = nc[NetCheck.MARGINAL].toInt()
    val drops = nc[NetCheck.OUTAGES].toInt()
    val (text, colour) = when {
        drops > 0 -> "Not steady: $drops dropout${if (drops == 1) "" else "s"} (longest %.0f s)".format(nc[NetCheck.WORST_OUTAGE]) to PsRed
        bad > 0 -> "Not steady: $bad bad second${if (bad == 1) "" else "s"}" to PsRed
        uneven > 0 -> "Mostly steady: $uneven uneven second${if (uneven == 1) "" else "s"}" to Amb
        else -> "Steady" to Grn
    }
    Text("$text in ${secs(nc[NetCheck.SECS])}", color = colour, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
    Text(
        "biggest gap %.1f ms · bursts up to %.1f ms · lost %d · %.0f packets/s".format(
            nc[NetCheck.WORST_GAP], nc[NetCheck.WORST_BURST], nc[NetCheck.LOST].toInt(), nc[NetCheck.RATE],
        ),
        color = Dim, fontSize = 10.sp,
    )
    val fifo = nc[NetCheck.FIFO_MIN]
    Text(
        if (nc[NetCheck.TX_SECS] > 0) "transmitting ${secs(nc[NetCheck.TX_SECS])}: the radio's TX buffer never below " +
            (if (fifo < 0) "?" else "%.0f ms".format(fifo)) +
            " · under/overflows ${(nc[NetCheck.UNDERRUNS] + nc[NetCheck.OVERRUNS]).toInt()}"
        else "Transmit (Two Tone) to check the radio's TX buffer too.",
        color = Dim, fontSize = 10.sp,
    )
    Text("Every second is written to netcheck.log in the app's folder.", color = Dim, fontSize = 10.sp)
}

/** Test switch (2026-12-13): is the stream steadier with the receive thread at a higher priority? Each
 * change starts a new check, so the numbers above are for one setting only. */
@Composable
private fun BoostSwitch(nc: DoubleArray) {
    var on by remember { mutableStateOf(NetCheck.boost) }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        val state = nc[NetCheck.BOOST].toInt()
        Text(
            "Test: radio thread priority · " + when {
                on && state == 1 -> "on (%d)".format(nc[NetCheck.BOOST_NICE].toInt())
                on && state == 2 -> "Android refused it"
                on -> "on…"
                else -> "off"
            },
            color = if (on && state == 2) Amb else Dim, fontSize = 10.sp,
        )
        SmallButton(if (on) "Turn off" else "Turn on", on = on) {
            on = !on
            NetCheck.boost = on
            Native.setNetBoost(on)
            Native.netCheckReset()
        }
    }
}

/** The pages' frame, with a back button to the drawer. */
@Composable
private fun PsPage(title: String, back: () -> Unit, right: @Composable () -> Unit = {}, body: @Composable () -> Unit) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = 760.dp).fillMaxWidth().padding(8.dp).clip(RoundedCornerShape(18.dp))
                .background(Color(0xF806080E)).border(1.dp, Line, RoundedCornerShape(18.dp))
                .clickable(enabled = false) {}.verticalScroll(rememberScrollState()).padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SmallButton("‹ PureSignal", onClick = back)
                SheetTitle(title)
                Spacer(Modifier.weight(1f))
                right()
            }
            if (!live) Text("Start the radio to use these.", color = Amb, fontSize = 10.5.sp)
            body()
        }
    }
}

// ---------------------------------------------------------------- AmpView (S4)

/** ps_menu.c's AmpView: the amplifier's magnitude (blue) and phase (yellow) as PS measures them, and PS's
 *  correction (red, green), 10 times a second. Drawn as deskHPSDR draws it. */
@Composable
private fun AmpViewPage(v: DoubleArray, back: () -> Unit) {
    val buf = remember { FloatArray(PsD.COUNT) }
    var frame by remember { mutableIntStateOf(0) }
    LaunchedEffect(Unit) {
        while (true) {
            if (live && engine.psDisp(buf) > 0) frame++
            delay(100)
        }
    }
    val ps = on(v, Tx.PS_ENABLE)
    val fb = v[Tx.PS_FEEDBACK].toInt()
    PsPage("AmpView", back, right = {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            GeneratorButton("Two Tone", v, Tx.PS_TWOTONE, Modifier.width(92.dp))
            GeneratorButton("Noise", v, Tx.PS_NOISE, Modifier.width(76.dp))
        }
        if (ps) Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
            StatusDot(on(v, Tx.PS_CORRECTING), "Correcting")
            Text("feedback $fb", color = if (fb > 0) psFeedbackColor(fb) else Dim, fontSize = 12.sp, fontWeight = FontWeight.Medium)
            Text("GetPk %.3f".format(v[Tx.PS_GETPK]), color = Dim, fontSize = 11.sp)
        }
    }) {
        val tm = rememberTextMeasurer()
        val lab = TextStyle(color = Color(0xFFF2B3A6), fontSize = 10.sp)
        Canvas(Modifier.fillMaxWidth().height(288.dp)) {
            if (frame < 0) return@Canvas   // reading it redraws on new data
            val left = 40.dp.toPx(); val right = 44.dp.toPx(); val top = 6.dp.toPx(); val bottom = 22.dp.toPx()
            val gw = size.width - left - right; val gh = size.height - top - bottom
            fun mx(x: Float) = left + gw * x.coerceIn(0f, 1f)
            fun my(m: Float) = top + gh * (1f - m.coerceIn(0f, 1f))
            fun py(deg: Float) = top + gh * (0.5f - deg.coerceIn(-180f, 180f) / 360f)
            drawRect(Color(0xFF050505), Offset(left, top), Size(gw, gh))
            for (i in 0..5) {
                val f = i / 5f
                drawLine(Color(0xFF616161), Offset(left + gw * f, top), Offset(left + gw * f, top + gh), 1f)
                drawLine(Color(0xFF616161), Offset(left, top + gh * f), Offset(left + gw, top + gh * f), 1f)
                drawText(tm, "%.1f".format(f), Offset(left + gw * f - 8.dp.toPx(), top + gh + 4.dp.toPx()), lab)
                drawText(tm, "%.1f".format(f), Offset(left - 26.dp.toPx(), top + gh * (1 - f) - 7.dp.toPx()), lab)
                drawText(tm, "${-180 + i * 72}", Offset(left + gw + 6.dp.toPx(), top + gh * (1 - f) - 7.dp.toPx()), lab)
            }
            drawRect(Color(0xFFBFBFBF), Offset(left, top), Size(gw, gh), style = Stroke(1f))
            // Thetis AmpView's reference lines: unity magnitude and zero phase
            drawLine(Color(0xFFA6A6A6), Offset(left, top + gh), Offset(left + gw, top), 1f)
            drawLine(Color(0xFF737373), Offset(left, top + gh / 2), Offset(left + gw, top + gh / 2), 1f,
                pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 4.dp.toPx())))
            val ns = buf[0].toInt().coerceIn(0, PsD.SAMPLES)
            val cp = buf[1].toInt().coerceIn(0, PsD.POINTS)
            val ref = buf[2]
            val dot = 1.6.dp.toPx()
            // amplifier magnitude: input magnitude versus measured output magnitude (ps_menu.c)
            for (i in 0 until ns) {
                val x = buf[PsD.X + i]
                drawRect(Color(0xFF33A6FF), Offset(mx(buf[PsD.YM + i] * x), my(x)), Size(dot, dot))
            }
            // amplifier phase, from the measured cosine / sine parts
            for (i in 0 until ns) {
                var ph = Math.toDegrees(atan2(buf[PsD.YS + i].toDouble(), buf[PsD.YC + i].toDouble())).toFloat() - ref
                while (ph > 180f) ph -= 360f
                while (ph < -180f) ph += 360f
                drawRect(Color(0xFFFFCC26), Offset(mx(buf[PsD.X + i]), py(ph)), Size(dot, dot))
            }
            if (cp > 1) {
                val mag = Path(); val phs = Path()
                for (i in 0 until cp) {
                    val xm = buf[PsD.XM_COR + i]
                    val p1 = Offset(mx(xm), my(buf[PsD.YM_COR + i] * xm))   // ym_cor is a gain, not an output
                    val p2 = Offset(mx(buf[PsD.XA_COR + i]), py(buf[PsD.YA_COR + i]))
                    if (i == 0) { mag.moveTo(p1.x, p1.y); phs.moveTo(p2.x, p2.y) } else { mag.lineTo(p1.x, p1.y); phs.lineTo(p2.x, p2.y) }
                }
                drawPath(mag, Color(0xFFF23359), style = Stroke(1.6.dp.toPx()))
                drawPath(phs, Color(0xFF33D94D), style = Stroke(1.6.dp.toPx()))
            }
            // the legend, as Thetis names them
            val lx = left + gw - 210.dp.toPx(); val ly = top + gh - 48.dp.toPx()
            listOf(Triple("Mag amp", Color(0xFF33A6FF), 0), Triple("Mag corr", Color(0xFFF23359), 1),
                Triple("Phs amp", Color(0xFFFFCC26), 2), Triple("Phs corr", Color(0xFF33D94D), 3)).forEach { (t, c, k) ->
                val x0 = lx + (k % 2) * 104.dp.toPx(); val y0 = ly + (k / 2) * 22.dp.toPx()
                drawLine(c, Offset(x0, y0), Offset(x0 + 20.dp.toPx(), y0), 2.dp.toPx())
                drawText(tm, t, Offset(x0 + 26.dp.toPx(), y0 - 7.dp.toPx()), TextStyle(color = Color(0xFFD9D9D9), fontSize = 10.sp))
            }
        }
        // read with `frame`, so the line follows new data too (code review)
        val ns = if (frame >= 0) buf[0].toInt() else 0; val cp = buf[1].toInt()
        Text("input magnitude →   ·   samples $ns   ·   correction points $cp   ·   phase reference %.1f°".format(buf[2]) +
            if (ps) "" else "   ·   PureSignal is off", color = Dim, fontSize = 10.sp)
    }
}

// ---------------------------------------------------------------- settings (S6)

@Composable
private fun PsSettingsPage(v: DoubleArray, back: () -> Unit) {
    val en = live
    PsPage("PureSignal settings", back) {
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Label("STABILITY (PS3 compression check)")
                Seg(listOf("Strict", "Medium", "Relaxed"), v[Tx.PS_TOLERANCE].roundToInt(), en) { Tx.set(Tx.PS_TOLERANCE, it.toDouble()) }
                Text("Strict 0.06 · Medium 0.04 · Relaxed 0.02 (deskHPSDR's default: suits a hard-driven amplifier)",
                    color = Dim, fontSize = 9.5.sp)
                Setting("Noise level (calibration)", v[Tx.PS_NOISE_LEVEL], -12f..3f, 1.0, { "%+.0f dB".format(it) }, en) {
                    Tx.set(Tx.PS_NOISE_LEVEL, it)
                }
                Toggle("Warn when TX ATT is 0 dB", on(v, Tx.PS_ZERO_WARN), Modifier.fillMaxWidth(), enabled = en) { setOn(Tx.PS_ZERO_WARN, it) }
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Setting("TX delay (+ delays TX, − delays RX)", v[Tx.PS_DELAY], -10000f..10000f, 50.0, { "%.0f ns".format(it) }, en) {
                    Tx.set(Tx.PS_DELAY, it)
                }
                // steps, not a slider: every change restarts PS (100 ms on the radio's thread), as ps_menu.c's entry
                Label("SETPK · the HL2's peak")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    val pk = v[Tx.PS_SETPK]
                    fun step(d: Double) { if (en) Tx.set(Tx.PS_SETPK, ((pk + d) * 1000).roundToInt().coerceIn(20, 1000) / 1000.0) }
                    SmallButton("−") { step(-0.001) }
                    Text("%.3f".format(pk), color = if (en) Txt else Dim, fontSize = 14.sp, fontWeight = FontWeight.Medium)
                    SmallButton("+") { step(0.001) }
                    SmallButton("HL2 0.240") { if (en) Tx.set(Tx.PS_SETPK, 0.24) }
                }
                Text("GetPk now %.3f".format(v[Tx.PS_GETPK]), color = Dim, fontSize = 10.sp)
            }
        }
    }
}

// ---------------------------------------------------------------- the TX ATT 0 warning

/** radio.c / ps_menu.c's warning when PureSignal goes on with TX ATT 0 dB. */
@Composable
internal fun PsZeroAttWarning() {
    val show by Tx.psWarn.collectAsState()
    if (!show) return
    var dontShow by remember { mutableStateOf(false) }
    val att = Tx.v.value[Tx.PS_ATT].toInt()
    Box(Modifier.fillMaxSize().background(Color(0x66000000)).clickable { Tx.psWarn.value = false }, contentAlignment = Alignment.Center) {
        Column(
            Modifier.width(360.dp).clip(RoundedCornerShape(14.dp)).background(Color(0xF8140A0E))
                .border(1.dp, PsRed.copy(alpha = 0.6f), RoundedCornerShape(14.dp)).clickable(enabled = false) {}.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text("PureSignal TX attenuation", color = PsRed, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            Text("TX attenuation is set very low ($att dB). Check the PureSignal feedback level or calibrate again: " +
                "a feedback level that is too high may overload the HL2's ADC. External attenuation in the feedback " +
                "path may make $att dB a valid setting.", color = Dim, fontSize = 11.sp)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Toggle("Don't show again", dontShow, Modifier.weight(1f)) { dontShow = it }
                SmallButton("OK") {
                    if (dontShow) Tx.set(Tx.PS_ZERO_WARN, 0.0)
                    Tx.psWarn.value = false
                }
            }
        }
    }
}
