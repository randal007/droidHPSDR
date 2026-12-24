// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.PI
import kotlin.math.ln
import kotlin.math.roundToInt
import kotlin.math.tan

private enum class DscBox { NONE, FREQ, SCAN, FILTER, MORE, CALL }
private val Panel = Color(0xFF080D17)
private val TIME = DateTimeFormatter.ofPattern("HH:mm", Locale.UK)
private val DAY = DateTimeFormatter.ofPattern("d MMM", Locale.UK)
private fun utc(ms: Long) = Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC)
private fun clock(ms: Long, now: Long): String = if (now / 86_400_000 == ms / 86_400_000) TIME.format(utc(ms)) else "${DAY.format(utc(ms))} ${TIME.format(utc(ms))}"

/** The DSC screen, full size over the radio screen, as the other apps'. */
@Composable
internal fun DscScreen(close: () -> Unit) {
    DisposableEffect(Unit) {
        Dsc.open()
        onDispose { Dsc.close() }
    }
    var box by remember { mutableStateOf(DscBox.NONE) }
    var picked by remember { mutableStateOf<String?>(null) }        // the call in the box: its first one's key
    BackHandler { close() }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            Dsc.poll()
            now = System.currentTimeMillis()
            delay(200)
        }
    }
    val version by Dsc.version
    val o by Dsc.opts.collectAsState()
    val view by Dsc.view.collectAsState()
    val freq by Radio.freq.collectAsState()
    val all = remember(version) { DscText.group(Dsc.calls) }
    val links = remember(all) { DscText.links(all) }
    val list = remember(all, o, Dsc.find, Dsc.cleared, Dsc.named) {
        val f = DscText.Filter(o.sure, o.tests, o.urgent, Dsc.find)
        all.filter { it.last.ms > Dsc.cleared && DscText.shows(it.call, f, Dsc::name) }
    }
    val show = { i: DscText.Item -> picked = i.call.heard.key; box = DscBox.CALL }
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) {
            awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
        })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            TopBar(freq, now, o, close) { box = it }
            when (view) {
                Dsc.View.LIST -> AudioWaterfall(AudioWaterfallState.shared, Modifier.fillMaxWidth().height(74.dp), slot = 60.0,
                    edges = Dsc.state.let { s -> s.on.flatMap { listOf((it - s.dial).toInt() - 85, (it - s.dial).toInt() + 85) } })
                Dsc.View.MAP -> DscMap(Modifier.weight(1f).fillMaxWidth(), true, list, show)
                Dsc.View.SPLIT -> DscMap(Modifier.fillMaxWidth().height(150.dp), false, list, show)
            }
            if (view != Dsc.View.MAP) Calls(Modifier.weight(1f).fillMaxWidth().background(Panel), list, all, links, now, o, show)
            Strip(now, freq, list) { a -> all.firstOrNull { i -> i.times.any { it.key == a.heard.key } }?.let(show) }
            BottomRow(view, o, freq) { box = it }
        }
        val close1 = { box = DscBox.NONE }
        when (box) {
            DscBox.NONE -> {}
            DscBox.FREQ -> FreqBox(freq, o, close1)
            DscBox.SCAN -> ScanBox(o, close1)
            DscBox.FILTER -> FilterBox(o, list.size, close1)
            DscBox.MORE -> MoreBox(o, close1)
            DscBox.CALL -> {
                val at = all.indexOfFirst { it.call.heard.key == picked }
                if (at < 0) LaunchedEffect(Unit) { box = DscBox.NONE }
                else { val i = list.indexOfFirst { it.call.heard.key == picked }; CallBox(all[at], links, list.getOrNull(i - 1).takeIf { i > 0 }, if (i >= 0) list.getOrNull(i + 1) else null, now, show, close1) }
            }
        }
    } }
}

