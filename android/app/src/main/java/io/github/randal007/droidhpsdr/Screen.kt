// droidHPSDR - GPL v3 or later.
//
// The operating screen: layout 1 ("glass cockpit") from the round-1
// mock-ups, picked by Randal on 2026-11-23, with the X6100 band bar and its
// segment tag. Sizes are dp at the S26 Ultra's 832 x 384 dp landscape.
package io.github.randal007.droidhpsdr

import android.app.Activity
import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.BoxWithConstraints
import android.net.Uri
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.AnimationState
import androidx.compose.animation.core.animateDecay
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.exponentialDecay
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt
import kotlin.math.roundToLong

internal val Bg = Color(0xFF05070D)
internal val Glass = Color(0xA80A101E)
internal val Line = Color(0x1AFFFFFF)
internal val Txt = Color(0xFFE9EEF7)
internal val Dim = Color(0xFF8B97AD)
internal val Acc = Color(0xFF3FD0FF)
internal val Amb = Color(0xFFFFB341)
internal val Grn = Color(0xFF3EE07A)
internal val Red = Color(0xFFFF5A50)


internal enum class Sheet { ANT, LEVELS, HL2SETUP, SCREEN, BAND, MODE, AF, LNA, FILTER, MENU, DISPLAY, FREQ, VFO, AGC, SDR, DISCOVERY, ABOUT, LICENCES, NOISE, EQ, DSP, TOOLBAR, RX, METER, TX, PA, TXPANEL, TXAUDIO, TXVOX, PS, CW, CAT, TCI, MIDI, OC, XVTR, SPOTS, SPOTLIST, REPORT, APPS, LOG, LOGBOOK, DRIVE }

internal fun Modifier.glass(r: Int = 14) =
    clip(RoundedCornerShape(r.dp)).background(Glass).border(1.dp, Line, RoundedCornerShape(r.dp))

@Composable
fun Screen(onStart: () -> Unit, onStop: () -> Unit) {
    MaterialTheme(colorScheme = darkColorScheme(primary = Acc, background = Bg, surface = Bg)) {
        val status by Radio.status.collectAsState()
        val freq by Radio.freq.collectAsState()
        val flat by Radio.flat.collectAsState()
        var sheet by remember { mutableStateOf<Sheet?>(null) }
        // deskHPSDR: a menu opened from the main menu goes back to it when closed
        var fromMenu by remember { mutableStateOf(false) }
        val dismiss = { sheet = if (fromMenu && sheet != Sheet.MENU) Sheet.MENU else null; fromMenu = false }
        val done = { sheet = null; fromMenu = false }
        BackHandler(enabled = sheet != null) { dismiss() }
        val goApp by Finder.go.collectAsState()                    // a tap on one of the mode finder's names
        LaunchedEffect(goApp) { if (goApp != null) { sheet = Sheet.APPS; fromMenu = false } }
        var flash by remember { mutableStateOf("" to 0L) }
        LaunchedEffect(Ft8Log.error) { if (Ft8Log.error.isNotEmpty()) flash = Ft8Log.error to System.currentTimeMillis() }   // it's written a moment later (code review)
        var spotList by remember { mutableStateOf(false) }   // the band's spots over the waterfall (U9)
        BackHandler(enabled = spotList && sheet == null) { spotList = false }

        Box(Modifier.fillMaxSize().background(Bg)) {
            AndroidView(factory = { SpectrumView(it) }, modifier = Modifier.fillMaxSize())
            SpectrumOverlay(Modifier.fillMaxSize())

            // ☰ → Screen: which parts show (E6); the info bar sits in the gaps between them (E8)
            val showMeter by Disp.showMeter.collectAsState()
            val showVfo by Disp.showVfo.collectAsState()
            val showChips by Disp.showChips.collectAsState()
            var meterRect by remember { mutableStateOf<Rect?>(null) }
            var pillRect by remember { mutableStateOf<Rect?>(null) }
            var buttonsRect by remember { mutableStateOf<Rect?>(null) }
            // hold the meter: deskHPSDR's Meter menu
            val analog by Radio.analogMeter.collectAsState()
            val meterMod = Modifier.align(Alignment.TopStart).padding(10.dp).onGloballyPositioned { meterRect = it.boundsInParent() }
            val tx by Tx.v.collectAsState()
            val onAir = tx[Tx.ON_AIR] != 0.0
            if (showMeter && onAir) {
                // M7 pick A: the meter card becomes the TX meter while on the air; clear of the camera hole when it's on
                // the left (Randal 2026-12-14: it hid the MIC row; the receive cards end well above it)
                TxMeterCard(Modifier.align(Alignment.TopStart).windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Start))
                    .padding(10.dp).onGloballyPositioned { meterRect = it.boundsInParent() })
            } else if (showMeter) {
                if (analog) AnalogMeter(status.meterDbm, meterMod) { sheet = Sheet.METER; fromMenu = false }
                else MeterCard(status.meterDbm, meterMod) { sheet = Sheet.METER; fromMenu = false }
            } else meterRect = null
            if (showVfo) {
                VfoPill(freq, status, onAir, { sheet = Sheet.MODE }, { sheet = Sheet.FILTER }, { sheet = Sheet.FREQ }, { sheet = Sheet.VFO },
                    Modifier.align(Alignment.TopCenter).padding(top = 8.dp).onGloballyPositioned { pillRect = it.boundsInParent() })
                SegmentTag(freq, Modifier.align(Alignment.TopCenter).padding(top = 76.dp))
                val stepArrows by Disp.showStepArrows.collectAsState()
                pillRect?.let { if (stepArrows) StepTabs(it) }   // O14 (StepButtons.kt)
                InfoGaps(status, meterRect, pillRect, buttonsRect, openLink = { sheet = Sheet.PS }) { sheet = Sheet.DISCOVERY }
            }

            Row(Modifier.align(Alignment.TopEnd).padding(12.dp).onGloballyPositioned { buttonsRect = it.boundsInParent() },
                horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                // tap: 2D/3D; hold: the display settings
                RoundButton(if (flat) "2D" else "3D", onLongClick = { sheet = Sheet.DISPLAY }) {
                    Radio.setFlat(!flat)
                    flash = (if (!flat) "2D spectrum" else "3D: ${Themes.STYLES[Radio.style.value].name}") +
                        " · hold for 3D looks and settings" to System.currentTimeMillis()
                }
                RoundButton("☰") { sheet = Sheet.MENU; fromMenu = false }
            }

            // the editor draws its own copy of the row in the same place: not both (they don't line up)
            // the chips scroll; PTT stays put at the right end, under the right thumb (M7 picture M1)
            val playingNow by Radio.playback.collectAsState()
            val pttShown = status.phase == Phase.RUNNING && !playingNow
            if (showChips && sheet != Sheet.TOOLBAR) ChipRow(status, { if (it == Sheet.SPOTLIST) spotList = !spotList else { sheet = it; fromMenu = false } },
                Modifier.align(Alignment.BottomStart).padding(start = 10.dp, bottom = 10.dp, top = 10.dp,
                    end = if (pttShown) 152.dp else 10.dp))
            if (pttShown) PttChip(Modifier.align(Alignment.BottomEnd).padding(10.dp))

            if (sheet != Sheet.APPS) if (status.rade != 0) RadeLine(Modifier.align(Alignment.BottomCenter).padding(bottom = if (showChips || pttShown) 62.dp else 10.dp))
            else CwLine(Modifier.align(Alignment.BottomCenter).windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)).padding(start = 10.dp, end = 10.dp, bottom = if (showChips || pttShown) 62.dp else 10.dp))
            if (spotList) SpotList(Modifier.align(Alignment.TopEnd).padding(top = 76.dp, end = 10.dp)) { spotList = false }
            Flash(flash, Modifier.align(Alignment.TopEnd).padding(top = 66.dp, end = 12.dp))   // over the list of spots
            val splitAt by Radio.split.collectAsState()
            BoxWithConstraints(Modifier.fillMaxSize()) {
                // under the frequency scale, but always clear of the chips
                SpotCard(Modifier.align(Alignment.TopCenter).padding(top = (maxHeight * splitAt + 22.dp).coerceIn(84.dp, maxOf(84.dp, maxHeight - 150.dp))))
            }

            val playing by Radio.playback.collectAsState()
            val waitHl2 by Radio.waitingForHl2.collectAsState()
            if (waitHl2 && status.phase != Phase.ERROR && status.phase != Phase.IDLE) {
                Text("Waiting for the HL2: after a replug it looks for a DHCP server first (about 20 s)",
                    color = Amb, fontSize = 12.sp, fontWeight = FontWeight.Medium,
                    modifier = Modifier.align(Alignment.TopCenter).padding(top = 96.dp)
                        .glass(8).padding(horizontal = 10.dp, vertical = 4.dp))
            }
            if (status.phase == Phase.DEMO || playing) {
                Text(if (playing) "DEMO · IQ recording" else "DEMO · no radio", color = Amb, fontSize = 12.sp, fontWeight = FontWeight.Bold,
                    modifier = Modifier.align(Alignment.TopStart).padding(start = 12.dp, top = 112.dp)
                        .glass(8).padding(horizontal = 8.dp, vertical = 3.dp))
            } else if (status.phase != Phase.RUNNING) {
                StatusCard(status, onStart, Modifier.align(Alignment.Center))
            }
            when (sheet) {
                Sheet.VFO -> VfoPanel(freq, status, dismiss)
                Sheet.MENU -> MainMenu(status, onStart, done) { sheet = it; fromMenu = true }
                Sheet.NOISE -> NoiseDrawer(status, dismiss)
                Sheet.LEVELS -> LevelsPanel(dismiss)
                Sheet.TXPANEL -> TxPanel(dismiss)
                Sheet.EQ -> EqPanel(status, dismiss)
                Sheet.TXAUDIO -> TxAudioDrawer(status, null, dismiss)
                Sheet.TXVOX -> TxAudioDrawer(status, "VOX", dismiss)
                Sheet.PS -> PsDrawer(dismiss)
                Sheet.DRIVE -> DrivePage(dismiss)
                Sheet.CW -> CwDrawer(dismiss)
                Sheet.TOOLBAR -> ToolbarEditor(status, dismiss)
                Sheet.APPS -> AppsBox(dismiss, done)   // ☰ → Apps (A1 + A2/AP4)
                Sheet.LOG -> Entry(null, dismiss, saved = { flash = it to System.currentTimeMillis() })   // the LOG chip
                Sheet.LOGBOOK -> LogScreen(map = true, dismiss)
                null -> {}
                else -> SheetHost(sheet!!, status, onStart, onStop, dismiss, done) { sheet = it }
            }
            RecMark(sheet != null)
            // over the sheets: AmpView keys the radio and covers the middle of the screen (code review)
            TxWarnings(Modifier.align(Alignment.Center).padding(bottom = 40.dp))
            PsZeroAttWarning()   // M7 step 4: PureSignal on with TX ATT 0 dB (deskHPSDR's warning)
        }
    }
}

