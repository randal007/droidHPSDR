// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.layout.widthIn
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.material3.Text
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlin.math.abs

/**
 * FT8, FT4 and FT2 (docs/APPS-PLAN.md), picture G1 (Randal, 2026-12-20): WSJT-X's layout, all decodes left, your frequency
 * right, the shared audio waterfall above; and with the world map (Ft8Map.kt): G2 Map, G7 Split. Transmit: Ft8Tx.kt, the
 * log: Ft8Log.kt. The decoder and the transmitter run in the native core (apps/ft8): on the phone in Direct, on the server in Remote (link 9).
 * AppRadio.kt puts the radio in USB-D on an FT8 frequency while FT8 is open, and back after.
 * Everything here runs on the main thread.
 */
object Ft8 {
    data class Msg(val slot: Int, val snr: Int, val dt: Float, val hz: Int, val text: String, val ap: Boolean, val sent: Boolean = false)

    /** FT8, FT4 or FT2. */
    val mode = MutableStateFlow(Ft8Mode.FT8)

    val msgs = mutableStateListOf<Msg>()           // oldest first, at most KEEP
    private const val KEEP = 600
    val sent = mutableStateListOf<Msg>()           // what went out
    private val seen = LinkedHashMap<String, Long>()   // slot|text, when: a decode seen again (Remote reconnects) isn't added
    val status = MutableStateFlow("0,0,0,0,-200,0,FT8")
    private val bands = BandLog()
    val rxHz = MutableStateFlow(1500)
    /** List (G1), Map (G2) or Split (G7). */
    enum class View(val label: String) { LIST("List"), MAP("Map"), SPLIT("Split") }
    val view = MutableStateFlow(View.LIST)
    /** Band activity shows only the CQs (Randal, 2026-12-24). What's sent to you is in "Your frequency" as ever. */
    val cqOnly = MutableStateFlow(false)
    @Volatile var isOpen = false
        private set
    private var prefs: SharedPreferences? = null
    private var lastFreq = 0L
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    fun init(ctx: Context) {
        prefs = ctx.getSharedPreferences("ft8", Context.MODE_PRIVATE)
        Ft8Heard.init(ctx)
        Ft8Log.init(ctx)
        Ft8Tx.init(ctx)
        Ft8Full.init(ctx)
        rxHz.value = prefs?.getInt("rxHz", 1500) ?: 1500
        mode.value = Ft8Mode.entries.firstOrNull { it.name == prefs?.getString("mode", null) } ?: Ft8Mode.FT8
        view.value = View.entries.firstOrNull { it.name == prefs?.getString("view", null) } ?: View.LIST
        cqOnly.value = prefs?.getBoolean("cqOnly", false) ?: false
    }

    fun setCqOnly(on: Boolean) {
        cqOnly.value = on
        prefs?.edit()?.putBoolean("cqOnly", on)?.apply()
    }

    fun setView(v: View) {
        view.value = v
        prefs?.edit()?.putString("view", v.name)?.apply()
    }

    fun bandFreq(f: Long): Pair<Int, Long>? = mode.value.near(f)

    /** The band the radio is on now, metres; 0 = not near one of the mode's frequencies. */
    fun bandNow() = bandFreq(Radio.freq.value)?.first ?: 0

    /** Another mode: to its frequency on this band. A QSO going on ends (ft8_tx.c), and so does what's on the air. */
    fun setMode(m: Ft8Mode) {
        if (m == mode.value) return
        val here = bandFreq(Radio.freq.value)
        mode.value = m
        prefs?.edit()?.putString("mode", m.name)?.apply()
        if (!isOpen) return
        Ft8Tx.moved()
        Ft8Tx.sendMode()
        Ft8Tx.set(Ft8Tx.opts.value)                 // a wider signal: not over the filter's edge
        setRx(rxHz.value)
        clearList()
        // off the old one's frequency by a little: they've tuned themselves, but a band has one place for each mode
        val to = m.freqs.firstOrNull { it.first == here?.first }
        if (to != null) Radio.tune(to.second.toDouble(), exact = true) else Ft8Tx.say("${m.name} has no frequency of its own${here?.let { " on ${Adif.bandName(it.first)}" } ?: " here"}: pick a band")
    }

    fun open() {
        if (isOpen) return
        isOpen = true
        start()
        AppRadio.open(near = 1500, own = "ft8") { mode.value.freqs.map { it.second } }
    }

