// droidHPSDR - GPL v3 or later.
//
// M8, deskHPSDR's Extras menu as one Spots page (Randal, 2026-12-07: pictures U2 the calls on the
// spectrum, U6 what a tapped one says, U8 the page, U9 the list over the waterfall; a tap also sets
// the mode). The engine is SpotFeed.kt; this is the settings, the connections and the screens.
//
// The connections go out over the phone's internet (WiFi or mobile data): the app itself is bound to
// the radio's Ethernet (RadioService), which has none.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.net.Inet4Address
import java.net.InetSocketAddress
import java.net.Socket
import kotlin.math.abs
import kotlin.math.hypot

internal object Spots {
    // deskHPSDR's defaults (radio.c)
    private const val CLUSTER_HOST = "dx.da0bcc.de"
    private const val CLUSTER_PORT = 7300
    private const val RBN_HOST = "telnet.reversebeacon.net"
    private const val RBN_PORT = 7000

    private lateinit var prefs: SharedPreferences
    private lateinit var appCtx: Context
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    val cluster = MutableStateFlow(false)
    val rbn = MutableStateFlow(false)
    val rbnCw = MutableStateFlow(true)
    val rbnRtty = MutableStateFlow(true)
    val rbnCq = MutableStateFlow(true)
    val call = MutableStateFlow("")
    val clusterHost = MutableStateFlow(CLUSTER_HOST)
    val clusterPort = MutableStateFlow(CLUSTER_PORT)
    val rbnHost = MutableStateFlow(RBN_HOST)
    val rbnPort = MutableStateFlow(RBN_PORT)
    val lifeMin = MutableStateFlow(15)
    val rows = MutableStateFlow(6)
    val tapMode = MutableStateFlow(true)      // a tap also sets the mode

    /** live: all spots by frequency, the connections, the last one tapped, the cluster's own text */
    val list = MutableStateFlow<List<Spot>>(emptyList())
    val clusterState = MutableStateFlow(LinkState.OFF)
    val rbnState = MutableStateFlow(LinkState.OFF)
    val tapped = MutableStateFlow<Pair<Spot, Long>?>(null)
    val text = MutableStateFlow<List<String>>(emptyList())

    private val store = SpotStore()
    private var clusterLink: LineLink? = null
    private var rbnLink: LineLink? = null

    /** The clock the spots' ages are measured on. */
    fun now() = SystemClock.elapsedRealtime()

    fun init(ctx: Context) {
        appCtx = ctx.applicationContext
        prefs = ctx.getSharedPreferences("spots", Context.MODE_PRIVATE)
        cluster.value = prefs.getBoolean("cluster", false)
        rbn.value = prefs.getBoolean("rbn", false)
        rbnCw.value = prefs.getBoolean("rbnCw", true)
        rbnRtty.value = prefs.getBoolean("rbnRtty", true)
        rbnCq.value = prefs.getBoolean("rbnCq", true)
        call.value = prefs.getString("call", "") ?: ""
        clusterHost.value = prefs.getString("clusterHost", CLUSTER_HOST) ?: CLUSTER_HOST
        clusterPort.value = prefs.getInt("clusterPort", CLUSTER_PORT)
        rbnHost.value = prefs.getString("rbnHost", RBN_HOST) ?: RBN_HOST
        rbnPort.value = prefs.getInt("rbnPort", RBN_PORT)
        lifeMin.value = prefs.getInt("lifeMin", 15)
        rows.value = prefs.getInt("rows", 6)
        tapMode.value = prefs.getBoolean("tapMode", true)
        scope.launch {
            while (true) {
                sync()   // the radio started or stopped
                val l = store.list(now())
                if (l != list.value) list.value = l
                delay(1000)
            }
        }
    }

    // ---- settings ----