// ---------------------------------------------------------------- spectrum overlay

/** VFO line, passband, frequency axis and band bar over the GL view, plus touch tuning. */
@Composable
private fun SpectrumOverlay(modifier: Modifier) {
    val freq by Radio.freq.collectAsState()
    val span by Radio.span.collectAsState()
    val status by Radio.status.collectAsState()
    val region by Radio.region.collectAsState()
    val peaks by Radio.peaks.collectAsState()
    val split by Radio.split.collectAsState()
    val flat by Radio.flat.collectAsState()
    val style by Radio.style.collectAsState()
    val dsp by Radio.dsp.collectAsState()
    val showAxis by Disp.showAxis.collectAsState()
    val ch60 by Hl2.channels60.collectAsState()
    val beaconsOn by Hl2.beacons.collectAsState()
    val contestOn by Hl2.contestFree.collectAsState()
    val showBandBar by Disp.showBandBar.collectAsState()
    val finder by Finder.on.collectAsState()
    val heard by Finder.list.collectAsState()
    val measurer = rememberTextMeasurer()
    val spots by Spots.list.collectAsState()
    val spotRows by Spots.rows.collectAsState()
    val spotTapped by Spots.tapped.collectAsState()
    val spotMeasurer = rememberTextMeasurer(256)   // a busy band's calls, kept measured
    val scope = rememberCoroutineScope()
    val fling = remember { arrayOfNulls<Job>(1) }
    // a single tap waits this long for a second one: double-tap puts the notch there (M5, D5)
    val tap = remember { arrayOfNulls<Job>(1) }
    val lastTap = remember { floatArrayOf(-1f, 0f, 0f) }   // uptime ms (as float), x, y
    // a spot tuned to, here or in a list: a flick still coasting, or a tap still waiting, must not tune away again
    androidx.compose.runtime.DisposableEffect(Unit) {
        Spots.beforeTune = { fling[0]?.cancel(); tap[0]?.cancel() }
        onDispose { Spots.beforeTune = {} }
    }
    // the AGC lines fade 3 s after their last change, and come back while dragged or when the AGC changes
    var agcTouch by remember { mutableStateOf(0L) }
    // (AGC Automatic moves the gain itself every 5 s: that alone doesn't bring them back)
    val userGain = if (dsp[Dsp.AGC_AUTO] == 0.0) dsp[Dsp.AGC_GAIN] else Double.NaN
    LaunchedEffect(userGain, dsp[Dsp.AGC_HANG_TH], dsp[Dsp.AGC_AUTO], status.agc) { agcTouch = System.nanoTime() }
    var agcActive by remember { mutableStateOf(true) }
    LaunchedEffect(agcTouch) { agcActive = true; delay(3000); agcActive = false }
    val agcAlpha by animateFloatAsState(if (agcActive) 1f else 0.25f, tween(if (agcActive) 150 else 900), label = "agc")

    /** Where the squelch line is (px from the top), as the peak labels place a level. */
    fun sqlY(splitY: Float, nf: Double, dbm: Double): Float = levelToY(splitY, nf, dbm, Radio.flat.value, Radio.style.value)
    // Lines on the spectrum (squelch, AGC) stay between the VFO pill (top) and the frequency axis.
    fun levelY(splitY: Float, top: Float, gap: Float, nf: Double, dbm: Double) =
        sqlY(splitY, nf, dbm).coerceIn(top, splitY - gap)
    /** The level a height stands for: levelY backwards (it only falls as the level rises). */
    fun dbmAt(splitY: Float, top: Float, gap: Float, nf: Double, y: Float): Double {
        var a = -170.0; var b = 10.0
        repeat(32) { val m = (a + b) / 2; if (levelY(splitY, top, gap, nf, m) > y) a = m else b = m }
        return (a + b) / 2
    }
    /** Squelch: in AM a real level (dBm); in the other modes upstream's 0..100 as a height. */
    fun sqlLineY(mode: Int, v: Double, splitY: Float, top: Float, gap: Float, nf: Double): Float =
        if (sqlIsLevel(mode)) levelY(splitY, top, gap, nf, sqlDbm(v))
        else top + (1 - v / 100.0).toFloat() * (splitY - gap - top)
    fun sqlAt(mode: Int, y: Float, splitY: Float, top: Float, gap: Float, nf: Double): Double =
        if (sqlIsLevel(mode)) ((dbmAt(splitY, top, gap, nf, y) + 160.0) / 160.0 * 100.0).coerceIn(0.0, 100.0)
        else ((1 - (y - top) / (splitY - gap - top)) * 100.0).coerceIn(0.0, 100.0)

    Canvas(
        modifier.pointerInput(Unit) {
            val slop = viewConfiguration.touchSlop
            val edgeTol = 22.dp.toPx()
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false)
                fling[0]?.cancel()
                // the call under the finger now: by the time it lifts they may have moved
                val spotHere = Spots.at(down.position, 8.dp.toPx())
                val heardHere = if (spotHere == null) Finder.at(down.position, 5.dp.toPx()) else null
                val w = size.width.toFloat()
                val sp0 = Radio.span.value
                val hzpx = sp0 / w
                val f0 = Radio.freq.value.toDouble()
                val st = Radio.status.value
                val lo = f0 - sp0 / 2
                val ritHz = if (st.ritOn) st.rit else 0L
                val xa = ((f0 + ritHz + st.filterLow - lo) / hzpx).toFloat()
                val xb = ((f0 + ritHz + st.filterHigh - lo) / hzpx).toFloat()
                val dA = abs(down.position.x - xa)
                val dB = abs(down.position.x - xb)
                val d0 = Radio.dsp.value
                val splitY = size.height * Radio.split.value
                val top = 90.dp.toPx(); val gap = 12.dp.toPx(); val nf = Radio.displayFloor
                // the notch (D5): drag it to move it, drag an edge (when it is wide enough) for its width,
                // push it off the top to remove it
                val notchOn = d0[Dsp.MNF] != 0.0 && d0[Dsp.MNF_FREQ] > 0
                val nx = ((d0[Dsp.MNF_FREQ] - lo) / hzpx).toFloat()
                val nHalfReal = (d0[Dsp.MNF_WIDTH] / 2 / hzpx).toFloat()
                val nHalf = maxOf(nHalfReal, 16.dp.toPx())
                // its width: two handles on its edges, or just outside a narrow notch (NOTCH_HANDLE), so
                // they can be grabbed at any zoom; a drag moves the edge by as much as the finger moves
                val handleX = maxOf(nHalfReal, NOTCH_HANDLE.dp.toPx())
                val notchEdge = notchOn && down.position.y < splitY &&
                    abs(abs(down.position.x - nx) - handleX) < 14.dp.toPx()
                // the squelch line (D6): drag it up and down inside the passband
                val sqlOn = d0[Dsp.SQL_ON] != 0.0 && ByMode.squelch(st.shown).isEmpty()
                val sy = sqlLineY(st.mode, d0[Dsp.SQL], splitY, top, gap, nf)
                // the AGC lines (M4 pick F): grab their handles on the left
                val agcY = levelY(splitY, top, gap, nf, d0[Dsp.AGC_LINE])
                val hangY = levelY(splitY, top, gap, nf, d0[Dsp.AGC_HANG_LINE])
                val handleW = 190.dp.toPx()
                // 0 = tune, 1 = low edge, 2 = high edge, 3 = RIT (RIT on: drag the middle of the passband),
                // 5 = notch, 6 = squelch line, 7 = AGC gain line, 8 = AGC hang threshold line
                val edge = when {
                    sqlOn && abs(down.position.y - sy) < 16.dp.toPx() &&
                        down.position.x > minOf(xa, xb) - 20.dp.toPx() && down.position.x < maxOf(xa, xb) + 20.dp.toPx() -> 6
                    st.agc != 0 && down.position.x < handleW && abs(down.position.y - agcY) < 16.dp.toPx() -> 7
                    (st.agc == 1 || st.agc == 2) && down.position.x < handleW && abs(down.position.y - hangY) < 16.dp.toPx() -> 8
                    notchEdge || (notchOn && abs(down.position.x - nx) < nHalf) -> 5
                    minOf(dA, dB) <= edgeTol -> if (dA < dB) 1 else 2
                    st.ritOn && down.position.x > xa && down.position.x < xb -> 3
                    else -> 0
                }
                val vt = VelocityTracker()
                vt.addPosition(down.uptimeMillis, down.position)
                var moved = false
                var pinch = false
                var startDist = 0f
                var startSpan = sp0
                while (true) {
                    val ev = awaitPointerEvent()
                    val pressed = ev.changes.filter { it.pressed }
                    if (pressed.isEmpty()) break
                    if (pressed.size >= 2) {
                        val d = (pressed[0].position - pressed[1].position).getDistance()
                        if (!pinch) {
                            pinch = true; moved = true; startDist = d; startSpan = Radio.span.value
                        } else if (d > 0f) {
                            Radio.setSpan(startSpan * startDist / d)
                        }
                        ev.changes.forEach { it.consume() }
                        continue
                    }
                    if (pinch) continue
                    val c = pressed[0]
                    vt.addPosition(c.uptimeMillis, c.position)
                    val dx = c.position.x - down.position.x
                    if (!moved && (c.position - down.position).getDistance() > slop) moved = true
                    if (moved) {
                        when (edge) {
                            1 -> Radio.setFilter((st.filterLow + dx * hzpx).roundToInt(), st.filterHigh)
                            2 -> Radio.setFilter(st.filterLow, (st.filterHigh + dx * hzpx).roundToInt())
                            3 -> {   // RIT drag, in deskHPSDR's RIT/XIT step (VFO panel: 1, 10 or 100 Hz)
                                val rs = st.ritStep.coerceAtLeast(1)
                                Radio.rit(true, st.rit + (dx * hzpx / rs).roundToLong() * rs)   // whole steps from where it was
                            }
                            5 -> if (c.position.y - down.position.y < -70.dp.toPx() && c.position.y < splitY * 0.3f) {
                                Radio.setDsp(Dsp.MNF, 0.0)   // pushed off the top: gone
                            } else if (Radio.dsp.value[Dsp.MNF] != 0.0) {
                                if (notchEdge) {
                                    val halfPx = nHalfReal + abs(c.position.x - nx) - abs(down.position.x - nx)
                                    val wHz = (2 * halfPx * hzpx).coerceIn(10.0, 15000.0)
                                    Radio.setDsp(Dsp.MNF_WIDTH, (wHz / 10).roundToInt() * 10.0)
                                } else {
                                    Radio.setDsp(Dsp.MNF_FREQ, (d0[Dsp.MNF_FREQ] + dx * hzpx).roundToLong().toDouble())
                                }
                            }
                            6 -> Radio.setDsp(Dsp.SQL, sqlAt(st.mode, c.position.y, splitY, top, gap, nf).roundToInt().toDouble())
                            7 -> {
                                agcTouch = System.nanoTime()
                                // more AGC gain = a lower line (WDSP's AGC top and its knee)
                                val target = dbmAt(splitY, top, gap, nf, c.position.y)
                                val g = (d0[Dsp.AGC_GAIN] - (target - d0[Dsp.AGC_LINE])).coerceIn(-20.0, 120.0).roundToInt().toDouble()
                                Radio.setDsp(Dsp.AGC_GAIN, g)
                                Radio.setDsp(Dsp.AGC_LINE, d0[Dsp.AGC_LINE] - (g - d0[Dsp.AGC_GAIN]))   // until the radio says
                            }
                            8 -> {
                                agcTouch = System.nanoTime()
                                val th = (d0[Dsp.AGC_HANG_TH] - (c.position.y - down.position.y) / 3.dp.toPx()).coerceIn(0.0, 100.0)
                                Radio.setDsp(Dsp.AGC_HANG_TH, th.roundToInt().toDouble())
                                Radio.setDsp(Dsp.AGC_HANG_LINE, dbmAt(splitY, top, gap, nf, c.position.y))
                            }
                            else -> Radio.tune(f0 - dx * hzpx)
                        }
                        c.consume()
                    }
                }
                val spot = if (moved) null else spotHere
                if (spot != null) {
                    Spots.tap(spot)
                } else if (!moved && heardHere != null) {
                    Finder.tap(heardHere)
                } else if (!moved) {
                    val f = lo + down.position.x * hzpx
                    val t = down.uptimeMillis.toFloat()
                    val again = tap[0]?.isActive == true && t - lastTap[0] < 300f &&
                        (down.position - Offset(lastTap[1], lastTap[2])).getDistance() < 40.dp.toPx()
                    if (again) {
                        // double-tap: the manual notch goes here (deskHPSDR: right-click on the panadapter)
                        tap[0]?.cancel()
                        lastTap[0] = -1f
                        Radio.setDsp(Dsp.MNF_FREQ, f)
                        Radio.setDsp(Dsp.MNF, 1.0)
                    } else {
                        // tap: put that signal in the middle of the passband
                        lastTap[0] = t; lastTap[1] = down.position.x; lastTap[2] = down.position.y
                        tap[0] = scope.launch {
                            delay(260)
                            Radio.tune(f - (st.filterLow + st.filterHigh) / 2.0)
                        }
                    }
                } else if (!pinch && edge == 0) {
                    val v = vt.calculateVelocity().x
                    if (abs(v) > 400f) {
                        fling[0] = scope.launch {
                            var acc = Radio.freq.value.toDouble()
                            var last = 0f
                            AnimationState(0f, v).animateDecay(exponentialDecay(frictionMultiplier = 1.4f)) {
                                acc -= (value - last) * Radio.span.value / w
                                last = value
                                Radio.tune(acc)
                            }
                        }
                    }
                }
            }
        },
    ) {
        val w = size.width
        val h = size.height
        val splitY = h * split
        val lo = freq - span / 2
        val hzpx = span / w
        fun x(f: Double) = ((f - lo) / hzpx).toFloat()

        // band-plan markers under everything (rx_panadapter.c): the region's 60 m channels, and in
        // IARU Region 1 the contest-free areas (CW or SSB, for the mode in use) and beacon segments
        fun mark(a: Double, b: Double, col: Color, edge: Color?) {
            val xa = x(a).coerceAtLeast(0f); val xb = x(b).coerceAtMost(w)
            if (xb <= 0f || xa >= w) return
            drawRect(col, Offset(xa, 0f), Size(maxOf(xb - xa, 1f), splitY))
            if (edge != null) {
                drawLine(edge, Offset(x(a), 0f), Offset(x(a), splitY), 1.dp.toPx())
                drawLine(edge, Offset(x(b), 0f), Offset(x(b), splitY), 1.dp.toPx())
            }
        }
        if (status.phase == Phase.RUNNING && !Radio.playback.value)
            for ((cf, cw) in ch60) mark(cf - cw / 2.0, cf + cw / 2.0, Color(0x47FFBE3C), Color(0xCCFFBE3C))
        if (region == 1) {
            val pink = Color(0x73FF59A6)
            if (contestOn) {
                val cwMode = status.mode == Modes.CWU || status.mode == Modes.CWL
                val ssbMode = status.mode == Modes.USB || status.mode == Modes.LSB
                for ((a, b, cwArea) in CONTEST_FREE) if ((cwArea && cwMode) || (!cwArea && ssbMode)) mark(a, b, pink, null)
            }
            if (beaconsOn) for ((a, b) in BEACON_AREAS) mark(a, b, pink, null)
        }

        // passband and VFO line
        val rit = if (status.ritOn) status.rit.toDouble() else 0.0   // RIT moves what you hear
        val pa = x(freq + rit + status.filterLow.toDouble())
        val pb = x(freq + rit + status.filterHigh.toDouble())
        drawRect(Color(0x2078C8FF), Offset(pa, 0f), Size(pb - pa, h))
        drawLine(Color(0x668CD2FF), Offset(pa, 0f), Offset(pa, h), 1.dp.toPx())
        drawLine(Color(0x668CD2FF), Offset(pb, 0f), Offset(pb, h), 1.dp.toPx())
        drawLine(Color(0xFFFF4D4D), Offset(x(freq.toDouble()), 0f), Offset(x(freq.toDouble()), h), 1.2.dp.toPx())

        // the manual notch (MNF): a red band, its width as wide as the notch
        if (dsp[Dsp.MNF] != 0.0 && dsp[Dsp.MNF_FREQ] > 0) {
            val cx = x(dsp[Dsp.MNF_FREQ])
            val half = maxOf((dsp[Dsp.MNF_WIDTH] / 2 / hzpx).toFloat(), 1.5.dp.toPx())
            drawRect(Color(0x38FF4D4D), Offset(cx - half, 0f), Size(2 * half, h))
            drawLine(Color(0xD9FF5A5A), Offset(cx - half, 0f), Offset(cx - half, h), 1.5.dp.toPx())
            drawLine(Color(0xD9FF5A5A), Offset(cx + half, 0f), Offset(cx + half, h), 1.5.dp.toPx())
            // width handles: on the edges, or just outside when the notch is narrower than them
            val hx = maxOf(half, NOTCH_HANDLE.dp.toPx())
            val hy = splitY * 0.55f
            for (sx in floatArrayOf(cx - hx, cx + hx)) {
                if (hx > half) drawLine(Color(0x99FF5A5A), Offset(if (sx < cx) sx else cx + half, hy),
                    Offset(if (sx < cx) cx - half else sx, hy), 1.dp.toPx())
                drawRoundRect(Color(0xFFFF5A5A), Offset(sx - 3.dp.toPx(), hy - 13.dp.toPx()), Size(6.dp.toPx(), 26.dp.toPx()),
                    CornerRadius(3.dp.toPx()))
                drawRoundRect(Color.White.copy(alpha = 0.8f), Offset(sx - 3.dp.toPx(), hy - 13.dp.toPx()),
                    Size(6.dp.toPx(), 26.dp.toPx()), CornerRadius(3.dp.toPx()),
                    style = androidx.compose.ui.graphics.drawscope.Stroke(1.dp.toPx()))
            }
        }

        // the squelch line across the passband, with its level (dBm only in AM: see sqlLabel)
        val top = 90.dp.toPx(); val gap = 12.dp.toPx()
        // deskHPSDR's AGC lines (rx_panadapter.c): the AGC gain knee, and for Long/Slow the hang threshold
        fun hline(y: Float, col: Color, text: String, fade: Float = 1f) {
            val dash = 12.dp.toPx()
            var xx = 12.dp.toPx()
            while (xx < w - 12.dp.toPx()) {
                drawLine(col.copy(alpha = 0.85f * fade), Offset(xx, y), Offset(xx + dash, y), 1.8.dp.toPx()); xx += dash * 1.7f
            }
            val t = measurer.measure(text, TextStyle(color = col.copy(alpha = fade), fontSize = 10.5.sp, fontWeight = FontWeight.SemiBold))
            val bx = 12.dp.toPx()
            drawRoundRect(Color(0xE008101E).copy(alpha = 0.88f * fade), Offset(bx, y - t.size.height / 2 - 5.dp.toPx()),
                Size(t.size.width + 18.dp.toPx(), t.size.height + 10.dp.toPx()), CornerRadius(13.dp.toPx()))
            drawRoundRect(col.copy(alpha = 0.6f * fade), Offset(bx, y - t.size.height / 2 - 5.dp.toPx()),
                Size(t.size.width + 18.dp.toPx(), t.size.height + 10.dp.toPx()), CornerRadius(13.dp.toPx()),
                style = androidx.compose.ui.graphics.drawscope.Stroke(1.dp.toPx()))
            drawText(t, topLeft = Offset(bx + 9.dp.toPx(), y - t.size.height / 2))
        }
        if (status.agc != 0) {
            val nf = Radio.displayFloor
            if (status.agc == 1 || status.agc == 2) {
                hline(levelY(splitY, top, gap, nf, dsp[Dsp.AGC_HANG_LINE]), Color(0xFFFF7F50),
                    "AGC-Th %.0f dBm  ↕".format(dsp[Dsp.AGC_HANG_LINE]), agcAlpha)
            }
            hline(levelY(splitY, top, gap, nf, dsp[Dsp.AGC_LINE]), Amb, "AGC-G %.0f dBm  ↕".format(dsp[Dsp.AGC_LINE]), agcAlpha)
        }
        if (dsp[Dsp.SQL_ON] != 0.0 && ByMode.squelch(status.shown).isEmpty()) {
            val sy = sqlLineY(status.mode, dsp[Dsp.SQL], splitY, top, gap, Radio.displayFloor)
            val dash = 10.dp.toPx()
            var xx = minOf(pa, pb)
            while (xx < maxOf(pa, pb)) {
                drawLine(Grn, Offset(xx, sy), Offset(minOf(xx + dash, maxOf(pa, pb)), sy), 3.dp.toPx())
                xx += dash * 1.8f
            }
            val t = measurer.measure("SQL " + sqlLabel(status.mode, dsp[Dsp.SQL]) + "  drag ↕",
                TextStyle(color = Txt, fontSize = 10.5.sp, fontWeight = FontWeight.Medium))
            val bx = (maxOf(pa, pb) + 8.dp.toPx()).coerceAtMost(w - t.size.width - 16.dp.toPx())
            drawRoundRect(Color(0xCC08101E), Offset(bx, sy - t.size.height / 2 - 4.dp.toPx()),
                Size(t.size.width + 16.dp.toPx(), t.size.height + 8.dp.toPx()), CornerRadius(12.dp.toPx()))
            drawText(t, topLeft = Offset(bx + 8.dp.toPx(), sy - t.size.height / 2))
        }

        // frequency axis between the 3D view and the waterfall (☰ → Screen can hide it)
        val axisH = 16.dp.toPx()
        if (showAxis) {
            drawRect(Color(0xB802050C), Offset(0f, splitY - axisH / 2), Size(w, axisH))
            val step = niceStep(span)
            var f = ceil(lo / step) * step
            val axisStyle = TextStyle(color = Color(0xD8E1EBFA), fontSize = 10.sp)
            while (f <= lo + span) {
                val xx = x(f)
                if (xx > 18.dp.toPx() && xx < w - 18.dp.toPx()) {
                    val label = measurer.measure(fmtAxis(f, step), axisStyle)
                    drawText(label, topLeft = Offset(xx - label.size.width / 2, splitY - label.size.height / 2))
                }
                f += step
            }
        }

        // band bar: red outside the bands, the plan's segments inside
        val under = splitY + (if (showAxis) axisH / 2 else 0f)
        if (finder) with(Finder) { drawTags(spotMeasurer, heard, lo, span, under + if (showBandBar) 4.dp.toPx() else 0f) } else Finder.noTags()
        if (showBandBar) bandBar(region, lo, lo + span, under, ::x, measurer)       // after the mode finder's names: its own keep clear of them

        // peak labels (deskHPSDR's "Peak Labels on Panadapter"), over the 2D trace or the front 3D ridge
        val nf = Radio.displayFloor
        val ls = TextStyle(color = Txt, fontSize = 9.5.sp, fontWeight = FontWeight.SemiBold)
        for ((pf, pdb) in peaks) {
            val px = x(pf)
            val top = levelToY(splitY, nf, pdb, flat, style)
            // below S1 deskHPSDR's table says "no signal": not worth a label
            if (Radio.labelsSmeter.value && SMeter.index(freq, pdb) == 0) continue
            val text = if (Radio.labelsSmeter.value) SMeter.label(freq, pdb) else "%.0f dBm".format(pdb)
            val t = measurer.measure(text, ls)
            val w = t.size.width + 10.dp.toPx()
            val h = t.size.height + 3.dp.toPx()
            val y = (top - h - 6.dp.toPx()).coerceAtLeast(70.dp.toPx())
            val cx = px.coerceIn(w / 2 + 2.dp.toPx(), size.width - w / 2 - 2.dp.toPx())   // keep it on screen
            drawRoundRect(Color(0xCC08101E), Offset(cx - w / 2, y), Size(w, h), CornerRadius(h / 2))
            drawLine(Color(0x66FFFFFF), Offset(px, y + h), Offset(px, top - 2.dp.toPx()), 1.dp.toPx())
            drawText(t, topLeft = Offset(cx - t.size.width / 2, y + 1.5.dp.toPx()))
        }

        with(Spots) { drawSpots(spotMeasurer, spots, freq, lo, span, splitY, spotRows, spotTapped?.first) }
    }
}

