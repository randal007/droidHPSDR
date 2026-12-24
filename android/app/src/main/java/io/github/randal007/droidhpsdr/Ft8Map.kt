// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlin.math.roundToInt

/**
 * The stations FT8 has heard, for the map (pictures G2 and G7, Randal 2026-12-20). What shows and for how long is
 * OpenX6100's FT8 map: the last 15 minutes, fading; yellow for 2 minutes after a call to you; a line between two
 * stations in a QSO, both heard, for 2 minutes; blue, who hears you (Ft8Heard); grey, in your log on this band; red, the
 * line to the station you're working (Ft8Tx). A tap on a station picks it to call. Main thread.
 */
internal object Ft8Stations {
    class Heard(val call: String) {
        var band = 0
        var grid = ""
        var snr = 0
        var msg: Ft8.Msg? = null
        val text get() = msg?.text ?: ""
        var cq = false
        var to = ""
        var at = 0L          // the times: SystemClock.elapsedRealtime()
        var toMeAt = 0L      // 0 = never
    }

    private const val HEARD = 15 * 60_000L
    private const val CALLING = 2 * 60_000L
    private const val LINK = 2 * 60_000L
    private const val KEEP = 500
    private val all = LinkedHashMap<String, Heard>()     // by call, the longest unheard first
    private val grids = HashMap<String, String>()        // every grid heard: it's the same on every band, so clear() leaves it
    val version = mutableIntStateOf(0)
    val map = WorldMapState()

    /** A new decode. band: metres, the one its slot was heard on (BandLog), which may not be the one the radio is on
     *  now; 0 = not an FT8 band. */
    fun add(m: Ft8.Msg, band: Int, me: String) {
        val t = Ft8Text.parse(m.text) ?: return
        if (t.from == me) return
        val now = SystemClock.elapsedRealtime()
        val here = Ft8.bandNow()
        if (t.grid.isNotEmpty()) { if (grids.size > 5000) grids.clear(); grids[t.from] = t.grid }
        // late, from a band left: what's known of it on this one stays
        if (band != here && all[t.from]?.band == here) return
        val s = all.remove(t.from)?.takeIf { it.band == band } ?: Heard(t.from).also { it.grid = grids[t.from] ?: "" }
        all[t.from] = s
        s.band = band
        if (t.grid.isNotEmpty()) s.grid = t.grid
        s.snr = m.snr
        s.msg = m
        s.cq = t.cq
        s.to = t.to
        s.at = now
        if (me.isNotEmpty() && t.to == me) s.toMeAt = now
        while (all.size > KEEP) all.remove(all.keys.first())
        version.intValue++
    }

    fun clear() {
        all.clear()
        map.picked = null
        version.intValue++
    }

    class Shown(val scene: MapScene, val heard: Map<String, Heard>, val cq: Int, val calling: Int, val dx: Pair<String, Double>?, val hearers: Map<String, HeardYou>)

    /** A signal's strength on the map, 0.05..1: -26 dB and under to +2 and over. */
    fun strength(snr: Int) = ((snr + 26) / 28f).coerceIn(0.05f, 1f)