    private fun put(flow: MutableStateFlow<Boolean>, key: String, v: Boolean) {
        flow.value = v
        prefs.edit().putBoolean(key, v).apply()
        if (key == "cluster" || key == "rbn") scope.launch { sync() }
    }
    fun setCluster(v: Boolean) = put(cluster, "cluster", v)
    fun setRbn(v: Boolean) = put(rbn, "rbn", v)
    fun setRbnCw(v: Boolean) = put(rbnCw, "rbnCw", v)
    fun setRbnRtty(v: Boolean) = put(rbnRtty, "rbnRtty", v)
    fun setRbnCq(v: Boolean) = put(rbnCq, "rbnCq", v)
    fun setTapMode(v: Boolean) = put(tapMode, "tapMode", v)
    fun setLifeMin(v: Int) { lifeMin.value = v; prefs.edit().putInt("lifeMin", v).apply() }
    fun setRows(v: Int) { rows.value = v.coerceIn(1, 10); prefs.edit().putInt("rows", rows.value).apply() }

    private fun putText(flow: MutableStateFlow<String>, key: String, v: String) {
        if (v == flow.value) return
        flow.value = v
        prefs.edit().putString(key, v).apply()
    }
    fun setCall(v: String) = putText(call, "call", v)
    fun setClusterHost(v: String) = putText(clusterHost, "clusterHost", v.ifEmpty { CLUSTER_HOST })
    fun setRbnHost(v: String) = putText(rbnHost, "rbnHost", v.ifEmpty { RBN_HOST })
    private fun putPort(flow: MutableStateFlow<Int>, key: String, v: Int) {
        if (v !in 1..65535 || v == flow.value) return
        flow.value = v
        prefs.edit().putInt(key, v).apply()
    }
    fun setClusterPort(v: Int) = putPort(clusterPort, "clusterPort", v)
    fun setRbnPort(v: Int) = putPort(rbnPort, "rbnPort", v)

    fun clear() { store.clear(); list.value = emptyList() }

    // ---- the connections ----

    /** Makes the connections what the settings say: on while the radio (or the demo) is, as in deskHPSDR. */
    @Synchronized
    private fun sync() {
        val radio = Radio.status.value.phase != Phase.IDLE
        val me = call.value
        clusterLink = sync(clusterLink, cluster.value, radio, clusterState, SpotSource.CLUSTER, "${clusterHost.value}:${clusterPort.value}:$me") {
            LineLink(it, me, 15 * 60_000, connector(clusterHost.value, clusterPort.value), { s -> clusterState.value = s }, ::clusterText,
                { l -> DxLine.parse(l)?.let { d -> store.add(d, SpotSource.CLUSTER, now(), lifeMin.value * 60_000L) } })
        }
        rbnLink = sync(rbnLink, rbn.value, radio, rbnState, SpotSource.RBN, "${rbnHost.value}:${rbnPort.value}:$me") {
            LineLink(it, me, 2 * 60_000, connector(rbnHost.value, rbnPort.value), { s -> rbnState.value = s }, {}, ::rbnLine)
        }
    }

    private fun sync(
        link: LineLink?, on: Boolean, radio: Boolean, state: MutableStateFlow<LinkState>, source: SpotSource, key: String, make: (String) -> LineLink,
    ): LineLink? {
        val want = on && radio && call.value.isNotEmpty()
        if (link != null && want && link.key == key) return link
        link?.stop()
        if (!on) store.remove(source)
        if (!want) {
            state.value = if (on && call.value.isEmpty()) LinkState.NEEDS_CALL else LinkState.OFF
            return null
        }
        return make(key).also { it.start() }
    }

    /** A connection over a network that has the internet: the app's own one may be the radio's Ethernet. */
    internal fun connector(host: String, port: Int): () -> Socket = {
        val net = internet() ?: throw NoInternet()
        val a = net.getAllByName(host).let { l -> l.firstOrNull { it is Inet4Address } ?: l.first() }
        net.socketFactory.createSocket().also { s ->
            try { s.connect(InetSocketAddress(a, port), 10_000) } catch (e: Exception) { s.close(); throw e }
        }
    }