// IARU Region 1 overlays, copied from rx_panadapter.c (deskHPSDR, (C) 2024-2026 Heiko Amft DL1BZ,
// GPL-3.0-or-later): contest-free guidance (low, high, true = CW / false = SSB) and the
// beacon-exclusive segments of the IARU Region 1 HF band plan (16 Oct 2020). Guidance only.
private val CONTEST_FREE = listOf(
    Triple(3_560_000.0, 3_800_000.0, true), Triple(3_650_000.0, 3_700_000.0, false),
    Triple(7_040_000.0, 7_200_000.0, true), Triple(7_080_000.0, 7_130_000.0, false),
    Triple(14_060_000.0, 14_350_000.0, true), Triple(14_100_000.0, 14_125_000.0, false),
    Triple(14_280_000.0, 14_350_000.0, false), Triple(21_350_000.0, 21_450_000.0, false),
    Triple(28_225_000.0, 28_400_000.0, false),
)
private val BEACON_AREAS = listOf(
    14_099_000.0 to 14_101_000.0, 18_109_000.0 to 18_111_000.0, 21_149_000.0 to 21_151_000.0,
    24_929_000.0 to 24_931_000.0, 28_190_000.0 to 28_199_000.0, 28_199_000.0 to 28_201_000.0,
    28_201_000.0 to 28_225_000.0,
)