    /** What the map shows now. */
    fun shown(band: Int, me: String, grid: String, qsos: Boolean, hears: List<HeardYou>, dxCall: String = "", dxGrid: String = ""): Shown {
        val now = SystemClock.elapsedRealtime()
        val here = all.values.filter { it.band == band && now - it.at < HEARD }
        val home = MapData.place(me, grid)
        val places = LinkedHashMap<String, MapPlace>()
        for (s in here) MapData.place(s.call, s.grid)?.let { places[s.call] = it }
        var cq = 0
        var calling = 0
        val hearers = hears.associateBy { it.call }
        val marks = here.mapNotNullTo(ArrayList()) { s ->
            val toMe = s.toMeAt != 0L && now - s.toMeAt < CALLING
            if (toMe) calling++ else if (s.cq) cq++
            val p = places[s.call] ?: return@mapNotNullTo null
            // in eighths, as OpenX6100's: the squares don't change every second
            val alpha = 1f - 0.65f * ((now - s.at) * 8 / HEARD) / 8f
            val k = strength(s.snr)
            val ring = if (s.call in hearers) HearsC else null
            when {
                s.call == dxCall -> MapMark(s.call, p, QsoC, 1f, 2, QsoC, k, ring)
                Ft8Log.isWorked(s.call, band) && !toMe -> MapMark(s.call, p, WorkedC, alpha, 0, null, k * 0.5f, ring)
                toMe -> MapMark(s.call, p, CallingC, 1f, 2, CallingC, k, ring)
                s.cq -> MapMark(s.call, p, CqSq, alpha, 1, Color(0xFFD6F7DD), k, ring)
                else -> MapMark(s.call, p, OtherC, alpha, 0, null, k, ring)
            }
        }
        val done = HashSet<String>()
        val links = (if (qsos) here else emptyList()).mapNotNullTo(ArrayList()) { s ->
            if (s.to.isEmpty() || s.to == me || now - s.at >= LINK) return@mapNotNullTo null
            val a = places[s.call] ?: return@mapNotNullTo null
            val b = places[s.to] ?: return@mapNotNullTo null
            if (!done.add(listOf(s.call, s.to).sorted().joinToString("|"))) return@mapNotNullTo null   // both heard: one line
            MapData.link(a, b, LinkC, 1.1f)
        }
        // who hears you: a line from you to each, brighter the better they do; those not heard here get a dot too
        val dim = if (hearers.size <= 15) 1f else Math.pow(15.0 / hearers.size, 0.65).toFloat()      // many: they'd add up to white
        for (y in hearers.values) {
            val p = MapData.place(y.call, y.grid) ?: continue
            if (y.call !in places) marks.add(MapMark(y.call, p, HearsC, 1f, 0, null, strength(y.snr), heard = false))
            if (home != null) links.add(MapData.link(home, places[y.call] ?: p, HearsC.copy(alpha = (0.35f + 0.6f * strength(y.snr)) * dim), 1.2f))
        }
        if (dxCall.isNotEmpty()) (places[dxCall] ?: MapData.place(dxCall, dxGrid.ifEmpty { grids[dxCall] ?: "" }))?.let { p ->
            if (dxCall !in places) marks.add(MapMark(dxCall, p, QsoC, 1f, 2, QsoC, 0.4f, null))
            if (home != null) links.add(MapData.link(home, p, QsoC, 2.4f))
        }
        val dx = home?.let { h -> places.map { (c, p) -> c to MapData.distance(h, p).first }.maxByOrNull { it.second } }
        return Shown(MapScene(home, me.ifEmpty { "you" }, MapData.continent(me, grid), marks, links), here.associateBy { it.call }, cq, calling, dx, hearers)
    }
}

/**
 * Who hears you (Randal, 2026-12-21): PSK Reporter's live reports of your call in this mode, on the band you're on, while FT8
 * (or JS8, its own) is open and it's switched on. Only what's reported from then on; the last 15 minutes show. The phone asks PSK Reporter
 * itself, in Remote too. Main thread.
 */
internal object Ft8Heard {
    private const val SHOWN = 15 * 60
    private var prefs: android.content.SharedPreferences? = null
    val on = MutableStateFlow(false)
    val qsos = MutableStateFlow(true)            // the lines between stations heard in a QSO
    val state = MutableStateFlow(LinkState.OFF)
    val version = mutableIntStateOf(0)
    private val all = LinkedHashMap<String, HeardYou>()
    private var feed: PskFeed? = null
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    fun init(ctx: android.content.Context) {
        val p = ctx.getSharedPreferences("ft8", android.content.Context.MODE_PRIVATE)
        prefs = p
        on.value = p.getBoolean("psk", false)
        qsos.value = p.getBoolean("qsos", true)
    }
    fun setOn(v: Boolean) { on.value = v; prefs?.edit()?.putBoolean("psk", v)?.apply() }
    fun setQsos(v: Boolean) { qsos.value = v; prefs?.edit()?.putBoolean("qsos", v)?.apply() }

    /** Listens to what's wanted now. band: metres, 0 = not on an FT8 band. */
    fun sync(open: Boolean, band: Int, call: String, mode: String = "FT8") {
        val me = call.trim().uppercase()
        val key = "$mode|$band|$me"
        val want = open && on.value && band > 0 && me.length in 3..12 && me.all { it in 'A'..'Z' || it in '0'..'9' || it == '/' }
        val f = feed
        if (f != null && (!want || f.key != key)) { f.stop(); feed = null }
        if (!want) {
            state.value = if (open && on.value && band > 0) LinkState.NEEDS_CALL else LinkState.OFF
            if (!on.value && all.isNotEmpty()) { all.clear(); version.intValue++ }
            return
        }
        if (feed != null) return
        if (keyShown != key) { all.clear(); version.intValue++; keyShown = key }
        var mine: PskFeed? = null
        fun post(g: () -> Unit) = main.post { if (feed === mine) g() }        // from one that was left: nothing
        mine = PskFeed(key, me, "${band}m", mode, Spots.connector(PskFeed.HOST, PskFeed.PORT), { post { state.value = it } },
            { r -> post { all.remove(r.call); all[r.call] = r; while (all.size > 500) all.remove(all.keys.first()); version.intValue++ } })
        feed = mine
        mine.start()
    }
    private var keyShown = ""

    /** Of this call on this band only. */
    fun shown(band: Int, call: String, mode: String = "FT8"): List<HeardYou> = if (!on.value || keyShown != "$mode|$band|${call.trim().uppercase()}") emptyList() else (System.currentTimeMillis() / 1000).let { t -> all.values.filter { t - it.at < SHOWN } }
}

