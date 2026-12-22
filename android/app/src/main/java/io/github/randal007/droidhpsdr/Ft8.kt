// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.material3.Text
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlin.math.abs

/**
 * FT8 (docs/APPS-PLAN.md), picture G1 (Randal, 2026-12-20): WSJT-X's layout, all decodes left, your frequency
 * right, the shared audio waterfall above; and with the world map (Ft8Map.kt): G2 Map, G7 Split. Transmit: Ft8Tx.kt, the
 * log: Ft8Log.kt. The decoder and the transmitter run in the native core (apps/ft8): on the phone in Direct, on the server in Remote (link 9).
 * While FT8 is open the radio is in USB-D (DIGU, deskHPSDR's 0-3000 Hz filter): deskHPSDR itself keeps NR, SNB and
 * ANF out of the digital modes, and the noise blanker is switched off here. Closing FT8 puts back the frequency,
 * mode, filter and noise blanker it found. That's done on the radio that's running: again when the radio starts, and
 * on the new engine when Remote connects or goes (code review), each time only once the radio's own status has come
 * (Radio.liveStatus); what was found on one engine is only ever put back on that one.
 * Everything here runs on the main thread.
 */
object Ft8 {
    data class Msg(val slot: Int, val snr: Int, val dt: Float, val hz: Int, val text: String, val ap: Boolean, val sent: Boolean = false)

    /** The FT8 frequencies, WSJT-X's (band in metres, Hz). */
    val FREQS = listOf(160 to 1_840_000L, 80 to 3_573_000L, 60 to 5_357_000L, 40 to 7_074_000L, 30 to 10_136_000L,
        20 to 14_074_000L, 17 to 18_100_000L, 15 to 21_074_000L, 12 to 24_915_000L, 10 to 28_074_000L,
        6 to 50_313_000L, 2 to 144_174_000L)

    val msgs = mutableStateListOf<Msg>()           // oldest first, at most KEEP
    private const val KEEP = 600
    val sent = mutableStateListOf<Msg>()           // what went out
    private val seen = HashSet<String>()           // slot|text: a decode seen again (Remote reconnects) isn't added
    val status = MutableStateFlow("0,0,0,0,-200,0")
    private val bands = BandLog()
    val rxHz = MutableStateFlow(1500)
    val awf = AudioWaterfallState()
    /** List (G1), Map (G2) or Split (G7). */
    enum class View(val label: String) { LIST("List"), MAP("Map"), SPLIT("Split") }
    val view = MutableStateFlow(View.LIST)
    @Volatile var isOpen = false
        private set
    private var prefs: SharedPreferences? = null
    private class Saved(val freq: Long, val mode: Int, val filter: Int, val lo: Int, val hi: Int, val nb: Double)
    private var saved: Saved? = null               // what FT8 found, to put back
    private var savedOn = ""                       // on which engine: "direct" or "remote"
    private var lastFreq = 0L
    private var setUp = false                      // the running radio is set for FT8
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private fun engineKey() = if (engine === Native) "direct" else "remote"
    /** The radio is running and its own status has come (Radio.liveStatus): only then are its values real. */
    private fun live() = Radio.running && Radio.liveStatus >= 10

    fun init(ctx: Context) {
        prefs = ctx.getSharedPreferences("ft8", Context.MODE_PRIVATE)
        Ft8Heard.init(ctx)
        Ft8Log.init(ctx)
        Ft8Tx.init(ctx)
        rxHz.value = prefs?.getInt("rxHz", 1500) ?: 1500
        view.value = View.entries.firstOrNull { it.name == prefs?.getString("view", null) } ?: View.LIST
    }

    fun setView(v: View) {
        view.value = v
        prefs?.edit()?.putString("view", v.name)?.apply()
    }

    /** The FT8 frequency of the band f is on (the nearest one), or null if none is near. */
    fun bandFreq(f: Long): Pair<Int, Long>? = FREQS.minByOrNull { abs(f - it.second) }?.takeIf { abs(f - it.second) < 1_500_000 }

    /** The band the radio is on now, metres; 0 = not near an FT8 frequency. */
    fun bandNow() = bandFreq(Radio.freq.value)?.first ?: 0

    fun open() {
        if (isOpen) return
        isOpen = true
        setUp = false
        start()
        setUpRadio()
    }