// the notch's width handles sit at least this far (dp) from its centre
private const val NOTCH_HANDLE = 22

/** Where a level (dBm) sits on the 2D trace or the front 3D ridge, px from the top: the renderer's levels. */
internal fun levelToY(splitY: Float, nf: Double, dbm: Double, flat: Boolean, style: Int): Float = if (flat) {
    val (lo2, hi2) = Disp.panLevels(nf)
    splitY * (1 - ((dbm - lo2) / (hi2 - lo2)).coerceIn(0.0, 1.0)).toFloat()
} else {
    val (floor, range) = Disp.levels3d(style, nf)
    val s = ((dbm - floor) / range).coerceIn(0.0, 1.0)
    splitY * (1 - SpectrumView.ridge3d(style, s)).toFloat()
}

private fun DrawScope.bandBar(
    region: Int, lo: Double, hi: Double, y: Float, x: (Double) -> Float,
    measurer: androidx.compose.ui.text.TextMeasurer,
) {
    val barH = 4.dp.toPx()
    drawRect(BandPlan.OUT_OF_BAND.copy(alpha = 0.85f), Offset(0f, y), Size(size.width, barH))
    for (b in BandPlan.bands) {
        if (b.hiHz < lo || b.loHz > hi) continue
        val a = x(b.loHz.toDouble()).coerceAtLeast(0f)
        val e = x(b.hiHz.toDouble()).coerceAtMost(size.width)
        drawRect(Color(0xFF2A3346), Offset(a, y), Size(e - a, barH))
    }
    val ls = TextStyle(fontSize = 8.5.sp, fontWeight = FontWeight.SemiBold)
    for (s in BandPlan.segments(region, lo.toLong(), hi.toLong())) {
        val a = x(s.loHz.toDouble()).coerceAtLeast(0f)
        val e = x(s.hiHz.toDouble()).coerceAtMost(size.width)
        drawRect(s.kind.color, Offset(a + 0.5f, y), Size(e - a - 1f, barH))
        if (e - a > 44.dp.toPx()) {
            val t = measurer.measure(s.kind.label.uppercase(), ls.copy(color = s.kind.color))
            val top = y + barH + 2.dp.toPx()
            if (t.size.width + 7.dp.toPx() <= e - a) Finder.beside(a + 5.dp.toPx(), e, top + t.size.height / 2f, t.size.width.toFloat(), 4.dp.toPx())?.let { drawText(t, topLeft = Offset(it, top)) }
        }
    }
}

private fun niceStep(span: Double): Double {
    for (s in doubleArrayOf(100.0, 200.0, 250.0, 500.0, 1e3, 2e3, 2.5e3, 5e3, 1e4, 2e4, 2.5e4, 5e4, 1e5))
        if (span / s <= 7) return s
    return 1e5
}

private fun fmtAxis(f: Double, step: Double): String {
    val d = if (step % 10_000 == 0.0) 2 else if (step % 1000 == 0.0) 3 else 4
    return "%.${d}f".format(f / 1e6)
}

// ---------------------------------------------------------------- top widgets

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MeterCard(dbm: Double, modifier: Modifier, onHold: () -> Unit) {
    val (label, level) = sMeter(dbm)
    Column(modifier.width(168.dp).glass().combinedClickable(onClick = {}, onLongClick = onHold)
        .padding(horizontal = 11.dp, vertical = 9.dp)) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            Text(label, color = Txt, fontSize = 20.sp, fontWeight = FontWeight.Medium)
            Text("%.0f dBm".format(dbm), color = Dim, fontSize = 11.sp)
        }
        Spacer(Modifier.height(6.dp))
        Canvas(Modifier.fillMaxWidth().height(9.dp)) {
            val n = 15
            val gap = 2.dp.toPx()
            val sw = (size.width - gap * (n - 1)) / n
            for (i in 0 until n) {
                val fill = (level - i).coerceIn(0.0, 1.0).toFloat()
                val x0 = i * (sw + gap)
                drawRect(Color(0x14FFFFFF), Offset(x0, 0f), Size(sw, size.height))
                if (fill > 0f) drawRect(if (i < 9) Grn else Red, Offset(x0, 0f), Size(sw * fill, size.height))
            }
        }
        Spacer(Modifier.height(3.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            for ((t, red) in listOf("S1" to false, "3" to false, "5" to false, "7" to false, "9" to false,
                "+20" to true, "+40" to true, "+60" to true)) {
                Text(t, color = if (red) Color(0xFFFF8A80) else Dim, fontSize = 8.5.sp)
            }
        }
    }
}

/** The label from deskHPSDR's S-unit table (SMeter.kt); the bar: 6 dB per S-unit, then 10 dB segments. */
internal fun sMeter(dbm: Double): Pair<String, Double> {
    val f = Radio.freq.value
    val s9 = if (f > 30_000_000L) -93.0 else -73.0
    val label = SMeter.label(f, dbm).let { if (it == "no signal") "S0" else if (it == "out of range") "S9+" else it }
    val level = if (dbm <= s9) ((dbm - s9) / 6.0 + 9.0).coerceAtLeast(0.0) else 9.0 + (dbm - s9) / 10.0
    return label to level
}

/**
 * The main VFO pill (M4 picks): VFO A big, VFO B small under it; on the right
 * the mode and filter, then a column with only the switches that are on (RIT,
 * split, lock, CTUN) - it makes the pill wider, never taller. Tap the pill for
 * the VFO panel, tap the digits to type a frequency, hold them and slide to tune.
 */
