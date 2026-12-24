// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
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
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

private enum class CwBox { NONE, MORE, CALL }
private val Panel = Color(0xFF080D17)
private val CwC = Color(0xFFFFC93D)
private val Pale = Color(0xFF6F7B90)                   // a guess
private val HHMM = DateTimeFormatter.ofPattern("HH:mm", Locale.UK)
private fun utc(ms: Long) = HHMM.format(Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC))
private val SIZES = listOf(15, 19, 24, 30)

/** The CW reader, full size over the radio screen: the waterfall, one station's text, large, and the list of all that are sending. */
@Composable
internal fun CwReaderScreen(close: () -> Unit) {
    DisposableEffect(Unit) {
        CwReader.open()
        onDispose { CwReader.hearWide(false); CwReader.close() }
    }
    var box by remember { mutableStateOf(CwBox.NONE) }
    var call by remember { mutableStateOf("") }
    BackHandler { close() }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { CwReader.poll(); now = System.currentTimeMillis(); delay(150) } }
    val version by CwReader.version
    val o by CwReader.opts.collectAsState()
    val st = remember(version, CwReader.shown) { CwReader.current() }
    val none = { box = CwBox.NONE }
    val tapCall = { c: String -> call = CwText.whole(c, st?.lines ?: emptyList()); box = CwBox.CALL }
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            TopBar(st, version, close)
            val live = st?.takeIf { it.live }
            AudioWaterfall(AudioWaterfallState.shared, Modifier.fillMaxWidth().height(66.dp), rxHz = (live?.tone?.roundToInt() ?: -100) - 25, width = 50, slot = 0.0,
                edges = remember(version) { CwReader.store.stations.filter { it.live && it !== live }.map { it.tone.roundToInt() } }, onTap = { CwReader.pick(it) })
            Row(Modifier.weight(1f).fillMaxWidth().background(Panel)) {
                Box(Modifier.weight(1f).fillMaxHeight()) { if (st == null) Empty(version) else key(st.key) { Words(st, version, o, tapCall) } }
                Box(Modifier.width(1.dp).fillMaxHeight().background(Color(0x14FFFFFF)))
                Stations(st, version, Modifier.width(292.dp).fillMaxHeight(), tapCall)
            }
            Strip(st, now, version)
            Bottom(st, version) { box = it }
        }
        when (box) {
            CwBox.NONE -> {}
            CwBox.MORE -> MoreBox(o, version, none)
            CwBox.CALL -> CallBox(call, st, none)
        }
    } }
}

