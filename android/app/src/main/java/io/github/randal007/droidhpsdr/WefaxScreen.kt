// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.graphics.Bitmap
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.Paint
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.withContext
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

private enum class FaxBox { NONE, STATIONS, MORE }
private enum class FaxView { MAIN, CHARTS, CHART }
private val Panel = Color(0xFF080D17)
private val WHEN = DateTimeFormatter.ofPattern("d MMM  HH:mm", Locale.UK)
private val CLOCK = DateTimeFormatter.ofPattern("HH:mm", Locale.UK)
private fun day(s: Long) = WHEN.format(Instant.ofEpochSecond(s).atZone(ZoneOffset.UTC))
private fun clock(ms: Long) = CLOCK.format(Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC))
private fun mins(s: Int) = if (s < 60) "$s s" else "${s / 60} min"

/** WeFax, full size over the radio screen: the chart big at the left, growing line by line (what the station sends today, while there's
 *  none); the waterfall, what's going on, what comes next and the last charts at its right. It never transmits. */
@Composable
internal fun WefaxScreen(close: () -> Unit) {
    DisposableEffect(Unit) {
        Wefax.open()
        onDispose { Wefax.close() }
    }
    var box by remember { mutableStateOf(FaxBox.NONE) }
    var view by remember { mutableStateOf(FaxView.MAIN) }
    var from by remember { mutableStateOf(FaxView.MAIN) }
    var chart by remember { mutableStateOf("") }               // the one that's open, by its id; "" the one coming in
    var fix by remember { mutableStateOf(false) }              // open it with the straightening on
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { Wefax.poll(); now = System.currentTimeMillis(); delay(120) } }
    val look = { id: String -> if (view != FaxView.CHART) from = view; chart = id; fix = false; view = FaxView.CHART }
    val back = { if (view == FaxView.MAIN) close() else view = if (view == FaxView.CHART) from else FaxView.MAIN }
    BackHandler { back() }
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            when (view) {
                FaxView.MAIN -> Main(now, back, { box = it }, look, { look(""); fix = true }) { view = FaxView.CHARTS }
                FaxView.CHARTS -> Charts(now, back, look)
                FaxView.CHART -> Chart(chart, fix, now, back, look)
            }
        }
        when (box) {
            FaxBox.NONE -> {}
            FaxBox.STATIONS -> StationsBox(now) { box = FaxBox.NONE }
            FaxBox.MORE -> MoreBox { box = FaxBox.NONE }
        }
    } }
}

@Composable
private fun Bar(content: @Composable () -> Unit) = Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp),
    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) { content() }
@Composable
private fun Back(tap: () -> Unit) = Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = tap).padding(horizontal = 6.dp))
@Composable
private fun Said(now: Long, modifier: Modifier = Modifier) {
    val note by Wefax.note.collectAsState()
    Text(if (now - note.second < 7000) note.first else "", color = Amb, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = modifier)
}
@Composable
private fun Step(t: String, tap: () -> Unit) = Text(t, color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold,
    modifier = Modifier.clip(RoundedCornerShape(7.dp)).background(Color(0x12FFFFFF)).clickable(onClick = tap).padding(horizontal = 9.dp, vertical = 6.dp))