@Composable
private fun TopBar(freq: Long, now: Long, o: Dsc.Opts, close: () -> Unit, open: (DscBox) -> Unit) {
    val st = Radio.status.collectAsState().value
    val s = Dsc.state
    Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
        AppIcon("dsc")
        val at = Dsc.here(freq)
        Tag(if (at != null) "${DscText.khz(at)} kHz" else "dial ${DscText.khz(freq)} kHz", if (at != null) Acc else Amb, Modifier.clickable { open(DscBox.FREQ) })
        if (at != null) Text(Dsc.group(at).label, color = Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 250.dp))
        if (Dsc.scanning) Tag(if (s.busy != 0L) "scan: a call" else "scanning", Grn, Modifier.clickable { open(DscBox.SCAN) })
        if (o.urgent || o.sure || !o.tests || Dsc.find.isNotBlank()) Tag("filter on", Amb, Modifier.clickable { open(DscBox.FILTER) })
        if (st.phase == Phase.RUNNING && st.mode != Modes.DIGU) Tag(Modes.name(st.mode), Amb)
        Spacer(Modifier.weight(1f))
        when {
            st.phase != Phase.RUNNING -> Text("the radio isn't running", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            s.muted -> Text("AF all the way down: nothing to read", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            s.busy != 0L -> Text("a call is coming in on ${DscText.khz(s.busy)}", color = Grn, fontSize = 11.5.sp, maxLines = 1)
        }
        val t = utc(now)
        Text("%02d:%02d:%02d".format(t.hour, t.minute, t.second), color = Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium)
    }
}

/** "🇨🇦 VICTORIA COAST GUARD RADIO", or its number. */
private fun who(i: DscId?, other: String): String {
    if (i == null) return other
    val f = DscText.flag(i.iso)
    return (if (f.isEmpty()) "" else "$f ") + ((if (i.known) Dsc.name(i.mmsi) else null) ?: i.mmsi)
}
private fun ofWhat(i: DscId?): String = i?.let { (if (it.country.isEmpty()) "" else "${it.country} ") + it.kind.word } ?: ""

/** What was heard, the newest on top; big: two lines each. A tap opens it. */
@Composable
private fun Calls(modifier: Modifier, list: List<DscText.Item>, all: List<DscText.Item>, links: DscText.Links, now: Long, o: Dsc.Opts, show: (DscText.Item) -> Unit) {
    if (list.isEmpty()) {
        Column(modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(if (all.isEmpty()) "No calls yet. Ships and coast stations call each other here with short bursts of tones, about six seconds each."
                else if (all.none { it.last.ms > Dsc.cleared }) "Cleared. The older calls are kept: ••• → Show them all." else "None of the ${all.size} calls passes the filter.", color = Dim, fontSize = 12.5.sp)
            if (all.isEmpty()) Text("8414.5 and 12577 kHz are the busiest by day, 4207.5 and 2187.5 by night. Scan goes through them by itself.", color = Dim, fontSize = 12.sp)
        }
        return
    }
    LazyColumn(modifier.padding(horizontal = 6.dp), state = atTop(list.first().last.ms)) {
        items(list, key = { it.call.heard.key }) { i ->
            val c = i.call
            val col = dscColor(c)
            val high = c.cat == DscCall.Cat.DISTRESS || c.cat == DscCall.Cat.URGENCY
            val tail = listOfNotNull(DscText.where(c).ifEmpty { null }, c.pos?.let { DscText.pos(it) }, if (i in links.asked) "an answer" else if (i in links.answer) "was answered" else null, if (i.times.size > 1) "${i.times.size} times" else null)
            Row(Modifier.fillMaxWidth().padding(vertical = 1.dp).clip(RoundedCornerShape(7.dp)).background(if (high) col.copy(alpha = 0.16f) else Color(0x08FFFFFF)).clickable { show(i) }.height(if (o.big) 46.dp else 26.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.width(4.dp).fillMaxHeight().background(col))
                Column(Modifier.width(96.dp).padding(start = 8.dp)) {
                    Text(clock(i.last.ms, now), color = Txt, fontSize = if (o.big) 13.sp else 11.5.sp, maxLines = 1)
                    if (o.big) Text(DscText.khz(i.last.hz), color = Dim, fontSize = 11.sp, maxLines = 1)
                }
                if (o.big) Column(Modifier.weight(1f)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(who(c.from, "?"), color = Txt, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, false))
                        Text("→", color = Dim, fontSize = 13.sp)
                        Text(who(c.to, c.toText), color = Txt, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, false))
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text(DscText.headline(c), color = col, fontSize = 12.sp, fontWeight = if (high) FontWeight.Bold else FontWeight.Normal, maxLines = 1)
                        Text(tail.joinToString(" · "), color = Dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    }
                } else {
                    Text("${who(c.from, "?")}  →  ${who(c.to, c.toText)}", color = Txt, fontSize = 12.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1.4f))
                    Text(if (c.cat == DscCall.Cat.URGENCY) DscText.headline(c) else DscText.what(c), color = col, fontSize = 11.5.sp, fontWeight = if (high) FontWeight.Bold else FontWeight.Normal, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(0.8f).padding(start = 8.dp))
                    Text(tail.joinToString(" · "), color = Dim, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(0.7f).padding(start = 8.dp))
                }
                Column(Modifier.width(if (o.big) 92.dp else 76.dp).padding(end = 10.dp), horizontalAlignment = Alignment.End) {
                    if (o.big || c.heard.ok) Text("${i.last.db} dB".replace('-', '−'), color = Dim, fontSize = 11.sp, maxLines = 1)
                    if (!c.heard.ok) Text("in part", color = Amb, fontSize = 11.sp, maxLines = 1) else if (o.big) Text("checked", color = Dim.copy(alpha = 0.6f), fontSize = 10.5.sp, maxLines = 1)
                }
            }
        }
    }
}

