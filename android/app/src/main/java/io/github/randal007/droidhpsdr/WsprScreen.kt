// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import java.time.Instant
import java.time.ZoneOffset
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

private enum class WsprBox { NONE, BAND, BEACON, MORE }
private val Panel = Color(0xFF080D17)

/** The WSPR screen, full size over the radio screen: as FT8's and JS8's. */
@Composable
internal fun WsprScreen(close: () -> Unit) {
    DisposableEffect(Unit) {
        Wspr.open()
        onDispose { Wspr.close() }
    }
    var box by remember { mutableStateOf(WsprBox.NONE) }
    BackHandler { close() }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            Wspr.poll()
            now = System.currentTimeMillis()
            delay(200)
        }
    }
    val version by Wspr.version
    val o by Wspr.opts.collectAsState()
    val view by Wspr.view.collectAsState()
    val freq by Radio.freq.collectAsState()
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) {
            awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
        })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            TopBar(freq, now, o, close) { box = it }
            when (view) {
                Wspr.View.LIST -> AudioWaterfall(AudioWaterfallState.wspr, Modifier.fillMaxWidth().height(110.dp), txHz = o.hz - 3, width = 6, slot = 120.0, edges = listOf(1400, 1600), txIn = 1402..1592, txSays = { (it + 3 + 2) / 5 * 5 }, onTx = { Wspr.set(o.copy(hz = it + 3)) },
                    onTap = { Wspr.set(o.copy(hz = it)) })
                Wspr.View.MAP -> WsprMap(Modifier.weight(1f).fillMaxWidth(), true, version, freq)
                Wspr.View.SPLIT -> WsprMap(Modifier.fillMaxWidth().height(150.dp), false, version, freq)
            }
            if (view != Wspr.View.MAP) SpotList(Modifier.weight(1f).fillMaxWidth().background(Panel), version, o, freq)
            Strip(o, now, version, freq) { box = WsprBox.BEACON }
            BottomRow(view) { box = it }
        }
        when (box) {
            WsprBox.NONE -> {}
            WsprBox.BAND -> BandBox(freq) { box = WsprBox.NONE }
            WsprBox.BEACON -> BeaconBox(o) { box = WsprBox.NONE }
            WsprBox.MORE -> MoreBox(o) { box = WsprBox.NONE }
        }
        AppAsk()
    } }
}