    private fun internet(): Network? {
        val cm = appCtx.getSystemService(ConnectivityManager::class.java)
        fun caps(n: Network) = cm.getNetworkCapabilities(n)?.takeIf {
            it.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) && it.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
        }
        cm.activeNetwork?.let { if (caps(it) != null) return it }
        @Suppress("DEPRECATION") val all = cm.allNetworks.filter { caps(it) != null }
        return all.firstOrNull { caps(it)?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true } ?: all.firstOrNull()
    }

    private fun rbnLine(l: String) {
        val d = DxLine.parse(l) ?: return
        val ok = when (d.rbnMode) { "CW" -> rbnCw.value; "RTTY" -> rbnRtty.value; else -> false }
        if (ok && (d.cq || !rbnCq.value)) store.add(d, SpotSource.RBN, now(), lifeMin.value * 60_000L)
    }

    /** The cluster's text for its window: the last line may not be finished yet (a question it asks). */
    private fun clusterText(t: String) {
        val clean = t.replace("\r\n", "\n").replace('\r', '\n').filter { it >= ' ' || it == '\n' }
        text.update { was -> (was.dropLast(1) + ((was.lastOrNull() ?: "") + clean).split('\n')).takeLast(300) }
    }

    fun command(c: String) {
        val l = synchronized(this) { clusterLink }
        scope.launch {
            clusterText("> $c\n")   // before its answer
            if (l?.send(c) != true) clusterText("[not connected]\n")
        }
    }

    /** Radio's poll: spots a TCI program sent (tci.c's spot, spot_delete, spot_clear). */
    fun pollTci() {
        for (l in engine.spotsTake().lines()) {
            val p = l.split('|')
            if (p.size != 3) continue
            val call = p[2].uppercase().take(15)   // as the cluster's
            when (p[0]) {
                "A" -> if (call.isNotEmpty()) store.add(DxLine(call, p[1].toLong(), "", ""), SpotSource.TCI, now(), lifeMin.value * 60_000L)
                "D" -> store.remove(call)
                "C" -> store.clear()
            }
        }
    }

    // ---- using them ----

    /** The spectrum's own tuning still under way: stopped first (SpectrumOverlay; the screen's thread, as tap()). */
    var beforeTune: () -> Unit = {}

    /** Tune to a spot, and show what is known about it. */
    fun tap(s: Spot) {
        beforeTune()
        val st = Radio.status.value
        val why = when {
            Tx.v.value[Tx.ON_AIR] != 0.0 -> "Not while transmitting"
            st.locked -> "The VFO is locked"
            !Radio.canTune(s.hz) -> "%.1f MHz: the radio doesn't go there".format(s.hz / 1e6)
            else -> ""
        }
        if (why.isNotEmpty()) { Tx.note.value = why to System.currentTimeMillis(); return }
        val t = if (tapMode.value) SpotMode.of(s, BandPlan.segmentAt(Radio.region.value, s.hz)?.kind, st.mode) else SpotTune(s.hz, null)
        Radio.tune(t.hz.toDouble(), exact = true)
        if (t.mode != null && t.mode != st.shown) Radio.setMode(t.mode)
        tappedDial = t.hz
        tapped.value = s to now()
    }

    private var tappedDial = 0L

    /** The radio is on this spot: at its frequency, or where a tap on it tuned (RTTY, FT8: beside it). [last]: the last one tapped. */
    fun tuned(s: Spot, freq: Long, last: Spot?): Boolean {
        if (abs(s.hz - freq) <= 150) return true
        val t = last ?: return false
        return freq == tappedDial && t.call == s.call && abs(t.hz - s.hz) <= SpotStore.SAME_HZ
    }

    /** The spots on the band [freq] is in (off the bands: the ones in view), the newest first. */
    fun here(l: List<Spot>, freq: Long): List<Spot> {
        val b = BandPlan.band(freq)
        val half = (Radio.span.value / 2).toLong()
        val r = if (b != null) b.loHz..b.hiHz else freq - half..freq + half
        return l.filter { it.hz in r }.sortedByDescending { it.added }
    }

    // where the calls were drawn last, for taps (the screen's thread only)
    private val hits = ArrayList<Pair<Rect, Spot>>()

    /** The call at [p], or within a fingertip of it. */
    fun at(p: Offset, reach: Float): Spot? {
        var best: Spot? = null
        var bestD = reach
        for ((r, s) in hits) {
            val d = hypot(maxOf(r.left - p.x, 0f, p.x - r.right), maxOf(r.top - p.y, 0f, p.y - r.bottom))
            if (d < bestD) { bestD = d; best = s }
        }
        return best
    }

    /** U2: the calls on the spectrum, each on a line down to its signal. Calls that don't fit are left out (zoom in). */
    fun DrawScope.drawSpots(measurer: TextMeasurer, all: List<Spot>, freq: Long, lo: Double, span: Double, splitY: Float, maxRows: Int, last: Spot?) {
        hits.clear()
        if (all.isEmpty()) return
        val top = 84.dp.toPx(); val bottom = splitY - 12.dp.toPx()
        val h = 21.dp.toPx(); val pitch = 25.dp.toPx()
        val fit = minOf(maxRows, ((bottom - top - 8.dp.toPx() - h) / pitch).toInt() + 1)
        if (bottom - top < h + 8.dp.toPx() || fit < 1) return
        val hzpx = span / size.width
        fun on(s: Spot) = tuned(s, freq, last)
        // some way past the edges too, so the rows don't jump as calls come into view
        val first = all.binarySearchBy((lo - span / 4).toLong()) { it.hz }.let { if (it < 0) -it - 1 else it }
        val view = all.subList(first, all.size).takeWhile { it.hz < lo + span * 1.25 }
            .sortedWith(compareByDescending<Spot> { on(it) }.thenByDescending { it.source.priority }.thenBy { it.added }).take(250)
        val t = view.map { measurer.measure(it.call, TextStyle(fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold), maxLines = 1) }
        val xs = FloatArray(view.size) { ((view[it].hz - lo) / hzpx).toFloat() }
        val ws = FloatArray(view.size) { t[it].size.width + 18.dp.toPx() }
        val row = SpotRows.place(xs, ws, fit, 2.dp.toPx())
        val shown = view.indices.filter { row[it] >= 0 && xs[it] + ws[it] / 2 > 0 && xs[it] - ws[it] / 2 < size.width }
        for (i in shown) {
            val y = top + row[i] * pitch + h
            val c = color(view[i].source)
            drawLine(Brush.verticalGradient(listOf(c.copy(alpha = 0.55f), c.copy(alpha = 0f)), y, bottom), Offset(xs[i], y), Offset(xs[i], bottom), 1.dp.toPx())
        }
        for (i in shown) {
            val s = view[i]
            val c = color(s.source)
            val r = Rect(Offset(xs[i] - ws[i] / 2, top + row[i] * pitch), Size(ws[i], h))
            drawRoundRect(if (on(s)) c else Color(0xD2080E1C), r.topLeft, r.size, CornerRadius(h / 2))
            if (!on(s)) drawRoundRect(c.copy(alpha = 0.4f), r.topLeft, r.size, CornerRadius(h / 2), style = Stroke(1.dp.toPx()))
            drawText(t[i], if (on(s)) Color(0xFF081020) else c, Offset(xs[i] - t[i].size.width / 2f, r.top + (h - t[i].size.height) / 2))
            hits += r to s
        }
    }

    /** deskHPSDR's colours. */
    fun color(s: SpotSource) = when (s) {
        SpotSource.CLUSTER -> Color.White
        SpotSource.RBN -> Color(0xFFFFE600)
        SpotSource.TCI -> Color(0xFFFF5CFF)
    }
}

