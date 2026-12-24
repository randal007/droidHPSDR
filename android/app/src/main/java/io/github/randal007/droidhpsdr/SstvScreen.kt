// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.graphics.Bitmap
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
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
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

private enum class SstvBox { NONE, BAND, NOW, QSO, MORE, LOG }
private enum class SstvView { MAIN, SEND, PICS, PICTURE }
private val Panel = Color(0xFF080D17)
private val WHEN = DateTimeFormatter.ofPattern("d MMM  HH:mm", Locale.UK)
private fun day(s: Long) = WHEN.format(Instant.ofEpochSecond(s).atZone(ZoneOffset.UTC))
private fun mhz(hz: Long) = "%.3f".format(Locale.US, hz / 1e6)

/** SSTV, full size over the radio screen: the picture big at the left, growing line by line; the waterfall, what's going on and the
 *  last pictures at its right. Sending is a screen of its own: what it shows is what goes out. */
@Composable
internal fun SstvScreen(close: () -> Unit) {
    DisposableEffect(Unit) {
        Sstv.open()
        onDispose { Sstv.close() }
    }
    var box by remember { mutableStateOf(SstvBox.NONE) }
    var view by remember { mutableStateOf(SstvView.MAIN) }
    var pic by remember { mutableStateOf("") }                  // the one that's open, by its id
    var from by remember { mutableStateOf(SstvView.MAIN) }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { Sstv.poll(); now = System.currentTimeMillis(); delay(120) } }
    var big by remember { mutableStateOf<String?>(null) }       // on the whole screen: a file, "" = the one coming in
    val look = { p: Sstv.Pic -> from = view; pic = p.id; view = SstvView.PICTURE }
    val make = { w: SstvWords -> Sstv.set(Sstv.draft.value.copy(words = w)); view = SstvView.SEND }
    val back = { if (view == SstvView.MAIN) close() else view = if (view == SstvView.PICTURE) from else SstvView.MAIN }
    BackHandler { back() }
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Column(Modifier.fillMaxSize()) {
      // the front page has its own Stop
      if (onItsWay() && (view != SstvView.MAIN || box != SstvBox.NONE || big != null)) OnAir()
      Box(Modifier.weight(1f).fillMaxWidth()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) {
            awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
        })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            when (view) {
                SstvView.MAIN -> Main(now, back, { box = it }, look, make, { big = "" }) { view = SstvView.PICS }
                SstvView.SEND -> Compose(now, back) { view = SstvView.MAIN }
                SstvView.PICS -> Pictures(now, back, look)
                SstvView.PICTURE -> Picture(pic, now, back, { pic = it }, { big = it }) { p, w ->
                    if (w == null) { p.file(false)?.let { Sstv.source(it.path) }; make(SstvText.WORDS.last()) }
                    else { if (SstvText.looksCall(p.call)) Sstv.work(p.call); SstvTheirs.id = p.id; make(w) }
                }
            }
        }
        when (box) {
            SstvBox.NONE -> {}
            SstvBox.BAND -> BandBox { box = SstvBox.NONE }
            SstvBox.NOW -> NowBox { box = SstvBox.NONE }
            SstvBox.QSO -> QsoBox({ box = SstvBox.LOG }) { box = SstvBox.NONE }
            SstvBox.MORE -> MoreBox { box = SstvBox.NONE }
            SstvBox.LOG -> LogBox { box = SstvBox.NONE }
        }
        big?.let { f -> Big(f) { big = null } }
        AppAsk()
      }
    } }
}

private fun onItsWay() = Sstv.state.tx != 0 || Sstv.sending != null
/** What's on its way out, by the core's word when it's on the air (this phone may have connected in the middle): mode, how much is out, seconds to go. */
private fun sentMode() = (if (Sstv.state.tx == 2) Sstv.state.mode else null) ?: Sstv.sending?.d?.mode
private fun sentSecs() = Sstv.sending?.secs ?: sentMode()?.let { SstvText.seconds(it, Sstv.ident()) } ?: 0.0
private fun sentWhat(): String { val s = Sstv.state; val g = Sstv.sending
    return if (s.tx == 2) "Sending ${sentMode()?.title ?: "a picture"}" else if (g != null && !g.way.went && g.way.part > 0) "Handing the picture over: ${(g.way.part * 100).roundToInt()} %" else "Getting ready to send" }
private fun sentLeft() = if (Sstv.state.tx == 2) SstvText.time(sentSecs() * (1 - Sstv.state.txPart)) + " to go" else ""

