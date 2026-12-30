// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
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
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Locale
import kotlin.math.abs

private val Card = Color(0xFF0F1521)
private val Violet = Color(0xFFB58CFF)
private val Blue = Color(0xFF5C9DFF)
private val HM = java.time.format.DateTimeFormatter.ofPattern("HH:mm", Locale.US).withZone(java.time.ZoneId.systemDefault())
private fun clock(at: Long, f: java.time.format.DateTimeFormatter = HM) = f.format(java.time.Instant.ofEpochSecond(at))

private val AprsKind.title get() = when (this) { AprsKind.POSITION -> "Position"; AprsKind.MESSAGE -> "Message"; AprsKind.ACK -> "Receipt"; AprsKind.BULLETIN -> "Bulletin"; AprsKind.OBJECT -> "Object"; AprsKind.STATUS -> "Status"; AprsKind.WEATHER -> "Weather"; AprsKind.OTHER -> "Other" }
private val AprsKind.colour get() = when (this) { AprsKind.POSITION -> Grn; AprsKind.MESSAGE, AprsKind.ACK -> Acc; AprsKind.BULLETIN -> Red; AprsKind.OBJECT -> Violet; AprsKind.WEATHER -> Blue; else -> Dim }
private val AprsTnc.Line.mine get() = went != AprsTnc.Went.HEARD
private fun toMe(s: AprsSays) = s.to.isNotEmpty() && Ax.base(s.to) == Ax.base(Spots.call.value)
private fun words(l: AprsTnc.Line): String {
    val s = l.says
    val t = s.text.ifEmpty { if (s.kind == AprsKind.POSITION) "" else "(nothing in it)" }
    return if (s.to.isEmpty()) t else "To ${if (!l.mine && toMe(s)) "you" else s.to}: $t"
}
/** km and degrees from here, by what it or the station's last position says. */
private fun far(l: AprsTnc.Line, grid: String): Pair<Int, Int>? {
    if (l.mine) return null
    val to = if (l.says.lat != null && l.says.lon != null) l.says.lat to l.says.lon else if (l.says.kind == AprsKind.OBJECT) return null else AprsTnc.places[l.who] ?: return null
    return AprsText.way(AprsText.grid(grid) ?: return null, to)
}

/** Another app in front; this one goes on (AprsTnc). */
private fun openDroid(ctx: Context) {
    val i = ctx.packageManager.getLaunchIntentForPackage("org.aprsdroid.app")
    if (i == null) AprsTnc.say("APRSdroid isn't on this phone") else ctx.startActivity(i)
}

private enum class AprsPage { NONE, HELP, BAND }

/** The APRS page (picture AR2, with AR6's packet in full; Randal, 2026-12-29): from the APRS app to the antenna at the top, the packets, the waterfall. */
@Composable
internal fun AprsScreen(close: () -> Unit) {
    DisposableEffect(Unit) {
        AprsTnc.open()
        onDispose { AprsTnc.close() }
    }
    var page by remember { mutableStateOf(AprsPage.NONE) }
    var shown by remember { mutableStateOf<AprsTnc.Line?>(null) }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { now = System.currentTimeMillis(); delay(250) } }
    val version by AprsTnc.version
    val ctx = LocalContext.current
    BackHandler { if (shown != null) shown = null else close() }
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
                Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
                AppIcon("aprs")
                Text("APRS", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                val note by AprsTnc.note.collectAsState()
                val said = note.first.isNotEmpty() && now - note.second < 8000
                Text(if (said) note.first else AprsTnc.trouble, color = if (said) Amb else Red, fontSize = 12.sp, maxLines = 2, lineHeight = 14.sp, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (Tx.v.collectAsState().value[Tx.ON_AIR] != 0.0) AirLine()
                DriveTag(DriveApp.APRS)
            }
            Column(Modifier.weight(1f).fillMaxWidth().padding(start = 8.dp, end = 8.dp, top = 5.dp, bottom = 7.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Chain(now) { page = it }
                Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Packets(version, shown, Modifier.weight(1f).fillMaxHeight()) { shown = if (shown === it) null else it }
                    val s = shown
                    if (s == null) Falls(Modifier.width(216.dp).fillMaxHeight()) else Whole(s, version, Modifier.width(300.dp).fillMaxHeight(), { openDroid(ctx) }) { shown = null }
                }
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (AprsTnc.may) Btn("■ TX enabled", Red, true) { AprsTnc.send(false) } else Btn("TX enable", Grn, false) { AprsTnc.send(true) }
                    Btn("Open APRSdroid", Acc, true) { openDroid(ctx) }
                    Btn("APRS app settings", Txt, false) { page = AprsPage.HELP }
                    Spacer(Modifier.weight(1f))
                    if (AprsTnc.lines.isNotEmpty()) Btn("Clear", Txt, false) { shown = null; AprsTnc.clear() }
                }
            }
        }
        val shut = { page = AprsPage.NONE }
        when (page) {
            AprsPage.NONE -> {}
            AprsPage.HELP -> Help(shut) { shut(); openDroid(ctx) }
            AprsPage.BAND -> Bands(shut)
        }
        DriveBox(DriveApp.APRS, 1500)
        AppAsk()
    } }
}