    /** USB-D, 0..3000 Hz, no noise blanker, an FT8 frequency; what was there kept for close(), once (a restore still
     *  waiting from the last close is kept: that's the user's own). Only on a live radio: poll() and radioLive() call
     *  it again. */
    private fun setUpRadio() {
        if (setUp || !live()) return
        setUp = true
        val st = Radio.status.value
        if (saved == null || savedOn != engineKey()) {
            saved = Saved(Radio.freq.value, st.mode, st.filter, st.filterLow, st.filterHigh, Radio.dsp.value[Dsp.NB])
            savedOn = engineKey()
        }
        if (st.mode != Modes.DIGU) Radio.setMode(Modes.DIGU)
        Radio.filterPreset(2)                       // DIGU "3.0k": 0..3000 Hz
        if (Radio.dsp.value[Dsp.NB] != 0.0) Radio.setDsp(Dsp.NB, 0.0)
        val f = Radio.freq.value
        if (FREQS.none { abs(f - it.second) < 3000 }) bandFreq(f)?.let { Radio.tune(it.second.toDouble(), exact = true) }
    }

    /** Puts back what was found, on the engine it was found on, when its radio is live; else it waits for that
     *  (radioLive): a stopped radio's settings aren't all the phone's to write (code review 3). */
    fun close() {
        if (!isOpen) return
        isOpen = false
        setUp = false
        engine.ft8On(false)                         // also ends what's being sent (ft8_app.c)
        Ft8Tx.closed()
        Ft8Heard.sync(false, 0, "")
        restoreIfLive()
    }

    private fun restoreIfLive() {
        val s = saved ?: return
        if (isOpen || savedOn != engineKey() || !live()) return
        saved = null
        if (Radio.status.value.mode != s.mode) Radio.setMode(s.mode)
        // 0..9 presets, 10 Var1, 11 Var2 (setFilter would write Var1: code review 2); even in DIGU (code review)
        if (s.filter in 0..11) Radio.filterPreset(s.filter) else Radio.setFilter(s.lo, s.hi)
        Radio.tune(s.freq.toDouble(), exact = true)
        if (s.nb != 0.0) Radio.setDsp(Dsp.NB, s.nb)
    }

    /** The radio's own status has come (Radio's poll, any thread): set it up, or put back what waits. */
    fun radioLive() {
        main.post { if (isOpen) setUpRadio() else restoreIfLive() }
    }

    private fun start() {
        settings()
        Ft8Tx.send()
        engine.ft8On(true)
    }

    /** The decoder's settings: Deep, 200..3000 Hz, your RX frequency and your call (a priori). */
    fun settings() = engine.ft8Settings(3, 200, 3000, rxHz.value, Spots.call.value, "", "")

    fun setRx(hz: Int) {
        rxHz.value = hz.coerceIn(200, 2950)
        prefs?.edit()?.putInt("rxHz", rxHz.value)?.apply()
        if (isOpen) settings()
    }

    /** Remote connected or gone (Remote.kt, from any thread): the engine left stops decoding, the new one starts from
     *  nothing and gets the FT8 setup itself; what was found on the old one isn't put on the new one (code review). */
    fun engineChanged() {
        if (engine !== Native) Native.ft8On(false)   // into Remote: the phone's own decoder stops (the server's stops when the phone goes)
        main.post {
            awf.clear()
            Ft8Tx.closed()
            setUp = false        // what to put back stays, for the engine it came from (savedOn)
            if (isOpen) { start(); setUpRadio() }
        }
    }

