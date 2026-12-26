// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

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
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

private enum class TextBox { NONE, BAND, QSO, MACROS, MORE, LOG }
private val Panel = Color(0xFF080D17)
private fun TextKind.color() = when (this) { TextKind.PSK -> Color(0xFF9B6BFF); TextKind.RTTY -> Color(0xFFFF9A3D); TextKind.OLIVIA -> Color(0xFFB6C93A); TextKind.HELL -> Color(0xFFFF7A4A) }

/** The screen of PSK31, RTTY, Olivia and Hell (its paper and settings: HellScreen.kt), full size over the radio screen: the waterfall, the text as it's heard and sent, the
 *  contact, your macros, and a line to type on. */
@Composable
internal fun TextScreen(kind: TextKind, close: () -> Unit) {
    val m = Digi.modes.getValue(kind)
    DisposableEffect(kind) {
        Digi.open(m)
        onDispose { Digi.close(m) }
    }
    var box by remember { mutableStateOf(TextBox.NONE) }
    BackHandler { close() }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { Digi.poll(); now = System.currentTimeMillis(); delay(150) } }
    val o by m.opts.collectAsState()
    val half = widthOf(kind, o) / 2
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0 && box == TextBox.NONE
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) {
            awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
        })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)).then(if (typing) Modifier.imePadding() else Modifier)) {
            if (!typing) {
                TopBar(m, o, close) { box = it }
                AudioWaterfall(AudioWaterfallState.shared, Modifier.fillMaxWidth().height(104.dp), rxHz = o.hz - half, width = 2 * half, slot = 0.0,
                    inner = (if (kind == TextKind.RTTY) o.shift else if (kind == TextKind.HELL) HellKinds.of(o.hell.kind).shift else 0).let { if (it > 0) listOf(half - it / 2, half + it / 2) else emptyList() },
                    rxTag = "‹ ›", rxIn = 170..2830 - 2 * half, rxSays = { it + half }, onRx = { m.place(it + half) }, onTap = { m.tap(it) })
            }
            if (kind == TextKind.HELL) HellPaperView(m, o, Modifier.weight(1f).fillMaxWidth()) else Words(m, Modifier.weight(1f).fillMaxWidth().background(Panel))
            Strip(m, o, now) { box = it }
            if (!typing) Macros(m) { box = TextBox.MACROS }
            Entry(m) { box = it }
        }
        when (box) {
            TextBox.NONE -> {}
            TextBox.BAND -> BandBox(m) { box = TextBox.NONE }
            TextBox.QSO -> QsoBox(m) { box = TextBox.NONE }
            TextBox.MACROS -> MacroBox(m) { box = TextBox.NONE }
            TextBox.MORE -> if (kind == TextKind.HELL) HellBox(m, o, { box = TextBox.LOG }) { box = TextBox.NONE } else MoreBox(m, o) { box = TextBox.NONE }
            TextBox.LOG -> LogBox { box = TextBox.NONE }
        }
        DriveBox(kind.drive, o.hz)
        AppAsk()
    } }
}

private fun widthOf(k: TextKind, o: TextMode.Opts) = when (k) { TextKind.PSK -> 62; TextKind.RTTY -> o.shift + (o.rate * 1.5).roundToInt(); TextKind.OLIVIA -> o.olivia.substringAfter('/').toIntOrNull() ?: 1000; TextKind.HELL -> HellKinds.of(o.hell.kind).width }