    fun close() {
        if (!isOpen) return
        isOpen = false
        engine.ft8On(false)                         // also ends what's being sent (ft8_app.c)
        Ft8Tx.closed()
        Ft8Heard.sync(false, 0, "")
        AppRadio.close()
    }

    private fun start() {
        settings()
        Ft8Tx.sendMode()
        Ft8Tx.send()
        engine.ft8On(true)
    }

    /** The decoder's settings: Deep, 200..3000 Hz, your RX frequency and your call (a priori). */
    fun settings() = engine.ft8Settings(3, 200, 3000, rxHz.value, Spots.call.value, "", "")

    fun setRx(hz: Int) {
        rxHz.value = hz.coerceIn(200, 3000 - mode.value.width)
        prefs?.edit()?.putInt("rxHz", rxHz.value)?.apply()
        if (isOpen) settings()
    }

    /** Remote connected or gone (Remote.kt, from any thread): the engine left stops decoding, the new one starts from
     *  nothing. (AppRadio gives it the setup.) */
    fun engineChanged() {
        if (engine !== Native) Native.ft8On(false)   // into Remote: the phone's own decoder stops (the server's stops when the phone goes)
        main.post {
            Ft8Tx.closed()
            if (isOpen) start()
        }
    }

    /** Takes what the engine has: new decodes, the status line (called 5 times a second while open). */
    fun poll() {
        AppRadio.setUp()
        val live = AppRadio.live()
        val band = bandNow()
        val now = System.currentTimeMillis()
        if (live && abs(Radio.freq.value - lastFreq) > 1000) { if (lastFreq != 0L) Ft8Tx.moved(); lastFreq = Radio.freq.value }
        if (live) bands.note(band, now)
        val t = engine.ft8Take()
        if (t.isNotEmpty()) {
            // a slot is only a time of day: yesterday's go first, or the same message at the same time would be there twice
            val old = seen.entries.takeWhile { now - it.value > 12 * 3_600_000L }.map { it.key }.toSet()
            if (old.isNotEmpty()) { seen.keys.removeAll(old); msgs.removeAll { "${it.slot}|${it.text}" in old } }
            for (line in t.split('\n')) {
                val f = line.split('\t')
                if (f.size < 7) continue
                val m = Msg(f[1].toIntOrNull() ?: continue, f[2].toIntOrNull() ?: 0, f[3].toFloatOrNull() ?: 0f,
                    f[4].toFloatOrNull()?.toInt() ?: 0, f[5], (f[6].toIntOrNull() ?: 0) > 0)
                if (f[6] == "-2") {                 // a QSO to log (ft8_app.h FT8_NOTE_QSO)
                    Adif.fromCore(f[5], Spots.call.value, Station.grid.value)?.let { if (Ft8Log.add(it)) { Ft8Tx.say("Logged: ${it.call}"); Ft8Full.logged(it.call); Ft8Stations.version.intValue++ } }
                    continue
                }
                if (f[6] == "-1") {                 // sent; one that was changed as it began takes the place of the first
                    sent.removeAll { it.slot == m.slot }
                    sent.add(m.copy(sent = true))
                    if (sent.size > 100) sent.removeAt(0)
                    continue
                }
                if (f.getOrNull(7) != mode.value.name) continue        // from before a switch
                if (seen.putIfAbsent("${m.slot}|${m.text}", now) != null) continue
                val on = bands.of(m.slot, now, mode.value.period) ?: band
                if (on == band) msgs.add(m)         // the list is this band's: not a slot that ended after a band change
                Ft8Stations.add(m, on, Spots.call.value)
            }
            while (msgs.size > KEEP) { val o = msgs.removeAt(0); seen.remove("${o.slot}|${o.text}") }
        }
        status.value = engine.ft8Status()
        Ft8Full.decoded(status.value.split(',').getOrNull(7)?.toLongOrNull() ?: 0)
        Ft8Tx.poll()
        Ft8Heard.sync(isOpen, band, Spots.call.value, mode.value.name)
    }