/** One line: a distress call just in, a notice, the way back from a voice frequency, or what this is. */
@Composable
private fun Strip(now: Long, freq: Long, list: List<DscText.Item>, open: (DscCall) -> Unit) {
    val note by Dsc.note.collectAsState()
    val a = Dsc.alarm
    Row(Modifier.fillMaxWidth().height(28.dp).background(if (a != null) Color(0xFF5A1418) else Color(0xFF0B101C)).clickable(enabled = a != null) { a?.let { Dsc.calm(); open(it) } }.padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        when {
            a != null -> {
                Text("${TIME.format(utc(a.ms))}  ${DscText.what(a)} · ${who(a.ship ?: a.from, "?")}${a.pos?.let { " · " + DscText.pos(it) } ?: ""}", color = Color.White, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Mini("Close", Red) { Dsc.calm() }
            }
            now - note.second < 8000 && note.first.isNotEmpty() -> Text(note.first, color = Amb, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            else -> {
                val on = Dsc.state.on
                Text(when {
                    Dsc.back != 0L -> "On ${DscText.khz(freq)} kHz by voice: calls aren't read here"
                    on.isEmpty() -> if (Radio.running) "Not on a DSC channel: tap the frequency" else "Not listening"
                    else -> "Reads ${on.sorted().joinToString(", ") { DscText.khz(it) }} kHz · ${list.size} call${if (list.size == 1) "" else "s"}"
                }, color = Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Text("For listening only: this is no safety equipment.", color = Dim.copy(alpha = 0.75f), fontSize = 10.5.sp, maxLines = 1)
            }
        }
        if (Dsc.back != 0L) Mini("Back to ${DscText.khz(Dsc.back)}", Acc) { Dsc.tune(Dsc.back) }
    }
}

@Composable
private fun BottomRow(view: Dsc.View, o: Dsc.Opts, freq: Long, open: (DscBox) -> Unit) {
    Row(Modifier.fillMaxWidth().height(48.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        Btn(if (Dsc.scanning) "Stop the scan" else "Scan", Grn, Dsc.scanning, Modifier.width(112.dp)) { if (Dsc.scanning) Dsc.stopScan() else Dsc.startScan() }
        SmallButton("Scan what") { open(DscBox.SCAN) }
        SmallButton("‹") { Dsc.step(-1) }
        SmallButton(Dsc.here(freq)?.let { DscText.khz(it) } ?: "Frequency", Modifier.width(96.dp)) { open(DscBox.FREQ) }
        SmallButton("›") { Dsc.step(1) }
        Spacer(Modifier.weight(1f))
        Row(Modifier.clip(RoundedCornerShape(10.dp)).background(Color(0x0FFFFFFF)).padding(2.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            Dsc.View.entries.forEach { v ->
                val on = v == view
                Text(v.label, color = if (on) Acc else Dim, fontSize = 12.sp, fontWeight = FontWeight.Medium,
                    modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(if (on) Acc.copy(alpha = 0.2f) else Color.Transparent).clickable { Dsc.setView(v) }.padding(horizontal = 14.dp, vertical = 8.dp))
            }
        }
        SmallButton(if (o.big) "Smaller" else "Bigger") { Dsc.set(o.copy(big = !o.big)) }
        SmallButton("Filter", on = o.urgent || o.sure || !o.tests || Dsc.find.isNotBlank()) { open(DscBox.FILTER) }
        SmallButton("•••") { open(DscBox.MORE) }
    }
}

// ---- the boxes

/** A frequency to tap. */
@Composable
private fun FreqKey(hz: Long, on: Boolean, tap: () -> Unit) {
    Box(Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF)).border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp))
        .clickable(onClick = tap).padding(horizontal = 14.dp, vertical = 8.dp)) { Text(DscText.khz(hz), color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold) }
}

@Composable
private fun FreqBox(freq: Long, o: Dsc.Opts, close: () -> Unit) = Page("Channels", close, 760, sub = "kHz") {
    val at = Dsc.here(freq)
    for (g in DscGroup.entries) if (g != DscGroup.OWN) {
        Head(g.label.uppercase() + if (g.sub.isEmpty()) "" else "  ·  ${g.sub}")
        Chips { g.hz.forEach { f -> FreqKey(f, f == at) { Dsc.tune(f); close() } } }
    }
    Head("YOUR OWN")
    if (o.own.isNotEmpty()) Chips { o.own.forEach { f -> FreqKey(f, f == at) { Dsc.tune(f); close() } } }
    var typed by remember { mutableStateOf("") }
    val hz = typed.replace(',', '.').toDoubleOrNull()?.let { (it * 1000).roundToInt().toLong() }
    val fits = hz != null && hz in 1_600_000..29_000_000
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.width(260.dp)) { SpotField("Another, kHz", typed, number = true, clean = { t -> t.filter { it.isDigit() || it == '.' || it == ',' }.take(9) }, live = true) { typed = it } }
        SmallButton(if (fits && hz!! in Dsc.channels()) "Go there" else "Add", enabled = fits) { if (Dsc.addOwn(hz!!)) Dsc.tune(hz); close() }
        if (at != null && at in o.own) SmallButton("Remove ${DscText.khz(at)}") { Dsc.dropOwn(at) }
    }
    Note("The dial goes 1 kHz below, in USB-D. Channels within 1.7 kHz above it are read at the same time.")
}