@Composable
private fun TopBar(m: TextMode, o: TextMode.Opts, close: () -> Unit, open: (TextBox) -> Unit) {
    val freq by Radio.freq.collectAsState()
    val bands = m.kind.bands(Radio.region.collectAsState().value)
    val near = bands.minByOrNull { abs(it.second - freq) }
    val s = m.state
    Row(
        Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
        AppIcon(when (m.kind) { TextKind.PSK -> "psk"; TextKind.RTTY -> "rtty"; TextKind.OLIVIA -> "oli"; TextKind.HELL -> "hell" })
        Text(m.kind.title, color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        val on = near != null && abs(near.second - freq) < 20
        Tag("${Adif.bandName(freq).let { if (it.isEmpty()) "" else "$it · " }}${"%.4f".format(Locale.US, freq / 1e6)}", if (on) Acc else Txt, Modifier.clickable { open(TextBox.BAND) })
        // a station outside the 3 kHz that shows: the dial, a kilohertz at a time
        Step("−1k") { if (m.state.tx == 0) Radio.tune((Radio.freq.value - 1000).toDouble(), exact = true) }
        Step("+1k") { if (m.state.tx == 0) Radio.tune((Radio.freq.value + 1000).toDouble(), exact = true) }
        val st = Radio.status.collectAsState().value
        if (st.phase == Phase.RUNNING && st.mode != Modes.DIGU) Tag(Modes.name(st.mode), Amb)
        DriveTag(m.kind.drive)
        if (m.kind == TextKind.RTTY) Tag("${rate(o.rate)} / ${o.shift}${if (o.reverse) " REV" else ""}", if (o.reverse) Amb else Txt, Modifier.clickable { open(TextBox.MORE) })
        if (m.kind == TextKind.OLIVIA) Tag(o.olivia + if (o.reverse) " REV" else "", if (o.reverse) Amb else Txt, Modifier.clickable { open(TextBox.MORE) })
        if (m.kind == TextKind.HELL) {
            Tag(HellKinds.of(o.hell.kind).name + (if (o.hell.reverse && !HellKinds.of(o.hell.kind).keyed) " REV" else "") + " ▾", if (o.hell.reverse && !HellKinds.of(o.hell.kind).keyed) Amb else Txt, Modifier.clickable { open(TextBox.MORE) })
            m.version.intValue
            if (m.paper.reversed && s.tx == 0) Tag("Black and white swapped?", Amb, Modifier.clickable { m.set(o.copy(hell = o.hell.copy(reverse = !o.hell.reverse))) })
        }
        Spacer(Modifier.weight(1f))
        when {
            st.phase != Phase.RUNNING -> Text("the radio isn't running", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            s.muted -> Text("AF all the way down: nothing to read", color = Amb, fontSize = 11.5.sp, maxLines = 1)
        }
        Text("${o.hz} Hz", color = Dim, fontSize = 11.5.sp, maxLines = 1)
        Meter(m, o)
    }
}

private val TextKind.drive get() = when (this) { TextKind.PSK -> DriveApp.PSK; TextKind.RTTY -> DriveApp.RTTY; TextKind.OLIVIA -> DriveApp.OLIVIA; TextKind.HELL -> DriveApp.HELL }

private fun rate(r: Double) = if (r == r.toInt().toDouble()) "${r.toInt()}" else "$r"

@Composable
private fun Step(t: String, tap: () -> Unit) = Text(t, color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold,
    modifier = Modifier.clip(RoundedCornerShape(7.dp)).background(Color(0x12FFFFFF)).clickable(onClick = tap).padding(horizontal = 9.dp, vertical = 6.dp))

/** How strong the signal is over the noise, with the squelch as a line: green while text comes through. Olivia: whether it has found a station. */
@Composable
private fun Meter(m: TextMode, o: TextMode.Opts) {
    val s = m.state
    val ol = m.kind == TextKind.OLIVIA
    val v = if (ol) s.quality / 100f else (s.level / 30f).coerceIn(0f, 1f)
    val good = if (ol) s.lock == 1 else s.open
    Text(if (ol) (if (s.lock == 1) "found ${"%+.0f".format(Locale.US, s.error)} Hz" else "searching") else "${s.level} dB", color = if (good) Grn else Dim, fontSize = 11.5.sp, maxLines = 1)
    Box(Modifier.width(84.dp).height(8.dp).clip(RoundedCornerShape(4.dp)).background(Color(0x1AFFFFFF))) {
        Box(Modifier.fillMaxHeight().fillMaxWidth(v).background(if (good) Grn else Color(0xFF51607A)))
        if (!ol && o.sql > 0) Box(Modifier.fillMaxHeight().fillMaxWidth(o.sql / 30f)) { Box(Modifier.align(Alignment.CenterEnd).width(2.dp).fillMaxHeight().background(Color.White)) }
    }
}

/** The text: received white, sent yellow; a callsign can be tapped: that's who you're working. It follows the newest line until you scroll back. */
@Composable
private fun Words(m: TextMode, modifier: Modifier) {
    val version by m.version
    val lines = remember(version) { m.lines.toList() }
    val list = rememberLazyListState()
    var follow by remember { mutableStateOf(true) }
    LaunchedEffect(list) { snapshotFlow { list.isScrollInProgress to list.canScrollForward }.collect { (moving, more) -> if (moving) follow = !more else if (!more) follow = true } }
    LaunchedEffect(version, follow) { if (follow && lines.isNotEmpty()) list.scrollToItem(lines.size - 1, 100_000) }
    Digi.changed.intValue
    val dx = Digi.qso.dx
    val me = Spots.call.collectAsState().value.trim().uppercase()
    Box(modifier) {
        if (lines.isEmpty()) Text(when (m.kind) {
            TextKind.PSK -> "Tap a signal on the waterfall: two thin lines close together. What it says shows here."
            TextKind.RTTY -> "Tap between a station's two lines on the waterfall. What it says shows here."
            TextKind.OLIVIA -> "Tap the middle of a signal on the waterfall. It takes a few seconds to find it; then what it says shows here, even under the noise."
            TextKind.HELL -> ""
        }, color = Dim, fontSize = 12.5.sp, modifier = Modifier.padding(16.dp))
        LazyColumn(Modifier.fillMaxSize().padding(horizontal = 12.dp), state = list) {
            items(lines) { l ->
                val grows = l === lines.last()
                val t = remember(l, dx, me, grows) { words(l, dx, me, grows) }
                Text(t, color = if (l.sent) TextSentC else Txt, fontSize = 15.sp, modifier = Modifier.fillMaxWidth().padding(vertical = 1.dp))
            }
        }
        if (!follow) Text("▼ newest", color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp).clip(RoundedCornerShape(8.dp)).background(Color(0xE6101827))
            .clickable { follow = true }.padding(horizontal = 12.dp, vertical = 7.dp))
    }
}

private val WORD = Regex("[A-Za-z0-9/]+")
private fun words(l: TextMode.Line, dx: String, me: String, grows: Boolean) = buildAnnotatedString {
    var at = 0
    if (!l.sent) for (w in WORD.findAll(l.text)) {
        val c = w.value.uppercase()
        if (!TextQso.looksCall(c) || (grows && w.range.last == l.text.length - 1)) continue      // half a call so far
        append(l.text.substring(at, w.range.first))
        at = w.range.last + 1
        val color = if (me.isNotEmpty() && c == me) Red else if (c == dx) Grn else Acc
        if (c == me) { pushStyle(SpanStyle(color = color, fontWeight = FontWeight.SemiBold)); append(w.value); pop() }
        else withLink(LinkAnnotation.Clickable(c, TextLinkStyles(SpanStyle(color = color, fontWeight = FontWeight.SemiBold))) { Digi.work(c) }) { append(w.value) }
    }
    append(l.text.substring(at))
}

/** The contact, or what's going on. A tap opens the contact. */
@Composable
private fun Strip(m: TextMode, o: TextMode.Opts, now: Long, open: (TextBox) -> Unit) {
    val note by Digi.note.collectAsState()
    Digi.changed.intValue
    val q = Digi.qso
    val s = m.state
    Row(Modifier.fillMaxWidth().height(28.dp).background(if (s.tx == 2) Color(0xFF4A1016) else Color(0xFF0B101C)).clickable { open(TextBox.QSO) }.padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        if (s.tx != 0) {
            Text("▲ ${m.kind.title} on ${o.hz} Hz" + if (s.waiting > 0) " · ${s.waiting} to go" else "", color = Color.White, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            AirLine()
        }
        if (now - note.second < 6000 && note.first.isNotEmpty()) Text(note.first, color = Amb, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        else Text(if (q.dx.isEmpty()) "Nobody yet: tap a callsign ${if (m.kind == TextKind.HELL) "on the paper" else "in the text"}, or it's taken after \"de\"" else listOf(q.dx, q.name, q.qth, "sent ${q.rstSent}${if (q.serialSent > 0) " %03d".format(q.serialSent) else ""}",
            "got ${q.rstRcvd} ${q.serialRcvd}".trim(), if (q.logged) "logged ✓" else if (Digi.waiting(q.dx)) "will be logged" else "").filter { it.isNotEmpty() }.joinToString("  ·  "),
            color = if (q.dx.isEmpty()) Dim else Txt, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (q.dx.isNotEmpty()) Text(if (Ft8Log.isWorked(q.dx, Adif.band(Radio.freq.value))) "worked on this band" else if (Ft8Log.isWorked(q.dx)) "worked before" else "", color = Dim, fontSize = 11.sp, maxLines = 1)
    }
}

/** Your macros, one tap each; the big one is what comes next in the contact. */
@Composable
private fun Macros(m: TextMode, edit: () -> Unit) {
    val macros by m.macros.collectAsState()
    Digi.changed.intValue
    val q = Digi.qso
    val next = m.next.pick(q.dx, macros)
    Row(Modifier.fillMaxWidth().height(42.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        if (next != null) Btn("Next: ${next.name}${if (q.dx.isNotEmpty() && !m.next.isCq(next)) " ${q.dx}" else ""}", m.kind.color(), true) { Digi.send(next) }
        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            macros.forEach { x -> SmallButton(x.name) { Digi.send(x) } }
        }
        SmallButton("Edit") { edit() }
    }
}

@Composable
private fun Entry(m: TextMode, open: (TextBox) -> Unit) {
    var t by remember { mutableStateOf("") }
    val s = m.state
    val focus = remember { FocusRequester() }
    val send = { Digi.send(t) { t = "" } }
    // while you type on during an over it idles instead of ending, and what you send joins it; ten seconds without a key and it ends
    LaunchedEffect(t) {
        if (m.state.tx == 0) return@LaunchedEffect
        m.hold(t.isNotEmpty())
        if (t.isNotEmpty()) { delay(10_000); m.hold(false) }
    }
    DisposableEffect(Unit) { onDispose { m.hold(false) } }
    Row(Modifier.fillMaxWidth().height(46.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        SmallButton("•••") { open(TextBox.MORE) }
        SmallButton("QSO") { open(TextBox.QSO) }
        Box(Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(19.dp)).background(Color(0xFF1B202B)).clickable { focus.requestFocus() }.padding(horizontal = 16.dp), contentAlignment = Alignment.CenterStart) {
            if (t.isEmpty()) Text(if (s.tx != 0) "type on: it joins what's going out" else "text to send", color = Dim.copy(alpha = 0.6f), fontSize = 13.sp)
            BasicTextField(
                value = t, onValueChange = { v -> t = v.filter { it in ' '..'~' || (m.kind == TextKind.HELL && it > '~' && !it.isSurrogate() && !it.isISOControl()) }.let { if (m.kind == TextKind.RTTY) it.uppercase() else it }.take(500) }, singleLine = true,
                textStyle = TextStyle(color = Txt, fontSize = 15.sp, fontWeight = FontWeight.Medium), cursorBrush = SolidColor(m.kind.color()),
                keyboardOptions = KeyboardOptions(capitalization = if (m.kind == TextKind.RTTY) KeyboardCapitalization.Characters else KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = ImeAction.Send),
                keyboardActions = KeyboardActions(onSend = { send() }), modifier = Modifier.fillMaxWidth().focusRequester(focus),
            )
        }
        if (s.tx != 0) Btn("Stop", Red, true, Modifier.width(76.dp)) { Digi.stop() }
        Btn("Send", m.kind.color(), t.isNotBlank(), Modifier.width(76.dp)) { send() }
    }
}

@Composable
private fun BandBox(m: TextMode, close: () -> Unit) = Page("Bands", close, 640) {
    val freq by Radio.freq.collectAsState()
    OwnFreqRow(m.kind.name, Digi::say, { hz -> if (m.state.tx != 0) Digi.say("Stop sending first") else { Radio.tune(hz.toDouble(), exact = true); m.clear() } }, close)
    Chips {
        m.kind.bands(Radio.region.collectAsState().value).forEach { (n, hz) ->
            val on = abs(freq - hz) < 20
            Column(Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF)).border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp))
                .clickable { if (m.state.tx != 0) Digi.say("Stop sending first") else { Radio.tune(hz.toDouble(), exact = true); m.clear() }; close() }.padding(horizontal = 18.dp, vertical = 7.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(n, color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                Text("%.4f".format(Locale.US, hz / 1e6), color = Dim, fontSize = 10.5.sp)
            }
        }
    }
    Note(when (m.kind) {
        TextKind.PSK -> "Where PSK31 is usually found, in the 3 kHz above the dial. −1k and +1k at the top move the dial."
        TextKind.RTTY -> "Where RTTY is usually found; in a contest it spreads far up the band: −1k and +1k at the top move the dial."
        TextKind.OLIVIA -> "The Olivia calling channels, with the signal in the middle of the waterfall, at 1500 Hz. 20 m wide is for 32/1000."
        TextKind.HELL -> "Where the Feld Hell Club meets, with the signal at 1000 Hz on the waterfall. Most of it is on 20 m, and up to 7 kHz above."
    })
}

/** The contact: who, name, place, reports, contest numbers; log it; and the switches. */
@Composable
private fun QsoBox(m: TextMode, close: () -> Unit) = Page("QSO", close, 700, sub = "", buttons = {
    SmallButton("New") { Digi.qso.clear(); Digi.changed.intValue++ }
}) {
    Digi.changed.intValue
    val q = Digi.qso
    fun set(f: () -> Unit) { f(); Digi.changed.intValue++ }
    val focus = LocalFocusManager.current
    val scope = rememberCoroutineScope()
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(1f)) { SpotField("Call", q.dx, caps = true, clean = { t -> t.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' || it == '/' }.take(15) }) { set { q.setDx(it) } } }
        Column(Modifier.weight(1f)) { SpotField("Name", q.name, clean = { it.take(31) }) { set { q.setName(it) } } }
        Column(Modifier.weight(1f)) { SpotField("Place", q.qth, clean = { it.take(31) }) { set { q.setQth(it) } } }
    }
    if (q.words.isNotEmpty() && q.dx.isNotEmpty() && (q.name.isEmpty() || q.qth.isEmpty())) {
        Head(if (q.name.isEmpty()) "THE NAME, FROM THE TEXT" else "THE PLACE, FROM THE TEXT")
        val name = q.name.isEmpty()
        Chips { q.words.toList().forEach { w -> SmallButton(w) { set { if (name) q.setName(w) else q.setQth(w) } } } }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Column(Modifier.weight(1f)) { Head("REPORT YOU GIVE · ${q.rstSent}"); Seg((1..9).map { "$it" }, q.sent - 1) { set { q.setSent(it + 1) } } }
        Column(Modifier.weight(1f)) { Head("REPORT YOU GOT · ${q.rstRcvd}"); Seg((1..9).map { "$it" }, q.rcvd - 1) { set { q.setRcvd(it + 1) } } }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(1f)) { SpotField(if (q.serialSent > 0) "Contest number: next (sent %03d)".format(q.serialSent) else "Contest number: next", "${q.serialNext}", number = true, clean = { t -> t.filter { it.isDigit() }.take(4) }) { set { it.toIntOrNull()?.let(q::setSerialNext); Digi.saveSerial() } } }
        Column(Modifier.weight(1f)) { SpotField("Number received", q.serialRcvd, number = true, clean = { t -> t.filter { it.isDigit() }.take(7) }) { set { q.setSerialRcvd(it) } } }
    }
    Btn(if (q.logged) "Log it again" else if (Digi.waiting(q.dx)) "Log it now (it will be, after the 73)" else "Log it", Grn, q.dx.isNotEmpty(), Modifier.fillMaxWidth()) {
        focus.clearFocus()                                         // what you just typed belongs to it
        scope.launch { delay(80); Digi.logNow() }
    }
    Toggle("Log when the 73 has gone out", Digi.autoLog.collectAsState().value, Modifier.fillMaxWidth()) { Digi.setAutoLog(it) }
    Toggle("Call, name and place from the text", Digi.pickUp.collectAsState().value, Modifier.fillMaxWidth(), sub = "after \"de\", \"name\", \"qth\"") { Digi.setPickUp(it) }
}

@Composable
private fun MacroBox(m: TextMode, close: () -> Unit) {
    val macros by m.macros.collectAsState()
    var edit by remember { mutableStateOf<Int?>(null) }
    var name by remember { mutableStateOf("") }
    var text by remember { mutableStateOf("") }
    val at = edit
    if (at == null) Page("Macros", close, 760, buttons = {
        SmallButton("As they came") { m.setMacros(m.kind.macros) }
        SmallButton("New", enabled = macros.size < 16) { name = ""; text = ""; edit = macros.size }
    }) {
        macros.forEachIndexed { i, x ->
            Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(9.dp)).background(Color(0x0DFFFFFF)).clickable { name = x.name; text = x.text; edit = i }.padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(x.name, color = m.kind.color(), fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.width(86.dp))
                Text(x.text, color = Txt, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Text("edit", color = Dim, fontSize = 11.sp)
            }
        }
        Note("The Next button goes by the names CQ, Answer, Report, TNX and 73.")
    } else {
        BackHandler { edit = null }
        Page(if (at < macros.size) "Edit ${macros[at].name}" else "New macro", { edit = null }, 760, buttons = {
            if (at < macros.size) SmallButton("Delete") { m.setMacros(macros.filterIndexed { i, _ -> i != at }); edit = null }
        }) {
            MacroField("Name", name, 23) { name = it }
            MacroField("Text", text, 300) { text = it }
            Chips { TextQso.TOKENS.filter { m.kind == TextKind.HELL || it.first != "<FHC>" }.forEach { (t, what) -> Column(Modifier.clip(RoundedCornerShape(8.dp)).background(Color(0x12FFFFFF)).clickable { text = (text.trimEnd() + " " + t).trim() }.padding(horizontal = 10.dp, vertical = 4.dp)) {
                Text(t, color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold); Text(what, color = Dim, fontSize = 9.5.sp) } } }
            Digi.changed.intValue
            Note("Now it would say: " + Digi.fill(TextMacro(name, text)).first)
            Btn("Save", Grn, name.isNotBlank() && text.isNotBlank(), Modifier.fillMaxWidth()) {
                if (name.isBlank() || text.isBlank()) return@Btn
                val l = macros.toMutableList()
                if (at < l.size) l[at] = TextMacro(name, text) else l.add(TextMacro(name, text))
                m.setMacros(l)
                edit = null
            }
        }
    }
}

@Composable
private fun MacroField(label: String, value: String, max: Int, set: (String) -> Unit) {
    val fr = remember { FocusRequester() }
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Color(0xFF0F1624)).border(1.dp, Line, RoundedCornerShape(10.dp)).clickable { fr.requestFocus() }.padding(horizontal = 12.dp, vertical = 11.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(label, color = Dim, fontSize = 11.sp, modifier = Modifier.width(38.dp))
        BasicTextField(value, { v -> set(v.filter { it in ' '..'~' }.take(max)) }, textStyle = TextStyle(color = Txt, fontSize = 14.sp), cursorBrush = SolidColor(Acc),
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false), modifier = Modifier.weight(1f).focusRequester(fr))
    }
}