    /** Takes what the engine has: new decodes, the status line, waterfall rows (called 5 times a second while open). */
    fun poll() {
        if (!Radio.running) setUp = false   // stopped: set it up again when it's live
        if (isOpen) setUpRadio()
        val band = bandNow()
        val now = System.currentTimeMillis()
        if (live() && abs(Radio.freq.value - lastFreq) > 1000) { if (lastFreq != 0L) Ft8Tx.moved(); lastFreq = Radio.freq.value }
        if (live()) bands.note(band, now)
        val t = engine.ft8Take()
        if (t.isNotEmpty()) {
            for (line in t.split('\n')) {
                val f = line.split('\t')
                if (f.size < 7) continue
                val m = Msg(f[1].toIntOrNull() ?: continue, f[2].toIntOrNull() ?: 0, f[3].toFloatOrNull() ?: 0f,
                    f[4].toFloatOrNull()?.toInt() ?: 0, f[5], (f[6].toIntOrNull() ?: 0) > 0)
                if (f[6] == "-2") {                 // a QSO to log (ft8_app.h FT8_NOTE_QSO)
                    Adif.fromCore(f[5], Spots.call.value, Station.grid.value)?.let { if (Ft8Log.add(it)) { Ft8Tx.say("Logged: ${it.call}"); Ft8Stations.version.intValue++ } }
                    continue
                }
                if (f[6] == "-1") {                 // sent; one that was changed as it began takes the place of the first
                    sent.removeAll { it.slot == m.slot }
                    sent.add(m.copy(sent = true))
                    if (sent.size > 100) sent.removeAt(0)
                    continue
                }
                if (!seen.add("${m.slot}|${m.text}")) continue
                val on = bands.of(m.slot, now) ?: band
                if (on == band) msgs.add(m)         // the list is this band's: not a slot that ended after a band change
                Ft8Stations.add(m, on, Spots.call.value)
            }
            while (msgs.size > KEEP) { val o = msgs.removeAt(0); seen.remove("${o.slot}|${o.text}") }
        }
        status.value = engine.ft8Status()
        Ft8Tx.poll()
        Ft8Heard.sync(isOpen, band, Spots.call.value)
        val rows = engine.awfTake()
        if (rows.isNotEmpty()) awf.push(rows)
    }

    fun clearList() { msgs.clear(); sent.clear(); seen.clear(); Ft8Stations.clear() }

    /** What a message is to you: CQ, addressed to you, or someone else's. */
    enum class Kind { CQ, ME, OTHER }
    fun kind(text: String, me: String): Kind {
        val w = text.split(' ')
        // <VE7NHW>: your call as a station with a long one sends it
        if (me.isNotEmpty() && w.firstOrNull()?.let(Ft8Text::bare) == me) return Kind.ME
        if (w.firstOrNull() == "CQ") return Kind.CQ
        return Kind.OTHER
    }
}

private val CqC = Color(0xFF6DF0A0)
private val CqBg = Color(0x1C3EE07A)
private val MeC = Color(0xFFFF9B9B)
private val MeBg = Color(0x38FF4D4D)

internal fun hms(slot: Int) = "%02d:%02d:%02d".format(slot / 10000, slot / 100 % 100, slot % 100)

/** The FT8 screen, full size over the radio screen (picture G1). */
@Composable
internal fun Ft8Screen(close: () -> Unit) {
    DisposableEffect(Unit) {
        Ft8.open()
        onDispose { Ft8.close() }
    }
    BackHandler(onBack = close)
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            Ft8.poll()
            now = System.currentTimeMillis()
            delay(200)
        }
    }
    val me by Spots.call.collectAsState()
    val rx by Ft8.rxHz.collectAsState()
    val st by Ft8.status.collectAsState()
    val freq by Radio.freq.collectAsState()
    val running = Radio.status.collectAsState().value.phase.let { it == Phase.RUNNING }
    val view by Ft8.view.collectAsState()
    val txo by Ft8Tx.opts.collectAsState()
    var txBox by remember { mutableStateOf(false) }
    var log by remember { mutableStateOf(false) }
    var bands by remember { mutableStateOf(false) }
    // a layer under the screen takes the touches nothing on it wants, so the radio screen below doesn't tune
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) {
            awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
        })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            TopBar(freq, st, now, running, close) { bands = true }
            if (view == Ft8.View.LIST) AudioWaterfall(Ft8.awf, Modifier.fillMaxWidth().height(60.dp), rxHz = rx, txHz = txo.hz,
                onHold = { Ft8Tx.set(txo.copy(hz = it - 25)) }, onTap = { Ft8.setRx(it - 25); if (!txo.hold) Ft8Tx.set(txo.copy(hz = it - 25)) })
            // one map for Map and Split: its pictures stay loaded from one to the other
            else Ft8Map(if (view == Ft8.View.MAP) Modifier.weight(1f).fillMaxWidth() else Modifier.fillMaxWidth().height(124.dp), full = view == Ft8.View.MAP, freq)
            if (view != Ft8.View.MAP) Row(Modifier.weight(1f).fillMaxWidth()) {
                BandActivity(Modifier.weight(1.5f).fillMaxHeight().background(Color(0xFF070B14)), me)
                Box(Modifier.width(1.dp).fillMaxHeight().background(Color(0x12FFFFFF)))
                YourFrequency(Modifier.weight(1f).fillMaxHeight().background(Color(0xFF080D17)), me, rx, view)
            }
            Ft8Strip(now) { txBox = true }
            BottomRow(view, { log = true }) { bands = true }
        }
        if (bands) BandPicker(freq) { bands = false }
        if (txBox) Ft8TxBox { txBox = false }
        if (log) LogBox { log = false }
        Ft8Ask()
    }
}