@Composable
private fun ScanBox(o: Dsc.Opts, close: () -> Unit) = Page("Scan", close, 640, buttons = {
    SmallButton(if (Dsc.scanning) "Stop" else "Start", on = Dsc.scanning) { if (Dsc.scanning) Dsc.stopScan() else { Dsc.startScan(); close() } }
}) {
    Head("ON EACH CHANNEL")
    Chips { Dsc.DWELLS.forEach { (s, t) -> SmallButton(t, on = o.dwell == s) { Dsc.set(o.copy(dwell = s)) } } }
    val n = Dsc.scanList().size
    val round = n * o.dwell
    Note(if (n < 2) "One channel: it stays there." else "$n channels, a round takes ${if (round < 120) "$round s" else "${round / 60} min"}. It stays while a call is coming in. A distress alert is sent five times running, half a minute: " + if (round <= 30) "a round this short finds them." else "a longer round misses some.")
    Head("WHAT TO SCAN")
    for (g in DscGroup.entries) if (g != DscGroup.OWN || o.own.isNotEmpty()) Toggle(g.label, g in o.scan, Modifier.fillMaxWidth(), sub = if (g == DscGroup.OWN) o.own.joinToString("  ") { DscText.khz(it) } else g.hz.joinToString("  ") { DscText.khz(it) }) {
        Dsc.set(o.copy(scan = if (it) o.scan + g else o.scan - g))
    }
}