@Composable
private fun MoreBox(m: TextMode, o: TextMode.Opts, close: () -> Unit) {
    val ctx = LocalContext.current
    var done by remember { mutableStateOf("") }
    var log by remember { mutableStateOf(false) }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        val f = Digi.file(m.kind)
        if (uri != null && f != null) done = try {
            (ctx.contentResolver.openOutputStream(uri, "wt") ?: throw java.io.IOException("no file")).use { out -> f.inputStream().use { it.copyTo(out) } }
            "saved"
        } catch (e: Exception) { "not saved: ${e.message}" }        // whatever the place it was sent to throws
    }
    if (log) { LogBox { log = false }; return }
    Page(m.kind.title, close, 640, buttons = { SmallButton("Log") { log = true }; SmallButton("Clear the text") { m.clear(); close() } }) {
        if (m.state.tx != 0) Note("While it's sending these can't be changed.")
        val free = m.state.tx == 0
        if (m.kind == TextKind.RTTY) {
            Head("SPEED, Bd")
            Chips { listOf(45.45, 50.0, 56.0, 75.0, 100.0, 110.0, 150.0).forEach { r -> SmallButton(rate(r), on = o.rate == r, enabled = free) { m.set(o.copy(rate = r)) } } }
            Head("SHIFT, Hz")
            Chips { listOf(170, 200, 425, 450, 850).forEach { s -> SmallButton("$s", on = o.shift == s, enabled = free) { m.set(o.copy(shift = s)) } } }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Btn("Snap to the station", m.kind.color(), false, Modifier.weight(1f)) { m.snap(); close() }
                Toggle("Follow it", o.afc, Modifier.weight(1f), sub = "when it drifts") { m.set(o.copy(afc = it)) }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Toggle("Reverse", o.reverse, Modifier.weight(1f), enabled = free, sub = "the tones the other way") { m.set(o.copy(reverse = it)) }
                Toggle("Letters after a space", o.usos, Modifier.weight(1f)) { m.set(o.copy(usos = it)) }
            }
        }
        if (m.kind == TextKind.OLIVIA) {
            Head("TONES / Hz")
            Chips { listOf("4/125", "4/250", "8/250", "8/500", "16/500", "16/1000", "32/1000", "64/2000").forEach { s -> SmallButton(s, on = o.olivia == s, enabled = free) { m.set(o.copy(olivia = s)) } } }
            Note("8/250, 16/500 and 32/1000 are the usual ones. Both stations need the same; it can't be told from the signal.")
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Btn("Search afresh", m.kind.color(), false, Modifier.weight(1f)) { m.resync(); close() }
                Toggle("Reverse", o.reverse, Modifier.weight(1f), enabled = free, sub = "a station on LSB") { m.set(o.copy(reverse = it)) }
            }
        }
        if (m.kind != TextKind.OLIVIA) {
            Setting("Squelch, over the noise (now ${m.state.level} dB)", o.sql.toDouble(), 0f..30f, 1.0, { if (it < 0.5) "off" else "${it.roundToInt()} dB" }) { m.set(m.opts.value.copy(sql = it.roundToInt())) }
        }
        Setting("Where on the waterfall", o.hz.toDouble(), 300f..2700f, 1.0, { "${it.roundToInt()} Hz" }, enabled = free) { m.set(m.opts.value.copy(hz = it.roundToInt())) }
        Toggle("Keep the text in a file", Digi.saveText.collectAsState().value, Modifier.fillMaxWidth(), sub = "one for each mode, on the phone") { Digi.setSaveText(it) }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            val some = remember { Digi.file(m.kind)?.exists() == true }
            SmallButton("Export it", enabled = some) { export.launch("${m.kind.id}.txt") }
            Text(done.ifEmpty { if (some) "" else "nothing kept yet" }, color = Dim, fontSize = 11.5.sp)
        }
    }
}