@Composable
private fun Step(name: String, right: String, what: String, c: Color, modifier: Modifier, tap: (() -> Unit)? = null) {
    val s = RoundedCornerShape(12.dp)
    Column(modifier.height(56.dp).clip(s).background(c.copy(alpha = 0.1f)).border(1.dp, c.copy(alpha = 0.5f), s).then(if (tap != null) Modifier.clickable(onClick = tap) else Modifier).padding(horizontal = 12.dp), verticalArrangement = Arrangement.Center) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(name, color = Txt, fontSize = 13.5.sp, fontWeight = FontWeight.Bold, maxLines = 1, modifier = Modifier.weight(1f))
            Text(right, color = c, fontSize = 12.5.sp, fontWeight = FontWeight.Bold, maxLines = 1)
        }
        Text(what, color = Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
@Composable
private fun Between(t: String, on: Boolean) = Column(Modifier.width(58.dp), horizontalAlignment = Alignment.CenterHorizontally) {
    Text(t, color = Dim, fontSize = 10.5.sp, maxLines = 1)
    Text("⇄", color = if (on) Grn else Color(0xFF5B667C), fontSize = 17.sp, lineHeight = 19.sp)
}

/** From the APRS app to the antenna: what's there, what's missing. */
@Composable
private fun Chain(now: Long, open: (AprsPage) -> Unit) {
    val freq by Radio.freq.collectAsState()
    val air = Tx.v.collectAsState().value[Tx.ON_AIR] != 0.0
    val n = AprsTnc.now
    val droid = AprsTnc.programs > 0
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Step("APRS app", if (droid) "✓" else "?", when {
            !droid -> "Not connected: tap for its settings"
            AprsTnc.programs > 1 -> "${AprsTnc.programs} are connected: one is enough"
            AprsTnc.lastFrom == 0L -> "Connected"
            else -> "Connected · last packet ${clock(AprsTnc.lastFrom / 1000)}"
        }, if (droid) Grn else Amb, Modifier.weight(1f)) { open(AprsPage.HELP) }
        Between("${AprsTnc.sent} sent", droid && AprsTnc.ready)
        Step("Modem", if (AprsTnc.ready) "✓" else if (AprsTnc.trouble.isNotEmpty()) "✕" else "…", when {
            AprsTnc.trouble.isNotEmpty() -> "Not there"
            !AprsTnc.ready -> "Starting"
            AprsTnc.onAir -> "Sending" + if (AprsTnc.waiting > 1) " · ${AprsTnc.waiting - 1} more to go" else ""
            n.ptt && AprsTnc.waiting == 0 -> "Finishing the last packet, off the air"       // it was cut off: the modem goes on to its end
            AprsTnc.waiting > 0 -> if (n.busy && !n.ptt) "Channel busy · ${AprsTnc.waiting} to go" else "${AprsTnc.waiting} to go"
            n.busy -> "Hears a signal"
            else -> "VARA HF, 500 Hz · listening"
        }, if (AprsTnc.ready) (if (n.busy && !AprsTnc.onAir && !n.ptt) Acc else Grn) else if (AprsTnc.trouble.isNotEmpty()) Red else Dim, Modifier.weight(1f))
        Between("${AprsTnc.heard} heard", AprsTnc.ready && AppRadio.live())
        val there = AprsText.DIALS.any { abs(it - freq) < 20 } || OwnFreqs.of("aprs").collectAsState().value.any { abs(it - freq) < 20 }
        Step(listOf(Adif.bandName(freq), "%.4f".format(Locale.US, freq / 1e6)).filter { it.isNotEmpty() }.joinToString(" · ") + " ▾", if (air) "TX" else if (AprsTnc.may) "ON" else "OFF", when {
            !Radio.running -> "The radio isn't running"
            air -> "On the air"
            !there -> "Not an APRS frequency: tap to choose"
            AprsTnc.may -> "TX enabled"
            else -> "Only listening: TX is off"
        }, if (!Radio.running || !there) Amb else if (air || AprsTnc.may) Red else Grn, Modifier.weight(1f)) { open(AprsPage.BAND) }
    }
}