@Composable
private fun FilterBox(o: Dsc.Opts, n: Int, close: () -> Unit) = Page("Filter", close, 600, sub = "$n call${if (n == 1) "" else "s"} show") {
    SpotField("Find", Dsc.find, clean = { it.take(40) }, live = true) { Dsc.find = it }
    Note("A name, a number, a country, a frequency, what it's about: several words narrow it down.")
    Toggle("Only what was read whole", o.sure, Modifier.fillMaxWidth(), sub = "error check right") { Dsc.set(o.copy(sure = it)) }
    Toggle("Test calls", o.tests, Modifier.fillMaxWidth()) { Dsc.set(o.copy(tests = it)) }
    Toggle("Only distress and urgency", o.urgent, Modifier.fillMaxWidth()) { Dsc.set(o.copy(urgent = it)) }
    Note("Distress and urgency calls always show, unless Find leaves them out.")
    if (Dsc.find.isNotEmpty() || o.sure || !o.tests || o.urgent) SmallButton("Everything again") { Dsc.find = ""; Dsc.set(o.copy(sure = false, tests = true, urgent = false)) }
}

@Composable
private fun MoreBox(o: Dsc.Opts, close: () -> Unit) {
    var done by remember { mutableStateOf("") }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/csv")) { uri -> if (uri != null) Dsc.export(uri) { done = if (it.isEmpty()) "saved" else "not saved: $it" } }
    val names = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { if (it != null) { Dsc.bring(it); close() } }
    Page("DSC", close, 640) {
        Chips {
            SmallButton("Clear the list") { Dsc.clear(); close() }
            if (Dsc.cleared > 0) SmallButton("Show them all") { Dsc.showAll(); close() }
            SmallButton("Export the calls", enabled = Dsc.calls.isNotEmpty()) { export.launch("dsc-calls.csv") }
            if (done.isNotEmpty()) Text(done, color = Dim, fontSize = 11.5.sp, modifier = Modifier.padding(8.dp))
        }
        Note("Clear hides what's there; nothing is thrown away. The newest 5000 calls are kept on the phone, distress and urgency for good.")
        Head("NAMES")
        Chips {
            SmallButton("Read a file of names") { names.launch(arrayOf("text/*", "application/octet-stream")) }
            if (Dsc.ownNames > 0) SmallButton("Forget your ${Dsc.ownNames}") { Dsc.forgetNames() }
        }
        Note("272,403 ships and coast stations come with the app. Your own go first: one by one in a call's box, or a file with a line for each, number;name (OpenX6100's mmsi.txt).")
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Toggle("Sound on a distress call", o.sound, Modifier.weight(1f), sub = "two soft notes, not while transmitting or with VOX on") { Dsc.set(o.copy(sound = it)) }
            SmallButton("Try it", enabled = !Dsc.hushed(Tx.v.collectAsState().value)) { Dsc.ring("tried") }
        }
        Toggle("Miles", o.miles, Modifier.fillMaxWidth(), sub = "on the map") { Dsc.set(o.copy(miles = it)) }
        Head("THE COLOURS")
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) { Legend() }
        Note("This is for listening only. It is no safety equipment: a ship needs an approved watch receiver, and a call missing here says nothing.")
    }
}

@Composable
private fun Legend() {
    Key(Color(0xFFFF4A45), "distress")
    Key(Color(0xFFF08A1E), "urgency")
    Key(Color(0xFFE2B028), "safety")
    Key(Color(0xFF7CC87A), "routine")
    Key(Color(0xFFA98BE0), "tests itself")
    Key(Color(0xFF5CB8E0), "automatic")
}