@Composable
private fun TopBar(st: CwStation?, version: Int, close: () -> Unit) {
    val freq by Radio.freq.collectAsState()
    val r = Radio.status.collectAsState().value
    val n = remember(version) { CwReader.store.now }
    Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
        AppIcon("cw")
        Text("CW reader", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        Tag("%.4f".format(Locale.US, freq / 1e6), Txt)
        if (r.phase == Phase.RUNNING) Tag(Modes.name(r.mode), if (CwReader.wide) Amb else Txt)
        if (st != null && st.live) {
            if (st.call.isNotEmpty()) Tag(st.call, Grn)
            Tag(if (st.wpm > 0) "${st.wpm} wpm" else "speed not known yet", if (st.wpm > 0) CwC else Dim)
            Text("${st.tone.roundToInt()} Hz" + if (st.db > -20) " · ${st.db} dB".replace('-', '−') else "", color = Dim, fontSize = 11.5.sp, maxLines = 1)
        }
        Spacer(Modifier.weight(1f))
        when {
            r.phase != Phase.RUNNING -> Text("the radio isn't running", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            n?.muted == true -> Text("AF all the way down: nothing to read", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            n?.sending == true -> Text("you're sending: it rests", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            n != null && n.load < 0 -> Text("it doesn't start: not enough memory", color = Amb, fontSize = 11.5.sp, maxLines = 1)
        }
    }
}

@Composable
private fun Empty(version: Int) {
    val r = Radio.status.collectAsState().value
    val picked = remember(version) { CwReader.store.stations.firstOrNull { it.picked } }
    Text(when {
        picked != null -> "Listening at ${picked.tone.roundToInt()} Hz…"
        r.phase == Phase.RUNNING && isCwMode(r.mode) -> "Morse you hear shows here as text, a few seconds after it's sent. Your filter lets ${r.filterHigh - r.filterLow} Hz through: stations beside it aren't read. \"Hear 3 kHz\", below, reads up to eight at once.\n\nYour radio stays as it is: you can go on working with the paddle; while you send, the reader rests."
        else -> "Morse stations you hear show here as text, up to eight at once, a few seconds after it's sent. The list at the right has them all; tap one there or on the waterfall to follow it."
    }, color = Dim, fontSize = 13.sp, lineHeight = 18.sp, modifier = Modifier.padding(16.dp))
}

private val WORD = Regex("[^ ]+")
/** Sure letters white, guesses pale; a callsign can be tapped, and any word it has something to say about. */
private fun words(t: CharSequence, q: CharSequence, tail: String, tailSure: String, me: String, call: (String) -> Unit): AnnotatedString = buildAnnotatedString {
    val all = t.toString() + tail; val sure = q.toString() + tailSure
    var at = 0
    fun put(from: Int, to: Int, c: Color?) {
        var i = from
        while (i < to) {
            var e = i + 1
            while (e < to && sure.getOrElse(e) { '0' } == sure.getOrElse(i) { '0' }) e++
            pushStyle(SpanStyle(color = if (sure.getOrElse(i) { '0' } == '0') Pale else c ?: Txt, fontWeight = if (c != null) FontWeight.SemiBold else null))
            append(CwText.shown(all.substring(i, e)))
            pop()
            i = e
        }
    }
    for (w in WORD.findAll(all)) {
        val a = w.range.first; val e = w.range.last + 1
        put(at, a, null)
        at = e
        val done = e < all.length || tail.isEmpty()                       // half a call so far
        val c = if (done) CwText.callIn(w.value) else null
        val says = if (c == null) CwText.explain(CwText.shown(w.value)) else null
        when {
            c != null -> withLink(LinkAnnotation.Clickable(c, TextLinkStyles(SpanStyle())) { call(c) }) { put(a, e, if (c == me) Red else Acc) }
            says != null -> withLink(LinkAnnotation.Clickable(w.value, TextLinkStyles(SpanStyle())) { CwReader.say(says) }) { put(a, e, null) }
            else -> put(a, e, null)
        }
    }
    put(at, all.length, null)
}
private inline fun AnnotatedString.Builder.withLink(l: LinkAnnotation.Clickable, block: () -> Unit) { val i = pushLink(l); block(); pop(i) }

/** The text. It follows the newest until you scroll back. */
@Composable
private fun Words(st: CwStation, version: Int, o: CwReader.Opts, call: (String) -> Unit) {
    val lines = remember(version, st.lines.size) { st.lines.toList() }
    val list = rememberLazyListState()
    var follow by remember { mutableStateOf(true) }
    LaunchedEffect(list) { snapshotFlow { list.isScrollInProgress to list.canScrollForward }.collect { (moving, more) -> if (moving) follow = !more else if (!more) follow = true } }
    LaunchedEffect(version, follow, o.size) { if (follow && lines.isNotEmpty()) list.scrollToItem(lines.size - 1, 100_000) }
    val me = Spots.call.collectAsState().value.trim().uppercase()
    val size = SIZES.getOrElse(o.size) { 19 }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize().padding(horizontal = 14.dp), state = list) {
            if (lines.isEmpty()) item { if (st.tail.isNotEmpty()) Text(remember(version) { words("", "", st.tail, st.tailSure, me, call) }, fontSize = size.sp, modifier = Modifier.padding(top = 8.dp)) else Text("Listening at ${st.tone.roundToInt()} Hz…", color = Dim, fontSize = 13.sp, modifier = Modifier.padding(top = 12.dp)) }
            items(lines, key = { it.at to System.identityHashCode(it) }) { l ->
                val newest = l === lines.last()
                val tail = if (newest) st.tail else ""
                val t = remember(l.text.length, tail, st.tailSure, newest, me) { words(l.text, l.sure, tail, if (newest) st.tailSure else "", me, call) }
                Column(Modifier.fillMaxWidth().padding(top = 7.dp)) {
                    Text("${utc(l.at)} · ${CwReader.khz(l.hz)} kHz", color = Dim, fontSize = 10.sp)
                    Text(t, fontSize = size.sp, lineHeight = 1.3.em)
                }
            }
            item { Spacer(Modifier.height(8.dp)) }
        }
        if (!follow) Text("▼ newest", color = Acc, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp).clip(RoundedCornerShape(8.dp)).background(Color(0xE6101827))
            .clickable { follow = true }.padding(horizontal = 12.dp, vertical = 7.dp))
    }
}