@Composable
private fun Right(l: AprsTnc.Line, size: Double = 12.0) {
    val (t, c) = when (l.went) {
        AprsTnc.Went.HEARD -> l.snr?.let { "%.0f dB".format(Locale.US, it).replace("-0 ", "0 ").replace('-', '−') to (if (it > 0) Grn else if (it > -6) Amb else Dim) } ?: ("" to Dim)
        AprsTnc.Went.WAITS -> if (AprsTnc.onAir(l)) "● TX" to Red else "waits" to Amb
        AprsTnc.Went.SENT -> "sent ✓" to Amb
        AprsTnc.Went.NOT -> "not sent" to Red
    }
    Text(t, color = c, fontSize = size.sp, fontWeight = FontWeight.Bold, maxLines = 1, textAlign = TextAlign.End, modifier = Modifier.width(54.dp))
}

/** Heard and sent, the newest at the top. */
@Composable
private fun Packets(version: Int, shown: AprsTnc.Line?, modifier: Modifier, tap: (AprsTnc.Line) -> Unit) {
    val grid by Station.grid.collectAsState()
    val l = remember(version) { AprsTnc.lines.reversed() }
    Box(modifier.clip(RoundedCornerShape(12.dp)).background(Card).border(1.dp, Line, RoundedCornerShape(12.dp))) {
        if (l.isEmpty()) Text(if (AprsTnc.programs > 0) "Nothing heard yet. Packets show here and in the APRS app." else "Packets you hear and send show here.\nConnect APRSdroid for the map and the messages: \"APRS app settings\" says how.",
            color = Dim, fontSize = 12.5.sp, lineHeight = 18.sp, textAlign = TextAlign.Center, modifier = Modifier.align(Alignment.Center).padding(20.dp))
        val list = rememberLazyListState()
        // at the top it follows the newest, however many came while the other app was in front; scrolled down it stays where you read
        var follow by remember { mutableStateOf(true) }
        var top by remember { mutableStateOf<Any?>(null) }      // the newest as the finger came down: still the first in sight, then others came in under it
        LaunchedEffect(list) { snapshotFlow { list.isScrollInProgress }.collect { moving ->
            if (moving) top = AprsTnc.lines.lastOrNull()?.id
            else {
                follow = list.firstVisibleItemIndex == 0 || list.layoutInfo.visibleItemsInfo.firstOrNull { it.index == list.firstVisibleItemIndex }?.key == top
                if (follow && list.firstVisibleItemIndex > 0) launch { list.scrollToItem(0) }      // of its own: a finger that breaks it off doesn't end this
            }
        } }
        LaunchedEffect(AprsTnc.clears) { follow = true; list.scrollToItem(0) }      // what waits to go out stays in it
        LaunchedEffect(l.firstOrNull()) { if (follow) list.scrollToItem(0) }
        LazyColumn(state = list, modifier = Modifier.fillMaxSize()) {
            items(l, key = { it.id }) { e ->
                val s = e.says
                Row(Modifier.fillMaxWidth().height(31.dp).background(if (e === shown) Acc.copy(alpha = 0.16f) else if (e.mine) WlC.copy(alpha = 0.07f) else Color.Transparent).clickable { tap(e) }.padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(clock(e.at), color = Dim, fontSize = 11.5.sp)
                    Text(if (e.mine) "You" else e.ax.from, color = if (e.mine) Amb else Txt, fontSize = 13.sp, fontWeight = FontWeight.Bold, maxLines = 1, modifier = Modifier.width(78.dp))
                    Text(s.kind.title, color = if (e.mine) Amb else s.kind.colour, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, textAlign = TextAlign.Center,
                        modifier = Modifier.width(62.dp).clip(RoundedCornerShape(5.dp)).background((if (e.mine) Amb else s.kind.colour).copy(alpha = 0.14f)).padding(vertical = 2.dp))
                    Text(words(e), color = if (!e.mine && s.kind == AprsKind.MESSAGE && toMe(s)) Color.White else Txt, fontSize = 12.5.sp, fontWeight = if (!e.mine && s.kind == AprsKind.MESSAGE && toMe(s)) FontWeight.Bold else FontWeight.Normal, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    if (shown == null) far(e, grid)?.let { (km, deg) -> Text("${km(km.toDouble())} ${WlText.way(deg)}", color = Dim, fontSize = 11.5.sp, maxLines = 1) }
                    Right(e)
                }
            }
        }
    }
}

@Composable
private fun Fact(k: String, v: String, c: Color = Txt) = Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
    Text(k, color = Dim, fontSize = 11.5.sp, maxLines = 1)
    Text(v, color = c, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.End, modifier = Modifier.weight(1f))
}