    fun clearList() { Ft8Full.cleared(); msgs.clear(); sent.clear(); seen.clear(); Ft8Stations.clear() }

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
    val mode by Ft8.mode.collectAsState()
    var txBox by remember { mutableStateOf(false) }
    var log by remember { mutableStateOf(false) }
    var gear by remember { mutableStateOf(false) }
    var kinds by remember { mutableStateOf(false) }
    val ctx = androidx.compose.ui.platform.LocalContext.current
    LaunchedEffect(Unit) { MapData.load(ctx) }              // countries and distances: the list, full auto
    var bands by remember { mutableStateOf(false) }
    // a layer under the screen takes the touches nothing on it wants, so the radio screen below doesn't tune
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) {
            awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
        })
        // the list: the waterfall runs on behind it, as JS8's (OverWaterfall)
        val see = view == Ft8.View.LIST
        if (see) Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)).padding(top = 44.dp)) {
            AudioWaterfall(AudioWaterfallState.long, Modifier.fillMaxSize(), strip = STRIP, rxHz = rx, txHz = txo.hz, width = mode.width, slot = mode.period,
                rxIn = 200..3000 - mode.width, txIn = 200..2850 - mode.width, onRx = { Ft8.setRx(it) }, onTx = { Ft8Tx.set(Ft8Tx.opts.value.copy(hz = it)) }, onTap = { val hz = it - mode.width / 2; Ft8.setRx(hz); if (Ft8Tx.placeOf(Ft8Tx.opts.value, Ft8Full.more.value) != Ft8Tx.Place.HOLD) Ft8Tx.set(Ft8Tx.opts.value.copy(hz = hz)) })
            Box(Modifier.fillMaxSize().padding(top = STRIP).background(OverWaterfall))
        }
        ProvideTextStyle(if (see) TextStyle(shadow = Shadow(Color.Black, Offset(0f, 2f), 5f)) else TextStyle.Default) {
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            TopBar(freq, st, now, running, close, { gear = true }) { bands = true }
            if (see) Spacer(Modifier.fillMaxWidth().height(STRIP))
            // one map for Map and Split: its pictures stay loaded from one to the other
            else Ft8Map(if (view == Ft8.View.MAP) Modifier.weight(1f).fillMaxWidth() else Modifier.fillMaxWidth().height(124.dp), full = view == Ft8.View.MAP, freq)
            if (view != Ft8.View.MAP) Row(Modifier.weight(1f).fillMaxWidth()) {
                BandActivity(Modifier.weight(1.5f).fillMaxHeight().background(if (see) Color.Transparent else Color(0xFF070B14)), me)
                Box(Modifier.width(1.dp).fillMaxHeight().background(if (see) Color(0x29FFFFFF) else Color(0x12FFFFFF)))
                YourFrequency(Modifier.weight(1f).fillMaxHeight().background(if (see) Color.Transparent else Color(0xFF080D17)), me, rx, view)
            }
            Ft8Strip(now, see) { txBox = true }
            BottomRow(view, see, { kinds = true }) { log = true }
        }
        }
        if (kinds) AutoKinds(231.dp) { kinds = false }       // over the button: the row's padding, Enable TX, CQ and Halt
        if (bands) BandPicker(freq) { bands = false }
        if (txBox) Ft8TxBox { txBox = false }
        if (log) LogBox { log = false }
        if (gear) Ft8Settings { gear = false }
        DriveBox(DriveApp.FT8, txo.hz)
        AppAsk()
    }
}