internal val CqSq = Color(0xFF3CF06E)
internal val CallingC = Color(0xFFFFDD32)
internal val OtherC = Color(0xFF46BE96)
internal val WorkedC = Color(0xFF9A9A9A)
internal val QsoC = Color(0xFFFF4A3D)
internal val YouC = Color(0xFFFFA028)
internal val LinkC = Color(0xBFAACDFF)
internal val HearsC = Color(0xFF42A5F5)          // OpenX6100's "heard you"
private val Dark = Color(0xBF0A0A0E)

internal fun km(v: Double) = "%,d km".format(java.util.Locale.US, v.roundToInt()).replace(',', ' ')

/** The FT8 map: full = the Map view (G2: legend, status, calls at the CQs); else Split's strip (G7). */
@Composable
internal fun Ft8Map(modifier: Modifier, full: Boolean, freq: Long) {
    val me = Spots.call.collectAsState().value
    val grid = Station.grid.collectAsState().value
    val state = Ft8Stations.map
    val version by Ft8Stations.version
    var tick by remember { mutableLongStateOf(0L) }          // the squares age with no new decodes too
    LaunchedEffect(Unit) { while (true) { delay(5000); tick++ } }
    val mode by Ft8.mode.collectAsState()
    val band = mode.near(freq)?.first ?: 0
    val load = MapData.state
    val psk by Ft8Heard.on.collectAsState()
    val qsos by Ft8Heard.qsos.collectAsState()
    val heardYou by Ft8Heard.version
    val tx by Ft8Tx.state.collectAsState()
    val logged by Ft8Log.version
    val shown = remember(version, tick, mode, me, grid, band, load, qsos, psk, heardYou, tx.dx, tx.grid, logged) { Ft8Stations.shown(band, me, grid, qsos, Ft8Heard.shown(band, me, mode.name), tx.dx, tx.grid) }
    // a station picked on the map is the one Call calls (its last message); picking sends nothing
    LaunchedEffect(state.picked) { state.picked?.let { id -> shown.heard[id]?.msg?.let { Ft8Tx.picked.value = it } } }
    var switches by remember { mutableStateOf(false) }
    val scene = shown.scene.let { s -> if (full) s else s.copy(marks = s.marks.map { if (it.rank == 2) it else it.copy(label = null) }) }
    Box(modifier.clipToBounds()) {
        WorldMap(state, scene, bottom = if (full) LEGEND else 0, small = !full) { m ->
            val s = shown.heard[m.id]
            val y = shown.hearers[m.id]?.let { "  hears you ${it.snr} dB".replace('-', '−') } ?: ""
            val h = scene.home
            val d = if (h != null) MapData.distance(h, m.place).let { "  ${km(it.first)}  az ${it.second.roundToInt() % 360}" } else ""
            val what = s?.let { (if (it.cq) "  ${it.text.substringBefore(" ${m.id}").substringBefore(" <")}" else "") + "  ${it.snr} dB".replace('-', '−') } ?: ""
            // no grid heard: say where its call puts it
            "${m.id}$what$y  ${m.place.where}$d"
        }
        if (load == MapData.Load.FAILED) Text("The map couldn't be loaded.", color = Amb, fontSize = 13.sp, modifier = Modifier.align(Alignment.Center))
        if (full) {
            val last = Ft8.msgs.lastOrNull()?.slot
            Column(Modifier.align(Alignment.TopEnd).padding(top = 6.dp, end = 8.dp), horizontalAlignment = Alignment.End,
                verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Status("${mode.name}${if (band > 0) " ${Adif.bandName(band)}" else ""}${last?.let { " · decoded ${hms(it)}" } ?: ""} · ${shown.heard.size} stations")
                Status("${shown.cq} CQ · ${shown.calling} calling you${shown.dx?.let { " · DX ${it.first} ${km(it.second)}" } ?: ""}")
                if (psk) Status(when (Ft8Heard.state.collectAsState().value) {
                    LinkState.CONNECTED -> "${shown.hearers.size} heard you · last 15 min"
                    LinkState.NEEDS_CALL -> "who hears me: set your callsign in Apps → My station"
                    LinkState.NO_INTERNET -> "who hears me: no internet"
                    LinkState.FAILED -> "PSK Reporter: no connection, trying again"
                    LinkState.CONNECTING -> "PSK Reporter: connecting"
                    LinkState.OFF -> "who hears me: not on a band of ${mode.name}'s"
                }, HearsC)
                if (scene.home == null && load == MapData.Load.READY) Status("Your callsign or grid is missing: Apps → My station", Amb)
            }
            Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(LEGEND.dp).background(Color(0xB3060A14)).padding(start = 10.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(13.dp)) {
                Key(CqSq, "CQ"); Key(CallingC, "calling you"); Key(OtherC, "other"); Key(WorkedC, "worked")
                if (tx.dx.isNotEmpty()) Key(QsoC, "your QSO", line = true)
                if (qsos) Key(LinkC, "QSOs heard", line = true)
                if (psk) Key(HearsC, "heard you", line = true)
                Key(YouC, "you")
                Text("hollow: by callsign", color = Dim, fontSize = 10.sp, maxLines = 1)
                Spacer(Modifier.weight(1f))
                MapButtons(state, switches) { switches = !switches }
            }
            if (switches) MapSwitches({ switches = false }) { Toggle("QSOs heard", qsos, Modifier.fillMaxWidth(), sub = "lines") { Ft8Heard.setQsos(it) } }
        } else if (state.mode == MapMode.HAND) {
            MapBack(state, Modifier.align(Alignment.BottomEnd))
        }
    }
}