/** One packet, everything in it (picture AR6). */
@Composable
private fun Whole(l: AprsTnc.Line, version: Int, modifier: Modifier, answer: () -> Unit, close: () -> Unit) {
    val ctx = LocalContext.current
    val grid by Station.grid.collectAsState()
    val s = l.says
    val c = if (l.mine) Amb else s.kind.colour
    @Suppress("UNUSED_EXPRESSION") version          // "waits" becomes "sent"
    Column(modifier.clip(RoundedCornerShape(12.dp)).background(Card).border(1.dp, Line, RoundedCornerShape(12.dp)).padding(start = 11.dp, end = 11.dp, top = 6.dp, bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(if (l.mine) "You" else l.ax.from, color = Txt, fontSize = 17.sp, fontWeight = FontWeight.Bold, maxLines = 1)
            Tag(s.kind.title, c)
            Spacer(Modifier.weight(1f))
            Text("✕", color = Dim, fontSize = 17.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 8.dp, vertical = 3.dp))
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (s.text.isNotEmpty()) SelectionContainer { Text(s.text, color = Txt, fontSize = 14.sp, modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(9.dp)).background(c.copy(alpha = 0.13f)).padding(horizontal = 10.dp, vertical = 7.dp)) }
            if (s.to.isNotEmpty()) Fact("To", if (toMe(s)) "${s.to} (you)" else s.to)
            Fact("When", clock(l.at, WL_CLOCK))
            when (l.went) {
                AprsTnc.Went.HEARD -> {
                    l.snr?.let { Fact("Signal to noise", "%.1f dB".format(Locale.US, it).replace('-', '−'), if (it > 0) Grn else Amb) }
                    far(l, grid)?.let { (km, deg) -> Fact("Distance", "${km(km.toDouble())}, ${WlText.way(deg)}") }
                    val by = l.ax.via.filter { it.endsWith("*") }.map { it.dropLast(1) }
                    if (l.who != l.ax.from) Fact("Passed on by", l.ax.from)
                    Fact("Came", if (by.isEmpty()) "directly" else "through ${by.joinToString(", ")}")
                }
                AprsTnc.Went.WAITS -> if (AprsTnc.onAir(l)) Fact("Sent", "going out now", Red) else Fact("Sent", "waits for a clear channel", Amb)
                AprsTnc.Went.SENT -> Fact("Sent", "yes", Amb)
                AprsTnc.Went.NOT -> Fact("Sent", "no", Red)
            }
            if (s.lat != null && s.lon != null) Fact("Position", "%.4f, %.4f".format(Locale.US, s.lat, s.lon).replace('-', '−'))
            Head("THE PACKET")
            SelectionContainer { Text(AprsText.plain(l.ax), color = Color(0xFFA9B6CC), fontSize = 11.sp, lineHeight = 15.sp, fontFamily = FontFamily.Monospace, modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(Color(0xFF05080F)).padding(horizontal = 9.dp, vertical = 6.dp)) }
        }
        val p = if (s.lat != null && s.lon != null) s.lat to s.lon else if (l.mine || s.kind == AprsKind.OBJECT) null else AprsTnc.places[l.who]
        if (p != null || !l.mine) Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            if (p != null) SmallButton("On the map", Modifier.weight(1f)) {
                val at = "%.5f,%.5f".format(Locale.US, p.first, p.second)
                try { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("geo:$at?q=$at(${Uri.encode(s.name.ifEmpty { l.who })})"))) } catch (_: android.content.ActivityNotFoundException) { AprsTnc.say("There's no map app on this phone") }
            }
            if (!l.mine) SmallButton("Answer in APRSdroid", Modifier.weight(1.4f), on = true, onClick = answer)
        }
    }
}

private const val LOW = 1000f
private const val HIGH = 2000f