@Composable
private fun Main(now: Long, close: () -> Unit, open: (FaxBox) -> Unit, look: (String) -> Unit, straighten: () -> Unit, all: () -> Unit) = Column(Modifier.fillMaxSize()) {
    val s = Wefax.state
    val live = Wefax.live
    val charts by Wefax.charts.collectAsState()
    val freq by Radio.freq.collectAsState()
    val st by Radio.status.collectAsState()
    val list by Wefax.stations.collectAsState()
    val minute = WefaxText.minute(now / 1000)
    val at = remember(list, freq, minute) { WefaxText.at(list, freq, minute) }
    Bar {
        Back(close)
        AppIcon("fax")
        Text("WeFax", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        Tag(if (at == null) "no station here" else "${at.second.call.ifEmpty { at.first.place }}  ${at.second.khz} kHz", if (at == null) Dim else Acc, Modifier.clickable { open(FaxBox.STATIONS) })
        if (at != null) Text(at.first.place, color = Dim, fontSize = 11.5.sp, maxLines = 1)
        Step("−50") { Wefax.nudge(-50) }
        Text("%.2f".format(Locale.US, freq / 1000.0), color = Txt, fontSize = 12.sp, maxLines = 1)
        Step("+50") { Wefax.nudge(50) }
        if (st.phase == Phase.RUNNING && st.mode != Modes.DIGU) Tag(Modes.name(st.mode), Amb, Modifier.clickable { Radio.setMode(Modes.DIGU); Radio.filterPreset(AppRadio.WIDE) })
        Said(now, Modifier.weight(1f))
        when {
            st.phase != Phase.RUNNING -> Text("the radio isn't running", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            st.mode != Modes.DIGU -> Text("charts are sent for USB-D: tap ${Modes.name(st.mode)}", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            // a filter that cuts white or black takes the chart's lines away, and nothing says why
            st.filterLow > 1300 || st.filterHigh < 2500 -> Text("the filter cuts the chart: tap for 3.0k", color = Amb, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.clickable { Radio.filterPreset(AppRadio.WIDE) })
            s.muted -> Text("AF all the way down: nothing to receive", color = Amb, fontSize = 11.5.sp, maxLines = 1)
        }
        val off = s.off
        if (off != null && abs(off) >= 25) Tag("${"%+d".format(Locale.US, off)} Hz off: tap", Amb, Modifier.clickable { Wefax.nudge(off) })
        if (s.db != null) Text("${s.db} dB", color = if (s.db >= 12) Grn else if (s.db >= 5) Amb else Dim, fontSize = 11.5.sp, maxLines = 1)
    }
    Row(Modifier.weight(1f).fillMaxWidth().background(Panel)) {
        Box(Modifier.weight(2.1f).fillMaxHeight()) {
            if (live != null && live.lines.rows > 0) Growing(live) { look("") } else Today(at, minute, now, s) { open(FaxBox.STATIONS) }
        }
        Column(Modifier.weight(1f).fillMaxHeight()) {
            BoxWithConstraints(Modifier.fillMaxWidth().height(84.dp)) {
                AudioWaterfall(AudioWaterfallState.shared, Modifier.fillMaxSize(), slot = 1e9, axis = false, edges = listOf(1500, 2300))
                for ((hz, t) in listOf(1500 to "black", 2300 to "white")) Text(t, color = Color(0xC0DCE6F5), fontSize = 9.5.sp, modifier = Modifier.offset(x = maxWidth * (hz / 3000f) + 3.dp, y = 1.dp))
            }
            Doing(s, live)
            if (at != null) Row(Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 3.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                at.first.freqs.take(5).forEach { f -> Text(f.khz, color = if (f.hz == at.second.hz) Acc else Dim, fontSize = 11.sp, fontWeight = FontWeight.Medium, maxLines = 1,
                    modifier = Modifier.clip(RoundedCornerShape(7.dp)).background(if (f.hz == at.second.hz) Acc.copy(alpha = 0.18f) else Color(0x12FFFFFF)).clickable { Wefax.tune(f.dial, "${f.call} ${f.khz} kHz") }.padding(horizontal = 8.dp, vertical = 5.dp)) }
            }
            if (live != null && at != null) for (e in WefaxText.next(at.second.entries, minute, 2)) Row(Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 2.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(e.time, color = Dim, fontSize = 11.sp)
                Text(e.text, color = Txt, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Text(WefaxText.inTime(WefaxText.wait(e, minute)), color = Dim, fontSize = 11.sp)
            }
            LazyVerticalGrid(GridCells.Adaptive(110.dp), Modifier.weight(1f).fillMaxWidth().padding(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                items(charts.take(30), key = { it.id }) { c -> Thumb(c) { look(c.id) } }
            }
        }
    }
    Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 5.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        SmallButton("•••") { open(FaxBox.MORE) }
        SmallButton("Stations") { open(FaxBox.STATIONS) }
        SmallButton("Charts${if (charts.isEmpty()) "" else " ${charts.size}"}") { all() }
        val book = Wefax.books.collectAsState().value.firstOrNull()
        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            if (book != null) {
                Text("${clock(book.utc * 1000)} to ${WefaxText.khz(book.hz)}: ${book.name}", color = Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                SmallButton("Don't") { Wefax.unbook(book) }
            }
        }
        if (live != null) {
            SmallButton("Drop it") { Wefax.end(false) }
            SmallButton("End and keep") { Wefax.end(true) }
            Btn("Straighten", WefaxC, true) { straighten() }
        } else if (s.rx == 0) Btn("Start now", WefaxC, true) { Wefax.now(); Wefax.say("Taking what's on the air as a chart") }
        else SmallButton("Not a chart") { Wefax.end(false) }
    }
}

/** What it's doing, in a line, and since when. */
@Composable
private fun Doing(s: Wefax.State, live: Wefax.Live?) {
    Wefax.version.intValue.let {}
    val (what, more) = when {
        live != null -> "Receiving, line ${live.lines.rows}" to "${mins(live.lines.rows * 60 / live.lpm)}${if (live.how == 'j') " · joined" else ""} · ${live.lpm} a minute${if (live.ioc == 288) " · IOC 288" else ""}"
        s.rx == 1 -> "Start tone" to "a chart begins"
        s.rx == 2 -> "Phasing" to "finding where its lines begin"
        Wefax.cleaning.isNotEmpty() -> "Cleaning the last chart" to "${(Wefax.cleaned * 100).roundToInt()} %"
        else -> "Listening" to if (!Wefax.opts.collectAsState().value.start) "charts don't start by themselves" else ""
    }
    LaunchedEffect(Wefax.cleaning) { while (Wefax.cleaning.isNotEmpty()) { Wefax.follow(); delay(300) } }
    Row(Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 7.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.size(8.dp).clip(CircleShape).background(if (live != null) Grn else if (s.rx != 0 || Wefax.cleaning.isNotEmpty()) Amb else Color(0xFF51607A)))
        Text(what, color = Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
        Text(more, color = Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
    }
}

/** The chart coming in, as wide as there's room, its newest lines at the bottom. */
@Composable
private fun Growing(v: Wefax.Live, tap: () -> Unit) {
    val paint = remember { Paint(Paint.FILTER_BITMAP_FLAG) }
    Canvas(Modifier.fillMaxSize().clipToBounds().background(Color(0xFF0D1422)).clickable(onClick = tap)) {
        Wefax.version.intValue.let {}
        val k = size.width / WefaxText.W
        val tall = if (v.ioc == 288) 2 else 1
        val h = v.paper.rows * k * tall
        val y = minOf(0f, size.height - h - 24f)
        drawIntoCanvas { it.nativeCanvas.drawBitmap(v.paper.b, android.graphics.Rect(0, 0, WefaxText.W, v.paper.rows), android.graphics.RectF(0f, y, size.width, y + h), paint) }
        drawRect(Acc, Offset(0f, y + h), Size(size.width, 3f))
    }
}

/** Nothing coming in: what this station sends today, by the clock. */
@Composable
private fun Today(at: Pair<WefaxStation, WefaxFreq>?, minute: Int, now: Long, s: Wefax.State, stations: () -> Unit) = Column(Modifier.fillMaxSize().padding(horizontal = 14.dp, vertical = 9.dp)) {
    if (at == null) {
        Text("Weather charts by shortwave", color = Txt, fontSize = 16.sp, fontWeight = FontWeight.Medium)
        Text("Pick a station: the app tunes to it, and its charts start by themselves and are kept, also when you come in the middle of one. One takes about ten minutes.", color = Dim, fontSize = 12.5.sp, lineHeight = 17.sp, modifier = Modifier.padding(vertical = 9.dp))
        Btn("Stations", WefaxC, true, Modifier.width(150.dp), stations)
        return@Column
    }
    val (st, f) = at
    val on = WefaxText.onAir(f.entries, minute)
    val next = WefaxText.next(f.entries, minute).firstOrNull()
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Text("${f.call.ifEmpty { st.place }}  ${f.khz} kHz", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1)
        Text(when { s.rx != 0 -> ""; !st.sends(now / 1000) -> "it doesn't send at this time of year"; on != null -> "if it can be heard here, ${on.time} is on the air"; next != null -> "the next ${WefaxText.inTime(WefaxText.wait(next, minute))}"; else -> "" }, color = Dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        Text("${clock(now)} UTC", color = Dim, fontSize = 12.sp, maxLines = 1)
    }
    if (st.note.isNotEmpty()) Text(st.note, color = Dim, fontSize = 11.sp, lineHeight = 14.sp, maxLines = 2, modifier = Modifier.padding(top = 3.dp))
    Schedule(f, minute, now, Modifier.weight(1f).padding(top = 6.dp), true)
}

/** A frequency's day; it opens at what's on. A tap on one: it's tuned to when it starts. */
@Composable
private fun Schedule(f: WefaxFreq, minute: Int, now: Long, modifier: Modifier, here: Boolean) {
    val on = WefaxText.onAir(f.entries, minute)
    val next = WefaxText.next(f.entries, minute).firstOrNull()
    val state = rememberLazyListState()
    val books by Wefax.books.collectAsState()
    LaunchedEffect(f.hz, f.call) { val i = f.entries.indexOf(on ?: next); if (i > 0) state.scrollToItem(maxOf(0, i - 1)) }
    if (f.entries.isEmpty()) Text("Its times aren't known.", color = Dim, fontSize = 12.5.sp, modifier = modifier)
    else LazyColumn(modifier, state, verticalArrangement = Arrangement.spacedBy(3.dp)) {
        items(f.entries) { e ->
            val wait = WefaxText.wait(e, minute)
            val utc = (now / 60_000 + wait) * 60
            val b = books.firstOrNull { it.hz == f.hz && abs(it.utc - utc) < 60 }
            Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(7.dp)).background(if (e === on) Grn.copy(alpha = 0.16f) else if (e === next) Acc.copy(alpha = 0.13f) else Color(0x09FFFFFF))
                .clickable { if (b != null) Wefax.unbook(b) else if (e === on) Wefax.tune(f.dial, "${f.call} ${f.khz} kHz") else Wefax.book(Wefax.Book(utc, f.hz, e.text)) }.padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(e.time, color = if (e === on) Grn else if (e === next) Acc else Dim, fontSize = 12.5.sp, fontWeight = FontWeight.Medium)
                Text(e.text, color = Txt, fontSize = 12.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Text(if (b != null) "tunes there" else if (e === on) (if (here) "on the air" else "on the air: tap") else if (wait < 180) WefaxText.inTime(wait) else "", color = if (b != null) Amb else Dim, fontSize = 11.5.sp, maxLines = 1)
            }
        }
    }
}

@Composable
private fun Thumb(c: WefaxChart, on: Boolean = false, tap: () -> Unit) {
    val n = Wefax.thumbed.intValue
    val b by produceState<Bitmap?>(null, c.id, n) { value = withContext(Dispatchers.IO) { Wefax.thumb(c.id) } }
    Box(Modifier.fillMaxWidth().aspectRatio(1.4f).clip(RoundedCornerShape(7.dp)).background(Color(0xFF0D1422)).border(if (on) 2.dp else 1.dp, if (on) WefaxC else Line, RoundedCornerShape(7.dp)).clickable(onClick = tap)) {
        b?.let { androidx.compose.foundation.Image(it.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, alignment = Alignment.TopCenter) }
        Column(Modifier.align(Alignment.BottomStart).fillMaxWidth().background(Color(0xB0000000)).padding(horizontal = 5.dp, vertical = 2.dp)) {
            Text(c.title.ifEmpty { "Chart" }, color = Color.White, fontSize = 9.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(horizontalArrangement = Arrangement.SpaceBetween, modifier = Modifier.fillMaxWidth()) {
                Text(c.call.ifEmpty { c.place }, color = WefaxC, fontSize = 9.sp, maxLines = 1)
                Text(day(c.utc), color = Dim, fontSize = 9.sp, maxLines = 1)
            }
        }
    }
}

// ---------------------------------------------------------------- the charts kept

@Composable
private fun Charts(now: Long, back: () -> Unit, look: (String) -> Unit) = Column(Modifier.fillMaxSize()) {
    val charts by Wefax.charts.collectAsState()
    var of by remember { mutableStateOf("") }
    var picking by remember { mutableStateOf(false) }
    var picked by remember { mutableStateOf(emptySet<String>()) }
    var sure by remember { mutableStateOf(false) }
    val calls = charts.map { it.call.ifEmpty { it.place } }.filter { it.isNotEmpty() }.groupingBy { it }.eachCount().toList().sortedByDescending { it.second }
    val l = if (calls.none { it.first == of }) charts else charts.filter { it.call.ifEmpty { it.place } == of }
    val some = l.filter { it.id in picked }
    val size by produceState(0L, charts) { value = withContext(Dispatchers.IO) { Wefax.size() } }
    Bar {
        Back(back)
        AppIcon("fax")
        Text("Charts", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        Text("${l.size}${if (size > 0) " · ${maxOf(1, size / 1_000_000)} MB" else ""}", color = Dim, fontSize = 11.5.sp, maxLines = 1)
        if (calls.size > 1 && !picking) for ((c, n) in calls.take(5)) SmallButton("$c $n", on = c == of) { of = if (of == c) "" else c; picked = emptySet() }
        Said(now, Modifier.weight(1f))
        if (picking) {
            SmallButton(if (some.size == l.size) "None" else "All") { picked = if (some.size == l.size) emptySet() else l.map { it.id }.toSet(); sure = false }
            SmallButton("Save to the phone", enabled = some.isNotEmpty()) { Wefax.export(some) }
            if (sure && some.isNotEmpty()) Btn("Delete ${some.size}?", Red, true) { Wefax.delete(some); picked = emptySet(); picking = false; sure = false }
            else SmallButton("Delete", enabled = some.isNotEmpty()) { sure = true }
            SmallButton("Done") { picking = false; picked = emptySet(); sure = false }
        } else SmallButton("Select", enabled = l.isNotEmpty()) { picking = true }
    }
    if (l.isEmpty()) Text("No charts yet. They come in by themselves while WeFax is open on a station that can be heard, and are kept here.", color = Dim, fontSize = 13.sp, modifier = Modifier.padding(20.dp))
    LazyVerticalGrid(GridCells.Adaptive(170.dp), Modifier.weight(1f).fillMaxWidth().padding(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(l, key = { it.id }) { c -> Thumb(c, c.id in picked) { if (picking) { picked = if (c.id in picked) picked - c.id else picked + c.id; sure = false } else look(c.id) } }
    }
}

/** How a chart lies on the screen. x, y: its point in the middle; zoom: the screen's points for one of its own, 0 = the whole of it. */
private class Pose {
    var x by mutableFloatStateOf(0f); var y by mutableFloatStateOf(0f); var zoom by mutableFloatStateOf(0f)
    /** The chart's size as it's seen, the screen's. */
    var cw = 1f; var ch = 1f; var w = 1f; var h = 1f; var fixing = false
    val whole get() = minOf(w / cw, h / ch)
    val z get() = if (zoom != 0f) zoom else if (fixing) w / cw else whole
    /** Not off the edge; smaller than the screen: in its middle. */
    fun go(x: Float, y: Float, k: Float) {
        zoom = if (k <= whole * 1.001f && !fixing) 0f else k.coerceIn(minOf(whole, 8f), 8f)
        val hx = w / z / 2
        val hy = h / z / 2
        this.x = if (2 * hx >= cw) cw / 2 else x.coerceIn(hx, cw - hx)
        this.y = if (2 * hy >= ch) ch / 2 else y.coerceIn(hy, ch - hy)
    }
}

/** One chart, on the whole screen: moved and made bigger with the fingers. id "": the one coming in. */
@Composable
private fun Chart(id: String, fix: Boolean, now: Long, back: () -> Unit, look: (String) -> Unit) {
    val charts by Wefax.charts.collectAsState()
    var was by remember(id) { mutableStateOf("") }               // the live one's id: it opens as a kept one when it's done
    val live = if (id.isEmpty()) Wefax.live else null
    if (live != null) LaunchedEffect(live.id) { was = live.id }
    val c = charts.firstOrNull { it.id == id.ifEmpty { was } }
    if (live == null && id.isEmpty() && c != null) { LaunchedEffect(Unit) { look(c.id) }; return }
    if (live == null && c == null) {
        // just finished: its last lines may still be on their way
        LaunchedEffect(Unit) { delay(20_000); back() }
        Column(Modifier.padding(20.dp)) { Back(back); Text("The chart is being put away...", color = Dim, fontSize = 13.sp) }
        return
    }
    val ctx = LocalContext.current
    val at = charts.indexOf(c)
    var asCame by remember(c?.id) { mutableStateOf(false) }
    var fixing by remember(id) { mutableStateOf(fix) }
    var info by remember(id) { mutableStateOf(false) }
    var plain by remember { mutableStateOf(false) }              // nothing but the chart
    // while it's straightened, what's tried out; else what's known
    var shift by remember(id) { mutableDoubleStateOf(0.0) }
    var slant by remember(id) { mutableDoubleStateOf(0.0) }
    var undo by remember(id) { mutableStateOf(0.0 to 0.0) }
    fun known() = live?.let { it.shift to it.slant } ?: c?.let { it.shift to it.slant } ?: (0.0 to 0.0)
    fun begin() { known().let { shift = it.first; slant = it.second; undo = it }; fixing = true }
    LaunchedEffect(id) { if (fix) begin() }
    val tried = rememberUpdatedState(if (fixing) shift to slant else null)

    // the picture
    var drawn by remember(id) { mutableIntStateOf(0) }
    val paper = live?.paper ?: remember(id) { WefaxPaper() }
    if (live != null) LaunchedEffect(fixing) { if (fixing) snapshotFlow { tried.value }.conflate().collect { t -> if (t != null && t != (live.shift to live.slant)) { Wefax.straighten(t.first, t.second); delay(30) } } }
    else if (c != null) LaunchedEffect(c.id, asCame, c.cleaned, fixing, c.shift, c.slant) {
        val g = withContext(Dispatchers.IO) { Wefax.read(c, asCame) } ?: return@LaunchedEffect
        snapshotFlow { tried.value }.conflate().collect { t ->
            val (a, b) = t ?: (c.shift to c.slant)
            val n = withContext(Dispatchers.Default) { WefaxPaper().apply { draw(g, c.rows, Wefax.seenShift(c.copy(shift = a), asCame), Wefax.seenSlant(c.copy(slant = b), asCame)) } }
            paper.take(n)
            drawn++
        }
    }
    val rows = live?.lines?.rows ?: c!!.rows
    val tall = if ((live?.ioc ?: c!!.ioc) == 288) 2f else 1f
    val turn = if (fixing) 0 else c?.turn ?: 0
    val mirror = !fixing && c?.mirror == true
    val negative = c?.negative == true
    val pose = remember(id) { Pose() }
    var size by remember { mutableStateOf(IntSize(1, 1)) }
    val cw = if (turn % 2 == 0) WefaxText.W.toFloat() else rows * tall
    val ch = if (turn % 2 == 0) rows * tall else WefaxText.W.toFloat()
    pose.cw = cw; pose.ch = ch; pose.w = size.width.toFloat(); pose.h = size.height.toFloat(); pose.fixing = fixing
    val z = pose.z
    LaunchedEffect(id, size, turn, fixing, live == null) { pose.go(if (pose.zoom == 0f) cw / 2 else pose.x, if (pose.zoom == 0f) (if (fixing) 0f else ch / 2) else pose.y, if (fixing && pose.zoom == 0f) size.width / cw else pose.zoom) }
    if (live != null && !fixing && pose.zoom == 0f) LaunchedEffect(rows) { pose.go(cw / 2, ch / 2, 0f) }
    var which by remember(id) { mutableIntStateOf(0) }           // what a finger changes: 0 shift, 1 slant
    val whichNow = rememberUpdatedState(which)
    val paint = remember(negative) { Paint(Paint.FILTER_BITMAP_FLAG).apply { if (negative) colorFilter = ColorMatrixColorFilter(ColorMatrix(floatArrayOf(-1f, 0f, 0f, 0f, 255f, 0f, -1f, 0f, 0f, 255f, 0f, 0f, -1f, 0f, 255f, 0f, 0f, 0f, 1f, 0f))) } }
    BackHandler(fixing || info || plain) { if (info) info = false else if (fixing) { shift = undo.first; slant = undo.second; if (live != null) Wefax.straighten(shift, slant); fixing = false } else plain = false }

    Box(Modifier.fillMaxSize()) { Column(Modifier.fillMaxSize()) {
        if (!plain || fixing) Bar {
            Back { if (fixing) { shift = undo.first; slant = undo.second; if (live != null) Wefax.straighten(shift, slant); fixing = false } else back() }
            AppIcon("fax")
            if (fixing) Text("Straighten", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            else Column(Modifier.weight(1f, fill = false)) {
                Text(if (live != null) "Coming in" else c!!.title.ifEmpty { "Chart" }, color = Txt, fontSize = 13.5.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(if (live != null) "line $rows" else listOf(c!!.call.ifEmpty { c.place }, WefaxText.khz(c.hz + WefaxText.CENTRE) + " kHz", day(c.utc) + " UTC").filter { it.isNotEmpty() }.joinToString("  ·  "), color = Dim, fontSize = 10.5.sp, maxLines = 1)
            }
            if (fixing) Text(if (which == 0) "Drag left or right until the edge of the paper is at the screen's edge. Up and down moves over the chart." else "Drag low on the chart, left or right, until what should stand upright does.", color = Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            else Spacer(Modifier.weight(0.6f))
            if (!fixing) {
                Box(Modifier.width(190.dp)) { Seg(listOf("All", "Width", "1:1"), if (pose.zoom == 0f) 0 else if (abs(z - size.width / cw) < 0.002f) 1 else if (abs(z - 1f) < 0.002f) 2 else -1) { pose.go(pose.x, if (pose.zoom == 0f && it == 1) 0f else pose.y, when (it) { 0 -> 0f; 1 -> size.width / cw; else -> 1f }) } }
                if (live == null && c != null) {
                    SmallButton("‹ newer", enabled = at > 0) { look(charts[at - 1].id) }
                    SmallButton("older ›", enabled = at in 0 until charts.size - 1) { look(charts[at + 1].id) }
                }
            }
        }
        Canvas(Modifier.weight(1f).fillMaxWidth().clipToBounds().background(Color(0xFF0D1422)).onSizeChanged { size = it }
            .pointerInput(id, fixing) { if (!fixing) detectTapGestures(onDoubleTap = { p ->
                val k = pose.z
                if (pose.zoom == 0f) pose.go(pose.x + (p.x - this.size.width / 2) / k, pose.y + (p.y - this.size.height / 2) / k, maxOf(1f, k * 2)) else pose.go(pose.x, pose.y, 0f)
            }) { plain = !plain } }
            .pointerInput(id, fixing, live == null) { awaitEachGesture {
                awaitFirstDown(requireUnconsumed = false)
                while (true) {
                    val e = awaitPointerEvent()
                    if (e.changes.none { it.pressed }) break
                    val pan = e.calculatePan()
                    val by = e.calculateZoom()
                    val k = pose.z
                    if (fixing && e.changes.count { it.pressed } == 1) {
                        if (abs(pan.x) >= abs(pan.y)) {
                            val d = pan.x / k
                            if (whichNow.value == 0) shift = WefaxText.near(shift - d) else {
                                val row = (pose.y + (e.changes[0].position.y - this.size.height / 2) / k) / tall
                                slant = (slant - d / maxOf(150f, row)).coerceIn(-6.0, 6.0)
                            }
                        } else pose.go(pose.x, pose.y - pan.y / k, k)
                    } else if (by != 1f || pan != Offset.Zero) {
                        val m = e.calculateCentroid() - Offset(this.size.width / 2f, this.size.height / 2f)
                        val n = (k * by).coerceIn(minOf(k, 0.05f), 8f)
                        if (m.x.isFinite()) pose.go(pose.x + m.x / k - m.x / n - pan.x / n, pose.y + m.y / k - m.y / n - pan.y / n, if (by == 1f && pose.zoom == 0f) 0f else n)
                    }
                    e.changes.forEach { if (it.positionChanged()) it.consume() }
                }
            } }) {
            if (live != null) Wefax.version.intValue.let {} else drawn.let {}
            if (paper.rows == 0) return@Canvas
            drawIntoCanvas {
                val n = it.nativeCanvas
                n.save()
                n.translate(size.width / 2f - pose.x * z, size.height / 2f - pose.y * z)
                n.scale(z, z)
                val ih = rows * tall
                when (turn) { 1 -> { n.translate(ih, 0f); n.rotate(90f) }; 2 -> { n.translate(WefaxText.W.toFloat(), ih); n.rotate(180f) }; 3 -> { n.translate(0f, WefaxText.W.toFloat()); n.rotate(270f) } }
                if (mirror) { n.translate(WefaxText.W.toFloat(), 0f); n.scale(-1f, 1f) }
                n.drawBitmap(paper.b, android.graphics.Rect(0, 0, WefaxText.W, paper.rows), android.graphics.RectF(0f, 0f, WefaxText.W.toFloat(), paper.rows * tall), paint)
                n.restore()
            }
            if (fixing) for (i in 1..7) drawLine(Acc.copy(alpha = 0.35f), Offset(size.width * i / 8f, 0f), Offset(size.width * i / 8f, size.height.toFloat()), 2f)       // to see what's upright
        }
        if (fixing) Row(Modifier.fillMaxWidth().height(46.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 5.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Box(Modifier.width(190.dp)) { Seg(listOf("Edge", "Slant"), which) { which = it } }
            // slant: so many points further at the bottom
            for (d in listOf(-25, -5, -1, 1, 5, 25)) SmallButton(if (d < 0) "◂ ${-d}" else "$d ▸") { if (which == 0) shift = WefaxText.near(shift - d) else slant = (slant - d / maxOf(1.0, rows.toDouble())).coerceIn(-6.0, 6.0) }
            Text(if (which == 0) "${shift.roundToInt()}" else "${(slant * rows).roundToInt()} at the bottom", color = Dim, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
            var busy by remember { mutableStateOf(false) }
            SmallButton(if (busy) "Looking..." else "By itself", enabled = !busy && rows >= 64) { busy = true; Wefax.byItself(live, c, slant) { a -> busy = false; if (a == null) Wefax.say("Nothing upright found: by hand, then") else { shift = a.first; slant = a.second } } }
            SmallButton("Undo") { shift = undo.first; slant = undo.second }
            Btn("Done", WefaxC, true, Modifier.width(90.dp)) {
                if (live != null) Wefax.straighten(shift, slant) else if (c != null && (shift to slant) != undo) Wefax.change(c.id) { it.copy(shift = shift, slant = slant, mine = true) }
                fixing = false
            }
        } else if (!plain) Row(Modifier.fillMaxWidth().height(46.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 5.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            if (live != null) {
                SmallButton("Drop it") { Wefax.end(false); back() }
                SmallButton("End and keep") { Wefax.end(true) }
            } else if (c != null) {
                SmallButton("Details") { info = true }
                SmallButton("↻ Turn") { Wefax.change(c.id) { it.copy(turn = (it.turn + 1) and 3) }; pose.zoom = 0f }
                SmallButton("Negative", on = c.negative) { Wefax.change(c.id) { it.copy(negative = !it.negative) } }
                SmallButton("Mirror", on = c.mirror) { Wefax.change(c.id) { it.copy(mirror = !it.mirror) } }
                if (c.cleaned) Box(Modifier.width(180.dp)) { Seg(listOf("Cleaned", "As received"), if (asCame) 1 else 0) { asCame = it == 1 } }
                else if (Wefax.cleaning == c.id) Text("cleaning...", color = Dim, fontSize = 11.5.sp)
                else SmallButton("Clean it") { Wefax.cleanUp(c) }
            }
            Spacer(Modifier.weight(1f))
            if (live == null && c != null) { SmallButton("Share") { Wefax.share(ctx, c, asCame) }; SmallButton("Save to the phone") { Wefax.export(listOf(c), asCame) } }
            Btn("Straighten", WefaxC, true) { begin(); pose.zoom = 0f }
        }
    }
        val note by Wefax.note.collectAsState()
        if (now - note.second < 5000) Text(note.first, color = Amb, fontSize = 12.5.sp, maxLines = 1, modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 54.dp).clip(RoundedCornerShape(8.dp)).background(Color(0xE60A0E1A)).padding(horizontal = 12.dp, vertical = 5.dp))
        if (info && c != null && live == null) Page("Chart", { info = false }, 620) {
            var sure by remember { mutableStateOf(false) }
            SpotField("What it is", c.title, clean = { it.take(80) }) { t -> Wefax.change(c.id) { it.copy(title = t.trim()) } }
            Note(listOfNotNull(listOf(c.call, c.place).filter { it.isNotEmpty() }.joinToString(", ").ifEmpty { "No station of the list is on this frequency" }, "${WefaxText.khz(c.hz + WefaxText.CENTRE)} kHz (dial ${"%.2f".format(Locale.US, c.hz / 1000.0)})", "${day(c.utc)} UTC, ${mins(c.secs)}",
                "${c.rows} lines, ${c.lpm} a minute, IOC ${c.ioc}", when (c.how) { 's' -> "from its start tone"; 'p' -> "from its phasing lines"; 'j' -> "it was already under way"; else -> "started by hand" },
                when (c.end) { 't' -> "to its stop tone"; 'n' -> "until the next one began"; 'g' -> "until the signal went"; 'f' -> "as long as they get"; 'q' -> "until the sound stopped or the dial moved"; else -> "ended by hand" }).joinToString("  ·  "))
            if (sure) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Btn("Delete it", Red, true, Modifier.weight(1f)) { val n = charts.getOrNull(at + 1) ?: charts.getOrNull(at - 1); info = false; Wefax.delete(listOf(c)); if (n != null) look(n.id) else back() }
                SmallButton("Keep it", Modifier.weight(1f)) { sure = false }
            } else SmallButton("Delete", Modifier.fillMaxWidth()) { sure = true }
        }
    }
}

// ---------------------------------------------------------------- the boxes

@Composable
private fun StationsBox(now: Long, close: () -> Unit) {
    val list by Wefax.stations.collectAsState()
    val freq by Radio.freq.collectAsState()
    val minute = WefaxText.minute(now / 1000)
    val home = Wefax.home()
    val l = remember(list, home) { if (home == null) list else list.sortedBy { s -> s.at?.let { WefaxText.km(home, it) } ?: 99_999 } }
    val here = WefaxText.at(list, freq, minute)?.first
    var on by remember { mutableStateOf(here ?: l.firstOrNull()) }
    var hz by remember(on) { mutableLongStateOf((on?.freqs?.firstOrNull { abs(it.dial - freq) <= 300 } ?: on?.freqs?.firstOrNull())?.hz ?: 0) }
    BackHandler(onBack = close)
    Box(Modifier.fillMaxSize().background(Color(0x99000000)).clickable(onClick = close), contentAlignment = Alignment.Center) {
        Column(Modifier.padding(6.dp).fillMaxWidth(0.94f).fillMaxHeight(0.97f).glass(16).background(Color(0xF50A0E1A)).clickable(enabled = false) {}.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Stations", color = Txt, fontSize = 16.sp, fontWeight = FontWeight.Medium)
                Text(if (home == null) "with your grid in Apps → My station, the nearest come first" else "the nearest first", color = Dim, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
                Text("${clock(now)} UTC", color = Dim, fontSize = 12.sp)
                SmallButton("Close", onClick = close)
            }
            Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                val state = rememberLazyListState()
                LaunchedEffect(Unit) { val i = l.indexOf(on); if (i > 1) state.scrollToItem(i - 1) }
                LazyColumn(Modifier.weight(1f), state, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    items(l) { s ->
                        val f = s.freqs.first()
                        val sends = s.sends(now / 1000)
                        val e = if (!sends) null else s.freqs.firstNotNullOfOrNull { WefaxText.onAir(it.entries, minute) }
                        val n = s.freqs.flatMap { it.entries }.minByOrNull { WefaxText.wait(it, minute) }
                        Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(9.dp)).background(if (s === on) Acc.copy(alpha = 0.2f) else Color(0x0DFFFFFF)).clickable { on = s }.padding(horizontal = 10.dp, vertical = 6.dp)) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                                Text("${s.place}, ${s.country}", color = if (s === here) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                                Text(s.call.ifEmpty { f.call }, color = Dim, fontSize = 11.5.sp, maxLines = 1)
                                if (home != null && s.at != null) Text("${WefaxText.km(home, s.at)} km", color = Dim, fontSize = 11.5.sp, maxLines = 1)
                            }
                            Text(if (e != null) "now  ${e.text}" else if (!sends) "not at this time of year" else if (n != null) "${WefaxText.inTime(WefaxText.wait(n, minute))}  ${n.text}" else "times not known", color = if (e != null) Grn else Dim, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
                val s = on
                if (s != null) Column(Modifier.weight(1.35f), verticalArrangement = Arrangement.spacedBy(7.dp)) {
                    val f = s.freqs.firstOrNull { it.hz == hz } ?: s.freqs.first()
                    Chips { s.freqs.forEach { q -> SmallButton("${q.khz}${if (q.call != s.call) " ${q.call}" else ""}", on = q.hz == f.hz) { hz = q.hz } } }
                    if (s.note.isNotEmpty()) Text(s.note, color = Amb, fontSize = 11.sp, lineHeight = 14.sp)
                    Schedule(f, minute, now, Modifier.weight(1f), abs(f.dial - freq) <= 300)
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Tap a later one and it tunes there in time.", color = Dim, fontSize = 11.sp, lineHeight = 14.sp, modifier = Modifier.weight(1f))
                        Btn("Tune to ${f.khz} kHz", WefaxC, true) { if (Wefax.tune(f.dial, "${f.call} ${f.khz} kHz: the dial is 1.9 kHz lower")) close() }
                    }
                }
            }
        }
    }
}

@Composable
private fun MoreBox(close: () -> Unit) = Page("WeFax", close, 680) {
    val o by Wefax.opts.collectAsState()
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { if (it != null) Wefax.bring(it) }
    val wide = Modifier.fillMaxWidth()
    Toggle("Clean each chart when it's done", o.clean, wide, sub = "a neural network; as received is kept too") { Wefax.set(o.copy(clean = it)) }
    Head("WHAT THE CHARTS ARE")
    Seg(listOf("Lines and writing", "Shades (satellite pictures)"), if (o.shades) 1 else 0) { Wefax.set(o.copy(shades = it == 1)) }
    Head("BY THEMSELVES")
    Toggle("Start at the start tone or the phasing lines", o.start, wide) { Wefax.set(o.copy(start = it)) }
    Toggle("Start in the middle of a chart", o.join, wide, sub = "about 15 s after you tune in") { Wefax.set(o.copy(join = it)) }
    Toggle("End at the stop tone", o.stop, wide) { Wefax.set(o.copy(stop = it)) }
    Head("LINES A MINUTE")
    val lpm = listOf(0, 60, 90, 120, 240)
    Seg(lpm.map { if (it == 0) "By itself" else "$it" }, lpm.indexOf(o.lpm)) { Wefax.set(o.copy(lpm = lpm[it])) }
    Head("IOC (HOW HIGH THE LINES ARE)")
    val ioc = listOf(0, 576, 288)
    Seg(ioc.map { if (it == 0) "By the start tone" else "$it" }, ioc.indexOf(o.ioc)) { Wefax.set(o.copy(ioc = ioc[it])) }
    Note("Nearly every station sends 120 lines a minute, IOC 576. 60 lines a minute in the middle of a chart is only found when it's set here.")
    Head("THE STATIONS' LIST")
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        SmallButton("Bring in a list of your own") { pick.launch(arrayOf("text/*", "application/octet-stream")) }
        if (Wefax.own) SmallButton("Back to the built-in one") { Wefax.bring(null) }
    }
    Note("${Wefax.stations.collectAsState().value.size} stations. Schedules change: the charts carry their own times, and each station sends its schedule as a chart.")
}