private fun browse(ctx: Context, url: String) { try { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } catch (_: ActivityNotFoundException) { Dsc.say("No browser on this phone") } }

/** One call, all of it. */
@Composable
private fun CallBox(i: DscText.Item, links: DscText.Links, newer: DscText.Item?, older: DscText.Item?, now: Long, show: (DscText.Item) -> Unit, close: () -> Unit) {
    val ctx = LocalContext.current
    val c = i.call
    val col = dscColor(c)
    var naming by remember(c) { mutableStateOf<String?>(null) }
    var sure by remember(c) { mutableStateOf(false) }
    Page(DscText.headline(c), close, 820, sub = "${clock(i.last.ms, now)} UTC · ${DscText.khz(i.last.hz)} kHz", buttons = {
        SmallButton("Newer", enabled = newer != null) { newer?.let(show) }
        SmallButton("Older", enabled = older != null) { older?.let(show) }
    }) {
        Text(DscText.explain(c, Dsc::name), color = Txt, fontSize = 13.5.sp, lineHeight = 19.sp,
            modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(col.copy(alpha = 0.13f)).border(1.dp, col.copy(alpha = 0.5f), RoundedCornerShape(10.dp)).padding(12.dp))
        val go = DscText.follow(c).filter { Radio.canTune(it) }
        if (go.isNotEmpty()) Chips { go.forEach { f -> Btn("Listen on ${DscText.khz(f)} kHz", Grn, false) { Dsc.listen(f); close() } } }
        val who = listOfNotNull(c.from?.let { "FROM" to it }, c.to?.let { "TO" to it }, c.ship?.takeIf { it.mmsi != c.from?.mmsi }?.let { "IN DISTRESS" to it })
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for ((what, id) in who) Column(Modifier.weight(1f).clip(RoundedCornerShape(10.dp)).background(Color(0x0DFFFFFF)).padding(10.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                val s = remember(id, Dsc.named) { if (id.known) Dsc.ship(id.mmsi) else null }
                Head(what)
                Text(who(id, ""), color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                Text(listOf(id.mmsi, s?.call ?: "", ofWhat(id)).filter { it.isNotEmpty() }.joinToString(" · "), color = Dim, fontSize = 11.5.sp)
                if (!s?.type.isNullOrEmpty() && s!!.type != "Coast station") Text(s.type, color = Dim, fontSize = 11.5.sp)
                if (id.known) Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    SmallButton(if (Dsc.isMine(id.mmsi)) "Your name" else "Name it") { naming = if (naming == id.mmsi) null else id.mmsi }
                    if (id.kind == DscId.Kind.SHIP) SmallButton("VesselFinder") { browse(ctx, "https://www.vesselfinder.com/vessels/details/${id.mmsi}") }
                }
            }
        }
        naming?.let { m ->
            SpotField("Your name for $m", if (Dsc.isMine(m)) Dsc.name(m) ?: "" else "", clean = { it.take(60) }) { Dsc.setName(m, it); naming = null }
        }
        val asked = links.asked[i]
        val answer = links.answer[i]
        if (asked != null || answer != null) Chips {
            asked?.let { SmallButton("The call it answers, ${clock(it.last.ms, now)}") { show(it) } }
            answer?.let { SmallButton("Its answer, ${clock(it.last.ms, now)}") { show(it) } }
        }
        Head("WHAT WAS SENT")
        val f = remember(c) { DscText.fields(c) }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            for (half in listOf(f.take((f.size + 1) / 2), f.drop((f.size + 1) / 2))) Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                for ((k, v) in half) Row { Text(k, color = Dim, fontSize = 11.5.sp, modifier = Modifier.width(150.dp)); Text(v, color = if (k == "Error check" && !c.heard.ok) Amb else Txt, fontSize = 11.5.sp, modifier = Modifier.weight(1f)) }
            }
        }
        Head("HOW IT WAS HEARD")
        Text(i.times.takeLast(12).joinToString("   ") { "${DscText.day(it.ms).takeLast(8)}  ${DscText.khz(it.hz)}  ${"${it.db}".replace('-', '−')} dB${if (it.off == 0) "" else "  ${if (it.off > 0) "+" else "−"}${kotlin.math.abs(it.off)} Hz"}" } + if (i.times.size > 12) "   (${i.times.size} in all)" else "", color = Txt, fontSize = 11.5.sp)
        Chips {
            SmallButton("Share") {
                val t = DscText.card(c, Dsc::name)
                try { ctx.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, t), null)) } catch (_: ActivityNotFoundException) { }
            }
            c.pos?.let { SmallButton("On the map") { Dsc.map.picked = markOf(c); Dsc.setView(Dsc.View.MAP); close() } }
            SmallButton(if (sure) "Delete it: sure?" else "Delete") { if (sure) { Dsc.delete(i); close() } else sure = true }
        }
    }
}