@Composable
private fun TopBar(freq: Long, st: String, now: Long, running: Boolean, close: () -> Unit, gear: () -> Unit, band: () -> Unit) {
    val s = st.split(',')
    val slots = s.getOrNull(1)?.toIntOrNull() ?: 0
    val muted = s.getOrNull(5) == "1"
    val m by Ft8.mode.collectAsState()
    val into = (now / 1000.0) % m.period
    // everyone's DT in the last slots: over 0.7 s in the middle (FT2, whose slots are short: 0.5; some begin 0.35 s after others), it's this clock, not theirs
    val off = remember(slots) { Ft8.msgs.takeLast(40).map { it.dt }.sorted().takeIf { it.size >= 8 }?.let { it[it.size / 2] }?.takeIf { abs(it) > if (m == Ft8Mode.FT2) 0.5f else 0.7f } }
    val utc = java.time.Instant.ofEpochMilli(now).atZone(java.time.ZoneOffset.UTC)
    Row(
        Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
        Row(Modifier.clip(RoundedCornerShape(9.dp)).background(Color(0x0FFFFFFF)).padding(2.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            Ft8Mode.entries.forEach { x ->
                val on = x == m
                Text(x.name, color = if (on) Color.White else Dim, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.clip(RoundedCornerShape(7.dp)).background(if (on) Acc.copy(alpha = 0.32f) else Color.Transparent)
                        .clickable { Ft8.setMode(x) }.padding(horizontal = 11.dp, vertical = 6.dp))
            }
        }
        val b = Ft8.bandFreq(freq)
        Tag("${b?.first?.let { "${Adif.bandName(it)} · " } ?: ""}${ft8Mhz(freq)} ▾", Acc, Modifier.clickable(onClick = band))
        val mode = Radio.status.collectAsState().value.mode
        val full by Ft8Full.mode.collectAsState()
        if (mode != Modes.DIGU) Tag(Modes.name(mode), Amb)
        DriveTag(DriveApp.FT8)
        if (full != AutoMode.OFF) Tag("AUTO · ${full.short} · ${Ft8Full.left(now)} min", Red, Modifier.clickable(onClick = gear))
        val (say, amber) = when {
            !running -> "the radio isn't running" to true
            muted -> "AF is down: no decodes" to true
            off != null -> "%s clock %.1f s %s".format(java.util.Locale.US, if (engine === Native) "your" else "server", abs(off), if (off > 0) "fast" else "slow") to true     // their signals look late: it's ahead
            slots == 0 -> "waits for a whole slot" to false
            else -> "" to false
        }
        // takes what's left, so Settings is never pushed off the screen (Randal's S26, 2026-12-26)
        Text(say, color = if (amber) Amb else Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.End, modifier = Modifier.weight(1f))
        Box(Modifier.width(64.dp).height(7.dp).clip(RoundedCornerShape(4.dp)).background(Color(0x1AFFFFFF))) {
            Box(Modifier.fillMaxHeight().fillMaxWidth((into / m.period).toFloat()).background(Acc))
        }
        Text("%02d:%02d:%02d".format(utc.hour, utc.minute, utc.second), color = Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium)
        SmallButton("Settings", onClick = gear)
    }
}

@Composable
internal fun Tag(t: String, c: Color, modifier: Modifier = Modifier) {
    Text(t, color = c, fontSize = 12.sp, fontWeight = FontWeight.SemiBold,
        modifier = modifier.clip(RoundedCornerShape(6.dp)).background(c.copy(alpha = 0.14f)).padding(horizontal = 9.dp, vertical = 3.dp))
}

private val DB = 34.dp

/** One decode: dB, DT, Hz (optional), the message coloured by what it is to you. */
@Composable
private fun MsgRow(m: Ft8.Msg, me: String, cols: Boolean, picked: Boolean = false, worked: Boolean = false, where: Boolean = false) {
    val k = Ft8.kind(m.text, me)
    val (c, bg) = if (m.sent) SentC to Color(0x24FFB341) else when (k) { Ft8.Kind.CQ -> if (worked) Dim to Color(0x0DFFFFFF) else CqC to CqBg; Ft8.Kind.ME -> MeC to MeBg; else -> Txt to Color.Transparent }
    Row(
        Modifier.fillMaxWidth().height(29.dp).clip(RoundedCornerShape(7.dp)).background(if (picked) Acc.copy(alpha = 0.25f) else bg)
            .clickable(enabled = !m.sent) { Ft8Tx.tap(m) }.padding(horizontal = 9.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        Text(if (m.sent) "TX" else if (m.snr > 0) "+${m.snr}" else "${m.snr}".replace('-', '−'), color = if (m.sent) SentC else strong(m.snr), fontSize = 14.5.sp, fontWeight = FontWeight.SemiBold,
            maxLines = 1, softWrap = false, textAlign = TextAlign.End, modifier = Modifier.width(DB))       // JS8's letters (Randal, 2026-12-24)
        if (cols) {
            Text("%.1f".format(m.dt), color = Dim, fontSize = 12.sp, maxLines = 1, softWrap = false, textAlign = TextAlign.End, modifier = Modifier.width(28.dp))
            Text("${m.hz}", color = Dim, fontSize = 12.sp, maxLines = 1, softWrap = false, textAlign = TextAlign.End, modifier = Modifier.width(36.dp))
        }
        Text(neat(m.text), color = c, fontSize = 14.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f))
        if (where && !m.sent) Ft8Text.parse(m.text)?.let { t ->
            Text(MapData.country(t.from), color = if (Ft8Full.isNew(t.from)) Amb else Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 104.dp))
            Text(Ft8Full.far(t.from, t.grid), color = Dim, fontSize = 11.5.sp, maxLines = 1, softWrap = false, textAlign = TextAlign.End, modifier = Modifier.width(62.dp))
        }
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
internal fun atTop(content: Any): LazyListState {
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
    val cq by Ft8.cqOnly.collectAsState()
    val x by Ft8Full.more.collectAsState()
    val groups = Ft8.msgs.toList().asReversed().filter { (!cq || Ft8.kind(it.text, me) == Ft8.Kind.CQ) &&
        (!x.hideWorked || logged >= 0 && Ft8Text.parse(it.text)?.let { t -> t.to != me && Ft8Log.isWorked(t.from, band) } != true) }.groupBy { it.slot }   // newest slot first, in arrival order
    Column(modifier.padding(start = 4.dp, end = 4.dp, top = 3.dp)) {
        Row(Modifier.padding(horizontal = 9.dp), horizontalArrangement = Arrangement.spacedBy(9.dp), verticalAlignment = Alignment.CenterVertically) {
            listOf("dB" to 34, "DT" to 28, "Hz" to 36).forEach { (t, w) ->
                Text(t.uppercase(), color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp, textAlign = TextAlign.End, modifier = Modifier.width(w.dp))
            }
            Text("BAND ACTIVITY", color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp, modifier = Modifier.weight(1f))
            // over the list it is about; a taller finger's place than it looks
            Box(Modifier.height(28.dp).clickable { Ft8.setCqOnly(!cq) }.padding(start = 12.dp), contentAlignment = Alignment.Center) {
                Text("CQ only", color = if (cq) Acc else Txt, fontSize = 11.5.sp, fontWeight = FontWeight.Medium, maxLines = 1,
                    modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(if (cq) Color(0x293FD0FF) else Color(0xFF0F1624))
                        .border(1.dp, if (cq) Acc.copy(alpha = 0.5f) else Line, RoundedCornerShape(8.dp)).padding(horizontal = 10.dp, vertical = 3.dp))
            }
        }
        if (groups.isEmpty()) {
            Text(if (cq && Ft8.msgs.isNotEmpty()) "No CQs heard yet. Tap \"CQ only\" to see everything." else "Decodes show here at the end of each ${"%.2f".format(java.util.Locale.US, Ft8.mode.collectAsState().value.period).trimEnd('0').trimEnd('.')} s slot.", color = Dim, fontSize = 12.sp, modifier = Modifier.padding(12.dp))
        }
        LazyColumn(Modifier.fillMaxSize(), state = atTop(groups)) {
            groups.forEach { (slot, list) ->
                item(key = "s$slot") { SlotLine(slot, list.size) }
                items(list.asReversed(), key = { "m$slot|${it.text}" }) { m ->
                    val worked = remember(m, logged, band) { Ft8Text.parse(m.text)?.let { it.from != me && Ft8Log.isWorked(it.from, band) } == true }
                    MsgRow(m, me, cols = true, picked = pick?.slot == m.slot && pick?.text == m.text, worked = worked, where = x.where)
                }
            }
        }
    }
}

/** Your frequency (half a signal around RX), everything sent to you and what you sent; newest on top. */
@Composable
private fun YourFrequency(modifier: Modifier, me: String, rx: Int, view: Ft8.View) {
    val pick by Ft8Tx.picked.collectAsState()
    val half = Ft8.mode.collectAsState().value.width / 2
    val heard = Ft8.msgs.filter { abs(it.hz - rx) <= half || (me.isNotEmpty() && it.text.split(' ').any { w -> Ft8Text.bare(w) == me }) }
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

/** Transmit (Ft8Tx.kt), the log; at the right, always whole, List / Map / Split (Ft8Map.kt): Randal's picks FB1 and FB2 in one,
 * 2026-12-26. The band is the blue tag on top, "CQ only" is over the list. */
@Composable
private fun BottomRow(view: Ft8.View, see: Boolean, kinds: () -> Unit, log: () -> Unit) {
    val tx by Ft8Tx.state.collectAsState()
    Row(
        Modifier.fillMaxWidth().height(48.dp).background(if (see) Color.Transparent else Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        val full by Ft8Full.mode.collectAsState()
        val on = tx.armed || full != AutoMode.OFF            // full auto at work, also while it only listens
        Btn(if (on) "TX on" else "Enable TX", Red, on, Modifier.width(86.dp)) { Ft8Tx.enable() }
        Btn("CQ", Acc, tx.armed && tx.step == Ft8Tx.CQ, Modifier.width(56.dp)) { Ft8Tx.cq() }
        Btn("Halt", Amb, tx.sending, Modifier.width(60.dp)) { Ft8Tx.halt() }
        // amber: chosen, Enable TX starts it; red: it runs, whichever kind; a hold changes the kind (Randal, 2026-12-25 and 26)
        HoldBtn("Auto: ${Ft8Full.kind.collectAsState().value.short}", if (full != AutoMode.OFF) Red else Amb, full != AutoMode.OFF || Ft8Full.on.collectAsState().value, Modifier.width(92.dp), hold = kinds) { Ft8Full.toggle() }
        // what doesn't fit (a big font) is scrolled here, not pushed off the right edge; the four before it stay put (AutoKinds goes by their places)
        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        // WSJT-X has these two on its main window too
        val o by Ft8Tx.opts.collectAsState()
        SmallButton("Hold TX", on = Ft8Tx.placeOf(o, Ft8Full.more.collectAsState().value) == Ft8Tx.Place.HOLD) { Ft8Tx.toggleHold() }
        val contact = tx.armed && tx.busy && tx.dx.isNotEmpty()      // they send in the other half
        val half = if ((if (contact) tx.seq else o.seq) == 0) "Even" else "Odd"
        SmallButton(if (tx.busy && !contact) "CQ: $half" else half) { if (contact) Ft8Tx.say("${tx.dx} sends in the other half: this one is yours until the contact is over") else Ft8Tx.half(1 - o.seq) }
        SmallButton("Log", onClick = log)
        }
        Row(Modifier.clip(RoundedCornerShape(10.dp)).background(Color(0x0FFFFFFF)).padding(2.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            Ft8.View.entries.forEach { v ->
                val on = v == view
                Row(Modifier.height(36.dp).clip(RoundedCornerShape(8.dp)).background(if (on) Acc.copy(alpha = 0.2f) else Color.Transparent).clickable { Ft8.setView(v) }.padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                    val c = if (on) Acc else Txt
                    ViewIcon(v, c)
                    Text(v.label, color = c, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                }
            }
        }
    }
}

/** Lines, a globe, a window in two, one over the other. */
@Composable
private fun ViewIcon(v: Ft8.View, c: Color) {
    androidx.compose.foundation.Canvas(Modifier.size(16.dp)) {
        val u = size.width / 24
        val pen = androidx.compose.ui.graphics.drawscope.Stroke(2 * u)
        fun line(x0: Float, y0: Float, x1: Float, y1: Float) = drawLine(c, Offset(x0 * u, y0 * u), Offset(x1 * u, y1 * u), 2 * u, androidx.compose.ui.graphics.StrokeCap.Round)
        when (v) {
            Ft8.View.LIST -> for (y in listOf(5f, 12f, 19f)) { line(3f, y, 3.2f, y); line(8f, y, 21f, y) }
            Ft8.View.MAP -> {
                drawCircle(c, 9.5f * u, Offset(12 * u, 12 * u), style = pen)
                drawOval(c, Offset(8 * u, 2.5f * u), androidx.compose.ui.geometry.Size(8 * u, 19 * u), style = pen)
                line(2.5f, 12f, 21.5f, 12f)
            }
            Ft8.View.SPLIT -> {
                drawRoundRect(c, Offset(2.5f * u, 3.5f * u), androidx.compose.ui.geometry.Size(19 * u, 17 * u), androidx.compose.ui.geometry.CornerRadius(2.5f * u), style = pen)
                line(2.5f, 10.5f, 21.5f, 10.5f)     // the map over the list
            }
        }
    }
}

/** The mode's frequencies; a tap tunes there. */
@Composable
private fun BandPicker(freq: Long, close: () -> Unit) {
    BackHandler(onBack = close)
    Box(Modifier.fillMaxSize().background(Color(0x99000000)).clickable(onClick = close).imePadding(), contentAlignment = Alignment.Center) {
        Column(Modifier.glass(16).background(Color(0xF50A0E1A)).clickable(enabled = false) {}.padding(14.dp).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(8.dp)) {
            val mode by Ft8.mode.collectAsState()
            Row(Modifier.width(498.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("${mode.name} frequencies", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                SmallButton("Close", onClick = close)
            }
            Column(Modifier.width(498.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { OwnFreqRow("ft8", Ft8Tx::say, { Radio.tune(it.toDouble(), exact = true); Ft8.clearList() }, close) }
            mode.freqs.chunked(6).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    row.forEach { (m, f) ->
                        val on = abs(freq - f) < 1500
                        Column(
                            Modifier.width(78.dp).clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF))
                                .border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp))
                                .clickable { Radio.tune(f.toDouble(), exact = true); Ft8.clearList(); close() }.padding(vertical = 7.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Text(Adif.bandName(m), color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                            Text(ft8Mhz(f), color = Dim, fontSize = 10.5.sp)
                        }
                    }
                }
            }
            if (mode == Ft8Mode.FT8) CbNote()
        }
    }
}
