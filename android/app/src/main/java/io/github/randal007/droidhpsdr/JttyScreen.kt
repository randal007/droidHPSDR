// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.width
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
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import java.time.Instant
import java.time.ZoneOffset
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

private enum class JttyBox { NONE, BAND, KEYS, QSO, MORE, LOG }
private val Panel = Color(0xFF080D17)
private val JttyC = Color(0xFFF06BA8)

/** The screen of JTTY, full size over the radio screen: the waterfall, everybody's messages, one line each, the contact, WSJT-X's keys, and a
 *  line to type on. */
@Composable
internal fun JttyScreen(close: () -> Unit) {
    DisposableEffect(Unit) {
        Jtty.open()
        onDispose { Jtty.close() }
    }
    var box by remember { mutableStateOf(JttyBox.NONE) }
    BackHandler { close() }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { Jtty.poll(); now = System.currentTimeMillis(); delay(150) } }
    val version by Jtty.version
    val q = Jtty.qso
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0 && box == JttyBox.NONE
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) {
            awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
        })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)).then(if (typing) Modifier.imePadding() else Modifier)) {
            if (!typing) {
                TopBar(now, version, close) { box = it }
                AudioWaterfall(AudioWaterfallState.shared, Modifier.fillMaxWidth().height(104.dp), rxHz = q.picked()?.takeIf { !it.tx }?.hz ?: -1, txHz = q.hz, width = JttyText.WIDTH, slot = 0.0, txIn = 200..2690, txSays = { (it + 5) / 10 * 10 }, onTx = { Jtty.place((it + 5) / 10 * 10) },
                    onTap = { Jtty.place((it - JttyText.WIDTH / 2 + 5) / 10 * 10) })
            }
            Messages(version, Modifier.weight(1f).fillMaxWidth().background(Panel))
            Strip(now, version) { box = JttyBox.QSO }
            if (!typing) Keys(version) { box = JttyBox.KEYS }
            Entry(version) { box = it }
        }
        when (box) {
            JttyBox.NONE -> {}
            JttyBox.BAND -> BandBox { box = JttyBox.NONE }
            JttyBox.KEYS -> KeyBox(version) { box = JttyBox.NONE }
            JttyBox.QSO -> QsoBox(version) { box = JttyBox.NONE }
            JttyBox.MORE -> MoreBox(version) { box = JttyBox.NONE }
            JttyBox.LOG -> LogBox { box = JttyBox.NONE }
        }
        AppAsk()
    } }
}