@Composable
private fun TopBar(freq: Long, st: String, now: Long, running: Boolean, close: () -> Unit, band: () -> Unit) {
    val s = st.split(',')
    val count = s.getOrNull(2)?.toIntOrNull() ?: 0
    val ms = s.getOrNull(3)?.toIntOrNull() ?: 0
    val slots = s.getOrNull(1)?.toIntOrNull() ?: 0
    val muted = s.getOrNull(5) == "1"
    val into = (now / 1000.0) % 15.0
    // everyone's DT in the last slots: over 0.7 s in the middle, it's this clock, not theirs
    val off = remember(slots) { Ft8.msgs.takeLast(40).map { it.dt }.sorted().takeIf { it.size >= 8 }?.let { it[it.size / 2] }?.takeIf { abs(it) > 0.7f } }
    val utc = java.time.Instant.ofEpochMilli(now).atZone(java.time.ZoneOffset.UTC)
    Row(
        Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
        Box(Modifier.size(28.dp).clip(RoundedCornerShape(8.dp)).background(Brush.linearGradient(listOf(Color(0xFF1FA2FF), Color(0xFF1152C4)))),
            contentAlignment = Alignment.Center) { Text("FT8", color = Color.White, fontSize = 9.sp, fontWeight = FontWeight.Bold) }
        Text("FT8", color = Txt, fontSize = 15.5.sp, fontWeight = FontWeight.SemiBold)
        val b = Ft8.bandFreq(freq)
        Tag("${b?.first?.let { "$it m · " } ?: ""}${"%.3f".format(freq / 1e6)}", Acc, Modifier.clickable(onClick = band))
        val mode = Radio.status.collectAsState().value.mode
        Tag(if (mode == Modes.DIGU) "USB-D" else Modes.name(mode), if (mode == Modes.DIGU) Txt else Amb)
        if (mode == Modes.DIGU) Text("NR off", color = Dim, fontSize = 10.5.sp)
        Spacer(Modifier.weight(1f))
        when {
            !running -> Text("the radio isn't running", color = Amb, fontSize = 11.5.sp)
            muted -> Text("AF all the way down: nothing to decode", color = Amb, fontSize = 11.5.sp)
            off != null -> Text("%s clock is about %.1f s off: signals look %s".format(if (engine === Native) "your" else "the server's", abs(off), if (off > 0) "late" else "early"), color = Amb, fontSize = 11.5.sp)
            slots == 0 -> Text("first decode after the next whole slot", color = Dim, fontSize = 11.5.sp)
            else -> Text("decoded $count · %.1f s".format(ms / 1000.0), color = Dim, fontSize = 11.5.sp)
        }
        Box(Modifier.width(90.dp).height(7.dp).clip(RoundedCornerShape(4.dp)).background(Color(0x1AFFFFFF))) {
            Box(Modifier.fillMaxHeight().fillMaxWidth((into / 15.0).toFloat()).background(Acc))
        }
        Text("%02d:%02d:%02d".format(utc.hour, utc.minute, utc.second), color = Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium)
    }
}

@Composable
private fun Tag(t: String, c: Color, modifier: Modifier = Modifier) {
    Text(t, color = c, fontSize = 12.sp, fontWeight = FontWeight.SemiBold,
        modifier = modifier.clip(RoundedCornerShape(6.dp)).background(c.copy(alpha = 0.14f)).padding(horizontal = 9.dp, vertical = 3.dp))
}