private fun ago(s: Spot, now: Long): String {
    val m = (now - s.heard) / 60_000
    return if (m < 1) "now" else if (m < 60) "$m min" else "${m / 60} h"
}

private fun kHz(hz: Long) = "%.1f".format(hz / 1000.0)

// ---------------------------------------------------------------- over the spectrum

/** U6: what is known about the spot just tapped, for a few seconds. */
@Composable
internal fun SpotCard(modifier: Modifier) {
    val tapped by Spots.tapped.collectAsState()
    var shown by remember { mutableStateOf<Spot?>(null) }
    var visible by remember { mutableStateOf(false) }
    LaunchedEffect(tapped) {
        val (s, t) = tapped ?: return@LaunchedEffect
        val left = 5000 - (Spots.now() - t)
        if (left <= 0) return@LaunchedEffect   // the screen came back long after
        shown = s
        visible = true
        delay(left)
        visible = false
    }
    val s = shown ?: return
    AnimatedVisibility(visible, modifier, enter = fadeIn(tween(120)), exit = fadeOut(tween(400))) {
        Column(Modifier.width(300.dp).glass().background(Color(0xB80A0E1A)).clickable { visible = false }.padding(horizontal = 14.dp, vertical = 10.dp)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text(s.call, color = Txt, fontSize = 20.sp, fontWeight = FontWeight.Bold)
                val a = ago(s, Spots.now())
                Text("${s.source.label} · ${if (a == "now") a else "$a ago"}", color = Dim, fontSize = 11.sp)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("${kHz(s.hz)} kHz", color = Txt, fontSize = 13.sp)
                if (s.by.isNotEmpty()) Text("heard by ${s.by}", color = Dim, fontSize = 13.sp)
            }
            if (s.comment.isNotEmpty()) Text(s.comment, color = Color(0xFFFFD08A), fontSize = 12.5.sp)
        }
    }
}