/** Over every page but the front one while a picture is on its way out: that it is, and Stop. */
@Composable
private fun OnAir() = Row(Modifier.fillMaxWidth().height(42.dp).background(if (Sstv.state.tx == 2) Color(0xFF4A1016) else Color(0xFF2A1218)).windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)).padding(horizontal = 12.dp),
    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
    val tx = Tx.v.collectAsState().value
    Text("▲ ${sentWhat()}", color = Color.White, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
    Text(sentLeft(), color = Txt, fontSize = 12.sp, maxLines = 1)
    if (Sstv.state.tx == 2) Text("%.1f W · SWR %.1f".format(Locale.US, tx[Tx.FWD], tx[Tx.SWR]), color = if (tx[Tx.HIGH_SWR] != 0.0) Red else Txt, fontSize = 11.5.sp, maxLines = 1)
    Box(Modifier.weight(1f).height(4.dp).clip(RoundedCornerShape(2.dp)).background(Color(0x1AFFFFFF))) { Box(Modifier.fillMaxHeight().fillMaxWidth(if (Sstv.state.tx == 2) Sstv.state.txPart.coerceIn(0f, 1f) else 0f).background(Red)) }
    Btn("Stop", Red, true, Modifier.width(110.dp)) { Sstv.halt() }
}

/** The picture that goes back small in the corner: the one you replied to, else the last one that came. */
private object SstvTheirs { var id by mutableStateOf("") }

/** A file's picture, read off the main thread. */
@Composable
private fun bitmap(path: String?): Bitmap? = produceState<Bitmap?>(path?.let { Sstv.cache.get(it) }, path) {
    value = path?.let { Sstv.cache.get(it) }
    if (value == null && path != null) value = withContext(Dispatchers.IO) { Sstv.read(path) }
}.value

/** A bitmap as big as it goes, its points sharp enough: 320 of them over a thousand of the screen's, smoothed. */
@Composable
private fun Shown(b: Bitmap, version: Int, modifier: Modifier = Modifier, over: BoxScope.() -> Unit = {}) {
    val img = remember(b) { b.asImageBitmap() }
    Box(modifier) {
        Canvas(Modifier.fillMaxSize()) {
            version.let {}                                                                                   // drawn again when lines come in
            val k = minOf(size.width / b.width, size.height / b.height)
            val w = b.width * k
            val h = b.height * k
            drawImage(img, dstOffset = IntOffset(((size.width - w) / 2).roundToInt(), ((size.height - h) / 2).roundToInt()), dstSize = IntSize(w.roundToInt(), h.roundToInt()), filterQuality = FilterQuality.Medium)
        }
        over()
    }
}

/** A picture on the whole screen; the one coming in ("") keeps growing, and stays when it's done. A tap closes it. */
@Composable
private fun Big(path: String, close: () -> Unit) {
    BackHandler(onBack = close)
    val version by Sstv.liveVersion
    val pics by Sstv.pics.collectAsState()
    val b = if (path.isEmpty()) Sstv.live ?: bitmap(pics.firstOrNull { !it.sent }?.file(false)?.path) else bitmap(path)
    Box(Modifier.fillMaxSize().background(Color.Black).clickable(onClick = close)) {
        if (b != null) Shown(b, version, Modifier.fillMaxSize())
        val s = Sstv.state
        if (path.isEmpty() && Sstv.live != null) Text("${s.mode?.title ?: ""}  ${(s.part * 100).roundToInt()} %", color = Dim, fontSize = 12.sp, modifier = Modifier.align(Alignment.BottomEnd).padding(12.dp))
    }
}

@Composable
private fun Bar(content: @Composable () -> Unit) = Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp),
    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) { content() }
@Composable
private fun Back(tap: () -> Unit) = Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = tap).padding(horizontal = 6.dp))
@Composable
private fun Said(now: Long, modifier: Modifier = Modifier) {
    val note by Sstv.note.collectAsState()
    Text(if (now - note.second < 7000) note.first else "", color = Amb, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = modifier)
}