@Composable
private fun TopBar(now: Long, version: Int, close: () -> Unit, open: (JttyBox) -> Unit) {
    val freq by Radio.freq.collectAsState()
    Row(
        Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
        AppIcon("jtty")
        Text("JTTY", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        val on = JttyText.BANDS.any { abs(it.second - freq) < 20 }
        Tag("${Adif.bandName(freq).let { if (it.isEmpty()) "" else "$it · " }}${"%.4f".format(Locale.US, freq / 1e6)}", if (on) Acc else Amb, Modifier.clickable { open(JttyBox.BAND) })
        // a contest spreads up the band
        Step("−1k") { Jtty.tune(Radio.freq.value - 1000) }
        Step("+1k") { Jtty.tune(Radio.freq.value + 1000) }
        val st = Radio.status.collectAsState().value
        if (st.phase == Phase.RUNNING && st.mode != Modes.DIGU) Tag(Modes.name(st.mode), Amb)
        val q = Jtty.qso
        Tag("TX ${q.hz} Hz", if (q.hz in JttyText.LOW..JttyText.HIGH) Txt else Amb, Modifier.clickable { open(JttyBox.MORE) })
        Tag("next nr %03d".format(Locale.US, q.serial), Txt, Modifier.clickable { open(JttyBox.QSO) })
        Spacer(Modifier.weight(1f))
        when {
            st.phase != Phase.RUNNING -> Text("the radio isn't running", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            Jtty.muted -> Text("AF all the way down: nothing to read", color = Amb, fontSize = 11.5.sp, maxLines = 1)
        }
        Text("${q.total} heard", color = Dim, fontSize = 11.5.sp, maxLines = 1)
        Text(clock(now / 1000), color = Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium)
    }
}

private fun clock(at: Long) = Instant.ofEpochSecond(at).atZone(ZoneOffset.UTC).let { "%02d:%02d:%02d".format(Locale.US, it.hour, it.minute, it.second) }

@Composable
private fun Step(t: String, tap: () -> Unit) = Text(t, color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold,
    modifier = Modifier.clip(RoundedCornerShape(7.dp)).background(Color(0x12FFFFFF)).clickable(onClick = tap).padding(horizontal = 9.dp, vertical = 6.dp))

/** One line a message, the newest last: ours red, to you blue, a CQ green, brighter while it's still coming in, grey: worked already. A tap picks
 *  whose it is, a tap on a callsign that one. It follows the newest until you scroll back. */
@Composable
private fun Messages(version: Int, modifier: Modifier) {
    val rows = remember(version) { Jtty.qso.rows.toList() }
    val small by Jtty.small.collectAsState()
    val logged by Ft8Log.version
    val band = Adif.band(Radio.freq.collectAsState().value)
    val list = rememberLazyListState()
    var follow by remember { mutableStateOf(true) }
    LaunchedEffect(list) { snapshotFlow { list.isScrollInProgress to list.canScrollForward }.collect { (moving, more) -> if (moving) follow = !more else if (!more) follow = true } }
    LaunchedEffect(version, follow) { if (follow && rows.isNotEmpty()) list.scrollToItem(rows.size - 1) }
    val q = Jtty.qso
    Box(modifier) {
        if (rows.isEmpty()) Text("Everybody in these 3 kHz shows here, one line for each message, a couple of seconds after it's sent. Tap one to answer it; Next says what goes out.", color = Dim, fontSize = 12.5.sp, modifier = Modifier.padding(16.dp))
        LazyColumn(Modifier.fillMaxSize().padding(horizontal = 6.dp), state = list) {
            items(rows, key = { it.id }) { r ->
                val on = r.id == q.sel
                val said = remember(r.text) { JttyText.said(r.text) }
                val me = q.toMe(r)
                val back = when { r.tx -> Color(0xFF6E1018); me -> Color(0xFF14328C); said.cq -> Color(0xFF24480A); else -> Color.Transparent }
                val dupe = remember(r.text, logged, band) { !r.tx && Jtty.dupe(said.from) }
                val c = if (!r.done && !r.tx) Color.White else if (dupe) Dim else Color(0xFFD5DCE8)
                val size = if (small) 12.5.sp else 15.sp
                Row(Modifier.fillMaxWidth().padding(vertical = if (small) 0.5.dp else 1.5.dp).clip(RoundedCornerShape(7.dp)).background(back)
                    .then(if (on) Modifier.border(1.5.dp, Acc, RoundedCornerShape(7.dp)).background(Color(0x22FFFFFF)) else Modifier)
                    .clickable { Jtty.pick(r) }.padding(horizontal = 9.dp, vertical = if (small) 2.dp else 5.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(clock(r.at), color = Dim, fontSize = 11.5.sp, maxLines = 1)
                    Text(if (r.tx) "TX" else "%+d dB".format(Locale.US, r.db).replace('-', '−'), color = if (r.tx) Color.White else Dim, fontSize = 11.5.sp, textAlign = TextAlign.End, maxLines = 1, modifier = Modifier.width(46.dp))
                    Text("${r.hz}", color = Dim, fontSize = 11.5.sp, textAlign = TextAlign.End, maxLines = 1, modifier = Modifier.width(32.dp))
                    Text(remember(r.text, q.call, q.me, r.tx, dupe) { calls(r, q.call, q.me, dupe) }, color = c, fontSize = size, fontWeight = if (me) FontWeight.SemiBold else FontWeight.Normal, modifier = Modifier.weight(1f, fill = false))
                    val more = when {
                        r.tx -> when (r.state) { 'w' -> "waiting"; 'a' -> "sending ${r.frame} of ${r.frames}"; 'x' -> "stopped at ${r.frame} of ${r.frames}"; 'n' -> "not sent"; else -> "" }
                        !r.done -> "…"
                        r.gap -> "not all of it"
                        dupe -> "worked"
                        else -> ""
                    }
                    if (more.isNotEmpty()) Text(more, color = if (r.tx && r.state in "nx") Amb else Dim, fontSize = 11.sp, maxLines = 1)
                }
            }
        }
        if (!follow) Text("▼ newest", color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp).clip(RoundedCornerShape(8.dp)).background(Color(0xE6101827))
            .clickable { follow = true }.padding(horizontal = 12.dp, vertical = 7.dp))
    }
}

/** The callsigns in it, to tap: any that looks like one, with a stroke too. */
private fun calls(r: JttyRow, dx: String, me: String, dupe: Boolean) = buildAnnotatedString {
    var at = 0
    if (!r.tx && r.done) for (w in WORD.findAll(r.text)) {
        val c = w.value
        if (c == me || !JttyText.standard(c) && !TextQso.looksCall(c)) continue
        append(r.text.substring(at, w.range.first))
        at = w.range.last + 1
        withLink(LinkAnnotation.Clickable(c, TextLinkStyles(SpanStyle(color = if (c == dx) Grn else if (dupe) Dim else Acc, fontWeight = FontWeight.SemiBold))) { Jtty.pick(r, c) }) { append(c) }
    }
    append(r.text.substring(at))
}
private val WORD = Regex("[A-Z0-9/]+")

/** The contact, or what's going on. A tap opens the contact. */
@Composable
private fun Strip(now: Long, version: Int, open: () -> Unit) {
    val note by Jtty.note.collectAsState()
    val q = Jtty.qso
    val sends = remember(version) { q.rows.lastOrNull { it.tx && it.state == 'a' } }
    Row(Modifier.fillMaxWidth().height(28.dp).background(if (Jtty.tx == 2) Color(0xFF4A1016) else Color(0xFF0B101C)).clickable(onClick = open).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        if (Jtty.tx != 0) {
            val tx = Tx.v.collectAsState().value
            val wait = q.waiting()
            Text("▲ " + (sends?.let { "${it.text} · ${it.hz} Hz" } ?: "JTTY") + if (wait > 0) " · $wait more" else "", color = Color.White, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
            Text("%.1f W · SWR %.1f".format(Locale.US, tx[Tx.FWD], tx[Tx.SWR]), color = if (tx[Tx.HIGH_SWR] != 0.0) Red else Txt, fontSize = 11.5.sp, maxLines = 1)
        }
        val c = q.contact(q.call)
        if (now - note.second < 6000 && note.first.isNotEmpty()) Text(note.first, color = Amb, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        else if (Jtty.tx == 0) Text(when {
            q.call.isNotEmpty() -> listOf("Working ${q.call}", c?.sent?.takeIf { it > 0 }?.let { "sent ${JttyText.number(it)}" } ?: "", c?.got?.takeIf { it.isNotEmpty() }?.let { "got 599 $it" } ?: "",
                if (c?.again == true) "asks for your number again" else "", if (Jtty.dupe(q.call)) "worked on this band already" else "").filter { it.isNotEmpty() }.joinToString("  ·  ")
            q.sel.isNotEmpty() -> "Whose message that is can't be told: tap a callsign"
            else -> "Nobody picked: whoever answers you is picked by itself"
        }, color = if (q.call.isEmpty()) Dim else Txt, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
    }
}

/** What comes next in the contact, big, and WSJT-X's eight keys. */
@Composable
private fun Keys(version: Int, all: () -> Unit) {
    val q = Jtty.qso
    val next = remember(version) { q.next() }
    Row(Modifier.fillMaxWidth().height(42.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Btn("Next: ${JttyText.KEYS[next - 1].second}${if (next != 1) " · ${q.call}" else ""}", JttyC, true) { Jtty.send(next) }
        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            JttyText.KEYS.forEachIndexed { i, k -> SmallButton("F${i + 1} ${k.second}") { Jtty.send(i + 1) } }
        }
        SmallButton("All") { all() }
    }
}

@Composable
private fun Entry(version: Int, open: (JttyBox) -> Unit) {
    var t by remember { mutableStateOf(TextFieldValue("")) }
    val q = Jtty.qso
    val focus = remember { FocusRequester() }
    val long = remember(t.text, version) { JttyText.expand(t.text, q.me, q.call, q.serial).trim().length }
    val send = { if (long > JttyText.MAX) Jtty.say("Too long: ${JttyText.MAX} characters at most") else Jtty.send(t.text) { t = TextFieldValue("") } }
    Row(Modifier.fillMaxWidth().height(46.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        SmallButton("•••") { open(JttyBox.MORE) }
        SmallButton("QSO") { open(JttyBox.QSO) }
        SmallButton("Reply") { val c = Jtty.reply(); if (c.isEmpty()) Jtty.say("Pick a station first: tap its message") else { t = TextFieldValue(c, TextRange(c.length)); focus.requestFocus() } }
        Row(Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(19.dp)).background(Color(0xFF1B202B)).clickable { focus.requestFocus() }.padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                if (t.text.isEmpty()) Text("any text; %M your call, %H theirs, %E 599 and the number", color = Dim.copy(alpha = 0.6f), fontSize = 13.sp, maxLines = 1)
                BasicTextField(
                    value = t, onValueChange = { v -> t = v.copy(text = v.text.uppercase().filter { it in ' '..'~' }.take(120)).let { n -> if (n.text.length == v.text.length) n else n.copy(selection = TextRange(n.text.length)) } }, singleLine = true,
                    textStyle = TextStyle(color = Txt, fontSize = 15.sp, fontWeight = FontWeight.Medium), cursorBrush = SolidColor(JttyC),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(onSend = { send() }), modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
            }
            if (t.text.isNotEmpty()) Text("$long / ${JttyText.MAX}", color = if (long > JttyText.MAX) Red else Dim, fontSize = 11.sp, maxLines = 1)
        }
        if (Jtty.tx != 0) Btn("Stop", Red, true, Modifier.width(76.dp)) { Jtty.stop() }
        Btn("Send", JttyC, t.text.isNotBlank(), Modifier.width(76.dp)) { send() }
    }
}

@Composable
private fun BandBox(close: () -> Unit) = Page("Bands", close, 640) {
    val freq by Radio.freq.collectAsState()
    OwnFreqRow("jtty", Jtty::say, Jtty::tune, close)
    Chips {
        JttyText.BANDS.forEach { (n, hz) ->
            val on = abs(freq - hz) < 20
            Column(Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF)).border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp))
                .clickable { Jtty.tune(hz); close() }.padding(horizontal = 18.dp, vertical = 7.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(n, color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                Text("%.4f".format(Locale.US, hz / 1e6), color = Dim, fontSize = 10.5.sp)
            }
        }
    }
    Note("WSJT-X's JTTY frequencies. In a contest it spreads up the band: −1k and +1k at the top move the dial. Another band empties the list.")
}

/** The eight keys, whole, as they'd go out now: a tap sends. */
@Composable
private fun KeyBox(version: Int, close: () -> Unit) = Page("Keys", close, 700, sub = "a tap sends it") {
    val q = Jtty.qso
    remember(version) { (1..8).map { q.plan(it) } }.forEach { p ->
        Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(9.dp)).background(Color(0x0DFFFFFF)).clickable { Jtty.send(p.key); if (p.text.isNotEmpty()) close() }.padding(horizontal = 12.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("F${p.key}", color = JttyC, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.width(26.dp))
            Text(JttyText.KEYS[p.key - 1].second, color = Dim, fontSize = 12.sp, maxLines = 1, modifier = Modifier.width(80.dp))
            Text(p.text.ifEmpty { p.no }, color = if (p.text.isEmpty()) Dim else Txt, fontSize = if (p.text.isEmpty()) 11.5.sp else 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        }
    }
    Note("TU, TU NOW, and Number after answering a CQ, log the contact once they have gone out; the number goes up then.")
}

/** The contact: who, the numbers, log it. */
@Composable
private fun QsoBox(version: Int, close: () -> Unit) = Page("QSO", close, 640, buttons = {
    val focus = LocalFocusManager.current
    val who = remember(version) { Jtty.qso.call.ifEmpty { Jtty.qso.last } }
    SmallButton("Nobody") { Jtty.new() }
    // up here: the keyboard covers the lower half. Leaving the field takes over what's typed, then it's logged
    Btn(if (who.isEmpty()) "Log it" else "Log $who", Grn, who.isNotEmpty()) { focus.clearFocus(); Jtty.logSoon() }
}) {
    val q = Jtty.qso
    val c = remember(version) { q.contact(q.call) }
    SpotField("Call", q.call, caps = true, clean = { t -> t.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' || it == '/' }.take(12) }) { Jtty.work(it) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(1f)) { SpotField("Your number: next" + if ((c?.sent ?: 0) > 0) " (sent %03d)".format(Locale.US, c?.sent) else "", "${q.serial}", number = true, clean = { t -> t.filter { it.isDigit() }.take(6) }) { it.toIntOrNull()?.let(Jtty::setSerial) } }
        Column(Modifier.weight(1f)) { SpotField("Theirs, after 599", c?.got ?: "", caps = true, clean = { t -> t.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' }.take(12) }) { if (Jtty.qso.call.isEmpty()) Jtty.say("Type the call first") else Jtty.setGot(it) } }
    }
    Note("It logs itself when your TU has gone out, or your number when you had answered a CQ. Log at the top is for one that ended otherwise.")
}

@Composable
private fun MoreBox(version: Int, close: () -> Unit) {
    var log by remember { mutableStateOf(false) }
    if (log) { LogBox { log = false }; return }
    Page("JTTY", close, 640, buttons = { SmallButton("Log") { log = true }; SmallButton("Clear the list") { Jtty.clear(); close() } }) {
        remember(version) { 0 }
        Setting("Where you send", Jtty.qso.hz.toDouble(), 1200f..1800f, 10.0, { "${it.roundToInt()} Hz" }) { Jtty.place((it / 10).roundToInt() * 10) }
        Note("Or tap the waterfall. WSJT-X stations look for JTTY between 1200 and 1800 Hz only, and around where they have clicked. Answering a CQ goes onto the other's frequency by itself.")
        Toggle("Small text", Jtty.small.collectAsState().value, Modifier.fillMaxWidth(), sub = "more messages on the screen") { Jtty.setSmall(it) }
    }
}