/** The spots to show in a list, refreshed only every 3 s: rows that jump can't be tapped. */
@Composable
private fun calmly(pick: (List<Spot>) -> List<Spot>, vararg keys: Any?): List<Spot> {
    val f by rememberUpdatedState(pick)
    var l by remember(*keys) { mutableStateOf(pick(Spots.list.value)) }
    LaunchedEffect(*keys) { while (true) { delay(3000); l = f(Spots.list.value) } }
    return l
}

/** U9: the band's spots over the waterfall. */
@Composable
internal fun SpotList(modifier: Modifier, close: () -> Unit) {
    val freq by Radio.freq.collectAsState()
    val band = BandPlan.band(freq)?.name
    val l = calmly({ Spots.here(it, Radio.freq.value) }, band)
    Column(modifier.width(266.dp).heightIn(max = 244.dp).glass().background(Color(0xA80A0E1A)).clickable(enabled = false) {}.padding(horizontal = 10.dp, vertical = 8.dp)) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            Text("Spots · ${band ?: "in view"}", color = Txt, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
            Text("✕", color = Dim, fontSize = 14.sp, modifier = Modifier.clip(CircleShape).clickable(onClick = close).padding(horizontal = 10.dp, vertical = 4.dp))
        }
        if (l.isEmpty()) Text(emptyText(), color = Dim, fontSize = 12.sp, modifier = Modifier.padding(vertical = 8.dp))
        LazyColumn(verticalArrangement = Arrangement.spacedBy(3.dp)) { items(l) { SpotRow(it, freq, wide = false) } }
    }
}

private fun emptyText() = when {
    !Spots.cluster.value && !Spots.rbn.value -> "Turn on the DX cluster or the Reverse Beacon"
    Spots.call.value.isEmpty() -> "Enter your callsign first"
    else -> "No spots yet"
}