/** One decode: dB, DT, Hz (optional), the message coloured by what it is to you. */
@Composable
private fun MsgRow(m: Ft8.Msg, me: String, cols: Boolean, picked: Boolean = false, worked: Boolean = false) {
    val k = Ft8.kind(m.text, me)
    val (c, bg) = if (m.sent) SentC to Color(0x24FFB341) else when (k) { Ft8.Kind.CQ -> if (worked) Dim to Color(0x0DFFFFFF) else CqC to CqBg; Ft8.Kind.ME -> MeC to MeBg; else -> Txt to Color.Transparent }
    Row(
        Modifier.fillMaxWidth().height(25.dp).clip(RoundedCornerShape(7.dp)).background(if (picked) Acc.copy(alpha = 0.25f) else bg)
            .clickable(enabled = !m.sent) { Ft8Tx.tap(m) }.padding(horizontal = 9.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        Text(if (m.sent) "TX" else if (m.snr > 0) "+${m.snr}" else "${m.snr}".replace('-', '−'), color = Dim, fontSize = 12.sp,
            textAlign = TextAlign.End, modifier = Modifier.width(26.dp))
        if (cols) {
            Text("%.1f".format(m.dt), color = Dim, fontSize = 11.5.sp, textAlign = TextAlign.End, modifier = Modifier.width(26.dp))
            Text("${m.hz}", color = Dim, fontSize = 11.5.sp, textAlign = TextAlign.End, modifier = Modifier.width(36.dp))
        }
        Text(neat(m.text), color = c, fontSize = 13.5.sp, fontWeight = FontWeight.Medium, maxLines = 1,
            modifier = Modifier.weight(1f))
        if (worked) Text("worked", color = Dim, fontSize = 9.5.sp)
        if (m.ap) Text("a", color = Dim, fontSize = 10.sp)
    }
}

@Composable
private fun SlotLine(slot: Int, n: Int) {
    Row(Modifier.fillMaxWidth().height(18.dp).padding(horizontal = 9.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.weight(1f).height(1.dp).background(Color(0x14FFFFFF)))
        Text("${hms(slot)} · $n", color = Color(0xFF5D6880), fontSize = 10.sp, letterSpacing = 0.6.sp)
        Box(Modifier.weight(1f).height(1.dp).background(Color(0x14FFFFFF)))
    }
}

/** A list that stays at its top when new rows come in there, unless you've scrolled down (LazyColumn keeps the row it showed). */
@Composable
private fun atTop(content: Any): LazyListState {
    val s = rememberLazyListState()
    remember(content) { Snapshot.withoutReadObservation { if (s.firstVisibleItemIndex == 0 && !s.isScrollInProgress) s.requestScrollToItem(0) } }
    return s
}

/** All decodes, the newest slot on top. */
@Composable
private fun BandActivity(modifier: Modifier, me: String) {
    val pick by Ft8Tx.picked.collectAsState()
    val band = Ft8.bandFreq(Radio.freq.collectAsState().value)?.first ?: 0
    val logged by Ft8Log.version
    val groups = Ft8.msgs.toList().asReversed().groupBy { it.slot }   // newest slot first, in arrival order
    Column(modifier.padding(start = 4.dp, end = 4.dp, top = 3.dp)) {
        Row(Modifier.padding(horizontal = 9.dp, vertical = 2.dp), horizontalArrangement = Arrangement.spacedBy(9.dp)) {
            listOf("dB" to 26, "DT" to 26, "Hz" to 36).forEach { (t, w) ->
                Text(t.uppercase(), color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp, textAlign = TextAlign.End, modifier = Modifier.width(w.dp))
            }
            Text("BAND ACTIVITY", color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp)
        }
        if (groups.isEmpty()) {
            Text("Decodes show here at the end of each 15 s slot.", color = Dim, fontSize = 12.sp, modifier = Modifier.padding(12.dp))
        }
        LazyColumn(Modifier.fillMaxSize(), state = atTop(groups)) {
            groups.forEach { (slot, list) ->
                item(key = "s$slot") { SlotLine(slot, list.size) }
                items(list.asReversed(), key = { "m$slot|${it.text}" }) { m ->
                    val worked = remember(m, logged, band) { Ft8Text.parse(m.text)?.let { it.from != me && Ft8Log.isWorked(it.from, band) } == true }
                    MsgRow(m, me, cols = true, picked = pick?.slot == m.slot && pick?.text == m.text, worked = worked)
                }
            }
        }
    }
}

/** Your frequency (within 25 Hz of RX), everything sent to you and what you sent; newest on top. */
@Composable
private fun YourFrequency(modifier: Modifier, me: String, rx: Int, view: Ft8.View) {
    val pick by Ft8Tx.picked.collectAsState()
    val heard = Ft8.msgs.filter { abs(it.hz - rx) <= 25 || (me.isNotEmpty() && it.text.split(' ').any { w -> Ft8Text.bare(w) == me }) }
    // by the clock: what you sent after what was heard in the slot before it
    val now = System.currentTimeMillis()
    val mine = (heard + Ft8.sent).sortedBy { slotAge(it.slot, now) }
    Column(modifier.padding(4.dp)) {
        Text("YOUR FREQUENCY · $rx Hz", color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp,
            modifier = Modifier.padding(horizontal = 9.dp, vertical = 2.dp))
        if (mine.isEmpty()) Text("${if (view == Ft8.View.LIST) "Tap the waterfall" else "Tap the waterfall in List"} to move it. What's heard there, and anything sent to ${me.ifEmpty { "you" }}, shows here.",
            color = Dim, fontSize = 11.5.sp, modifier = Modifier.padding(9.dp))
        LazyColumn(Modifier.fillMaxSize(), state = atTop(mine)) {
            items(mine.take(100), key = { "y${it.sent}|${it.slot}|${it.text}" }) { MsgRow(it, me, cols = false, picked = pick?.slot == it.slot && pick?.text == it.text) }
        }
    }
}

/** Transmit (Ft8Tx.kt), the log, List / Map / Split (Ft8Map.kt), the band. */
@Composable
private fun BottomRow(view: Ft8.View, log: () -> Unit, band: () -> Unit) {
    val tx by Ft8Tx.state.collectAsState()
    val o by Ft8Tx.opts.collectAsState()
    Row(
        Modifier.fillMaxWidth().height(48.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        Btn(if (tx.armed) "TX on" else "Enable TX", Red, tx.armed, Modifier.width(92.dp)) { Ft8Tx.enable() }
        Btn("CQ", Acc, tx.armed && tx.step == Ft8Tx.CQ, Modifier.width(62.dp)) { Ft8Tx.cq() }
        Btn("Halt", Amb, tx.sending, Modifier.width(66.dp)) { Ft8Tx.halt() }
        Btn(if (o.auto) "Auto ✓" else "Auto", Grn, o.auto, Modifier.width(76.dp)) { Ft8Tx.set(o.copy(auto = !o.auto)) }
        SmallButton("Log", onClick = log)
        Spacer(Modifier.weight(1f))
        Row(Modifier.clip(RoundedCornerShape(10.dp)).background(Color(0x0FFFFFFF)).padding(2.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            Ft8.View.entries.forEach { v ->
                val on = v == view
                Text(v.label, color = if (on) Acc else Dim, fontSize = 12.sp, fontWeight = FontWeight.Medium,
                    modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(if (on) Acc.copy(alpha = 0.2f) else Color.Transparent)
                        .clickable { Ft8.setView(v) }.padding(horizontal = 14.dp, vertical = 8.dp))
            }
        }
        SmallButton("Band", onClick = band)
    }
}

/** The FT8 frequencies; a tap tunes there. */
@Composable
private fun BandPicker(freq: Long, close: () -> Unit) {
    Box(Modifier.fillMaxSize().background(Color(0x99000000)).clickable(onClick = close), contentAlignment = Alignment.Center) {
        Column(Modifier.glass(16).background(Color(0xF50A0E1A)).clickable(enabled = false) {}.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("FT8 frequencies", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.Medium)
            Ft8.FREQS.chunked(6).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    row.forEach { (m, f) ->
                        val on = abs(freq - f) < 3000
                        Column(
                            Modifier.width(78.dp).clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF))
                                .border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp))
                                .clickable { Radio.tune(f.toDouble(), exact = true); Ft8.clearList(); close() }.padding(vertical = 7.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Text("$m m", color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                            Text("%.3f".format(f / 1e6), color = Dim, fontSize = 10.5.sp)
                        }
                    }
                }
            }
        }
    }
}
