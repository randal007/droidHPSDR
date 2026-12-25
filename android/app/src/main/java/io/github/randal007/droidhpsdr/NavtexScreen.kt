// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs
import kotlin.math.asinh
import kotlin.math.roundToInt
import kotlin.math.tan
import kotlinx.coroutines.delay

private enum class NavBox { NONE, FREQ, SHOWS, AREA, MORE, DELETE }
private val Panel = Color(0xFF080D17)
private val NavC = Color(0xFF2FB5A6)
private val PlaceC = Color(0xFF7FC4FF)
private val WHEN = DateTimeFormatter.ofPattern("d MMM HH:mm", Locale.UK)
private val CLOCK = DateTimeFormatter.ofPattern("HH:mm:ss", Locale.UK)
private fun utc(ms: Long) = Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC)
private fun day(ms: Long) = WHEN.format(utc(ms))
private fun minute(ms: Long) = utc(ms).let { it.hour * 60 + it.minute }
private fun num(v: Int) = "$v".replace('-', '−')

/** Warnings red, gales amber, search and rescue on red, forecasts blue: OpenX6100's colours for what a message is about. */
private fun kindColor(m: NavMsg) = when { m.kept -> Dim; m.kind == 'D' -> Color(0xFFFF6B6B); m.kind == 'A' || m.kind == 'L' -> Color(0xFFFF9A62); m.kind == 'B' -> Amb; m.kind == 'E' || m.kind == 'C' -> Color(0xFF6FB6FF); m.kind == null -> Color(0xFFC79BFF); else -> NavC }
private fun title(m: NavMsg) = when { m.kept -> "Text you kept"; m.kind != null -> NavtexText.KINDS[m.kind]?.first ?: "Kind ${m.kind}"; m.plain -> "SITOR-B message"; else -> "Without its start" }

/** The screen of NAVTEX, full size over the radio screen: the waterfall, the messages with the one you read beside them, the text as it comes, the
 *  stations and warnings on the map, the timetable. */
@Composable
internal fun NavtexScreen(close: () -> Unit) {
    DisposableEffect(Unit) {
        Navtex.open()
        onDispose { Navtex.close() }
    }
    var box by remember { mutableStateOf(NavBox.NONE) }
    var picked by remember { mutableStateOf("") }              // the message that's read; "" the one coming in, or the newest
    BackHandler { close() }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { Navtex.poll(); now = System.currentTimeMillis(); delay(200) } }
    val version by Navtex.version
    val view by Navtex.view.collectAsState()
    val o by Navtex.opts.collectAsState()
    val none = { box = NavBox.NONE }
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            TopBar(now, version, close) { box = it }
            if (view == Navtex.View.LIST || view == Navtex.View.TEXT) AudioWaterfall(AudioWaterfallState.shared, Modifier.fillMaxWidth().height(66.dp), rxHz = NavtexText.CENTRE - 85, width = 170, slot = 0.0, onTap = { Navtex.centre(it) })
            Box(Modifier.weight(1f).fillMaxWidth().background(Panel)) {
                when (view) {
                    Navtex.View.LIST -> Messages(version, o, picked, { picked = it }) { picked = it; Navtex.toMap(it) }
                    Navtex.View.TEXT -> Running(version, o)
                    Navtex.View.MAP -> NavtexMap(version, o, now) { picked = it; Navtex.setView(Navtex.View.LIST) }
                    Navtex.View.TIMES -> Times(version, o, now) { box = NavBox.AREA }
                }
            }
            Strip(now, o)
            Bottom(view, version) { box = it }
        }
        when (box) {
            NavBox.NONE -> {}
            NavBox.FREQ -> FreqBox(o, none)
            NavBox.SHOWS -> ShowsBox(version, o, none)
            NavBox.AREA -> AreaBox(o, none)
            NavBox.MORE -> MoreBox(version, o, none) { box = it }
            NavBox.DELETE -> DeleteBox(none)
        }
    } }
}