@Composable
private fun SpotRow(s: Spot, freq: Long, wide: Boolean) {
    val tapped by Spots.tapped.collectAsState()   // two FT8 calls share a dial: the frequency alone wouldn't tell
    val on = Spots.tuned(s, freq, tapped?.first)
    Row(
        Modifier.fillMaxWidth().height(31.dp).clip(RoundedCornerShape(9.dp)).background(if (on) Color(0x2E3FD0FF) else Color(0x0AFFFFFF))
            .clickable { Spots.tap(s) }.padding(horizontal = 9.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        Box(Modifier.width(4.dp).height(15.dp).clip(RoundedCornerShape(2.dp)).background(Spots.color(s.source)))
        Text(s.call, color = Txt, fontSize = 13.5.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.width(78.dp))
        Text(kHz(s.hz), color = Txt, fontSize = 12.5.sp, maxLines = 1, modifier = Modifier.width(58.dp))
        if (wide) Text(s.comment, color = Dim, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        else Spacer(Modifier.weight(1f))
        Text(ago(s, Spots.now()), color = Dim, fontSize = 10.5.sp, maxLines = 1)
    }
}

// ---------------------------------------------------------------- the page (U8)

private enum class SpotView { LIST, SETUP, CLUSTER }

@Composable
internal fun SpotsSheet() {
    var view by remember { mutableStateOf(SpotView.LIST) }
    BackHandler(enabled = view != SpotView.LIST) { view = SpotView.LIST }
    when (view) {
        SpotView.LIST -> SpotsMain { view = it }
        SpotView.SETUP -> SpotsSetup { view = SpotView.LIST }
        SpotView.CLUSTER -> ClusterWindow { view = SpotView.LIST }
    }
}

@Composable
private fun SpotsMain(open: (SpotView) -> Unit) {
    val freq by Radio.freq.collectAsState()
    val cluster by Spots.cluster.collectAsState()
    val rbn by Spots.rbn.collectAsState()
    val cw by Spots.rbnCw.collectAsState()
    val rtty by Spots.rbnRtty.collectAsState()
    val cq by Spots.rbnCq.collectAsState()
    val life by Spots.lifeMin.collectAsState()
    val rows by Spots.rows.collectAsState()
    var tab by remember { mutableStateOf(0) }
    val band = BandPlan.band(freq)?.name
    val l = calmly({ all ->
        when (tab) {
            0 -> Spots.here(all, Radio.freq.value)
            2 -> all.filter { it.source == SpotSource.CLUSTER }.sortedByDescending { it.added }
            3 -> all.filter { it.source == SpotSource.RBN }.sortedByDescending { it.added }
            else -> all.sortedByDescending { it.added }
        }
    }, tab, band)
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        SheetTitle("Spots")
        Text("tap a call to tune to it", color = Dim, fontSize = 11.sp)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1.45f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Seg(listOf("This band", "All bands", "DX cluster", "RBN"), tab) { tab = it }
            if (l.isEmpty()) Text(emptyText(), color = Dim, fontSize = 12.sp, modifier = Modifier.padding(8.dp))
            LazyColumn(Modifier.height(212.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) { items(l) { SpotRow(it, freq, wide = true) } }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            val finder by Finder.on.collectAsState()
            val found by Finder.list.collectAsState()
            SwitchRow("Find digital modes", if (!finder) "names what's on the spectrum, by listening" else if (!Radio.running) "starts with the radio" else if (found.isEmpty()) "listening: nothing named yet" else "named on the waterfall, where they were heard; tap one to go there", finder) { Finder.setOn(it) }
            SwitchRow("DX cluster", stateText(cluster, Spots.clusterState.collectAsState().value, "stations other hams report"), cluster) {
                Spots.setCluster(it)
                if (it && Spots.call.value.isEmpty()) open(SpotView.SETUP)
            }
            SwitchRow("Reverse Beacon", stateText(rbn, Spots.rbnState.collectAsState().value, "automatic receivers around the world"), rbn) {
                Spots.setRbn(it)
                if (it && Spots.call.value.isEmpty()) open(SpotView.SETUP)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                Toggle("CW", cw, Modifier.weight(1f), enabled = rbn) { Spots.setRbnCw(it) }
                Toggle("RTTY", rtty, Modifier.weight(1f), enabled = rbn) { Spots.setRbnRtty(it) }
            }
            Toggle("Only CQ", cq, Modifier.fillMaxWidth(), enabled = rbn) { Spots.setRbnCq(it) }
            Label("CALLS STAY FOR (Reverse Beacon: 1 minute)")
            val lives = listOf(5, 15, 30, 60, 720)
            Seg(listOf("5 m", "15 m", "30 m", "1 h", "12 h"), lives.indexOf(life)) { Spots.setLifeMin(lives[it]) }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("Rows on the spectrum", color = Dim, fontSize = 11.sp, modifier = Modifier.weight(1f))
                SmallButton("−") { Spots.setRows(rows - 1) }
                Text("$rows", color = Txt, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center, modifier = Modifier.width(20.dp))
                SmallButton("+") { Spots.setRows(rows + 1) }
            }
            SmallButton("Callsign and addresses ›", Modifier.fillMaxWidth()) { open(SpotView.SETUP) }
            SmallButton("Cluster window ›", Modifier.fillMaxWidth()) { open(SpotView.CLUSTER) }
        }
    }
}