/** Everybody, by tone; below them those who are gone. */
@Composable
private fun Stations(on: CwStation?, version: Int, modifier: Modifier, call: (String) -> Unit) {
    val l = remember(version) { CwReader.store.stations.sortedWith(compareBy({ !it.live }, { if (it.live) it.tone.toLong() else -it.last })) }
    LazyColumn(modifier.padding(horizontal = 6.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        item { Spacer(Modifier.height(3.dp)) }
        if (l.isEmpty()) item { Text("Stations show here, each on its tone, with the callsign once it's known.", color = Dim, fontSize = 11.5.sp, modifier = Modifier.padding(8.dp)) }
        items(l, key = { it.key }) { st ->
            val (t, q) = remember(version) { st.end(42) }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(if (st === on) CwC.copy(alpha = 0.18f) else Color(0x0DFFFFFF)).clickable { CwReader.pick(st) }.padding(horizontal = 9.dp, vertical = 5.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(if (st.live) "${st.tone.roundToInt()}" else utc(st.last), color = if (st.live && st.idle < 8) Grn else Dim, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                    if (st.call.isNotEmpty()) Text(st.call, color = Acc, fontSize = 14.sp, fontWeight = FontWeight.Bold, maxLines = 1, modifier = Modifier.clickable { CwReader.pick(st); call(st.call) })
                    Text(listOf(if (st.wpm > 0) "${st.wpm} wpm" else "", if (!st.live) "gone" else if (st.idle >= 8) "silent ${st.idle} s" else "").filter { it.isNotEmpty() }.joinToString(" · "), color = Dim, fontSize = 10.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
                    Text(CwReader.khz(st.hz), color = Dim, fontSize = 10.5.sp, maxLines = 1)
                }
                Last(t, q, 12)
            }
        }
    }
}

/** The end of a text on one line: the newest at the right always shows. */
@Composable
private fun Last(t: String, q: String, size: Int, modifier: Modifier = Modifier) = Box(modifier.fillMaxWidth().clipToBounds()) {
    Text(remember(t, q) { words(t.dropLast(1), q.dropLast(1), t.takeLast(1), q.takeLast(1), "", {}).let { a -> buildAnnotatedString { append(a.text); a.spanStyles.forEach { addStyle(it.item, it.start, it.end) } } } }, fontSize = size.sp, maxLines = 1, softWrap = false, modifier = Modifier.fillMaxWidth().wrapContentWidth(if (t.length < 30) Alignment.Start else Alignment.End, unbounded = true))
}

/** A notice, what a tapped word means, or how it stands. */
@Composable
private fun Strip(st: CwStation?, now: Long, version: Int) {
    val note by CwReader.note.collectAsState()
    val said = now - note.second < 7000 && note.first.isNotEmpty()
    val live = remember(version) { CwReader.store.stations.count { it.live } }
    Row(Modifier.fillMaxWidth().height(28.dp).background(Color(0xFF0B101C)).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        val by = if (CwReader.shown != null) "you picked this one; Auto follows whoever sends" else "it follows whoever sends; tap a station to stay with it"
        Text(when {
            said -> note.first
            CwReader.silent() -> "No answer from the reader yet"
            live == 0 -> "Nobody sends Morse here right now"
            else -> "$live station${if (live == 1) "" else "s"} · $by · pale letters are guesses"
        }, color = if (said) Amb else Dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (st != null && !st.live) Text("this one is gone", color = Dim, fontSize = 11.sp, maxLines = 1)
    }
}

@Composable
private fun Bottom(st: CwStation?, version: Int, open: (CwBox) -> Unit) {
    val ctx = LocalContext.current
    Row(Modifier.fillMaxWidth().height(48.dp).background(Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        Btn("Auto", CwC, CwReader.shown == null, Modifier.width(76.dp)) { CwReader.auto() }
        SmallButton("•••") { open(CwBox.MORE) }
        SmallButton("Clear") { CwReader.clear() }
        SmallButton("Share", enabled = remember(version) { st != null && st.lines.isNotEmpty() }) { if (st != null) share(ctx, CwReader.text(st)) }
        Spacer(Modifier.weight(1f))
        SmallButton("Zero beat", enabled = st != null && st.hz > 0) { if (st != null) CwReader.zeroBeat(st) }
        SmallButton(if (CwReader.wide) "Hearing 3 kHz" else "Hear 3 kHz", on = CwReader.wide) { CwReader.hearWide(!CwReader.wide) }
    }
}
private fun share(ctx: Context, t: String) {
    // more than about a megabyte can't be handed over: the newest
    try { ctx.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, t.takeLast(100_000)), null)) } catch (_: ActivityNotFoundException) { }
}

/** A callsign that was tapped: into the log, put right first if a letter is wrong. */
@Composable
private fun CallBox(call: String, st: CwStation?, close: () -> Unit) {
    val now = remember { System.currentTimeMillis() / 1000 }
    val from = remember {
        val hz = st?.hz ?: 0
        val f = if (hz > 0 && Adif.band(hz) > 0) hz else if (Radio.running) Radio.freq.value else 0
        Qso(call, "", "599", "599", now, now, f, Adif.band(f), "CW", Spots.call.value.trim().uppercase(), Station.grid.value)
    }
    Entry(null, close, from)
}

@Composable
private fun MoreBox(o: CwReader.Opts, version: Int, close: () -> Unit) {
    val ctx = LocalContext.current
    var done by remember { mutableStateOf("") }
    var log by remember { mutableStateOf(false) }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        val f = CwReader.kept()
        if (uri != null && f != null) done = try {
            (ctx.contentResolver.openOutputStream(uri, "wt") ?: throw java.io.IOException("no file")).use { out -> f.inputStream().use { it.copyTo(out) } }
            "saved"
        } catch (e: Exception) { "not saved: ${e.message}" }        // whatever the place it was sent to throws
    }
    if (log) { LogBox { log = false }; return }
    Page("CW reader", close, 640, buttons = { SmallButton("Log") { log = true } }) {
        Head("TEXT SIZE")
        Seg(listOf("Small", "Normal", "Large", "Very large"), o.size) { CwReader.set(o.copy(size = it)) }
        Toggle("A line on the main screen", o.line, Modifier.fillMaxWidth(), sub = "the newest text over the radio's spectrum, with this screen closed") { CwReader.set(o.copy(line = it)) }
        Toggle("Keep the text in a file", o.keep, Modifier.fillMaxWidth(), sub = "on the phone: when, where, who and what") { CwReader.set(o.copy(keep = it)) }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            val some = remember(done) { CwReader.kept() != null }
            SmallButton("Export the file", enabled = some) { export.launch("cw.txt") }
            SmallButton("Delete it", enabled = some) { CwReader.forgetKept { done = "deleted" } }
            Text(done.ifEmpty { if (some) "" else "nothing kept yet" }, color = Dim, fontSize = 11.5.sp)
        }
        Note("Tap a callsign to log it. Tap a word like QTH, 5NN or <KN> for what it means. White letters: both of its networks read the same. Pale ones are guesses, in weak or broken signals.")
        val n = remember(version) { CwReader.store.now }
        if (n != null && n.load > 0) Note("It uses ${n.load} % of one processor core${if (engine === Native) "" else " of the server"}. If that gets too much it follows fewer stations.")
    }
}

/** The newest text over the main screen's spectrum, when it's switched on: one line; touches go through it. */
@Composable
internal fun CwLine(modifier: Modifier = Modifier) {
    val o by CwReader.opts.collectAsState()
    val st = Radio.status.collectAsState().value
    if (!o.line || st.phase != Phase.RUNNING) return
    DisposableEffect(Unit) {
        CwReader.open()
        onDispose { CwReader.close() }
    }
    LaunchedEffect(Unit) { while (true) { CwReader.poll(); delay(250) } }
    val version by CwReader.version
    val s = remember(version) { CwReader.current()?.takeIf { it.live || System.currentTimeMillis() - it.last < 30_000 } } ?: return
    val (t, q) = remember(version) { s.end(90) }
    if (t.isBlank()) return
    Row(modifier.clip(RoundedCornerShape(8.dp)).background(Color(0x99050A14)).padding(horizontal = 10.dp, vertical = 3.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(listOf(s.call, if (s.wpm > 0) "${s.wpm} wpm" else "").filter { it.isNotEmpty() }.joinToString(" "), color = CwC, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        Last(t, q, 17, Modifier.weight(1f))
    }
}