@Composable
private fun TopBar(now: Long, version: Int, close: () -> Unit, open: (NavBox) -> Unit) {
    val freq by Radio.freq.collectAsState()
    Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
        AppIcon("nav")
        Text("NAVTEX", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        val hz = freq + NavtexText.CENTRE
        val ch = NavtexText.channel(hz)
        val known = remember(ch) { NavtexText.stations.any { it.hz == ch } || ch in NavtexText.SAFETY }
        Tag("${NavtexText.khz(if (known) ch else hz)} kHz", if (known) Acc else Amb, Modifier.clickable { open(NavBox.FREQ) })
        val st = Radio.status.collectAsState().value
        if (st.phase == Phase.RUNNING && st.mode != Modes.DIGU) Tag(Modes.name(st.mode), Amb)
        val s = Navtex.state
        if (s.there) Tag("a station · ${num(s.db)} dB" + if (abs(s.off) >= 15) " · ${num(s.off)} Hz off" else "", Grn)
        val new = remember(version) { Navtex.messages.count { it.new } }
        if (new > 0) Tag("$new new", NavC)
        Spacer(Modifier.weight(1f))
        when {
            st.phase != Phase.RUNNING -> Text("the radio isn't running", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            s.muted -> Text("AF all the way down: nothing to read", color = Amb, fontSize = 11.5.sp, maxLines = 1)
        }
        Text("${CLOCK.format(utc(now))} UTC", color = Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
    }
}

/** What's going on: the search, a notice, a message coming in, or whose turn it is by the timetable. */
@Composable
private fun Strip(now: Long, o: Navtex.Opts) {
    val note by Navtex.note.collectAsState()
    val s = Navtex.state
    val scan = Navtex.scan
    val min = minute(now)
    val grid by Station.grid.collectAsState()
    val turn = remember(min, s.hz, o.area, grid) { whose(min, s.hz) }
    Row(Modifier.fillMaxWidth().height(28.dp).background(if (scan != null) Color(0xFF0C2A2B) else Color(0xFF0B101C)).clickable { Navtex.setView(if (Navtex.view.value == Navtex.View.TIMES) Navtex.View.LIST else Navtex.View.TIMES) }.padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        val (t, c) = when {
            now - note.second < 6000 && note.first.isNotEmpty() -> note.first to Amb
            scan != null && scan.found -> "Search: a station on ${NavtexText.khz(scan.hz)} kHz" + (if (s.there) "" else ", it may have finished: on in a moment") to Grn
            scan != null -> "Searching: ${NavtexText.khz(scan.hz)} kHz, ${scan.on + 1} of ${scan.list.size}" + (if (s.there) " · a rhythm, waiting for text" else if (s.near >= 60) " · something there" else "") to Txt
            else -> turn to Dim
        }
        Text(t, color = c, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (scan != null) Mini("Stop", Red) { Navtex.search(false) }
    }
}

/** "On now: H Amphitrite Point until 01:20 · next: D Digby Island 04:30". On this frequency, in your area. */
private fun whose(min: Int, hz: Long): String {
    val ch = NavtexText.channel(hz)
    val a = Navtex.area()
    val l = NavtexText.stations.filter { it.hz == ch && it.state != 'o' && it.starts.isNotEmpty() && (a == 0 || it.area == a) }
    if (l.isEmpty()) return if (hz < 100_000) "" else if (a == 0) "Your grid is missing: Apps → My station. With it the timetable shows your own area" else "No station of NAVAREA ${NavtexText.ROMAN[a]} is known on ${NavtexText.khz(ch)} kHz"
    fun name(s: NavStation) = "${if (s.letter != ' ') "${s.letter} " else ""}${s.name}"
    val on = l.filter { it.wait(min) == 0 }
    val next = l.filter { it.wait(min) > 0 }.minByOrNull { it.wait(min) }.takeIf { on.size < l.size } ?: return "On now: ${on.joinToString(", ") { name(it) }}"
    return (if (on.isEmpty()) "Nobody's turn now in NAVAREA ${NavtexText.ROMAN.getOrElse(a) { "" }}" else "On now: ${on.joinToString(", ") { "${name(it)} until ${NavtexText.hhmm((it.next(min) ?: 0) + it.turn)}" }}") + "  ·  next: ${name(next)} ${NavtexText.hhmm(next.next(min) ?: 0)}, in ${next.wait(min).let { if (it < 60) "$it min" else "${it / 60} h ${it % 60}" }}"
}

@Composable
private fun Bottom(view: Navtex.View, version: Int, open: (NavBox) -> Unit) {
    Row(Modifier.fillMaxWidth().height(48.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        val on = Navtex.scan != null
        Btn(if (on) "Searching" else "Search", if (on) Grn else Acc, on, Modifier.width(98.dp)) { Navtex.search(!on) }
        SmallButton("•••") { open(NavBox.MORE) }
        if (view == Navtex.View.TEXT) {
            SmallButton("Clear") { Navtex.clearLive() }
            SmallButton("Keep") { Navtex.keepLive() }
        } else {
            val hidden = remember(version) { hidden() }
            SmallButton(if (hidden > 0) "What shows · $hidden hidden" else "What shows", on = hidden > 0) { open(NavBox.SHOWS) }
        }
        Spacer(Modifier.weight(1f))
        Row(Modifier.clip(RoundedCornerShape(10.dp)).background(Color(0x0FFFFFFF)).padding(2.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            Navtex.View.entries.forEach { v ->
                Text(v.label, color = if (v == view) Acc else Dim, fontSize = 12.sp, fontWeight = FontWeight.Medium, maxLines = 1,
                    modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(if (v == view) Acc.copy(alpha = 0.2f) else Color.Transparent).clickable { Navtex.only = false; Navtex.setView(v) }.padding(horizontal = 12.dp, vertical = 8.dp))
            }
        }
        SmallButton("Frequency") { open(NavBox.FREQ) }
    }
}

private fun hidden() = Navtex.home().let { h -> Navtex.messages.count { !Navtex.shown(it, Navtex.opts.value, NavtexText.station(it, h)?.first) } }

// ---------------------------------------------------------------- messages

private class NavRow(val m: NavMsg, val st: Pair<NavStation, Boolean>?, val sum: NavtexText.Summary)

/** The list at the left, the message at the right. What's coming in is on top. */
@Composable
private fun Messages(version: Int, o: Navtex.Opts, picked: String, pick: (String) -> Unit, map: (String) -> Unit) {
    val grid by Station.grid.collectAsState()
    val rows = remember(version, o, grid) { val h = Navtex.home(); Navtex.messages.map { NavRow(it, NavtexText.station(it, h), NavtexText.summary(it)) }.filter { Navtex.shown(it.m, o, it.st?.first) } }
    val coming = remember(version, Navtex.state.there) { Navtex.now() }
    val at = rows.indexOfFirst { it.m.id == picked }.let { if (it < 0 && coming == null) 0 else it }
    val row = rows.getOrNull(at)
    Row(Modifier.fillMaxSize()) {
        Column(Modifier.width(346.dp).fillMaxHeight().padding(start = 6.dp)) {
            if (rows.isEmpty() && coming == null) Text(if (Navtex.messages.isEmpty()) "Messages show here as they come in: from ZCZC to NNNN, by station and kind. NAVTEX stations take turns, ten minutes each every four hours: the timetable says when it's yours." else "All the messages are hidden: What shows, below.",
                color = Dim, fontSize = 12.sp, modifier = Modifier.padding(12.dp))
            LazyColumn(Modifier.fillMaxSize(), state = atTop("${coming != null} ${rows.firstOrNull()?.m?.id}"), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                if (coming != null) item("coming") { Coming(coming, row == null) { pick("") } }
                items(rows, key = { it.m.id }) { r -> Card(r, r === row) { pick(r.m.id); Navtex.read(r.m) } }
            }
        }
        Box(Modifier.width(1.dp).fillMaxHeight().background(Color(0x14FFFFFF)))
        Box(Modifier.weight(1f).fillMaxHeight()) {
            when {
                row != null -> key(row.m.id) { Read(row, o, rows.getOrNull(at - 1)?.m, rows.getOrNull(at + 1)?.m, { pick(it.id); Navtex.read(it) }, map) { rows.getOrNull(at + 1)?.m?.let { n -> pick(n.id) } ?: pick(""); Navtex.delete(setOf(row.m.id)) } }
                coming != null -> Page(coming, o, "Coming in" + if (coming.code.isEmpty()) "" else ": ${coming.code}, ${title(coming).lowercase()}")
            }
        }
    }
}

@Composable
private fun Coming(m: NavMsg, on: Boolean, tap: () -> Unit) = Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(if (on) Grn.copy(alpha = 0.2f) else Grn.copy(alpha = 0.1f)).clickable(onClick = tap).padding(horizontal = 9.dp, vertical = 5.dp),
    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
    Text(m.code.ifEmpty { "…" }, color = Grn, fontSize = 14.sp, fontWeight = FontWeight.Bold, fontFamily = FontFamily.Monospace)
    Text("coming in: ${m.shown().trimEnd().substringAfterLast('\n')}", color = Txt, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
}

@Composable
private fun Card(r: NavRow, on: Boolean, tap: () -> Unit) {
    val m = r.m
    val c = kindColor(m)
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(if (on) Acc.copy(alpha = 0.2f) else if (m.kind == 'D') Color(0x33C02020) else Color(0x0DFFFFFF)).clickable(onClick = tap).padding(horizontal = 9.dp, vertical = 5.dp), verticalArrangement = Arrangement.spacedBy(1.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            if (m.new) Box(Modifier.size(7.dp).clip(CircleShape).background(NavC))
            if (m.code.isNotEmpty()) Text(m.code, color = c, fontSize = 14.sp, fontWeight = FontWeight.Bold, fontFamily = FontFamily.Monospace, maxLines = 1)
            Text(title(m), color = c, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            if (m.grade != NavMsg.Grade.GOOD && !m.kept) Text(if (m.grade == NavMsg.Grade.BAD) "bad" else "damaged", color = if (m.grade == NavMsg.Grade.BAD) Red else Amb, fontSize = 10.sp, maxLines = 1)
            if (m.copies > 1) Text("×${m.copies}", color = Dim, fontSize = 11.sp, maxLines = 1)
            Text(day(m.last), color = Dim, fontSize = 10.5.sp, maxLines = 1)
        }
        val who = r.st?.first?.name ?: r.sum.station
        Text(listOf(who, r.sum.title, r.sum.more).filter { it.isNotEmpty() }.joinToString(" · ").ifEmpty { if (m.kind == 'Z') "nothing to say" else "empty" }, color = if (m.new) Txt else Color(0xFFB4BECF), fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** One message: what it is, and its text with what's doubtful, lost, mended and a place in colour. */
@Composable
private fun Read(r: NavRow, o: Navtex.Opts, newer: NavMsg?, older: NavMsg?, go: (NavMsg) -> Unit, map: (String) -> Unit, delete: () -> Unit) {
    val m = r.m
    val ctx = LocalContext.current
    var sure by remember { mutableStateOf(false) }
    val reading = remember(m) { NavtexText.read(m) }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 6.dp, top = 5.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Column(Modifier.weight(1f)) {
                Text(listOf(m.code, title(m)).filter { it.isNotEmpty() }.joinToString("  "), color = kindColor(m), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                val st = r.st?.let { (s, sure) -> "${if (sure) "" else "probably "}${s.name}, ${s.country}${if (s.language.isNotEmpty() && s.lang != "EE") ", ${s.language}" else ""}" }
                Text(listOfNotNull(st, "${NavtexText.khz(NavtexText.channel(m.hz))} kHz").joinToString(" · "), color = Txt, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (sure) { SmallButton("Keep it") { sure = false }; Btn("Delete", Red, true, tap = delete) }
            else {
                SmallButton("Newer", enabled = newer != null) { newer?.let(go) }
                SmallButton("Older", enabled = older != null) { older?.let(go) }
                if (reading.places.isNotEmpty()) SmallButton("Map") { map(m.id) }
                SmallButton("Share") { shareText(ctx, NavtexText.share(m, r.st?.first) { "${day(it)} UTC" }) }
                SmallButton("Delete") { sure = true }
            }
        }
        val bad = listOfNotNull(if (m.noStart) "the start is missing" else null, if (m.noEnd) "the end is missing" else null, if (m.lost >= 0.5) "${m.lost.roundToInt()} % lost" else null, if (m.doubt >= 0.5) "${m.doubt.roundToInt()} % doubtful" else null)
        Text("heard ${day(m.at)}" + (if (m.copies > 1) " to ${day(m.last)} UTC, ${m.copies} times, put together" else " UTC") + if (bad.isEmpty()) "" else " · ${bad.joinToString(", ")}",
            color = if (m.kept || bad.isEmpty()) Dim else if (m.grade == NavMsg.Grade.GOOD) Dim else Amb, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 12.dp))
        Words(remember(reading) { coloured(reading) }, o)
    }
}

/** The one that's coming in: it follows its end. */
@Composable
private fun Page(m: NavMsg, o: Navtex.Opts, head: String) = Column(Modifier.fillMaxSize()) {
    Text(head, color = Grn, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(start = 12.dp, top = 6.dp))
    Words(remember(m) { coloured(NavtexText.read(m)) }, o, follow = true)
}

@Composable
private fun Words(t: AnnotatedString, o: Navtex.Opts, follow: Boolean = false) {
    val scroll = rememberScrollState()
    if (follow) LaunchedEffect(t, scroll.maxValue) { scroll.scrollTo(scroll.maxValue) }
    SelectionContainer { Text(t.ifBlank { AnnotatedString("(empty)") } as AnnotatedString, color = Txt, fontSize = if (o.small) 12.sp else 14.5.sp, lineHeight = if (o.small) 16.sp else 19.5.sp, fontFamily = FontFamily.Monospace,
        modifier = Modifier.fillMaxSize().verticalScroll(scroll).padding(horizontal = 12.dp, vertical = 6.dp)) }
}

private fun coloured(r: NavtexText.Reading) = buildAnnotatedString {
    var i = 0
    while (i < r.text.length) {
        val k = r.look[i]
        var e = i
        while (e < r.text.length && r.look[e] == k) e++
        val c = when (k) { NavtexText.Look.PLAIN -> null; NavtexText.Look.DOUBT -> Amb; NavtexText.Look.LOST -> Red; NavtexText.Look.PLACE -> PlaceC; NavtexText.Look.MENDED -> Grn }
        if (c == null) append(r.text.substring(i, e)) else withStyle(SpanStyle(color = c)) { append(r.text.substring(i, e)) }
        i = e
    }
}

private fun shareText(ctx: Context, t: String) {
    try { ctx.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, t), null)) } catch (_: ActivityNotFoundException) { }
}

// ---------------------------------------------------------------- the text as it comes

/** Everything a station sends, also what's no message; it follows the newest until you scroll back. */
@Composable
private fun Running(version: Int, o: Navtex.Opts) {
    val lines = remember(version) {
        val l = ArrayList<AnnotatedString>(); var s = 0
        for (i in 0..Navtex.live.length) if (i == Navtex.live.length || Navtex.live[i] == '\n') { if (i > s || i < Navtex.live.length) l.add(paint(Navtex.live.substring(s, i), Navtex.liveSure.substring(s, i))); s = i + 1 }
        l
    }
    val list = rememberLazyListState()
    var follow by remember { mutableStateOf(true) }
    LaunchedEffect(list) { snapshotFlow { list.isScrollInProgress to list.canScrollForward }.collect { (moving, more) -> if (moving) follow = !more else if (!more) follow = true } }
    LaunchedEffect(version, follow) { if (follow && lines.isNotEmpty()) list.scrollToItem(lines.size - 1) }
    Box(Modifier.fillMaxSize()) {
        if (lines.isEmpty()) Text("Everything that comes in shows here as it comes, also on the HF frequencies whose messages have no NAVTEX frame. Yellow: doubtful, red *: lost.", color = Dim, fontSize = 12.sp, modifier = Modifier.padding(16.dp))
        LazyColumn(Modifier.fillMaxSize().padding(horizontal = 12.dp), state = list) { items(lines.size) { Text(lines[it], color = Txt, fontSize = if (o.small) 12.sp else 14.5.sp, lineHeight = if (o.small) 15.5.sp else 19.sp, fontFamily = FontFamily.Monospace) } }
        if (!follow) Text("▼ newest", color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp).clip(RoundedCornerShape(8.dp)).background(Color(0xE6101827)).clickable { follow = true }.padding(horizontal = 12.dp, vertical = 7.dp))
    }
}
private fun paint(t: String, s: String) = buildAnnotatedString {
    for (i in t.indices) when (s[i]) {
        'm' -> withStyle(SpanStyle(color = NavC)) { append(t[i]) }
        '0' -> withStyle(SpanStyle(color = Red)) { append(if (t[i] > ' ') '*' else t[i]) }
        in '1'..'3' -> withStyle(SpanStyle(color = Amb)) { append(t[i]) }
        else -> append(t[i])
    }
}

// ---------------------------------------------------------------- the map

private fun spot(lat: Double, lon: Double) = MapPlace(lat, lon, Math.toDegrees(asinh(tan(Math.toRadians(lat.coerceIn(-85.0, 85.0))))), false, "", "")
private fun far(home: MapPlace?, p: MapPlace) = home?.let { h -> MapData.distance(h, p).let { "  ${(it.first / 1.852).roundToInt()} nm  az ${it.second.roundToInt() % 360}" } } ?: ""

/** The stations of your area on this frequency (and any that was heard in the last day), whose turn it is with a ring; the places the messages of the last three days name. */
@Composable
private fun NavtexMap(version: Int, o: Navtex.Opts, now: Long, read: (String) -> Unit) {
    val state = Navtex.map
    val load = MapData.state
    val me by Spots.call.collectAsState()
    val grid by Station.grid.collectAsState()
    val min = minute(now)
    val ch = NavtexText.channel(Navtex.state.hz.let { if (it > 100_000) it else Radio.freq.value + NavtexText.CENTRE })
    var switches by remember { mutableStateOf(false) }
    val focus = Navtex.focus                                   // the message whose places all show
    val about = remember(version, o, ch, min, me, grid, load, focus, Navtex.only) { HashMap<String, Pair<String, NavMsg?>>() }     // by the mark's name, which is its label
    val only = Navtex.only && focus != null
    val scene = remember(version, o, ch, min, me, grid, load, focus, only) {
        val at = Navtex.home()
        val area = Navtex.area()
        val marks = ArrayList<MapMark>()
        val day = Navtex.messages.filter { now - it.last < 86_400_000 }
        val heard = day.mapNotNull { m -> NavtexText.station(m, at)?.first?.let { it to m } }.groupBy({ it.first }, { it.second })
        val from = if (only) Navtex.messages.firstOrNull { it.id == focus }?.let { NavtexText.station(it, at)?.first } else null
        for (s in NavtexText.stations) {
            if (if (only) s != from else s.hz != ch || area != 0 && s.area != area && s !in heard) continue
            val id = "${if (s.letter != ' ') "${s.letter} " else ""}${s.name}"
            if (id in about) continue
            val got = heard[s]
            val off = s.state == 'o'
            val turn = !off && s.wait(min) == 0
            marks.add(MapMark(id, spot(s.lat, s.lon), if (got != null) Grn else if (off) Dim else NavC, if (off) 0.4f else 1f, if (turn) 2 else if (got != null) 1 else 0, if (got != null || turn || area != 0) Txt else null, 0.4f, if (turn) Amb else null, got != null))
            about[id] = "${s.name}, ${s.country}${if (off) "  off the air" else s.next(min)?.let { if (turn) "  on now" else "  next ${NavtexText.hhmm(it)}" } ?: ""}${got?.let { "  heard ${day(it.maxOf { m -> m.last })}" } ?: ""}" to null
        }
        for (m in Navtex.messages) {
            val all = m.id == focus
            if ((only || now - m.last > 3 * 86_400_000L) && !all || m.kept) continue
            val p = NavtexText.read(m).places
            val name = m.code.ifEmpty { "SITOR-B" }.let { if (it in about) "$it ${day(m.last)}" else it }
            (if (all) p else p.take(1)).forEachIndexed { i, q ->
                val id = if (i == 0) name else "$name, ${i + 1}"
                if (id !in about) {
                    marks.add(MapMark(id, spot(q.lat, q.lon), kindColor(m), 1f, if (all) 3 else 1, if (i == 0) kindColor(m) else null, 0.3f, heard = false))
                    about[id] = "$id  ${title(m)}" to m
                }
            }
        }
        MapScene(MapData.place(me, grid), me.trim().uppercase().ifEmpty { "you" }, MapData.continent(me, grid), marks, emptyList())
    }
    // from a message to its mark, and from a tapped mark to its message
    LaunchedEffect(focus, load) { if (focus != null && about[state.picked]?.second?.id != focus) about.entries.filter { it.value.second?.id == focus }.minByOrNull { it.key.length }?.let { state.picked = it.key } }
    LaunchedEffect(state.picked) { state.picked?.let { about[it] }?.let { if (it.second != null || !Navtex.only) Navtex.focus = it.second?.id } }     // its station, with only one message on it: that stays
    Box(Modifier.fillMaxSize().clipToBounds()) {
        WorldMap(state, scene, bottom = LEGEND) { m -> (about[m.id]?.first ?: "") + far(scene.home, m.place) }
        if (load == MapData.Load.FAILED) Text("The map couldn't be loaded.", color = Amb, fontSize = 13.sp, modifier = Modifier.align(Alignment.Center))
        Column(Modifier.align(Alignment.TopEnd).padding(top = 6.dp, end = 8.dp), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Status("${NavtexText.khz(ch)} kHz" + if (Navtex.area() > 0) " · NAVAREA ${NavtexText.ROMAN[Navtex.area()]}" else " · all stations")
            if (scene.home == null && load == MapData.Load.READY) Status("Your callsign or grid is missing: Apps → My station", Amb)
            val m = state.picked?.let { about[it]?.second }
            if (only) Text("Show all", color = Acc, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(Color(0xE6101827)).clickable { Navtex.only = false }.padding(horizontal = 14.dp, vertical = 8.dp))
            if (m != null) Text("Read ${m.code.ifEmpty { "it" }}", color = Acc, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(Color(0xE6101827)).clickable { read(m.id) }.padding(horizontal = 14.dp, vertical = 8.dp))
        }
        Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(LEGEND.dp).background(Color(0xB3060A14)).padding(start = 10.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(13.dp)) {
            Key(NavC, "station"); Key(Grn, "heard today"); Key(Amb, "ringed: on now", line = true); Key(Color(0xFFFF9A62), "named in a message"); Key(YouC, "you")
            Spacer(Modifier.weight(1f))
            MapButtons(state, switches) { switches = !switches }
        }
        if (switches) MapSwitches({ switches = false }, "") {}
    }
}

// ---------------------------------------------------------------- the timetable

@Composable
private fun Times(version: Int, o: Navtex.Opts, now: Long, area: () -> Unit) {
    val min = minute(now)
    val grid by Station.grid.collectAsState()
    var on by remember { mutableIntStateOf(0) }                // 0 all, 1..3 NAVTEX's, 4 HF
    val a = remember(o.area, grid) { Navtex.area() }
    val home = remember(grid) { Navtex.home() }
    val heard = remember(version, grid) { Navtex.messages.mapNotNull { m -> if (m.kept) null else NavtexText.station(m, home)?.first?.let { it to m } }.groupBy({ it.first }, { it.second }).mapValues { (_, l) -> l.maxBy { it.last } } }
    val rows = remember(min, a, on) {
        NavtexText.stations.filter { (a == 0 || it.area == a) && (on == 0 || (if (on == 4) it.letter == ' ' else it.letter != ' ' && it.hz == NavtexText.MAIN[on - 1].first)) }
            .sortedWith(compareBy({ if (it.state == 'o') 2 else if (it.starts.isEmpty()) 1 else 0 }, { it.wait(min) }, { it.hz }))
    }
    Column(Modifier.fillMaxSize().padding(horizontal = 8.dp)) {
        Row(Modifier.fillMaxWidth().padding(vertical = 5.dp).horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            SmallButton(if (a == 0) "All areas ▾" else "NAVAREA ${NavtexText.ROMAN[a]} · ${NavtexText.AREAS[a]} ▾", on = true, onClick = area)
            listOf("All", "518", "490", "4209.5", "HF").forEachIndexed { i, t -> SmallButton(t, on = on == i) { on = i } }
            Text("a tap goes there · times in UTC", color = Dim, fontSize = 11.sp, maxLines = 1)
        }
        if (rows.isEmpty()) Text("No station is known here.", color = Dim, fontSize = 12.sp, modifier = Modifier.padding(12.dp))
        LazyColumn(Modifier.fillMaxSize(), state = atTop(min)) {
            items(rows) { s ->
                val w = s.wait(min)
                val off = s.state == 'o'
                val c = if (off) Dim.copy(alpha = 0.6f) else if (w == 0) Color.White else Txt
                Row(Modifier.fillMaxWidth().padding(vertical = 1.dp).clip(RoundedCornerShape(7.dp)).background(if (w == 0 && !off) NavC.copy(alpha = 0.25f) else Color(0x08FFFFFF)).clickable { Navtex.tune(s.hz) }.padding(horizontal = 10.dp, vertical = 5.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(if (off) "off" else s.next(min)?.let { NavtexText.hhmm(it) } ?: "", color = c, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.width(44.dp))
                    Text(if (off) "" else if (w == 0) "now" else if (w < 0) "times not known" else if (w < 60) "in $w min" else "in ${w / 60} h %02d".format(Locale.US, w % 60), color = if (w == 0 && !off) Grn else Dim, fontSize = 11.sp, maxLines = 1, modifier = Modifier.width(if (w < 0) 88.dp else 66.dp))
                    Text("${s.letter}", color = if (off) c else NavC, fontSize = 15.sp, fontWeight = FontWeight.Bold, maxLines = 1, textAlign = TextAlign.Center, modifier = Modifier.width(18.dp))
                    Column(Modifier.weight(1f)) {
                        Text("${s.name}, ${s.country}", color = c, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        val sub = listOf(if (s.language.isNotEmpty()) s.language else "", if (s.state == '?') "may be off" else "", s.note).filter { it.isNotEmpty() }.joinToString(" · ")
                        if (sub.isNotEmpty()) Text(sub, color = Dim, fontSize = 10.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    heard[s]?.let { Text("heard ${day(it.last)}", color = Grn, fontSize = 11.sp, maxLines = 1) }
                    Text(home?.let { h -> "${NavtexText.miles(h.first, h.second, s.lat, s.lon).roundToInt()} nm" } ?: "", color = Dim, fontSize = 11.5.sp, textAlign = TextAlign.End, maxLines = 1, modifier = Modifier.width(62.dp))
                    Text(NavtexText.khz(s.hz), color = c, fontSize = 13.sp, fontWeight = FontWeight.Medium, textAlign = TextAlign.End, maxLines = 1, modifier = Modifier.width(58.dp))
                }
            }
            item { Note("Stations change their times and break down, and so may this list (the World NAVTEX Database, October 2026; HF 2024): to know when to listen, not to rely on. Ten minutes a turn; an important warning may come at any time.") }
        }
    }
}

@Composable
private fun AreaBox(o: Navtex.Opts, close: () -> Unit) = Page("NAVAREA", close, 640) {
    val own = NavtexText.area(Navtex.home())
    Picture("Yours${if (own > 0) ": ${NavtexText.ROMAN[own]}" else ""}", if (own > 0) "${NavtexText.AREAS[own]}, by your grid" else "your grid is missing: Apps → My station", o.area == 0) { Navtex.set(o.copy(area = 0)); close() }
    remember { NavtexText.stations.map { it.area }.distinct().sorted() }.chunked(2).forEach { two ->
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { two.forEach { i -> Picture("NAVAREA ${NavtexText.ROMAN[i]}", NavtexText.AREAS[i], o.area == i, Modifier.weight(1f)) { Navtex.set(o.copy(area = i)); close() } }; if (two.size == 1) Spacer(Modifier.weight(1f)) }
    }
}
@Composable
private fun Picture(t: String, sub: String, on: Boolean, modifier: Modifier = Modifier, tap: () -> Unit) = Column(modifier.fillMaxWidth().clip(RoundedCornerShape(9.dp)).background(if (on) Acc.copy(alpha = 0.2f) else Color(0x0DFFFFFF)).clickable(onClick = tap).padding(horizontal = 12.dp, vertical = 6.dp)) {
    Text(t, color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
    Text(sub, color = Dim, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

// ---------------------------------------------------------------- frequencies, the search

@Composable
private fun FreqBox(o: Navtex.Opts, close: () -> Unit) {
    var pick by remember { mutableStateOf(false) }             // false: a tap goes there; true: the search takes it or not
    val freq by Radio.freq.collectAsState()
    val ch = NavtexText.channel(freq + NavtexText.CENTRE)
    val n = remember(o) { Navtex.scanList(o).size }
    Page("Frequency", close, 700, buttons = { SmallButton("Go there", on = !pick) { pick = false }; SmallButton("Pick for the search · $n", on = pick) { pick = true } }) {
        @Composable fun chip(hz: Long, sub: String) {
            val on = if (pick) hz in o.scan else hz == ch
            val can = Radio.canTune(hz - NavtexText.CENTRE)
            Column(Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF)).border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp))
                .clickable(enabled = can) { if (pick) Navtex.set(o.copy(scan = if (on) o.scan - hz else o.scan + hz)) else { Navtex.tune(hz); close() } }.padding(horizontal = 14.dp, vertical = 6.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(NavtexText.khz(hz) + if (pick && on) " ✓" else "", color = if (!can) Dim.copy(alpha = 0.4f) else if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                if (sub.isNotEmpty()) Text(sub, color = Dim, fontSize = 10.sp, maxLines = 1)
            }
        }
        Head("NAVTEX")
        Chips { NavtexText.MAIN.forEach { (hz, t) -> chip(hz, t) } }
        Head("MARINE SAFETY ON HF (GMDSS), SITOR-B")
        Chips { NavtexText.SAFETY.forEach { chip(it, "") } }
        if (pick) {
            Toggle("The coast stations on HF too", o.coast, Modifier.fillMaxWidth(), sub = "${remember { coast().size }} frequencies, longer to go round") { Navtex.set(o.copy(coast = it)) }
            Toggle("Stay with the first it finds", o.stay, Modifier.fillMaxWidth(), sub = "off: to the end of what it sends, then on") { Navtex.set(o.copy(stay = it)) }
            Note("The search listens a few seconds on each, longer where something like a station is, and stops when you turn the dial.")
        } else {
            Head("COAST STATIONS ON HF, SITOR-B")
            remember { coast().map { it.name }.distinct() }.forEach { name -> Row(verticalAlignment = Alignment.CenterVertically) { Text(name, color = NavC, fontSize = 11.5.sp, modifier = Modifier.width(150.dp)); Chips { NavtexText.stations.filter { it.letter == ' ' && it.name == name && it.hz !in NavtexText.SAFETY }.forEach { chip(it.hz, "") } } } }
            Note("The frequency is the station's, halfway between its two tones; the dial is 1500 Hz below it. For any other, turn the dial or tap the station in the waterfall.")
        }
    }
}
private fun coast() = NavtexText.stations.filter { it.letter == ' ' && it.hz !in NavtexText.SAFETY }.sortedBy { it.name }

// ---------------------------------------------------------------- what shows, more

@Composable
private fun ShowsBox(version: Int, o: Navtex.Opts, close: () -> Unit) = Page("What shows", close, 700, sub = "what's hidden is kept", buttons = { SmallButton("Everything") { Navtex.set(o.copy(hideKinds = emptySet(), hideStations = emptySet())) } }) {
    Head("KINDS")
    Chips { NavtexText.KINDS.forEach { (k, t) -> val fixed = k in NavtexText.ALWAYS; SmallButton("$k ${t.second}", on = k !in o.hideKinds, enabled = !fixed) { Navtex.set(o.copy(hideKinds = if (k in o.hideKinds) o.hideKinds - k else o.hideKinds + k)) } } }
    Note("Warnings and search and rescue (A, B, D, L) always show: a ship's receiver can't switch them off either.")
    val list = remember(version, o.area) {
        val h = Navtex.home(); val a = Navtex.area()
        (Navtex.messages.mapNotNull { NavtexText.station(it, h)?.first } + NavtexText.stations.filter { it.area == a && it.letter != ' ' && it.state != 'o' } + NavtexText.stations.filter { Navtex.key(it) in o.hideStations }).distinct().sortedWith(compareBy({ it.hz }, { it.letter }))
    }
    list.groupBy { it.hz }.forEach { (hz, l) ->
        Head("STATIONS ON ${NavtexText.khz(hz)} KHZ")
        Chips { l.forEach { s -> val k = Navtex.key(s); SmallButton("${if (s.letter != ' ') "${s.letter} " else ""}${s.name}", on = k !in o.hideStations) { Navtex.set(o.copy(hideStations = if (k in o.hideStations) o.hideStations - k else o.hideStations + k)) } } }
    }
}

@Composable
private fun MoreBox(version: Int, o: Navtex.Opts, close: () -> Unit, open: (NavBox) -> Unit) {
    val ctx = LocalContext.current
    var done by remember { mutableStateOf("") }
    val some = remember(version) { Navtex.messages.size }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        if (uri != null) done = try {
            val h = Navtex.home()
            (ctx.contentResolver.openOutputStream(uri, "wt") ?: throw java.io.IOException("no file")).use { f -> f.write(Navtex.messages.joinToString("\n----------------------------------------\n\n") { m -> NavtexText.share(m, NavtexText.station(m, h)?.first) { "${day(it)} UTC" } }.toByteArray()) }
            "saved"
        } catch (e: Exception) { "not saved: ${e.message}" }        // whatever the place it was sent to throws
    }
    Page("NAVTEX", close, 620) {
        Chips {
            SmallButton("What shows") { open(NavBox.SHOWS) }
            SmallButton("Area") { open(NavBox.AREA) }
            SmallButton("Save all as text", enabled = some > 0) { export.launch("navtex.txt") }
            SmallButton("Delete the messages", enabled = some > 0) { open(NavBox.DELETE) }
        }
        if (done.isNotEmpty()) Text(done, color = Dim, fontSize = 11.5.sp)
        Toggle("Small text", o.small, Modifier.fillMaxWidth()) { Navtex.set(o.copy(small = it)) }
        Head("A MESSAGE'S FOUR CHARACTERS")
        Note("The station (B1, a letter that is also its place in the timetable), what it's about (B2), and its number (01 to 99, over and over; 00 is urgent). One that comes again is put together with the first: what one hearing lost, the other fills in.")
        Head("COLOURS IN THE TEXT")
        Text(buildAnnotatedString { withStyle(SpanStyle(color = Amb)) { append("doubtful") }; append("   "); withStyle(SpanStyle(color = Red)) { append("* lost") }; append("   "); withStyle(SpanStyle(color = PlaceC)) { append("a position") }; append("   "); withStyle(SpanStyle(color = Grn)) { append("figures that came as letters, put back") } }, color = Txt, fontSize = 12.sp)
        Note("$some message${if (some == 1) "" else "s"} on the phone; the last 500 are kept. Not for navigation: a ship needs a certified receiver.")
    }
}

@Composable
private fun DeleteBox(close: () -> Unit) = Page("Delete the messages", close, 520) {
    val all = Navtex.messages
    val old = all.filter { System.currentTimeMillis() - it.last > 3 * 86_400_000L }
    Chips {
        Btn("All ${all.size}", Red, all.isNotEmpty()) { Navtex.delete(all.map { it.id }.toSet()); close() }
        SmallButton("Older than three days: ${old.size}", enabled = old.isNotEmpty()) { Navtex.delete(old.map { it.id }.toSet()); close() }
    }
    Note("There's no way back.")
}