@Composable
private fun VfoPill(
    freq: Long, st: Status, onAir: Boolean, onMode: () -> Unit, onFilter: () -> Unit, onFreq: () -> Unit, onPanel: () -> Unit,
    modifier: Modifier,
) {
    Row(
        modifier.height(74.dp).glass()
            // on the air: a red edge (M7 pick A)
            .then(if (onAir) Modifier.border(1.5.dp, Color(0xD9FF4D4D), RoundedCornerShape(14.dp)) else Modifier)
            .clickable(onClick = onPanel).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Box(Modifier.clip(RoundedCornerShape(6.dp)).background(if (onAir) Color(0xFFFF4D4D) else Amb)
                    .padding(horizontal = 7.dp, vertical = 1.dp)) {
                    Text(if (onAir) "TX" else "A", color = if (onAir) Color.White else Color(0xFF1A1000), fontSize = 11.sp,
                        fontWeight = FontWeight.Bold)
                }
                val haptic = LocalHapticFeedback.current
                Box(
                    Modifier.pointerInput(Unit) {
                        // tap: type a frequency (deskHPSDR's VFO number pad)
                        detectTapGestures(onTap = { onFreq() })
                    }.pointerInput(Unit) {
                        // hold, then drag sideways: one step per 8 dp
                        val px = 8.dp.toPx()
                        var start = 0L
                        var acc = 0f
                        detectDragGesturesAfterLongPress(
                            onDragStart = {
                                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                start = Radio.freq.value
                                acc = 0f
                            },
                        ) { change, drag ->
                            change.consume()
                            acc += drag.x
                            Radio.tune(start + (acc / px).toInt() * Radio.step.value.toDouble())
                        }
                    },
                ) { FreqText(freq, 32) }
            }
            if (st.freqB > 0) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("B", color = Dim, fontSize = 10.sp, fontWeight = FontWeight.Bold,
                        modifier = Modifier.width(24.dp), textAlign = TextAlign.Center)
                    FreqText(st.freqB, 13, dim = true)
                }
            }
        }
        Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Tag(Modes.name(st.shown), Acc, Color(0x293FD0FF), onMode)
            Tag(widthLabel(st.filterHigh - st.filterLow), Txt, Color(0x14FFFFFF), onFilter)
        }
        val txOn by Tx.v.collectAsState()
        val cat by Cat.clients.collectAsState()
        val tci by Tci.clients.collectAsState()
        val midi by Midi.connected.collectAsState()
        val on = buildList {
            if (st.ritOn) add("RIT %+d".format(st.rit) to Amb)
            if (st.split) add("SPLIT · TX B" to Color(0xFFC9A8FF))
            if (txOn[Tx.XIT_ON] != 0.0 && Radio.running && !Radio.playback.value) add("XIT %+.0f".format(txOn[Tx.XIT]) to Color(0xFFFF9D9D))
            if (st.ctun) add("CTUN" to Acc)
            if (st.locked) add("🔒 LOCK" to Dim)
            if (st.band >= Radio.XVTR0) add("XVTR" to Color(0xFFC9A8FF))
            if (cat > 0) add("CAT" to Grn)   // deskHPSDR's VFO bar shows it too
            if (tci > 0) add("TCI" to Grn)
            if (midi > 0) add("MIDI" to Grn)
        }
        if (on.isNotEmpty()) {
            Box(Modifier.width(1.dp).height(46.dp).background(Line))
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                on.forEach { (t, c) -> Text(t, color = c, fontSize = 10.sp, fontWeight = FontWeight.Bold) }
            }
        }
    }
}

/** Tap the pill: the VFO panel drops open under it (round 2, picture 3). */
@Composable
private fun VfoPanel(freq: Long, st: Status, close: () -> Unit) {
    Box(Modifier.fillMaxSize().background(Color(0x55000000)).clickable(onClick = close)) {
        Column(
            Modifier.align(Alignment.TopCenter).padding(top = 8.dp).width(440.dp).glass(18)
                .background(Color(0xE6090D18)).clickable(enabled = false) {}.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Box(Modifier.clip(RoundedCornerShape(6.dp)).background(Amb).padding(horizontal = 7.dp, vertical = 1.dp)) {
                    Text("A", color = Color(0xFF1A1000), fontSize = 11.sp, fontWeight = FontWeight.Bold)
                }
                FreqText(freq, 30)
                Tag(Modes.name(st.shown), Acc, Color(0x293FD0FF)) {}
            }
            Row(
                Modifier.clip(RoundedCornerShape(8.dp)).clickable { Radio.vfoOp(2) }.padding(vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text("B", color = Dim, fontSize = 12.sp, fontWeight = FontWeight.Bold, modifier = Modifier.width(26.dp),
                    textAlign = TextAlign.Center)
                FreqText(st.freqB, 20, dim = true)
                Tag(Modes.name(st.modeB), Txt, Color(0x14FFFFFF)) { Radio.vfoOp(2) }
                Text("tap B to make it active", color = Dim, fontSize = 10.sp)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                PanelButton("A›B", modifier = Modifier.weight(1f)) { Radio.vfoOp(0) }
                PanelButton("B›A", modifier = Modifier.weight(1f)) { Radio.vfoOp(1) }
                PanelButton("A⇄B", modifier = Modifier.weight(1f)) { Radio.vfoOp(2) }
                PanelButton("SPLIT", st.split, if (st.split) "TX on B" else null, Modifier.weight(1f)) { Radio.vfoOp(3) }
            }
            // XIT (M7): the TX VFO's offset, in the RIT/XIT step
            val txv by Tx.v.collectAsState()
            val xitOn = txv[Tx.XIT_ON] != 0.0
            val xit = txv[Tx.XIT]
            val xitLive = Radio.running && !Radio.playback.value   // the real radio's TX VFO only
            val xs = st.ritStep.coerceAtLeast(1)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                PanelButton("XIT", xitOn, "%+.0f Hz".format(xit), Modifier.weight(1f), enabled = xitLive) { Tx.set(Tx.XIT_ON, if (xitOn) 0.0 else 1.0) }
                PanelButton("XIT −", modifier = Modifier.weight(1f), enabled = xitLive) { Tx.set(Tx.XIT, (xit - xs).coerceAtLeast(-9999.0)) }
                PanelButton("XIT +", modifier = Modifier.weight(1f), enabled = xitLive) { Tx.set(Tx.XIT, (xit + xs).coerceAtMost(9999.0)) }
                PanelButton("XIT 0", modifier = Modifier.weight(1f), enabled = xitLive) { Tx.set(Tx.XIT, 0.0) }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                PanelButton("RIT", st.ritOn, "%+d Hz".format(st.rit), Modifier.weight(1f)) { Radio.rit(!st.ritOn) }
                PanelButton("RIT 0", modifier = Modifier.weight(1f)) { Radio.rit(st.ritOn, 0) }
                PanelButton("CTUN", st.ctun, modifier = Modifier.weight(1f)) { Radio.ctun(!st.ctun) }
                PanelButton("LOCK", st.locked, modifier = Modifier.weight(1f)) { Radio.lock(!st.locked) }
                val step by Radio.step.collectAsState()
                PanelButton("STEP", false, if (step >= 1000) "${step / 1000} kHz" else "$step Hz", Modifier.weight(1f)) {
                    val steps = listOf(1, 10, 50, 100, 500, 1000)
                    Radio.setStep(steps[(steps.indexOf(step) + 1) % steps.size])
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("RIT / XIT step", color = Dim, fontSize = 10.sp)
                    val steps = listOf(1, 10, 100)
                    Seg(steps.map { "$it Hz" }, steps.indexOf(st.ritStep), enabled = Radio.running && !Radio.playback.value, h = 30) {
                        Radio.setRitStep(steps[it])
                    }
                }
                val so by Hl2.splitOff.collectAsState()
                Toggle("Split off on band change", so, Modifier.weight(1f)) { Hl2.setSplitOff(it) }
            }
            Text("RIT on: drag the middle of the passband · tap outside to close", color = Dim, fontSize = 10.sp,
                modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center)
        }
    }
}