@Composable
private fun stateText(on: Boolean, s: LinkState, off: String): String {
    if (!on) return off
    return when (s) {
        LinkState.OFF -> "starts with the radio"
        LinkState.NEEDS_CALL -> "needs your callsign, below"
        LinkState.CONNECTING -> "connecting"
        LinkState.CONNECTED -> "connected"
        LinkState.NO_INTERNET -> "no internet: WiFi or mobile data"
        LinkState.FAILED -> "not connected, trying again soon"
    }
}

@Composable
private fun SubTitle(t: String, right: String, back: () -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.clip(RoundedCornerShape(8.dp)).clickable(onClick = back).padding(end = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("‹  ", color = Acc, fontSize = 20.sp)
            SheetTitle(t)
        }
        Text(right, color = Dim, fontSize = 11.sp)
    }
}

@Composable
private fun SpotsSetup(back: () -> Unit) {
    val call by Spots.call.collectAsState()
    val ch by Spots.clusterHost.collectAsState()
    val cp by Spots.clusterPort.collectAsState()
    val rh by Spots.rbnHost.collectAsState()
    val rp by Spots.rbnPort.collectAsState()
    val tapMode by Spots.tapMode.collectAsState()
    val host = { t: String -> t.filter { it.code in 33..126 }.take(63) }
    val port = { t: String -> t.filter { it in '0'..'9' }.take(5) }
    SubTitle("Spots: callsign and addresses", "both ask for your callsign when they connect", back)
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            SpotField("Your callsign", call, caps = true, clean = { t -> t.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' || it == '/' || it == '-' }.take(15) }) { Spots.setCall(it) }
            SwitchRow("A tap also sets the mode", "CW, sideband or digital, from the spot or the band plan", tapMode) { Spots.setTapMode(it) }
            SmallButton("Clear all spots", Modifier.fillMaxWidth()) { Spots.clear() }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            SpotField("DX cluster", ch, clean = host) { Spots.setClusterHost(it) }
            SpotField("DX cluster port", "$cp", number = true, clean = port) { t -> t.toIntOrNull()?.let { Spots.setClusterPort(it) } }
            SpotField("Reverse Beacon", rh, clean = host) { Spots.setRbnHost(it) }
            SpotField("Reverse Beacon port", "$rp", number = true, clean = port) { t -> t.toIntOrNull()?.let { Spots.setRbnPort(it) } }
        }
    }
}

/** A text setting, taken over when done typing, not at every letter (each change connects anew). leave: also by leaving
 *  it without Done. live: every letter counts at once, for a box with a button under it (a tap on that doesn't end the typing). */