@Composable
private fun TopBar(freq: Long, now: Long, o: Wspr.Opts, close: () -> Unit, open: (WsprBox) -> Unit) {
    val b by Wspr.beacon.collectAsState()
    Row(
        Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
        Box(Modifier.size(28.dp).clip(RoundedCornerShape(8.dp)).background(Brush.linearGradient(listOf(WsprC, Color(0xFF0E7386)))),
            contentAlignment = Alignment.Center) { Text("WSPR", color = Color.White, fontSize = 7.5.sp, fontWeight = FontWeight.Bold) }
        val name = WsprText.bandName(freq)
        Tag("${if (name.isEmpty()) "" else "$name · "}${"%.4f".format(Locale.US, freq / 1e6)}", if (Wspr.off(freq) < 20) Acc else Amb, Modifier.clickable { open(WsprBox.BAND) })
        val st = Radio.status.collectAsState().value
        if (st.phase == Phase.RUNNING && st.mode != Modes.DIGU) Tag(Modes.name(st.mode), Amb)
        Tag("TX ${o.hz} Hz", Txt, Modifier.clickable { open(WsprBox.BEACON) })
        if (b.period > 0) Tag("beacon ${if (b.period == 1) "every slot" else "1 in ${b.period}"}", Grn, Modifier.clickable { open(WsprBox.BEACON) })
        if (o.upload) {
            val n = Wspr.net
            val can = WsprText.canReport(Wspr.me(), Wspr.grid())
            Tag(when {
                !can -> "WSPRnet: no callsign or grid"
                n.state == WsprNet.State.NO_INTERNET -> "WSPRnet: no internet"
                n.state == WsprNet.State.DOWN -> "WSPRnet can't be reached · ${n.waiting} wait"
                n.state == WsprNet.State.REFUSED -> "WSPRnet refused a spot"
                else -> "WSPRnet${if (n.sent > 0) " ${n.sent}" else ""}"
            }, if (can && n.state == WsprNet.State.OK) WsprC else Amb, Modifier.clickable { open(WsprBox.MORE) })
        }
        Spacer(Modifier.weight(1f))
        val clock = Wspr.clock
        when {
            st.phase != Phase.RUNNING -> Text("the radio isn't running", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            Wspr.muted -> Text("AF all the way down: nothing to decode", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            clock != null -> Text("the ${if (engine === Native) "phone's" else "server's"} clock seems %.1f s %s".format(Locale.US, abs(clock), if (clock > 0) "slow" else "fast"), color = Amb, fontSize = 11.5.sp, maxLines = 1)
        }
        val into = Math.floorMod(now, 120_000L)
        Text("${into / 1000} / 120", color = Dim, fontSize = 11.sp, maxLines = 1)
        Box(Modifier.width(96.dp).height(7.dp).clip(RoundedCornerShape(4.dp)).background(Color(0x1AFFFFFF))) {
            Box(Modifier.fillMaxHeight().fillMaxWidth(into / 120_000f).background(if (b.sending) Red else WsprC))
        }
        val utc = Instant.ofEpochMilli(now).atZone(ZoneOffset.UTC)
        Text("%02d:%02d:%02d".format(utc.hour, utc.minute, utc.second), color = Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium)
    }
}

/** By its callsign: the grid is on the screen already. */
private fun country(call: String) = MapData.place(call, "")?.where ?: ""

private val COLS = listOf(96, 62, 74, 62, 46, 46, 96)
private val NAMES = listOf("CALL", "GRID", "POWER", "Hz", "dB", "DT", "DISTANCE")

/** What was heard, slot by slot, the newest on top, the strongest first in each. A tap picks the station: where it is. */
@Composable
private fun SpotList(modifier: Modifier, version: Int, o: Wspr.Opts, freq: Long) {
    val ctx = LocalContext.current
    LaunchedEffect(Unit) { MapData.load(ctx) }              // the distances need it too
    val load = MapData.state
    val me = Spots.call.collectAsState().value
    val grid = Station.grid.collectAsState().value
    val rows = remember(version) {
        val by = Wspr.spots.groupBy { it.slot to it.dial }
        Wspr.slots.flatMap { s -> listOf<Any>(s) + (by[s.slot to s.dial] ?: emptyList()).sortedByDescending { it.snr } }
    }
    val home = remember(load, me, grid) { MapData.place(Wspr.me(), grid) }
    val hears = Wspr.hearers?.associateBy { it.call } ?: emptyMap()
    Column(modifier.padding(horizontal = 6.dp)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 3.dp)) {
            NAMES.forEachIndexed { i, t -> Text(t, color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp, textAlign = if (i in 3..5) TextAlign.End else TextAlign.Start, modifier = Modifier.width(COLS[i].dp).padding(end = if (i in 3..5) 14.dp else 0.dp)) }
            Text("WHERE", color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp)
        }
        if (rows.isEmpty()) Text("WSPR listens for two minutes at a time, from every even minute. What it hears shows here at the end of each.", color = Dim, fontSize = 12.sp, modifier = Modifier.padding(16.dp))
        else LazyColumn(Modifier.fillMaxSize(), state = atTop(Wspr.slots.firstOrNull()?.slot ?: 0L)) {
            items(rows) { r ->
                if (r is WsprSlot) Row(Modifier.fillMaxWidth().padding(top = 5.dp, bottom = 1.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("${WsprText.hhmm(r.slot)}  ${WsprText.bandName(r.dial).ifEmpty { "%.4f".format(Locale.US, r.dial / 1e6) }}", color = WsprC, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(start = 10.dp))
                    Text(when { r.sent -> "sent"; !r.heard -> "not heard whole"; r.count == 0 -> "nothing"; r.count == 1 -> "1 station"; else -> "${r.count} stations" }, color = if (r.sent) SentC else Dim, fontSize = 11.sp)
                    Box(Modifier.weight(1f).height(1.dp).background(Color(0x12FFFFFF)))
                } else if (r is WsprSpot) {
                    val call = WsprText.plain(r.call)
                    val p = remember(call, r.grid, load) { MapData.place(call, r.grid) }
                    val d = remember(home, p) { if (home != null && p != null) MapData.distance(home, p).first else null }
                    Row(Modifier.fillMaxWidth().height(24.dp).clip(RoundedCornerShape(7.dp)).background(if (Wspr.map.picked == call) Acc.copy(alpha = 0.2f) else Color.Transparent).clickable { Wspr.map.picked = call }.padding(horizontal = 10.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        @Composable fun cell(i: Int, t: String, c: Color = Txt, bold: Boolean = false) = Text(t, color = c, fontSize = 13.sp, fontWeight = if (bold) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1,
                            textAlign = if (i in 3..5) TextAlign.End else TextAlign.Start, modifier = Modifier.width(COLS[i].dp).padding(end = if (i in 3..5) 14.dp else 0.dp))
                        cell(0, r.call, if (call in hears) HearsC else Txt, true)
                        cell(1, r.grid)
                        cell(2, WsprText.power(r.dbm))
                        cell(3, "${r.hz.roundToInt()}", Dim)
                        cell(4, "${r.snr}".replace('-', '−'), if (r.snr >= -10) Grn else if (r.snr < -24) Amb else Txt)
                        cell(5, "%.1f".format(Locale.US, r.dt).replace('-', '−'), Dim)
                        cell(6, d?.let { (if (p?.approx == true) "≈" else "") + Wspr.far(it) } ?: "")
                        Text(remember(call, load) { country(call) }, color = Dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    }
                }
            }
        }
    }
}

/** One line of what's going on: sending, waiting to, a notice, the station you tapped, or what was heard. A tap opens the beacon. */
@Composable
private fun Strip(o: Wspr.Opts, now: Long, version: Int, freq: Long, open: () -> Unit) {
    val b by Wspr.beacon.collectAsState()
    val note by Wspr.note.collectAsState()
    Row(Modifier.fillMaxWidth().height(28.dp).background(if (b.sending) Color(0xFF4A1016) else if (b.period > 0) Color(0xFF241016) else Color(0xFF0B101C)).clickable(onClick = open).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        val into = (now / 1000 - b.slot).toInt()
        when {
            b.sending -> {
                val tx = Tx.v.collectAsState().value
                Text("▲ ${b.text} dBm · ${WsprText.mw(b.mw)}", color = Color.White, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.weight(1f))
                Text("%d s more · %.2f W · SWR %.1f".format(Locale.US, (112 - into).coerceIn(0, 112), tx[Tx.FWD], tx[Tx.SWR]), color = if (tx[Tx.HIGH_SWR] != 0.0) Red else Txt, fontSize = 11.5.sp, maxLines = 1)
                Mini("Stop", Red) { Wspr.start(false) }
            }
            now - note.second < 8000 && note.first.isNotEmpty() -> Text(note.first, color = Amb, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            b.period > 0 -> {
                val left = (b.slot - now / 1000).coerceAtLeast(0)
                Text(if (b.why == 32) AppTx.why(32, o.hz, "WSPR") else "The beacon sends at ${WsprText.hhmm(b.slot)}, in ${left / 60}:%02d".format(left % 60) + " · ${o.hz} Hz · ${WsprText.mw(b.mw)}" + if (o.report >= 0) ", says ${WsprText.power(b.dbm)}" else "",
                    color = Txt, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Mini("Off", Red) { Wspr.start(false) }
            }
            else -> {
                val pick = Wspr.map.picked
                val s = remember(version, pick) { pick?.let { c -> Wspr.spots.firstOrNull { WsprText.plain(it.call) == c } } }
                val home = MapData.place(Wspr.me(), Wspr.grid())
                val t = if (s != null) {
                    val p = MapData.place(pick!!, s.grid)
                    val d = if (home != null && p != null) MapData.distance(home, p).let { " · ${Wspr.far(it.first)} · az ${it.second.roundToInt() % 360}" } else ""
                    "$pick ${s.grid}${country(pick).let { if (it.isEmpty()) "" else " · $it" }}$d · heard ${Wspr.spots.count { WsprText.plain(it.call) == pick }}×, last ${WsprText.hhmm(s.slot)} at ${"${s.snr}".replace('-', '−')} dB with ${WsprText.power(s.dbm)}"
                } else {
                    val last = Wspr.slots.firstOrNull()
                    when {
                        Wspr.missed > 12 && Radio.status.collectAsState().value.phase == Phase.RUNNING -> "This slot began without us: listening to the whole of the next one"
                        last == null || Wspr.off(freq) > 300 -> if (Wspr.off(freq) > 300) "Not on a WSPR frequency: Band" else "Listening"
                        else -> "Listening · the last slot: ${last.count} station${if (last.count == 1) "" else "s"}"
                    }
                }
                Text(t, color = Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            }
        }
    }
}

@Composable
private fun BottomRow(view: Wspr.View, open: (WsprBox) -> Unit) {
    val b by Wspr.beacon.collectAsState()
    Row(
        Modifier.fillMaxWidth().height(48.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        Btn(if (b.period > 0) "Beacon ✓" else "Beacon", if (b.period > 0) Red else Acc, b.period > 0, Modifier.width(92.dp)) { open(WsprBox.BEACON) }
        SmallButton("•••") { open(WsprBox.MORE) }
        SmallButton("Clear") { Wspr.clear() }
        Spacer(Modifier.weight(1f))
        Row(Modifier.clip(RoundedCornerShape(10.dp)).background(Color(0x0FFFFFFF)).padding(2.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            Wspr.View.entries.forEach { v ->
                val on = v == view
                Text(v.label, color = if (on) Acc else Dim, fontSize = 12.sp, fontWeight = FontWeight.Medium,
                    modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(if (on) Acc.copy(alpha = 0.2f) else Color.Transparent)
                        .clickable { Wspr.setView(v) }.padding(horizontal = 14.dp, vertical = 8.dp))
            }
        }
        SmallButton("Band") { open(WsprBox.BAND) }
    }
}

@Composable
private fun BandBox(freq: Long, close: () -> Unit) = Page("Bands", close, 640) {
    Chips {
        WsprText.BANDS.forEach { q ->
            val on = abs(freq - q.hz) < 300
            Column(Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF)).border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp))
                .clickable { Wspr.tune(q.hz); close() }.padding(horizontal = 18.dp, vertical = 7.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(q.name, color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                Text("%.4f".format(Locale.US, q.hz / 1e6), color = Dim, fontSize = 10.5.sp)
            }
        }
    }
    Note("Another band switches the beacon off.")
}

@Composable
private fun BeaconBox(o: Wspr.Opts, close: () -> Unit) = Page("Beacon", close, 700, sub = "${Wspr.me().ifEmpty { "no callsign" }} ${Wspr.grid().take(4)}") {
    val b by Wspr.beacon.collectAsState()
    Chips {
        SmallButton("Off", on = b.period == 0) { Wspr.start(false) }
        // a tap on one switches it on: that's what sends
        Wspr.EVERY.forEach { (n, t) -> SmallButton(t, on = b.period == n) { Wspr.set(o.copy(every = n)); if (Wspr.beacon.value.period == 0) Wspr.start(true) } }
    }
    Note("Sends your call, grid and power for 111 s in one two-minute slot of that many, which one by chance. It goes off when you leave WSPR, change the band, or use PTT.")
    Head("POWER FROM THE RADIO")
    Chips { WsprText.POWERS.forEach { p -> SmallButton(WsprText.mw(p.toDouble()), on = o.mw == p) { Wspr.set(o.copy(mw = p)) } } }
    val d = Tx.v.collectAsState().value[Tx.DRIVE]
    Note((if (AppRadio.live() && d <= 0) "The drive is at 0: nothing goes out. " else if (b.mw > 0 && b.mw < o.mw - 0.5) "The drive gives no more than ${WsprText.mw(b.mw)}: that's what goes out. " else "") + "The drive (now ${Tx.driveLabel(d, false)}) is the most it can be, and isn't changed.")
    Head("THE MESSAGE SAYS")
    Chips {
        SmallButton("what the radio gives", on = o.report < 0) { Wspr.set(o.copy(report = -1)) }
        WsprText.REPORTS.forEach { r -> SmallButton(WsprText.power(r), on = o.report == r) { Wspr.set(o.copy(report = r)) } }
    }
    Note("With an amplifier behind the radio, pick what it puts out.")
    Setting("Frequency in the 200 Hz", o.hz.toDouble(), 1405f..1595f, 5.0, { "${it.roundToInt()} Hz" }) { Wspr.set(Wspr.opts.value.copy(hz = it.roundToInt())) }
}

@Composable
private fun MoreBox(o: Wspr.Opts, close: () -> Unit) {
    val ctx = LocalContext.current
    val who by Ft8Heard.on.collectAsState()
    var done by remember { mutableStateOf("") }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        val f = Wspr.file
        if (uri != null && f != null) done = try {
            (ctx.contentResolver.openOutputStream(uri, "wt") ?: throw java.io.IOException("no file")).use { out -> f.inputStream().use { it.copyTo(out) } }
            "saved"
        } catch (e: Exception) { "not saved: ${e.message}" }        // whatever the place it was sent to throws
    }
    Page("WSPR", close, 600) {
        Toggle("Report to WSPRnet", o.upload, Modifier.fillMaxWidth(), sub = "what you hear, with your callsign and grid") { Wspr.set(o.copy(upload = it)) }
        Toggle("Who hears me", who, Modifier.fillMaxWidth(), sub = "from WSPRnet's reports (wspr.live), the last hour") { Ft8Heard.setOn(it) }
        Toggle("Miles", o.miles, Modifier.fillMaxWidth()) { Wspr.set(o.copy(miles = it)) }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            val some = remember { Wspr.file?.exists() == true }
            SmallButton("Export the spots", enabled = some) { export.launch("wspr_spots.txt") }
            Text(done.ifEmpty { if (some) "" else "none kept yet" }, color = Dim, fontSize = 11.5.sp)
        }
        Note("Every spot is also kept on the phone, as WSJT-X's wspr_spots.txt.")
    }
}

/** What the map shows, by OpenX6100's rules (src/wspr_map.c): everyone heard on this band in the last hour, green, fading by
 *  eighths; blue, a line to who heard you; the farthest each way by name. */
private class WsprShown(val scene: MapScene, val heard: Map<String, WsprSpot>, val far: Pair<String, Double>?, val farYou: Pair<String, Double>?)

private fun shown(freq: Long, now: Long, hears: List<HeardYou>): WsprShown {
    val me = Wspr.me()
    val home = MapData.place(me, Station.grid.value)
    val mhz = WsprText.mhz(freq)
    val heard = LinkedHashMap<String, WsprSpot>()
    for (s in Wspr.spots) if (WsprText.mhz(s.dial) == mhz && now - s.slot < 3720) heard.putIfAbsent(WsprText.plain(s.call), s)
    val by = hears.associateBy { it.call }
    val places = HashMap<String, MapPlace>()
    for ((c, s) in heard) MapData.place(c, s.grid)?.let { places[c] = it }
    fun strength(snr: Int) = ((snr + 30) / 32f).coerceIn(0.05f, 1f)          // WSPR goes down to about -30
    fun most(l: Collection<Pair<String, MapPlace>>) = home?.let { h -> l.map { (c, p) -> c to MapData.distance(h, p).first }.maxByOrNull { it.second } }
    val far = most(places.toList())
    val farYou = most(hears.mapNotNull { y -> MapData.place(y.call, y.grid)?.let { y.call to it } })
    val marks = ArrayList<MapMark>()
    for ((c, s) in heard) {
        val p = places[c] ?: continue
        val alpha = 1f - 0.7f * ((now - s.slot).coerceIn(0, 3600) * 8 / 3600) / 8f
        val top = c == far?.first
        marks.add(MapMark(c, p, CqSq, alpha, if (top) 1 else 0, if (top) Txt else null, strength(s.snr), if (c in by) HearsC else null))
    }
    val links = ArrayList<MapLink>()
    val dim = if (hears.size <= 15) 1f else Math.pow(15.0 / hears.size, 0.65).toFloat()
    for (y in hears) {
        val p = MapData.place(y.call, y.grid) ?: continue
        if (y.call !in places) marks.add(MapMark(y.call, p, HearsC, 1f, if (y.call == farYou?.first) 1 else 0, if (y.call == farYou?.first) HearsC else null, strength(y.snr), heard = false))
        if (home != null) links.add(MapData.link(home, places[y.call] ?: p, HearsC.copy(alpha = (0.35f + 0.6f * strength(y.snr)) * dim), 1.2f))
    }
    return WsprShown(MapScene(home, me.ifEmpty { "you" }, MapData.continent(me, Station.grid.value), marks, links), heard, far, farYou)
}

@Composable
private fun WsprMap(modifier: Modifier, full: Boolean, version: Int, freq: Long) {
    val state = Wspr.map
    val load = MapData.state
    val me = Spots.call.collectAsState().value
    val grid = Station.grid.collectAsState().value
    val who by Ft8Heard.on.collectAsState()
    val hears = if (who) Wspr.hearers ?: emptyList() else emptyList()
    var tick by remember { mutableLongStateOf(0L) }          // they fade with no new ones too
    LaunchedEffect(Unit) { while (true) { delay(30_000); tick++ } }
    val shown = remember(version, tick, me, grid, freq, load, hears) { shown(freq, System.currentTimeMillis() / 1000, hears) }
    val scene = shown.scene
    val heardMe = remember(hears) { hears.associateBy { it.call } }
    var switches by remember { mutableStateOf(false) }
    fun db(v: Int) = "$v dB".replace('-', '−')
    Box(modifier.clipToBounds()) {
        WorldMap(state, if (full) scene else scene.copy(marks = scene.marks.map { it.copy(label = null) }), bottom = if (full) LEGEND else 0, small = !full) { m ->
            val s = shown.heard[m.id]
            val d = scene.home?.let { h -> MapData.distance(h, m.place).let { "  ${Wspr.far(it.first)}  az ${it.second.roundToInt() % 360}" } } ?: ""
            "${m.id}${s?.let { "  ${WsprText.power(it.dbm)}  ${db(it.snr)}" } ?: ""}${heardMe[m.id]?.let { "  hears you ${db(it.snr)}" } ?: ""}  ${m.place.where}${if (m.place.approx) "" else "  " + country(m.id)}$d"
        }
        if (load == MapData.Load.FAILED) Text("The map couldn't be loaded.", color = Amb, fontSize = 13.sp, modifier = Modifier.align(Alignment.Center))
        if (full) {
            Column(Modifier.align(Alignment.TopEnd).padding(top = 6.dp, end = 8.dp), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Status("WSPR ${WsprText.bandName(freq)} · ${shown.heard.size} station${if (shown.heard.size == 1) "" else "s"} in the last hour")
                shown.far?.let { Status("farthest heard: ${it.first} ${Wspr.far(it.second)}") }
                if (who) Status(when {
                    !WsprText.callOk(Wspr.me()) -> "who hears me: set your callsign in Apps → My station"
                    Wspr.hearersFailed && hears.isEmpty() -> "who hears me: wspr.live didn't answer"
                    Wspr.hearers == null -> "who hears me: asking"
                    else -> "${hears.size} heard you in the last hour${shown.farYou?.let { " · farthest ${it.first} ${Wspr.far(it.second)}" } ?: ""}"
                }, HearsC)
                if (scene.home == null && load == MapData.Load.READY) Status("Your callsign or grid is missing: Apps → My station", Amb)
            }
            Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(LEGEND.dp).background(Color(0xB3060A14)).padding(start = 10.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(13.dp)) {
                Key(CqSq, "heard here")
                if (who) Key(HearsC, "heard you", line = true)
                Key(YouC, "you")
                Text("fades over an hour", color = Dim, fontSize = 10.sp, maxLines = 1)
                Spacer(Modifier.weight(1f))
                MapButtons(state, switches) { switches = !switches }
            }
            if (switches) MapSwitches({ switches = false }, "WSPRnet") {}
        } else if (state.mode == MapMode.HAND) MapBack(state, Modifier.align(Alignment.BottomEnd))
    }
}