// ---- the map

private fun place(p: DscPos, approx: Boolean, where: String) = MapPlace(p.lat, p.lon, Math.toDegrees(ln(tan(PI / 4 + Math.toRadians(p.lat.coerceIn(-85.0, 85.0)) / 2))), approx, "", where)

/** Its mark on the map: one for a ship, wherever it said it was last. */
private fun markOf(c: DscCall) = "p" + ((if (c.cat == DscCall.Cat.DISTRESS) c.ship else c.from)?.takeIf { it.known }?.mmsi ?: c.heard.key)
private class DscShown(val scene: MapScene, val items: Map<String, DscText.Item>, val heard: Int, val placed: Int)

/** Coast stations where their town is, ships where they said they were; lines between the two ends of a call. */
private fun shown(list: List<DscText.Item>): DscShown {
    val marks = LinkedHashMap<String, MapMark>()
    val items = HashMap<String, DscText.Item>()
    val links = LinkedHashMap<String, MapLink>()
    val me = Spots.call.value.trim().uppercase()
    val home = MapData.place(me, Station.grid.value)
    val ships = HashMap<String, MapPlace>()              // the newest position of each
    for (i in list) { val c = i.call; val p = c.pos ?: continue; val s = (if (c.cat == DscCall.Cat.DISTRESS) c.ship else c.from)?.mmsi ?: continue; ships.putIfAbsent(s, place(p, false, "")) }
    fun strength(db: Int) = ((db + 8) / 38f).coerceIn(0.1f, 1f)
    fun at(id: DscId?): MapPlace? = if (id == null || !id.known) null else if (id.kind == DscId.Kind.COAST) Dsc.coasts[id.mmsi]?.let { place(it, true, id.country) } else ships[id.mmsi]
    var placed = 0
    for (i in list.take(500)) {
        val c = i.call
        val col = dscColor(c)
        val high = c.cat == DscCall.Cat.DISTRESS || c.cat == DscCall.Cat.URGENCY
        val a = at(c.from); val b = at(c.to)
        if (c.pos != null) {
            val k = markOf(c)
            val was = marks[k]
            val s = if (c.cat == DscCall.Cat.DISTRESS) c.ship else c.from
            if (was == null || (high && was.ring == null)) marks[k] = MapMark(k, was?.place ?: place(c.pos!!, false, ""), col, 1f, if (high) 3 else 1, if (high) col else Txt, strength(i.last.db), if (high) Red else null)
            if (was == null || marks[k] !== was) items[k] = i
            if (s != null && high && a != null && c.from?.mmsi != s.mmsi) links["$k|"] = MapData.link(a, marks[k]!!.place, col.copy(alpha = 0.7f), 1.5f)
        }
        for ((id, p) in listOf(c.from to a, c.to to b)) if (id != null && p != null && id.kind == DscId.Kind.COAST && id.mmsi !in marks) {
            marks[id.mmsi] = MapMark(id.mmsi, p, if (id === c.from) col else Color(0xFF9FB4D0), if (id === c.from) 1f else 0.75f, 0, if (id === c.from) Txt else Dim, strength(i.last.db), heard = id === c.from)
            items[id.mmsi] = i
        }
        if (a != null || b != null || c.pos != null) placed++
        if (a != null && b != null && links.size < 150) { val k = listOf(c.from!!.mmsi, c.to!!.mmsi).sorted().joinToString("|"); if (k !in links && (a.lat != b.lat || a.lon != b.lon)) links[k] = MapData.link(a, b, col.copy(alpha = 0.6f), 1.2f) }
    }
    return DscShown(MapScene(home, me.ifEmpty { "you" }, "", marks.values.toList(), links.values.toList()), items, list.size, placed)
}