@Composable
internal fun SpotField(label: String, value: String, number: Boolean = false, caps: Boolean = false, clean: (String) -> String, leave: () -> Boolean = { true }, live: Boolean = false, set: (String) -> Unit) {
    var text by remember(value) { mutableStateOf(value) }
    val focus = LocalFocusManager.current
    // what wasn't taken (a port that isn't one) goes back to what it was; a change comes back as a new value
    val apply by rememberUpdatedState { done: Boolean -> if (text != value) { if (done || leave()) set(text); text = value } }
    DisposableEffect(Unit) { onDispose { apply(false) } }
    // a tap anywhere on the row types (Randal, 2026-12-15: only the text line took taps, a thin strip when empty)
    val fr = remember { FocusRequester() }
    val kb = LocalSoftwareKeyboardController.current
    Row(
        Modifier.fillMaxWidth().height(48.dp).clip(RoundedCornerShape(10.dp)).background(Color(0xFF0F1624))
            .border(1.dp, Line, RoundedCornerShape(10.dp)).clickable { fr.requestFocus(); kb?.show() }.padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(label, color = Dim, fontSize = 11.sp, maxLines = 1)
        BasicTextField(
            value = text, onValueChange = { text = clean(it); if (live) set(text) }, singleLine = true,
            textStyle = TextStyle(color = Txt, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.End),
            cursorBrush = SolidColor(Acc),
            keyboardOptions = KeyboardOptions(
                capitalization = if (caps) KeyboardCapitalization.Characters else KeyboardCapitalization.None, autoCorrectEnabled = false,
                keyboardType = if (number) KeyboardType.Number else if (caps) KeyboardType.Text else KeyboardType.Uri, imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(onDone = { apply(true); focus.clearFocus() }),
            modifier = Modifier.weight(1f).fillMaxHeight().focusRequester(fr).onFocusChanged { if (!it.isFocused) apply(false) },
            decorationBox = { field ->
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterEnd) {
                    if (text.isEmpty()) Text("tap to type", color = Dim.copy(alpha = 0.5f), fontSize = 13.sp)
                    field()
                }
            },
        )
    }
}

/** U10: the DX cluster's own text, and a line to type commands on. */
@Composable
private fun ClusterWindow(back: () -> Unit) {
    val lines by Spots.text.collectAsState()
    val host by Spots.clusterHost.collectAsState()
    val on by Spots.cluster.collectAsState()
    val state by Spots.clusterState.collectAsState()
    var cmd by remember { mutableStateOf("") }
    val scroll = rememberLazyListState()
    // stay at the end, unless scrolled up to read
    val atEnd = !scroll.canScrollForward
    LaunchedEffect(lines) { if (atEnd && lines.isNotEmpty()) scroll.scrollToItem(lines.size - 1) }
    val send = { if (cmd.isNotBlank()) { Spots.command(cmd.trim()); cmd = "" } }
    SubTitle("DX cluster", "$host · ${if (on) stateText(true, state, "") else "off"}", back)
    Box(Modifier.fillMaxWidth().height(190.dp).clip(RoundedCornerShape(10.dp)).background(Color(0x80000000)).padding(horizontal = 12.dp, vertical = 8.dp)) {
        if (lines.isEmpty()) Text(if (on) "Nothing from the cluster yet" else "Turn on the DX cluster first", color = Dim, fontSize = 12.sp)
        LazyColumn(Modifier.fillMaxSize(), scroll) {
            items(lines) {
                Text(it, color = if (it.startsWith("DX de ")) Txt else Dim, fontSize = 11.sp, fontFamily = FontFamily.Monospace, maxLines = 2)
            }
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(
            Modifier.weight(1f).height(38.dp).clip(RoundedCornerShape(10.dp)).background(Color(0xFF0F1624)).border(1.dp, Line, RoundedCornerShape(10.dp))
                .padding(horizontal = 12.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            if (cmd.isEmpty()) Text("Type a cluster command, e.g. sh/dx 20", color = Dim.copy(alpha = 0.6f), fontSize = 13.sp)
            BasicTextField(
                value = cmd, onValueChange = { t -> cmd = t.filter { it.code in 32..126 }.take(120) }, singleLine = true,
                textStyle = TextStyle(color = Txt, fontSize = 14.sp), cursorBrush = SolidColor(Acc),
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Send),
                keyboardActions = KeyboardActions(onSend = { send() }), modifier = Modifier.fillMaxWidth(),
            )
        }
        SmallButton("Send", on = true) { send() }
    }
}