@Composable
private fun PanelButton(
    label: String, on: Boolean = false, sub: String? = null, modifier: Modifier = Modifier, enabled: Boolean = true,
    onClick: () -> Unit,
) {
    Column(
        modifier.height(42.dp).clip(RoundedCornerShape(12.dp))
            .background(if (on) Color(0x293FD0FF) else Color(0xFF0F1624))
            .border(1.dp, if (on) Acc.copy(alpha = 0.5f) else Line, RoundedCornerShape(12.dp))
            .clickable(enabled = enabled, onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
    ) {
        Text(label, color = if (!enabled) Dim else if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium)
        if (sub != null) Text(sub, color = Dim, fontSize = 9.5.sp)
    }
}

@Composable
private fun FreqText(freq: Long, size: Int, dim: Boolean = false) {
    val mhz = freq / 1_000_000
    val khz = (freq / 1000) % 1000
    val hz = freq % 1000
    Text(
        buildAnnotatedString {
            withStyle(SpanStyle(color = if (dim) Dim else Txt, fontSize = size.sp, fontWeight = FontWeight.Medium)) {
                append("%d.%03d".format(mhz, khz))
            }
            withStyle(SpanStyle(color = Dim, fontSize = (size * 0.6).sp)) { append(".%03d".format(hz)) }
        },
    )
}

@Composable
private fun Tag(text: String, fg: Color, bg: Color, onClick: () -> Unit) {
    Box(
        Modifier.widthIn(min = 52.dp).clip(RoundedCornerShape(6.dp)).background(bg).clickable(onClick = onClick)
            .padding(horizontal = 7.dp, vertical = 2.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, color = fg, fontSize = 11.sp, fontWeight = FontWeight.SemiBold) }
}

internal fun widthLabel(hz: Int) = if (hz >= 1000) "%.1fk".format(hz / 1000.0) else "$hz"

/** The X6100 band bar's tag: band and segment, shown for 2 s whenever either changes. */
@Composable
private fun SegmentTag(freq: Long, modifier: Modifier) {
    val region by Radio.region.collectAsState()
    val ch by Hl2.channels60.collectAsState()   // the 60 m channel set changes what the tag says
    val st by Radio.status.collectAsState()
    val playing by Radio.playback.collectAsState()
    val key = BandPlan.tagKey(region, freq) + "/" + ch.size + "/" + (st.phase == Phase.RUNNING && !playing)
    var visible by remember { mutableStateOf(false) }
    LaunchedEffect(key) {
        visible = true
        delay(2000)
        visible = false
    }
    val tag = BandPlan.tag(region, freq)
    val seg = BandPlan.segmentAt(region, freq)
    AnimatedVisibility(visible, modifier, enter = fadeIn(tween(120)), exit = fadeOut(tween(500))) {
        Row(
            Modifier.glass(20).border(1.dp, tag.color.copy(alpha = 0.55f), RoundedCornerShape(20.dp))
                .padding(horizontal = 14.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(Modifier.size(9.dp).clip(CircleShape).background(tag.color))
            Text(tag.text, color = tag.color, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
            if (seg != null) {
                Text("%.3f – %.3f".format(seg.loHz / 1e6, seg.hiHz / 1e6), color = Dim, fontSize = 11.sp)
            }
        }
    }
}

@Composable
private fun Flash(flash: Pair<String, Long>, modifier: Modifier) {
    var visible by remember { mutableStateOf(false) }
    val bad = flash.first == Ft8Log.error                    // a contact that isn't kept: longer, amber
    LaunchedEffect(flash) {
        if (flash.first.isEmpty()) return@LaunchedEffect
        visible = true
        delay(if (bad) 8000 else 1800)
        visible = false
    }
    AnimatedVisibility(visible, modifier, enter = fadeIn(), exit = fadeOut(tween(400))) {
        Text(flash.first, color = if (bad) Amb else Txt, fontSize = 12.sp, modifier = Modifier.glass(10).padding(horizontal = 10.dp, vertical = 5.dp))
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun RoundButton(label: String, onLongClick: (() -> Unit)? = null, onClick: () -> Unit) {
    Box(
        Modifier.size(44.dp).clip(CircleShape).background(Glass).border(1.dp, Line, CircleShape)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick),
        contentAlignment = Alignment.Center,
    ) { Text(label, color = Txt, fontSize = if (label.length > 1) 13.sp else 18.sp, fontWeight = FontWeight.SemiBold) }
}

// ---------------------------------------------------------------- bottom chips

/** The bottom row: the chips Randal picked (deskHPSDR's Toolbar menu, the phone's way; see Dsp.kt). */
@Composable
private fun ChipRow(st: Status, open: (Sheet) -> Unit, modifier: Modifier) {
    val ids by Radio.chips.collectAsState()
    // more chips than fit: the row scrolls sideways instead of squashing the last ones together
    Row(modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        // the CW chip only in CWU / CWL (M7 step 3, C1)
        // and SPOTS only while something can bring spots, or there are some
        val cluster by Spots.cluster.collectAsState()
        val rbn by Spots.rbn.collectAsState()
        val spots by Spots.list.collectAsState()
        val withSpots = cluster || rbn || spots.isNotEmpty()
        ids.filter { (it != "CW" || isCwMode(st.mode)) && (it != "SPOTS" || withSpots) }.forEach { ChipFor(it, st, open) }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun Chip(
    label: String, value: String, on: Boolean = false, modifier: Modifier = Modifier,
    onLongClick: (() -> Unit)? = null, off: String = "", onClick: () -> Unit,
) {
    // off: why it does nothing in this mode (ByMode): greyed, a tap says it
    if (off.isNotEmpty()) return Chip(label, "—", false, modifier.alpha(0.5f), onLongClick) { Tx.note.value = off to System.currentTimeMillis() }
    Column(
        modifier.height(46.dp).widthIn(min = 70.dp).glass(13)
            .then(if (on) Modifier.border(1.dp, Acc.copy(alpha = 0.55f), RoundedCornerShape(13.dp)) else Modifier)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick).padding(horizontal = 12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text(label, color = Dim, fontSize = 10.sp, letterSpacing = 0.4.sp)
        Text(value, color = if (on) Acc else Txt, fontSize = 15.sp, fontWeight = FontWeight.Medium)
    }
}

// ---------------------------------------------------------------- status and sheets

@Composable
private fun StatusCard(st: Status, onStart: () -> Unit, modifier: Modifier) {
    Column(
        modifier.widthIn(max = 420.dp).glass(18).padding(18.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val relink by Remote.relinking.collectAsState()
        val title = if (relink && st.phase == Phase.CONNECTING) "Link to the shack PC lost" else when (st.phase) {
            Phase.IDLE -> "Radio stopped"
            Phase.PREPARING -> "Getting ready"
            Phase.CONNECTING -> "Connecting"
            Phase.ERROR -> "Not connected"
            Phase.RUNNING, Phase.DEMO -> ""
        }
        Text(title, color = if (st.phase == Phase.ERROR) Red else if (relink) Amb else Txt, fontSize = 17.sp, fontWeight = FontWeight.Medium)
        if (st.message.isNotEmpty()) Text(st.message, color = Dim, fontSize = 12.sp)
        if (st.phase == Phase.ERROR || st.phase == Phase.IDLE) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                CardButton(if (st.phase == Phase.ERROR) "Try again" else "Start", Acc, onStart)
                CardButton("Demo band", Amb) { Radio.startDemo() }
            }
        }
    }
}

@Composable
private fun CardButton(text: String, color: Color, onClick: () -> Unit) {
    Text(
        text, color = color, fontSize = 14.sp, fontWeight = FontWeight.SemiBold,
        modifier = Modifier.clip(RoundedCornerShape(10.dp)).background(color.copy(alpha = 0.16f))
            .clickable(onClick = onClick).padding(horizontal = 18.dp, vertical = 8.dp),
    )
}

@Composable
private fun SheetHost(
    which: Sheet, st: Status, onStart: () -> Unit, onStop: () -> Unit, dismiss: () -> Unit, close: () -> Unit,
    open: (Sheet) -> Unit = {},
) {
    Box(Modifier.fillMaxSize().background(Color(0x66000000)).clickable(onClick = dismiss)) {
        Column(
            Modifier.align(Alignment.BottomCenter)
                .widthIn(max = if (which in WIDE_SHEETS) 660.dp else 560.dp).fillMaxWidth()
                .clip(RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp)).background(Color(0xF20C111E))
                .border(1.dp, Line, RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp))
                .clickable(enabled = false) {}.heightIn(max = 330.dp)
                .verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            when (which) {
                Sheet.BAND -> BandSheet(close)
                Sheet.MODE -> ModeSheet(st, close)
                Sheet.AF -> SliderSheet("AF (HL2+ speaker)", Radio.volumeDb.collectAsState().value, -40f..0f,
                    { "${((it + 40) / 40 * 100).roundToInt()}" }) { Radio.setVolume(it) }
                Sheet.LNA -> SliderSheet("LNA gain", Radio.lnaDb.collectAsState().value, -12f..48f,
                    { "%+.0f dB".format(it) }) { Radio.setLna(it.roundToInt().toDouble()) }
                Sheet.FILTER -> FilterSheet(st, close)
                Sheet.SDR -> SdrDeviceSheet(st) { open(Sheet.HL2SETUP) }
                Sheet.HL2SETUP -> Hl2SetupSheet(st, onStart, onStop)
                Sheet.DISCOVERY -> DiscoverySheet(st, onStart, onStop, close)
                Sheet.ABOUT -> AboutSheet { open(Sheet.LICENCES) }
                Sheet.LICENCES -> LicencesSheet { open(Sheet.ABOUT) }
                Sheet.REPORT -> ReportSheet(close)
                Sheet.DSP -> DspSheet(st)
                Sheet.RX -> RxSheet(st)
                Sheet.METER -> MeterSheet()
                Sheet.NOISE, Sheet.EQ, Sheet.TOOLBAR, Sheet.TXAUDIO, Sheet.TXVOX, Sheet.PS, Sheet.CW, Sheet.DRIVE, Sheet.APPS, Sheet.LOG, Sheet.LOGBOOK -> {}
                Sheet.DISPLAY -> DisplaySheet()
                Sheet.SCREEN -> ScreenSheet()
                Sheet.ANT -> AntSheet()
                Sheet.FREQ -> FreqSheet(close)
                Sheet.AGC -> AgcSheet(st, close)
                Sheet.TX -> TxSheet()
                Sheet.PA -> PaSheet()
                Sheet.CAT -> CatSheet()
                Sheet.TCI -> TciSheet()
                Sheet.MIDI -> MidiSheet()
                Sheet.OC -> OcSheet()
                Sheet.XVTR -> XvtrSheet(dismiss)
                Sheet.SPOTS -> SpotsSheet()
                Sheet.VFO, Sheet.MENU, Sheet.SPOTLIST, Sheet.LEVELS, Sheet.TXPANEL -> {}
            }
        }
    }
}

@Composable
private fun IpField(value: String, hint: String, modifier: Modifier, set: (String) -> Unit) {
    var text by remember(value) { mutableStateOf(value) }
    Box(
        modifier.height(40.dp).clip(RoundedCornerShape(10.dp)).background(Color(0xFF0F1624))
            .border(1.dp, Line, RoundedCornerShape(10.dp)).padding(horizontal = 12.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        if (text.isEmpty()) Text(hint, color = Dim.copy(alpha = 0.6f), fontSize = 13.sp)
        BasicTextField(
            value = text,
            onValueChange = { t -> text = t.filter { it.isDigit() || it == '.' }; set(text) },
            singleLine = true,
            textStyle = TextStyle(color = Txt, fontSize = 14.sp),
            cursorBrush = SolidColor(Acc),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

@Composable
internal fun SheetTitle(t: String) = Text(t, color = Txt, fontSize = 17.sp, fontWeight = FontWeight.Medium)

@Composable
internal fun GridButtons(items: List<String>, selected: String?, cols: Int, onClick: (Int) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(7.dp)) {
        items.chunked(cols).forEachIndexed { r, row ->
            Row(horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                row.forEachIndexed { c, label ->
                    val on = label == selected
                    Box(
                        Modifier.weight(1f).height(42.dp).clip(RoundedCornerShape(12.dp))
                            .background(if (on) Color(0x293FD0FF) else Color(0xFF0F1624))
                            .border(1.dp, if (on) Acc.copy(alpha = 0.5f) else Line, RoundedCornerShape(12.dp))
                            .clickable { onClick(r * cols + c) },
                        contentAlignment = Alignment.Center,
                    ) { Text(label, color = if (on) Acc else Txt, fontSize = 14.sp, fontWeight = FontWeight.Medium) }
                }
                repeat(cols - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

/** Band sheet (M4 pick E): deskHPSDR's bands, this band's stack, memories M0-M9. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun BandSheet(close: () -> Unit) {
    val st by Radio.status.collectAsState()
    var refresh by remember { mutableStateOf(0) }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        SheetTitle("Band")
        Text("tap the band again for its next stack entry", color = Dim, fontSize = 11.sp)
    }
    if (!Radio.running) {
        Text("Bands, band stacks and memories come from the radio: start it first.", color = Dim, fontSize = 12.sp)
        return
    }
    val bands = remember(refresh) { Radio.bands() }
    val sel = bands.firstOrNull { it.index == st.band }?.title
    GridButtons(bands.map { it.title }, sel, 7) { Radio.band(bands[it].index) }
    val (cur, stack) = remember(st.band, st.bandstack, st.freq_dummy(), refresh) { Radio.bandstackEntries(st.band) }
    if (stack.isNotEmpty()) {
        Label("${sel ?: ""} band stack")
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            stack.forEachIndexed { i, e ->
                val on = i == cur
                Column(
                    Modifier.weight(1f).height(44.dp).clip(RoundedCornerShape(12.dp))
                        .background(if (on) Color(0x293FD0FF) else Color(0xFF0F1624))
                        .border(1.dp, if (on) Acc.copy(alpha = 0.5f) else Line, RoundedCornerShape(12.dp))
                        .clickable { Radio.bandstack(i); refresh++ },
                    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
                ) {
                    FreqText(e.freq, 13)
                    Text(Modes.name(if (on && e.mode == st.mode) st.shown else e.mode), color = Dim, fontSize = 9.5.sp)
                }
            }
        }
    }
    Label("Memories · tap to recall, hold to store the current frequency")
    val mems = remember(refresh) { Radio.memories() }
    val haptic = LocalHapticFeedback.current
    Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        mems.forEachIndexed { i, (f, _) ->
            Column(
                Modifier.weight(1f).height(42.dp).clip(RoundedCornerShape(10.dp)).background(Color(0xFF0F1624))
                    .border(1.dp, Line, RoundedCornerShape(10.dp))
                    .combinedClickable(
                        onClick = { Radio.memory(false, i); close() },
                        onLongClick = {
                            haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                            Radio.memory(true, i); refresh++
                        },
                    ),
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
            ) {
                Text("M$i", color = Dim, fontSize = 9.sp)
                Text(if (f > 0) "%.3f".format(f / 1e6) else "—", color = Txt, fontSize = 11.sp)
            }
        }
    }
}

private fun Status.freq_dummy() = rows / 30   // re-read the stack about once a second

@Composable
private fun ModeSheet(st: Status, close: () -> Unit) {
    SheetTitle("Mode")
    GridButtons(Modes.picker.map { Modes.name(it) }, Modes.name(st.shown), 6) {
        Radio.setMode(Modes.picker[it])
        close()
    }
    RadeSettings()
}

@Composable
private fun SliderSheet(title: String, value: Double, range: ClosedFloatingPointRange<Float>, fmt: (Double) -> String,
                        set: (Double) -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        SheetTitle(title)
        Text(fmt(value), color = Acc, fontSize = 17.sp, fontWeight = FontWeight.Medium)
    }
    Slider(
        value = value.toFloat(), onValueChange = { set(it.toDouble()) }, valueRange = range,
        colors = SliderDefaults.colors(thumbColor = Acc, activeTrackColor = Acc),
    )
}

/** deskHPSDR's own filter table for the mode (filter.c): its presets, then Var1/Var2. */
@Composable
private fun FilterSheet(st: Status, close: () -> Unit) {
    SheetTitle("Filter · ${Modes.name(st.shown)}")
    if (!Radio.running) {
        Text("Start the radio first.", color = Dim, fontSize = 12.sp)
        return
    }
    val list = remember(st.mode) { Radio.filters(st.mode) }
    val shown = list.withIndex().filter { it.value.first.isNotBlank() }
    val label = { t: Triple<String, Int, Int> ->
        if (t.first.startsWith("Var")) "${t.first} ${widthLabel(t.third - t.second)}" else t.first
    }
    GridButtons(shown.map { label(it.value) }, list.getOrNull(st.filter)?.let(label), 4) {
        Radio.filterPreset(shown[it].index)
        close()
    }
    Text("Or drag the passband edges on the spectrum (that sets Var1).", color = Dim, fontSize = 11.sp)
}

/** AGC (deskHPSDR's AGC menu: the modes; gain and hang threshold come with the AGC line). */
@Composable
private fun AgcSheet(st: Status, close: () -> Unit) {
    SheetTitle("AGC")
    GridButtons(AGC_NAMES, AGC_NAMES.getOrNull(st.agc), 5) { Radio.agc(it); close() }
    AgcMore(st)
}

internal val AGC_NAMES = listOf("Off", "Long", "Slow", "Med", "Fast")

/** deskHPSDR's VFO number pad: type a frequency, finish with MHz or kHz. */
@Composable
private fun FreqSheet(close: () -> Unit) {
    var text by remember { mutableStateOf("") }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        SheetTitle("Frequency")
        Spacer(Modifier.weight(1f))
        Text(text.ifEmpty { "type, then MHz or kHz" }, color = if (text.isEmpty()) Dim else Txt,
            fontSize = if (text.isEmpty()) 13.sp else 26.sp, fontWeight = FontWeight.Medium)
    }
    fun enter(scale: Double) {
        val v = text.toDoubleOrNull() ?: return
        Radio.tune(v * scale, exact = true)
        close()
    }
    val keys = listOf("1", "2", "3", "MHz", "4", "5", "6", "kHz", "7", "8", "9", "⌫", ".", "0", "Clear", "Cancel")
    GridButtons(keys, null, 4) {
        when (val k = keys[it]) {
            "MHz" -> enter(1e6)
            "kHz" -> enter(1e3)
            "⌫" -> text = text.dropLast(1)
            "Clear" -> text = ""
            "Cancel" -> close()
            "." -> if (!text.contains('.')) text += "."
            else -> if (text.length < 12) text += k
        }
    }
}

@Composable
internal fun Label(t: String) = Text(t, color = Dim, fontSize = 11.sp)

/** One button of the main menu: opens [sheet], or isn't built yet ([later] = the milestone that brings it). */
private class MenuItem(val label: String, val sheet: Sheet? = null, val later: String? = null)

/**
 * deskHPSDR's main menu (src/new_menu.c), same columns and order so a
 * deskHPSDR user finds things: radio, VFO, RX, TX, RX+TX, control.
 * Diversity is left out (it needs RX2); P2 ADC/DDC and Saturn never show on an HL2.
 */
private val MENU_COLUMNS = listOf(
    listOf(MenuItem("SDR Device", Sheet.SDR), MenuItem("Screen", Sheet.SCREEN), MenuItem("Display", Sheet.DISPLAY),
        MenuItem("Meter", Sheet.METER), MenuItem("XVTR", Sheet.XVTR), MenuItem("Discovery", Sheet.DISCOVERY)),
    listOf(MenuItem("VFO", Sheet.VFO), MenuItem("Band", Sheet.BAND), MenuItem("BandStack", Sheet.BAND),
        MenuItem("Mode", Sheet.MODE), MenuItem("Memory", Sheet.BAND)),
    listOf(MenuItem("RX", Sheet.RX), MenuItem("RX Filter", Sheet.FILTER), MenuItem("Noise", Sheet.NOISE),
        MenuItem("AGC", Sheet.AGC), MenuItem("Digital drive", Sheet.DRIVE)),
    listOf(MenuItem("TX", Sheet.TX), MenuItem("PA", Sheet.PA), MenuItem("TX audio", Sheet.TXAUDIO), MenuItem("VOX", Sheet.TXVOX),
        MenuItem("PureSignal", Sheet.PS), MenuItem("CW", Sheet.CW)),
    listOf(MenuItem("DSP", Sheet.DSP), MenuItem("WDSP EQ", Sheet.EQ), MenuItem("Ant", Sheet.ANT),
        MenuItem("OC Output", Sheet.OC), MenuItem("Spots", Sheet.SPOTS)),
    listOf(MenuItem("Toolbar", Sheet.TOOLBAR), MenuItem("CAT", Sheet.CAT), MenuItem("TCI", Sheet.TCI), MenuItem("MIDI", Sheet.MIDI)),
)

/** The ☰ button: deskHPSDR's main menu grid. A menu opened from here comes back here when closed. */
@Composable
private fun MainMenu(st: Status, onStart: () -> Unit, close: () -> Unit, open: (Sheet) -> Unit) {
    val ctx = LocalContext.current
    var note by remember { mutableStateOf("") }
    Box(Modifier.fillMaxSize().background(Color(0x66000000)).clickable(onClick = close)) {
        BoxWithConstraints(Modifier.align(Alignment.Center).padding(6.dp)) {
            val narrow = maxWidth < 600.dp
            Column(
                Modifier.widthIn(max = 820.dp).fillMaxWidth().glass(18).background(Color(0xF20C111E))
                    .clickable(enabled = false) {}.verticalScroll(rememberScrollState()).padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween) {
                    SheetTitle("DroidHPSDR - Menu")
                    Text(
                        when (st.phase) {
                            Phase.RUNNING -> "${st.network} · ${st.sampleRate / 1000} kHz · lost ${st.lostPackets} · ADC overloads ${st.adcOverloads}"
                            Phase.DEMO -> "demo band, no radio"
                            else -> "${st.phase.name.lowercase()}${if (st.message.isNotEmpty()) ": ${st.message}" else ""}"
                        },
                        color = Dim, fontSize = 11.sp,
                    )
                }
                // first row: Close menu / Restart Protocol / Minimize (deskHPSDR's Iconify; Randal: "Minimize" says what it does) / Exit
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    MenuButton("Close menu", Modifier.weight(1f), onClick = close)
                    if (st.phase == Phase.RUNNING && Remote.selected.value && !Radio.playback.value) {
                        Spacer(Modifier.weight(1f))   // Remote: no protocol here to restart (Discovery disconnects)
                    } else if (st.phase == Phase.RUNNING && !Radio.playback.value) {
                        MenuButton("Restart Protocol P1", Modifier.weight(1f)) { RadioService.restart(ctx); close() }
                    } else {
                        MenuButton("Start radio", Modifier.weight(1f)) { onStart(); close() }
                    }
                    // the radio keeps running in the background (foreground service)
                    MenuButton("Minimize", Modifier.weight(1f)) { (ctx as? Activity)?.moveTaskToBack(true); close() }
                    // the radio stops and the app goes, as the notification's Stop does; that one can be swiped away (Randal, 2026-12-26)
                    MenuButton("Exit", Modifier.weight(1f), color = Red) {
                        if (Radio.status.value.phase == Phase.DEMO || Radio.playback.value) Radio.stopDemo()
                        RadioService.stop(ctx); close(); (ctx as? Activity)?.finishAndRemoveTask()
                    }
                    // the Apps box (picture A1, Randal 2026-12-06)
                    MenuButton("Apps", Modifier.weight(1f), color = Acc) { open(Sheet.APPS) }
                }
                Box(Modifier.fillMaxWidth().height(1.dp).background(Line))
                val press: (MenuItem) -> Unit = { item ->
                    if (item.sheet != null) open(item.sheet)
                    else note = "${item.label} isn't built yet: it comes with ${item.later}"
                }
                val blocks = if (narrow) MENU_COLUMNS.chunked(3) else listOf(MENU_COLUMNS)
                blocks.forEach { cols ->
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        cols.forEach { col ->
                            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                col.forEach { item ->
                                    MenuButton(item.label, Modifier.fillMaxWidth(), later = item.later) { press(item) }
                                }
                            }
                        }
                    }
                }
                Box(Modifier.fillMaxWidth().height(1.dp).background(Line))
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(note, color = Amb, fontSize = 11.sp, modifier = Modifier.weight(1f))
                    // About, and next to it the bug report / feature request (Randal, 2026-12-19: picture RP2)
                    Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        MenuButton("About", Modifier.weight(1f)) { open(Sheet.ABOUT) }
                        MenuButton("Report bug / idea", Modifier.weight(1.4f), color = Amb) { open(Sheet.REPORT) }
                    }
                    Spacer(Modifier.weight(1f))
                }
            }
        }
    }
}

@Composable
private fun MenuButton(label: String, modifier: Modifier, later: String? = null, color: Color? = null, onClick: () -> Unit) {
    Row(
        modifier.height(32.dp).clip(RoundedCornerShape(10.dp))
            .background(color?.copy(alpha = 0.08f)?.compositeOver(Color(0xFF0F1624)) ?: Color(0xFF0F1624))
            .border(1.dp, color?.copy(alpha = 0.55f) ?: Line, RoundedCornerShape(10.dp)).clickable(onClick = onClick),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = color ?: if (later == null) Txt else Dim.copy(alpha = 0.7f), fontSize = 13.sp,
            fontWeight = FontWeight.Medium, maxLines = 1)
        if (later != null) Text(later, color = Dim.copy(alpha = 0.5f), fontSize = 9.sp)
    }
}

private val WIDE_SHEETS = setOf(Sheet.DISCOVERY, Sheet.DISPLAY, Sheet.SCREEN, Sheet.SDR, Sheet.HL2SETUP, Sheet.ANT, Sheet.TX, Sheet.PA, Sheet.CAT, Sheet.TCI, Sheet.MIDI, Sheet.OC, Sheet.XVTR, Sheet.SPOTS, Sheet.REPORT, Sheet.LICENCES)

/** deskHPSDR's Discovery: where the radio is, start/stop, and the demo band. */
@Composable
private fun DiscoverySheet(st: Status, onStart: () -> Unit, onStop: () -> Unit, close: () -> Unit) {
    val ctx = LocalContext.current
    SheetTitle("Discovery")
    DirectRemoteSwitch(st, onStop)
    val remote by Remote.selected.collectAsState()
    if (remote) { RemotePage(st, onStart, onStop); return }
    val wired by Radio.wiredIp.collectAsState()
    val wifi by Radio.wifiIp.collectAsState()
    Label("Radio address: on the USB Ethernet link / on WiFi")
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        IpField(wired, "169.254.19.221", Modifier.weight(1f)) { Radio.setWiredIp(it) }
        IpField(wifi, "radio's IP on your WiFi", Modifier.weight(1f)) { Radio.setWifiIp(it) }
    }
    GridButtons(
        listOf(if (st.phase == Phase.RUNNING && !Radio.playback.value) "Stop radio" else "Start radio",
            if (st.phase == Phase.DEMO || Radio.playback.value) "Stop demo" else "Demo band"), null, 2,
    ) {
        when (it) {
            0 -> { if (st.phase == Phase.RUNNING && !Radio.playback.value) onStop() else onStart(); close() }
            else -> { if (st.phase == Phase.DEMO || Radio.playback.value) Radio.stopDemo() else Radio.startDemo(); close() }
        }
    }
    val pm = ctx.getSystemService(PowerManager::class.java)
    if (!pm.isIgnoringBatteryOptimizations(ctx.packageName)) {
        GridButtons(listOf("Let it run in the background (battery setting)"), null, 1) {
            ctx.startActivity(
                Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${ctx.packageName}")),
            )
        }
    }
}

/** Whose work is inside and under what terms: the texts in assets/licenses. */
@Composable
private fun LicencesSheet(back: () -> Unit) {
    val ctx = LocalContext.current
    val texts = listOf("Whose work" to "NOTICES", "GPL 3" to "GPL-3", "GPL 2" to "GPL-2", "LGPL 2.1" to "LGPL-2.1", "Apache 2.0" to "Apache-2.0",
        "MPL 2.0" to "MPL-2.0", "MIT and BSD" to "MIT-BSD")
    var shown by remember { mutableStateOf(texts[0]) }
    val text = remember(shown) { runCatching { ctx.assets.open("licenses/${shown.second}.txt").use { it.readBytes().decodeToString() } }.getOrDefault("?") }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        SheetTitle("Licences")
        SmallButton("Back") { back() }
    }
    GridButtons(texts.map { it.first }, shown.first, 4) { shown = texts[it] }
    Text(text, color = Dim, fontSize = 11.sp)
}

/** deskHPSDR's About. */
@Composable
private fun AboutSheet(licences: () -> Unit) {
    val ctx = LocalContext.current
    val version = remember { runCatching { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName }.getOrNull() ?: "?" }
    SheetTitle("About DroidHPSDR")
    Text("Version $version", color = Txt, fontSize = 13.sp)
    Text(
        "An Android front end for the Hermes Lite 2, built on deskHPSDR by Heiko Amft DL1BZ, " +
            "which is built on piHPSDR by John Melton G0ORX/N6LYT and Christoph van Wüllen DL1YCF. " +
            "DSP: WDSP by Warren Pratt NR0V. GPLv3.",
        color = Dim, fontSize = 12.sp,
    )
    Text(
        "Free software under the GNU General Public License, version 3 or later, without any warranty. The source code:",
        color = Dim, fontSize = 12.sp,
    )
    Text("github.com/randal007/droidHPSDR", color = Acc, fontSize = 12.sp,
        modifier = Modifier.clickable { runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(Report.REPO))) } })
    SmallButton("Licences") { licences() }
    Text(
        "Libraries: FFTW by Matteo Frigo and Steven G. Johnson (MIT), GPL 2 or later; RNNoise by Jean-Marc Valin (NR3), BSD 3-Clause; libspecbleach by " +
            "Luciano Dato (NR4), LGPL 2.1; both as changed by Heiko Amft DL1BZ. libwebsockets by Andy Green, MIT; Opus by Xiph.Org, BSD 3-Clause; Eigen, MPL 2.0; " +
            "CRC++ by Daniel Bahr, BSD 3-Clause; Jetpack Compose, AndroidX and Kotlin by Google and JetBrains, Apache License 2.0; Google's code scanner, ML Kit Terms of Service.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text("The band plan: OpenX6100's by Randal Warren VE7NHW, LGPL 2.1, after the IARU's.", color = Dim, fontSize = 10.5.sp)
    Text(
        "The apps' map: the Earth by day and by night from NASA's Earth Observatory (Blue Marble, Black Marble); relief, land " +
            "and borders from Natural Earth (public domain); countries from AD1C's cty.dat (country-files.com, MIT); map code " +
            "from OpenX6100. Who hears you: PSK Reporter (pskreporter.info); for WSPR, WSPRnet (wsprnet.org) through wspr.live.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "FT8, FT4: the decoders of WSJT-X by Joe Taylor K1JT, Steven Franke K9AN, Bill Somerville G4WJS, Uwe Risse DG2YCB and the WSJT team, in C: FT8 by " +
            "Steffen Lav OZ1LAV (qmx-panadapter), FT4 ours. GPLv3. Messages: ft8_lib by Kārlis Goba YL3JG, MIT; kiss_fft by Mark Borgerding, BSD. FT2: a mode by Martino Merola IU8LMC.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "JS8: its core, the modem and the messages, is the JS8Call-improved team's, from their Android port (JS8Android, by punk-kaos). The team: Chris Olson AC9KH, " +
            "Allan Bazinet W6BAZ, Wyatt KJ4CTD, Joe Counsil K0OG, Andreas DJ3EI, Rob K4RWR and Jordan Sherer KN4CRD, who made JS8 and JS8Call, " +
            "itself from WSJT-X by Joe Taylor K1JT and the WSJT team. The app around the core from OpenX6100 by Randal Warren VE7NHW. GPLv3.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "WSPR: the coder and decoder from OpenX6100 by Kris SP2KMO, with parts of WSJT-X's wsprd by Steven Franke K9AN and Joe Taylor K1JT, and Andy Talbot G4JNT's description of WSPR. GPLv3.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "Channels and the recorder: after OpenX6100's, by Hany El Imam and Oleg Belousov R1CBU.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "RADE, the digital voice: by David Rowe VK5DGR and Jean-Marc Valin; the C version (rade_c) and the callsign with it from FreeDV by Peter B Marks and Mooneer Salem, BSD 2-Clause; Opus, BSD 3-Clause.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "PSK31, RTTY and Olivia: the coders and the contact handling from OpenX6100 by Kris SP2KMO; Olivia is by Pawel Jalocha SP9VRC, PSK31 by Peter Martinez G3PLX. GPLv3 and LGPL 2.1.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "Hell: after Murray Greenman ZL1BPU's descriptions of the Hellschreiber modes, by him, Nino Porcino IZ8BLY and Con Wassilieff ZL2AFP; the fonts and the RSID from fldigi by Dave Freese W1HKJ, GPLv3; the frequencies from the Feld Hell Club; Rudolf Hell invented it in 1929.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "Winlink: the mail is Pat by Martin Hebnes Pedersen LA5NTA, MIT, its VARA part by Jeremy Bush, MIT, from N8JJA's copy; the modem is VerityRF (verityrf.com), GPLv3.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "The mode finder is ours; RSID's list of modes is from fldigi by Dave Freese W1HKJ, Stelios Bounanos M0GLD and John Douyere VK2ETA, GPLv3; RSID is by Patrick Lindecker F6CTE.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "JTTY: the coder, the receiver and the contest rules from OpenX6100 by Kris SP2KMO, GPLv3, after the WSJT-X team's description of their mode.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "SSTV: the decoder, the noise cleaners and the pictures' words from OpenX6100 by Hany El Imam, LGPL 2.1; how it finds the lines after QSSTV by Johan Maes ON4QZ.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "WeFax: the network that cleans the charts and the stations' list from OpenX6100 by Hany El Imam, LGPL 2.1; the schedules after weatherfax.com and NOAA.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "NAVTEX: what a message, a position and mended figures look like after OpenX6100 by Hany El Imam, LGPL 2.1; the stations and their times from Alan Gale G4TMV's World NAVTEX and NBDP databases (ndblist.info).",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "CW reader: two neural networks by others, DeepCW by e04, MIT, and Modern CW Decoder by SP9EPS, Apache License 2.0.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "DSC: what a call says and the names of ships and coast stations from OpenX6100 by Hany El Imam, LGPL 2.1 and GPLv3. The names: FCC, NOAA, Wikidata, SDRangel's list by " +
            "Jon Beniston M7RCE; Fintraffic / digitraffic.fi, CC BY 4.0; historical AIS data taken from the Danish AIS system under the Danish Emergency Management Agency. " +
            "Where the coast stations are: GeoNames, CC BY 4.0.",
        color = Dim, fontSize = 10.5.sp,
    )
    Text(
        "2D background pictures: NASA (ISS crews, STS-39, SDO, JPL-Caltech/DSN, Apollo 8 / Bill Anders); " +
            "Cosmic Cliffs: NASA, ESA, CSA, STScI (CC BY 4.0, resized). NASA does not endorse this app.",
        color = Dim, fontSize = 10.5.sp,
    )
}