/** The name on the map, not the number. */
private fun label(k: String, i: DscText.Item?): String = if (k.startsWith("p")) i?.call?.let { c -> (if (c.cat == DscCall.Cat.DISTRESS) c.ship else c.from)?.let { Dsc.name(it.mmsi) ?: it.mmsi } } ?: "not identified" else Dsc.name(k) ?: k

@Composable
private fun DscMap(modifier: Modifier, full: Boolean, list: List<DscText.Item>, show: (DscText.Item) -> Unit) {
    val state = Dsc.map
    val load = MapData.state
    val me = Spots.call.collectAsState().value
    val grid = Station.grid.collectAsState().value
    val s = remember(list, load, me, grid, Dsc.named, Dsc.coasts) { if (load == MapData.Load.READY) shown(list) else DscShown(MapScene(null, "", "", emptyList(), emptyList()), emptyMap(), list.size, 0) }
    // the map writes a station's id beside it: its name then, the number only where there's none
    val names = remember(s) { val used = HashSet<String>(); s.scene.marks.associate { m -> m.id to label(m.id, s.items[m.id]).let { n -> var t = n; var k = 2; while (!used.add(t)) t = "$n ($k)".also { k++ }; t } } }
    val back = remember(names) { names.entries.associate { it.value to it.key } }
    LaunchedEffect(names, state.picked) { state.picked?.let { p -> if (p !in back) names[p]?.let { state.picked = it } } }          // "On the map" picks by the call
    val scene = remember(s, names, full) { s.scene.copy(marks = s.scene.marks.map { it.copy(id = names.getValue(it.id), label = if (full) it.label else null) }) }
    var switches by remember { mutableStateOf(false) }
    Box(modifier.clipToBounds()) {
        WorldMap(state, scene, bottom = if (full) LEGEND else 0, small = !full) { m ->
            val c = s.items[back[m.id]]?.call
            val d = scene.home?.let { h -> MapData.distance(h, m.place).let { "  ${Dsc.far(it.first)}  az ${it.second.roundToInt() % 360}" } } ?: ""
            "${m.id}${c?.let { "  ${DscText.what(it)}" } ?: ""}${if (m.place.approx) "  ${m.place.where}" else ""}$d"
        }
        if (load == MapData.Load.FAILED) Text("The map couldn't be loaded.", color = Amb, fontSize = 13.sp, modifier = Modifier.align(Alignment.Center))
        s.items[back[state.picked ?: ""]]?.let { i -> Row(Modifier.align(Alignment.TopStart).padding(6.dp).height(32.dp)) { Mini("Its newest call", Acc) { show(i) } } }
        if (full) {
            Column(Modifier.align(Alignment.TopEnd).padding(top = 6.dp, end = 8.dp), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Status("${s.placed} of ${s.heard} call${if (s.heard == 1) "" else "s"} with a place")
                if (load == MapData.Load.READY && s.placed == 0) Status("Ships seldom say where they are; coast stations show at their town", Dim)
                if (scene.home == null && load == MapData.Load.READY) Status("Your callsign or grid is missing: Apps → My station", Amb)
            }
            Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(LEGEND.dp).background(Color(0xB3060A14)).padding(start = 10.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Legend()
                Key(YouC, "you")
                Spacer(Modifier.weight(1f))
                MapButtons(state, switches) { switches = !switches }
            }
            if (switches) MapSwitches({ switches = false }, "") {}
        } else if (state.mode == MapMode.HAND) MapBack(state, Modifier.align(Alignment.BottomEnd))
    }
}