/** The waterfall round the packets, half a minute of it, the newest at the top; what we sent is orange. */
@Composable
private fun Falls(modifier: Modifier) {
    val state = AudioWaterfallState.link
    val measure = rememberTextMeasurer()
    LaunchedEffect(Unit) { while (true) withFrameNanos { state.slide(it) } }
    val src = remember { android.graphics.Rect() }
    val dst = remember { android.graphics.RectF() }
    val paint = remember { android.graphics.Paint().apply { isFilterBitmap = true } }
    Canvas(modifier.clip(RoundedCornerShape(12.dp)).clipToBounds()) {
        state.version.intValue
        val h = size.height - 15.dp.toPx()
        val w = size.width
        val rows = state.rows
        val one = h / rows
        val first = state.top
        fun y(row: Long) = (first - row + (state.shown - first).toFloat() - 1) * one
        clipRect(0f, 0f, w, h) {
            drawRect(Color(state.floor))
            if (first >= 0) {
                val l = state.lineOf(first)
                src.set((LOW / 3000 * 512).toInt(), l, (HIGH / 3000 * 512).toInt(), l + rows + 1)
                dst.set(0f, y(first), w, y(first) + (rows + 1) * one)
                drawIntoCanvas { it.nativeCanvas.drawBitmap(state.bitmap, src, dst, paint) }
                val newest = state.timeOf(first)
                if (newest != null) {
                    fun at(t: Double): Float {
                        if (t >= newest) return 0f
                        val r = state.rowAt(t, first, rows + 1)
                        return if (r < 0) ((newest - t) / state.seconds * h).toFloat() else y(r)
                    }
                    for (o in AprsTnc.overs) {
                        val up = if (o[1] == 0.0) 0f else at(o[1])
                        if (up < h) drawRect(WlC, Offset(0f, up), Size(w, maxOf(at(o[0]) - up, one)), blendMode = BlendMode.Color)
                    }
                }
            }
        }
        for (f in listOf(1250, 1500, 1750)) {
            val t = measure.measure("$f", TextStyle(color = Dim, fontSize = 10.sp))
            val x = (f - LOW) / (HIGH - LOW) * w
            drawText(t, topLeft = Offset(x - t.size.width / 2, h + 1.dp.toPx()))
        }
    }
}

/** How the APRS app is told to use this as its TNC. */
@Composable
private fun Help(close: () -> Unit, open: () -> Unit) = Page("APRS app settings", close, 640) {
    val call = Spots.call.collectAsState().value.ifEmpty { "Apps → My station" }
    Note("APRSdroid has the map, the messages and the objects; this page is its radio. Set it up once:")
    listOf(
        "In APRSdroid 2.0: Settings, at the bottom → Connection Preferences",
        "Connection Protocol: TNC (KISS). Not VARA HF: that one uses the phone's own sound",
        "Connection Type: TCP/IP",
        "Server: 127.0.0.1:${AprsTnc.PORT}",
        "Your callsign there must be yours here too ($call); an SSID like -7 is fine",
        "Then, back in its Log, the pin at the top → Start Tracking: the first box here turns green",
    ).forEachIndexed { i, t ->
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Text("${i + 1}", color = Acc, fontSize = 13.sp, fontWeight = FontWeight.Bold)
            Text(t, color = Txt, fontSize = 13.sp, lineHeight = 18.sp)
        }
    }
    Note("Leave this page open: it goes on while the other app is in front, and stops when you go back to the spectrum. TX is off each time it opens.")
    Head("SHORT AND SELDOM: PACKETS ARE SLOW, AND EVERYBODY SHARES THE FREQUENCY")
    Note("As APRSdroid comes, a position takes about 20 seconds on the air. In its Settings, turn on Compressed Beacon Settings → Normal, and empty the Comment field: 12 seconds; without the altitude too (Position privacy) 6. " +
        "Under Location Settings, take periodic with a long time, or manual, instead of SmartBeaconing, which sends often while you drive. The longest message takes 32 seconds.")
    Note("Any other APRS app or program on this phone that knows KISS over TCP works too, at the same address. Connect one at a time.")
    Btn("Open APRSdroid", Acc, true, tap = open)
}

@Composable
private fun Bands(close: () -> Unit) = Page("Frequency", close, 560) {
    val freq by Radio.freq.collectAsState()
    fun go(hz: Long) { if (Radio.status.value.locked) AprsTnc.say("The dial is locked: unlock it first") else { Radio.tune(hz.toDouble(), exact = true); close() } }
    Chips {
        AprsText.DIALS.forEach { hz ->
            val on = abs(freq - hz) < 20
            Column(Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF)).border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp))
                .clickable { go(hz) }.padding(horizontal = 18.dp, vertical = 7.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(Adif.bandName(hz), color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                Text("%.4f".format(Locale.US, hz / 1e6), color = Dim, fontSize = 10.5.sp)
            }
        }
    }
    OwnFreqRow("aprs", AprsTnc::say, { Radio.tune(it.toDouble(), exact = true) }, close)
    Note("Where APRS stations with VARA HF meet, USB. Stations with 300 or 1200 baud packet are elsewhere and can't be read here.")
}