@Composable
private fun Main(now: Long, close: () -> Unit, open: (SstvBox) -> Unit, look: (Sstv.Pic) -> Unit, make: (SstvWords) -> Unit, big: () -> Unit, all: () -> Unit) = Column(Modifier.fillMaxSize()) {
    val s = Sstv.state
    val q by Sstv.qso.collectAsState()
    val pics by Sstv.pics.collectAsState()
    val got = pics.filter { !it.sent }
    val freq by Radio.freq.collectAsState()
    val st by Radio.status.collectAsState()
    val near = SstvText.bands(Radio.region.collectAsState().value).minByOrNull { abs(it.second - freq) }
    Bar {
        Back(close)
        AppIcon("sstv")
        Text("SSTV", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        Tag("${Adif.bandName(freq).let { if (it.isEmpty()) "" else "$it · " }}${mhz(freq)}", if (near != null && abs(near.second - freq) < 20) Acc else Txt, Modifier.clickable { open(SstvBox.BAND) })
        Step("−1k") { Sstv.tune(Radio.freq.value - 1000) }
        Step("+1k") { Sstv.tune(Radio.freq.value + 1000) }
        if (st.phase == Phase.RUNNING) Tag(Modes.name(st.mode), if (st.mode == Modes.DIGU || st.mode == Modes.DIGL) Txt else Amb, Modifier.clickable { Sstv.flip() })
        Spacer(Modifier.weight(1f))
        when {
            st.phase != Phase.RUNNING -> Text("the radio isn't running", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            // a filter that cuts white turns the bright parts dark, and nothing says why
            (st.mode == Modes.DIGU || st.mode == Modes.DIGL) && (minOf(abs(st.filterLow), abs(st.filterHigh)) > 1150 || maxOf(abs(st.filterLow), abs(st.filterHigh)) < 2500) ->
                Text("the filter cuts the picture: tap for 3.0k", color = Amb, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.clickable { Radio.filterPreset(AppRadio.WIDE) })
            s.muted -> Text("AF all the way down: nothing to receive", color = Amb, fontSize = 11.5.sp, maxLines = 1)
        }
        if (s.rx == 1) {
            if (s.off != 0) Text("${"%+d".format(Locale.US, s.off)} Hz off", color = Dim, fontSize = 11.5.sp, maxLines = 1)
            Text("lines ${s.syncs} %", color = if (s.syncs >= 70) Grn else if (s.syncs >= 40) Amb else Dim, fontSize = 11.5.sp, maxLines = 1)
            Box(Modifier.width(70.dp).height(8.dp).clip(RoundedCornerShape(4.dp)).background(Color(0x1AFFFFFF))) { Box(Modifier.fillMaxHeight().fillMaxWidth(s.syncs / 100f).background(if (s.syncs >= 70) Grn else if (s.syncs >= 40) Amb else Color(0xFF51607A))) }
        }
    }
    Row(Modifier.weight(1f).fillMaxWidth().background(Panel)) {
        // ---- the picture
        val last = got.firstOrNull()
        val version by Sstv.liveVersion
        val going = Sstv.sending
        val out = going?.b
        val live = Sstv.live
        BoxWithConstraints(Modifier.fillMaxHeight().aspectRatio(1.25f).background(Color.Black).clickable(enabled = out == null && (live != null || last != null)) { if (live != null) big() else last?.let(look) }) {
            val high = maxHeight
            val b = out ?: live ?: bitmap(last?.file(false)?.path)
            if (b != null) {
                Shown(b, version, Modifier.fillMaxSize())
                val k = minOf(maxWidth / b.width, maxHeight / b.height)
                val top = (high - k * b.height) / 2
                val at = if (going != null) s.txPart * b.height * (going.secs / going.d.mode.secs).toFloat() else if (live != null) Sstv.liveLine.toFloat() else -1f
                if (at in 0f..b.height.toFloat()) {
                    if (out != null) Box(Modifier.offset(y = top + k * at).fillMaxWidth().height(maxOf(0.dp, k * (b.height - at))).background(Color(0x8C05070C)))          // still to be sent
                    Box(Modifier.offset(y = top + k * at).fillMaxWidth().height(2.dp).background(if (out != null) Red else Acc))
                }
            } else Column(Modifier.align(Alignment.Center).padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Listening for pictures", color = Txt, fontSize = 16.sp, fontWeight = FontWeight.Medium)
                Text("They start by themselves and are kept. The usual frequency is 14.230 MHz; a picture takes from half a minute to two.", color = Dim, fontSize = 12.sp, lineHeight = 16.sp, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
            }
            if (out == null && live == null && last != null) Text("${last.mode.title} · ${day(last.utc)}${if (last.call.isEmpty()) "" else " · ${last.call}"}", color = Color.White, fontSize = 11.sp, maxLines = 1,
                modifier = Modifier.align(Alignment.BottomStart).padding(6.dp).clip(RoundedCornerShape(6.dp)).background(Color(0x99000000)).padding(horizontal = 8.dp, vertical = 3.dp))
        }
        // ---- the rest
        Column(Modifier.weight(1f).fillMaxHeight()) {
            BoxWithConstraints(Modifier.fillMaxWidth().height(92.dp)) {
                AudioWaterfall(AudioWaterfallState.shared, Modifier.fillMaxSize(), slot = 1e9, axis = false, edges = listOf(1200, 1500, 2300))
                for ((hz, t) in listOf(1200 to "sync", 1500 to "black", 2300 to "white")) Text(t, color = Color(0xC0DCE6F5), fontSize = 9.5.sp, modifier = Modifier.offset(x = maxWidth * (hz / 3000f) + 3.dp, y = 1.dp))
            }
            Doing(s, now, open)
            LazyVerticalGrid(GridCells.Adaptive(96.dp), Modifier.weight(1f).fillMaxWidth().padding(horizontal = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                items(pics.take(40), key = { it.id }) { p -> Thumb(p) { look(p) } }
            }
        }
    }
    Strip(s, q, now) { open(SstvBox.QSO) }
    Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 5.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        SmallButton("•••") { open(SstvBox.MORE) }
        SmallButton("QSO") { open(SstvBox.QSO) }
        SmallButton("Pictures${if (pics.isEmpty()) "" else " ${pics.size}"}") { all() }
        when (s.rx) {
            1 -> { SmallButton("Keep what's here") { Sstv.end(true) }; SmallButton("Drop it") { Sstv.end(false) } }
            2 -> SmallButton("Stop looking") { Sstv.end(false) }
            else -> if (s.tx == 0) SmallButton("Start now") { open(SstvBox.NOW) }
        }
        Spacer(Modifier.weight(1f))
        if (onItsWay()) Btn("Stop", Red, true, Modifier.width(110.dp)) { Sstv.halt() }
        else {
            if (Sstv.canRepeat) SmallButton("Repeat") { Sstv.repeat() }
            SmallButton("CQ") { make(SstvText.WORDS[0]) }
            val next = q.next()
            if (q.dx.isEmpty() || q.logged) Btn("Send a picture", SstvC, true) { make(Sstv.draft.value.words) }
            else Btn("${next.name} to ${q.dx}", SstvC, true) { make(next) }
        }
    }
}

@Composable
private fun Step(t: String, tap: () -> Unit) = Text(t, color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold,
    modifier = Modifier.clip(RoundedCornerShape(7.dp)).background(Color(0x12FFFFFF)).clickable(onClick = tap).padding(horizontal = 9.dp, vertical = 6.dp))

/** What the receiver is doing, in a line or two, with how far it is. */
@Composable
private fun Doing(s: Sstv.State, now: Long, open: (SstvBox) -> Unit) {
    val m = s.mode
    val (what, part) = when {
        s.tx == 2 -> sentWhat() to s.txPart
        onItsWay() -> sentWhat() to 0f
        s.rx == 1 && m != null -> "Receiving ${m.title}" to s.part
        s.work == 1 -> "Decoding the whole picture" to 0f
        s.work == 2 -> "Cleaning the picture" to s.workPart
        s.rx == 2 -> (if (m == null) "Looking for a picture" else "Looking for ${m.title}") to 0f
        else -> "Listening" to 0f
    }
    val left = when { s.tx == 2 -> sentLeft(); s.rx == 1 && m != null && Sstv.liveJoined -> "line ${Sstv.liveLine} · it was already under way"; s.rx == 1 && m != null -> "line ${(part * m.h).roundToInt()} of ${m.h} · " + SstvText.time(m.secs * (1 - part)) + " to go"; else -> "" }
    Column(Modifier.fillMaxWidth().clickable(enabled = s.rx == 0 && s.tx == 0) { open(SstvBox.NOW) }.padding(horizontal = 10.dp, vertical = 7.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Box(Modifier.size(8.dp).clip(CircleShape).background(if (s.tx != 0) Red else if (s.rx == 1) Grn else if (s.rx == 2 || s.work != 0) Amb else Color(0xFF51607A)))
            Text(what, color = Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
            Text(left, color = Dim, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
        }
        Box(Modifier.fillMaxWidth().height(4.dp).clip(RoundedCornerShape(2.dp)).background(Color(0x1AFFFFFF))) { Box(Modifier.fillMaxHeight().fillMaxWidth(part.coerceIn(0f, 1f)).background(if (s.tx != 0) Red else Acc)) }
    }
}

@Composable
private fun Thumb(p: Sstv.Pic, on: Boolean = false, tap: () -> Unit) {
    val b = bitmap(p.file(false)?.path)
    Box(Modifier.fillMaxWidth().aspectRatio(1.25f).clip(RoundedCornerShape(7.dp)).background(Color.Black).border(if (on) 2.dp else 1.dp, if (on) SstvC else Line, RoundedCornerShape(7.dp)).clickable(onClick = tap)) {
        if (b != null) Shown(b, 0, Modifier.fillMaxSize())
        Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().background(Color(0x99000000)).padding(horizontal = 5.dp, vertical = 1.dp), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(if (p.sent) "▲ ${p.call.ifEmpty { "sent" }}" else p.call.ifEmpty { p.mode.title }, color = if (p.sent) Amb else Color.White, fontSize = 9.sp, maxLines = 1)
            Text(day(p.utc).takeLast(5), color = Dim, fontSize = 9.sp, maxLines = 1)
        }
    }
}

/** The contact, or what's going on. A tap opens the contact. */
@Composable
private fun Strip(s: Sstv.State, q: SstvContact, now: Long, open: () -> Unit) {
    val note by Sstv.note.collectAsState()
    Row(Modifier.fillMaxWidth().height(28.dp).background(if (s.tx == 2) Color(0xFF4A1016) else Color(0xFF0B101C)).clickable(onClick = open).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        if (s.tx != 0) {
            val tx = Tx.v.collectAsState().value
            Text("▲ sending", color = Color.White, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            Text("%.1f W · SWR %.1f".format(Locale.US, tx[Tx.FWD], tx[Tx.SWR]), color = if (tx[Tx.HIGH_SWR] != 0.0) Red else Txt, fontSize = 11.5.sp, maxLines = 1)
        }
        if (now - note.second < 7000 && note.first.isNotEmpty()) Said(now, Modifier.weight(1f))
        else Text(if (q.dx.isEmpty()) "Nobody yet: a picture that names its sender fills this in, or tap here" else listOf(q.dx, q.name, "sent ${q.sent}", "got ${q.rcvd}", if (q.logged) "logged ✓" else "").filter { it.isNotEmpty() }.joinToString("  ·  "),
            color = if (q.dx.isEmpty()) Dim else Txt, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (q.dx.isNotEmpty()) Text(if (Ft8Log.isWorked(q.dx, Adif.band(Radio.freq.value))) "worked on this band" else if (Ft8Log.isWorked(q.dx)) "worked before" else "", color = Dim, fontSize = 11.sp, maxLines = 1)
    }
}

// ---------------------------------------------------------------- a picture to send

@Composable
private fun Compose(now: Long, back: () -> Unit, sent: () -> Unit) = Column(Modifier.fillMaxSize()) {
    DisposableEffect(Unit) { Sstv.composing = true; onDispose { Sstv.composing = false } }
    val d by Sstv.draft.collectAsState()
    val q by Sstv.qso.collectAsState()
    val mine by Sstv.mine.collectAsState()
    val pics by Sstv.pics.collectAsState()
    val own by Sstv.words.collectAsState()
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    val src = bitmap(d.src.ifEmpty { null })
    val theirs = pics.firstOrNull { it.id == SstvTheirs.id } ?: pics.firstOrNull { !it.sent }
    val small = bitmap(theirs?.file(false)?.path)
    val me = Spots.call.collectAsState().value
    val minute = if ("<UTC>" in d.words.top + d.words.mid + d.words.bottom) now / 60_000 else 0
    val b = remember(d, q, src, small, me, minute) { if (d.src.isNotEmpty() && src == null) null else Sstv.draw(d, src, small) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { u -> if (u != null) Sstv.take(u) }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicturePreview()) { u -> if (u != null) Sstv.take(u) }
    val limit = Tx.v.collectAsState().value[Tx.TIMEOUT]
    val ident = if (Sstv.opts.collectAsState().value.ident) me.trim().uppercase() else ""
    if (!typing) Bar {
        Back(back)
        AppIcon("sstv")
        Text("Send a picture", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        Said(now, Modifier.weight(1f))
        if (Sstv.state.rx == 1) Text("receiving ${Sstv.state.mode?.title ?: ""} ${(Sstv.state.part * 100).roundToInt()} %", color = Grn, fontSize = 11.5.sp, maxLines = 1)
    }
    Row(Modifier.weight(1f).fillMaxWidth().background(Panel).then(if (typing) Modifier.imePadding() else Modifier)) {
        // ---- as it will be sent; two fingers and a drag move the picture under the words
        val dd by rememberUpdatedState(d)
        val ss by rememberUpdatedState(src)
        Box(Modifier.fillMaxHeight().aspectRatio(1.25f).background(Color.Black).pointerInput(Unit) {
            detectTransformGestures { _, pan, zoom, _ ->
                val s = ss ?: return@detectTransformGestures
                val z = (dd.zoom * zoom).coerceIn(1f, 6f)
                val n = dd.copy(zoom = z)
                val (w, h) = Sstv.size(n, s)
                val k = size.height.toFloat() / n.mode.h
                fun move(at: Float, by: Float, room: Float) = if (room < 1f) 0f else (at + by / k / (room / 2)).coerceIn(-1f, 1f)
                Sstv.set(n.copy(x = move(n.x, pan.x, w - n.mode.w), y = move(n.y, pan.y, h - n.mode.h)))
            }
        }) { if (b != null) Shown(b, 0, Modifier.fillMaxSize()) }
        Column(Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(7.dp)) {
            Head("THE WORDS")
            Chips {
                (SstvText.WORDS + own).forEach { w -> SmallButton(w.name, on = d.words == w) { Sstv.set(d.copy(words = w)) } }
            }
            if ("<CALL>" in d.words.top + d.words.mid + d.words.bottom || q.dx.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                Column(Modifier.weight(1f)) { SpotField("To", q.dx, caps = true, clean = SstvText::call, live = true) { Sstv.typed(it) } }
                Column(Modifier.weight(1f)) { SpotField("Report", q.sent, number = true, clean = { t -> t.filter { it in '0'..'9' }.take(3) }, live = true) { Sstv.qso.value = Sstv.qso.value.copy(sent = it) } }
            }
            val clean = { t: String -> t.filter { it in ' '..'~' }.take(60) }
            SpotField("Top", d.words.top, caps = true, clean = clean, live = true) { Sstv.set(Sstv.draft.value.let { x -> x.copy(words = x.words.copy(top = it)) }) }
            SpotField("Middle", d.words.mid, caps = true, clean = clean, live = true) { Sstv.set(Sstv.draft.value.let { x -> x.copy(words = x.words.copy(mid = it)) }) }
            SpotField("Bottom", d.words.bottom, caps = true, clean = clean, live = true) { Sstv.set(Sstv.draft.value.let { x -> x.copy(words = x.words.copy(bottom = it)) }) }
            if (d.words !in SstvText.WORDS && d.words !in own) Row(horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                SmallButton("Keep these words") { val n = "Own ${(1..99).first { i -> own.none { it.name == "Own $i" } }}"; val w = d.words.copy(name = n); Sstv.setWords((own + w).takeLast(12)); Sstv.set(d.copy(words = w)) }
            } else if (d.words in own) SmallButton("Forget ${d.words.name}") { Sstv.setWords(own - d.words) }
            Toggle("Their picture in the corner", d.words.inset, Modifier.fillMaxWidth(), enabled = theirs != null, sub = theirs?.let { "${it.call.ifEmpty { it.mode.title }}, ${day(it.utc)}" } ?: "none received yet") { Sstv.set(d.copy(words = d.words.copy(inset = it))) }
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                SstvText.INKS.forEachIndexed { i, k ->
                    Row(Modifier.height(30.dp).clip(RoundedCornerShape(8.dp)).background(if (i < 10) Color(0xFF151B28) else Color(0xFFD5DAE4)).border(if (d.ink == i) 2.dp else 1.dp, if (d.ink == i) SstvC else Line, RoundedCornerShape(8.dp)).clickable { Sstv.set(d.copy(ink = i)) }.padding(horizontal = 7.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(3.dp)) { listOf(k.top, k.mid, k.bottom).forEach { c -> Box(Modifier.size(9.dp).clip(CircleShape).background(Color(c))) } }
                }
            }
            Head("THE PICTURE")
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                SmallButton("From the phone") { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
                SmallButton("Camera") { try { camera.launch(null) } catch (_: android.content.ActivityNotFoundException) { Sstv.say("This phone has no camera app") } }
                SmallButton("None", on = d.src.isEmpty()) { Sstv.source("") }
                if (src != null) SmallButton(if (d.whole) "All of it" else "Fills it", on = d.whole) { Sstv.set(d.copy(whole = !d.whole, zoom = 1f, x = 0f, y = 0f)) }
            }
            val choice = mine.map { it.path } + pics.filter { !it.sent }.mapNotNull { it.file(false)?.path }
            val row = rememberLazyListState()
            LaunchedEffect(mine) { if (choice.isNotEmpty()) row.scrollToItem(0) }                       // one just picked is the first
            if (choice.isNotEmpty()) LazyRow(state = row, horizontalArrangement = Arrangement.spacedBy(6.dp)) { items(choice, key = { it }) { p ->
                Box(Modifier.height(58.dp).width(72.dp).clip(RoundedCornerShape(7.dp)).background(Color.Black).border(if (d.src == p) 2.dp else 1.dp, if (d.src == p) SstvC else Line, RoundedCornerShape(7.dp)).clickable { Sstv.source(p) }) { bitmap(p)?.let { Shown(it, 0, Modifier.fillMaxSize()) } }
            } }
            if (src != null) Note("Drag the picture, or pinch it, to choose the part that shows.")
            Head("THE MODE")
            Chips { SstvMode.entries.forEach { m ->
                val ok = SstvText.fits(m, ident, limit)
                val on = d.mode == m
                Column(Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) SstvC.copy(alpha = 0.22f) else Color(0x12FFFFFF)).border(1.dp, if (on) SstvC.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp)).clickable { Sstv.set(d.copy(mode = m)) }.padding(horizontal = 12.dp, vertical = 5.dp)) {
                    Text(m.title, color = if (!ok) Dim.copy(alpha = 0.5f) else if (on) SstvC else Txt, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold)
                    Text(SstvText.time(SstvText.seconds(m, ident)) + if (m == SstvMode.ROBOT8) " · grey" else "", color = Dim, fontSize = 10.sp)
                }
            } }
            Note((if (!SstvText.fits(d.mode, ident, limit)) "${d.mode.title} takes longer than the TX timeout, ${SstvText.time(limit)} (☰ → TX): it won't be sent. " else "") + d.mode.what.let { if (it.isEmpty()) "" else "${d.mode.title}: $it. " } + "The mode of the last picture that came in is taken when you open this page.")
        }
    }
    if (!typing) Row(Modifier.fillMaxWidth().height(46.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 5.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        val tx by Tx.v.collectAsState()
        Text("Drive ${Tx.driveLabel(tx[Tx.DRIVE], false)}, all of it for the whole picture: more heat than speech", color = Dim, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        val ok = b != null && SstvText.fits(d.mode, ident, limit)
        Btn("Send · ${d.mode.title} · ${SstvText.time(SstvText.seconds(d.mode, ident))}", SstvC, ok, Modifier.width(260.dp)) { if (b != null && Sstv.send(b, d)) sent() }
    }
}

// ---------------------------------------------------------------- the pictures kept

@Composable
private fun Pictures(now: Long, back: () -> Unit, look: (Sstv.Pic) -> Unit) = Column(Modifier.fillMaxSize()) {
    val pics by Sstv.pics.collectAsState()
    var sent by remember { mutableStateOf(false) }
    var picking by remember { mutableStateOf(false) }
    var picked by remember { mutableStateOf(emptySet<String>()) }
    var sure by remember { mutableStateOf(false) }
    val l = pics.filter { it.sent == sent }
    val some = l.filter { it.id in picked }
    Bar {
        Back(back)
        AppIcon("sstv")
        Box(Modifier.width(260.dp)) { Seg(listOf("Received ${pics.count { !it.sent }}", "Sent ${pics.count { it.sent }}"), if (sent) 1 else 0) { sent = it == 1; picked = emptySet(); sure = false } }
        Said(now, Modifier.weight(1f))
        if (picking) {
            SmallButton(if (some.size == l.size) "None" else "All") { picked = if (some.size == l.size) emptySet() else l.map { it.id }.toSet(); sure = false }
            SmallButton("Save to the phone", enabled = some.isNotEmpty()) { Sstv.export(some, false) }
            if (sure) Btn("Delete ${some.size}?", Red, true) { Sstv.delete(some); picked = emptySet(); picking = false; sure = false }
            else SmallButton("Delete", enabled = some.isNotEmpty()) { sure = true }
            SmallButton("Done") { picking = false; picked = emptySet(); sure = false }
        } else SmallButton("Select", enabled = l.isNotEmpty()) { picking = true }
    }
    if (l.isEmpty()) Text(if (sent) "Nothing sent yet." else "No pictures yet. They come in by themselves while SSTV is open, and are kept here.", color = Dim, fontSize = 13.sp, modifier = Modifier.padding(20.dp))
    LazyVerticalGrid(GridCells.Adaptive(150.dp), Modifier.weight(1f).fillMaxWidth().padding(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(l, key = { it.id }) { p -> Thumb(p, p.id in picked) { if (picking) { picked = if (p.id in picked) picked - p.id else picked + p.id; sure = false } else look(p) } }
    }
}

@Composable
private fun Picture(id: String, now: Long, back: () -> Unit, go: (String) -> Unit, big: (String) -> Unit, use: (Sstv.Pic, SstvWords?) -> Unit) = Column(Modifier.fillMaxSize()) {
    val pics by Sstv.pics.collectAsState()
    val p = pics.firstOrNull { it.id == id }
    if (p == null) { LaunchedEffect(Unit) { back() }; return }
    val ctx = LocalContext.current
    val same = pics.filter { it.sent == p.sent }
    val at = same.indexOf(p)
    var asCame by remember(p.id) { mutableStateOf(false) }
    var sure by remember(p.id) { mutableStateOf(false) }
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    if (!typing) Bar {
        Back(back)
        AppIcon("sstv")
        Text("${p.mode.title}  ·  ${day(p.utc)} UTC  ·  ${mhz(p.hz)} MHz${if (p.call.isEmpty()) "" else "  ·  ${if (p.sent) "to" else "from"} ${p.call}"}", color = Txt, fontSize = 14.sp, fontWeight = FontWeight.Medium, maxLines = 1)
        Said(now, Modifier.weight(1f))
        SmallButton("‹ newer", enabled = at > 0) { go(same[at - 1].id) }
        SmallButton("older ›", enabled = at < same.size - 1) { go(same[at + 1].id) }
    }
    Row(Modifier.weight(1f).fillMaxWidth().background(Panel).then(if (typing) Modifier.imePadding() else Modifier)) {
        val b = bitmap(p.file(asCame)?.path)
        Box(Modifier.fillMaxHeight().aspectRatio(1.25f).background(Color.Black).clickable { p.file(asCame)?.let { big(it.path) } }) { if (b != null) Shown(b, 0, Modifier.fillMaxSize()) }
        Column(Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()).padding(12.dp), verticalArrangement = Arrangement.spacedBy(9.dp)) {
            if (p.raw != null && p.clean != null) Seg(listOf("Cleaned", "As received"), if (asCame) 1 else 0) { asCame = it == 1 }
            if (!p.sent) {
                SpotField("From (their call)", p.call, caps = true, clean = SstvText::call) { Sstv.setCall(p, it) }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Btn("Reply", SstvC, true, Modifier.weight(1f)) { use(p, SstvText.WORDS[2]) }
                    Btn("Reply with it in the corner", SstvC, false, Modifier.weight(1.4f)) { use(p, SstvText.WORDS.first { it.inset }) }
                }
            }
            Btn("Send this picture", SstvC, false, Modifier.fillMaxWidth()) { use(p, null) }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SmallButton("Share", Modifier.weight(1f)) { Sstv.share(ctx, p, asCame) }
                SmallButton("Save to the phone", Modifier.weight(1.4f)) { Sstv.export(listOf(p), asCame) }
            }
            if (sure) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Btn("Delete it", Red, true, Modifier.weight(1f)) { val n = same.getOrNull(at + 1) ?: same.getOrNull(at - 1); Sstv.delete(listOf(p)); if (n != null) go(n.id) else back() }
                SmallButton("Keep it", Modifier.weight(1f)) { sure = false }
            } else SmallButton("Delete", Modifier.fillMaxWidth()) { sure = true }
            if (p.joined) Note("It was already under way when it was found: ${p.h} of ${p.mode.h} lines.")
        }
    }
}

// ---------------------------------------------------------------- the boxes

@Composable
private fun BandBox(close: () -> Unit) = Page("Bands", close, 640) {
    val freq by Radio.freq.collectAsState()
    OwnFreqRow("sstv", Sstv::say, Sstv::tune, close)
    Chips {
        SstvText.bands(Radio.region.collectAsState().value).forEach { (n, hz) ->
            val on = abs(freq - hz) < 20
            Column(Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF)).border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp))
                .clickable { Sstv.tune(hz); close() }.padding(horizontal = 18.dp, vertical = 7.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(n, color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                Text("${mhz(hz)} ${if (SstvText.lower(hz)) "LSB" else "USB"}", color = Dim, fontSize = 10.5.sp)
            }
        }
    }
    Note("Where pictures are sent; 14.230 is the busiest by far. Below 10 MHz they're sent on the lower sideband, as speech is: the app follows the band. A tap on USB-D or LSB-D at the top changes it by hand.")
}

@Composable
private fun NowBox(close: () -> Unit) = Page("A picture is on the air now", close, 620) {
    Note("Pictures start by themselves, also ones already under way. If this one hasn't: find it, or say which mode it is.")
    Btn("Find it", SstvC, true, Modifier.fillMaxWidth()) { Sstv.now(null); close() }
    Chips { SstvMode.entries.forEach { m -> SmallButton(m.title) { Sstv.now(m); close() } } }
}

@Composable
private fun QsoBox(log: () -> Unit, close: () -> Unit) = Page("QSO", close, 700, buttons = { SmallButton("Log") { log() }; SmallButton("New") { Sstv.qso.value = SstvContact() } }) {
    val q by Sstv.qso.collectAsState()
    val o by Sstv.opts.collectAsState()
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(1f)) { SpotField("Call", q.dx, caps = true, clean = SstvText::call) { Sstv.typed(it) } }
        Column(Modifier.weight(1f)) { SpotField("Name", q.name, clean = { it.take(31) }) { Sstv.qso.value = Sstv.qso.value.copy(name = it) } }
    }
    val r = { t: String -> t.filter { it in '0'..'9' }.take(3) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(1f)) { SpotField("Report you give", q.sent, number = true, clean = r) { Sstv.qso.value = Sstv.qso.value.copy(sent = it) } }
        Column(Modifier.weight(1f)) { SpotField("Report you got", q.rcvd, number = true, clean = r) { Sstv.qso.value = Sstv.qso.value.copy(rcvd = it) } }
    }
    Note("Readability 1 to 5, strength 1 to 9, and the picture 1 to 5: 595 is perfect.")
    Btn(if (q.logged) "Log it again" else "Log it", Grn, q.dx.isNotEmpty(), Modifier.fillMaxWidth()) { Sstv.logNow() }
    Toggle("Log when the 73 picture has gone out", o.autoLog, Modifier.fillMaxWidth()) { Sstv.set(o.copy(autoLog = it)) }
}

@Composable
private fun MoreBox(close: () -> Unit) = Page("SSTV", close, 660) {
    val o by Sstv.opts.collectAsState()
    Head("CLEANING A PICTURE")
    Seg(listOf("Not", "Classic", "Neural network"), o.clean) { Sstv.set(o.copy(clean = it)) }
    Note("The neural network was trained on SSTV and takes out most of the noise; very thin lines may get softer. The picture as it was received is always kept too.")
    Toggle("Find pictures already under way", o.join, Modifier.fillMaxWidth(), sub = "when the start was missed") { Sstv.set(o.copy(join = it)) }
    Toggle("A new picture ends the one coming in", o.restart, Modifier.fillMaxWidth(), sub = "once its lines are heard") { Sstv.set(o.copy(restart = it)) }
    Toggle("Your call in tones after the picture", o.ident, Modifier.fillMaxWidth(), sub = "FSK ID: MMSSTV shows who it's from") { Sstv.set(o.copy(ident = it)) }
}