internal const val LEGEND = 30   // dp

@Composable
internal fun Choice(t: String, on: Boolean, tap: () -> Unit) {
    Box(Modifier.height(26.dp).clip(RoundedCornerShape(5.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color.Transparent)
        .border(1.dp, Color(0x4DFFFFFF), RoundedCornerShape(5.dp)).clickable(onClick = tap).padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
        Text(t, color = if (on) Acc else Txt, fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
    }
}

@Composable
internal fun Status(t: String, c: Color = Txt) = Text(t, color = c, fontSize = 11.sp, modifier = Modifier.background(Dark).padding(horizontal = 6.dp, vertical = 1.dp))

@Composable
internal fun Key(c: Color, t: String, line: Boolean = false) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Box((if (line) Modifier.width(14.dp).height(2.dp) else Modifier.size(8.dp).clip(CircleShape)).background(c))
        Text(t, color = Txt, fontSize = 10.5.sp, maxLines = 1)
    }
}

/** The map's own buttons, the same in every app: Layers, 3D, World / Auto / Close. */
@Composable
internal fun MapButtons(state: WorldMapState, open: Boolean, layers: () -> Unit) {
    Choice("Layers", open, layers)
    Choice("3D", MapLook.tilt < MapView.FLAT) { MapLook.lay(if (MapLook.tilt < MapView.FLAT) MapView.FLAT else MapView.BACK) }
    Row(Modifier.height(26.dp).border(1.dp, Color(0x4DFFFFFF), RoundedCornerShape(5.dp)).clip(RoundedCornerShape(5.dp))) {
        listOf(MapMode.WORLD to "World", MapMode.AUTO to "Auto", MapMode.CLOSE to "Close").forEach { (m, t) ->
            val on = state.mode == m
            Box(Modifier.fillMaxHeight().background(if (on) Acc.copy(alpha = 0.22f) else Color.Transparent)
                .clickable { state.mode = m }.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                Text(t, color = if (on) Acc else Txt, fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
            }
        }
    }
}

/** What shows on the map: what every app has, and [own]. who: who knows who hears you, "" = nobody. */
@Composable
internal fun BoxScope.MapSwitches(close: () -> Unit, who: String = "PSK Reporter", own: @Composable () -> Unit) {
    Box(Modifier.fillMaxSize().padding(bottom = LEGEND.dp).pointerInput(Unit) { detectTapGestures { close() } })
    val l = MapLook.layers
    val psk by Ft8Heard.on.collectAsState()
    Column(Modifier.align(Alignment.BottomEnd).padding(end = 8.dp, bottom = (LEGEND + 6).dp).width(270.dp).glass(14).background(Color(0xE60A0E1A))
        .pointerInput(Unit) { detectTapGestures { } }.padding(8.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
        val wide = Modifier.fillMaxWidth()
        if (who.isNotEmpty()) Toggle("Who hears me", psk, wide, sub = who) { Ft8Heard.setOn(it) }
        Toggle("Heat map", l.heat, wide, sub = "where signals come from") { MapLook.set(l.copy(heat = it)) }
        own()
        Toggle("Signal columns", l.columns, wide, sub = "in 3D") { MapLook.set(l.copy(columns = it)) }
        Toggle("Moving lights", l.motion, wide) { MapLook.set(l.copy(motion = it)) }
    }
}

/** Moved by finger in a strip, where there's no World / Auto / Close: the way back. */
@Composable
internal fun MapBack(state: WorldMapState, modifier: Modifier) {
    Box(modifier.padding(6.dp).clip(RoundedCornerShape(5.dp)).background(Dark)
        .border(1.dp, Color(0x4DFFFFFF), RoundedCornerShape(5.dp)).clickable { state.mode = MapMode.AUTO }.padding(horizontal = 14.dp, vertical = 6.dp)) {
        Text("Auto", color = Txt, fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
    }
}
