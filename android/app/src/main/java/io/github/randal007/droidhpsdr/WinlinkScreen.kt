// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.util.Base64
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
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
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.util.Locale

internal val WlC = Color(0xFFFF9D3F)
private val Card = Color(0xFF0F1521)
private enum class WlPage { NONE, WRITE, STATIONS, SETTINGS, BAND, LOG }

/** The screen of Winlink, full size over the radio screen: a mail program (picture WL1), and while there's a link the link's own page (WL22, WinlinkLink.kt). */
@Composable
internal fun WinlinkScreen(close: () -> Unit) {
    DisposableEffect(Unit) {
        Winlink.open()
        onDispose { Winlink.close() }
    }
    var page by remember { mutableStateOf(WlPage.NONE) }
    var link by remember { mutableStateOf(false) }
    var leave by remember { mutableStateOf(false) }
    var box by remember { mutableStateOf(WlBox.IN) }
    var mid by remember { mutableStateOf("") }
    var file by remember { mutableStateOf<WlFile?>(null) }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { Winlink.poll(); now = System.currentTimeMillis(); delay(120) } }
    LaunchedEffect(Winlink.show) { if (Winlink.show) { Winlink.show = false; if (page != WlPage.WRITE) page = WlPage.NONE; link = true } }
    val version by Winlink.version
    val out = { if (Winlink.busy) leave = true else close() }
    BackHandler { if (link) link = false else out() }
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        val side = Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))
        if (link) WinlinkLink(version, now, side, { link = false }) { page = WlPage.WRITE }
        else Column(side) {
            TopBar(version, now, out, { link = true }) { page = it }
            Row(Modifier.weight(1f).fillMaxWidth().padding(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Folders(version, box, { box = it; mid = "" }) { page = it }
                val l = remember(version, box) { Winlink.box(box) }
                Mails(l, box, mid, now, Modifier.weight(0.9f)) { mid = it.mid; Winlink.read(it) }
                Message(l.firstOrNull { it.mid == mid }, now, Modifier.weight(1.45f), { file = it }) { page = WlPage.WRITE }
            }
        }
        val shut = { page = WlPage.NONE }
        if (!link) file?.let { FileBox(it) { file = null } }
        when (page) {
            WlPage.NONE -> {}
            WlPage.WRITE -> Writer(side, now, shut)
            WlPage.STATIONS -> Stations(version, shut)
            WlPage.SETTINGS -> Settings({ page = WlPage.LOG }, shut)
            WlPage.BAND -> Page("Frequency", shut, 520) {
                Note("Each gateway has its own frequency: Gateways → tap it, and the radio goes there. This is only for another one.")
                OwnFreqRow("wl", Winlink::say, Winlink::dial, shut)
            }
            WlPage.LOG -> Page("Everything that happened", shut, 760) {
                Winlink.log.reversed().take(200).forEach { Text("${WL_CLOCK.format(java.time.Instant.ofEpochSecond(it.at))}  ${it.text}", color = if (it.sign == '✕') Red else if (it.sign == '·') Dim else Txt, fontSize = 11.sp) }
                if (Winlink.log.isEmpty()) Note("Nothing yet.")
            }
        }
        if (leave) Page("There's a link with ${Winlink.with}", { leave = false }, 480) {
            Note("Closing Winlink ends it at once, without a goodbye. What was on its way comes another time.")
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Btn("End it and close", Red, true) { leave = false; close() }
                Btn("Stay", Acc, false) { leave = false }
            }
        }
        if (page != WlPage.NONE && page != WlPage.WRITE) Said(now, Modifier.align(Alignment.BottomCenter))      // else it's in the top bar
        Winlink.ask?.let { Question(it) }
        DriveBox(DriveApp.WINLINK, 1500)
        AppAsk()
    } }
}
/** 7.1015, and 7.10153 when it isn't on a round 100 Hz. */
private fun mhz(hz: Long) = "%.6f".format(Locale.US, hz / 1e6).let { it.dropLast(2) + it.takeLast(2).trimEnd('0') }
internal val WL_CLOCK = java.time.format.DateTimeFormatter.ofPattern("HH:mm:ss", Locale.US).withZone(java.time.ZoneId.systemDefault())

/** What the app has to say, for a few seconds. */
@Composable
private fun Said(now: Long, modifier: Modifier) {
    val note by Winlink.note.collectAsState()
    if (note.first.isEmpty() || now - note.second > 6000) return
    Text(note.first, color = Color.White, fontSize = 12.5.sp, fontWeight = FontWeight.Medium, maxLines = 2, overflow = TextOverflow.Ellipsis,
        modifier = modifier.padding(bottom = 14.dp).clip(RoundedCornerShape(10.dp)).background(Color(0xF0263248)).border(1.dp, Amb.copy(alpha = 0.6f), RoundedCornerShape(10.dp)).padding(horizontal = 14.dp, vertical = 7.dp))
}

@Composable
private fun TopBar(version: Int, now: Long, close: () -> Unit, link: () -> Unit, open: (WlPage) -> Unit) {
    val freq by Radio.freq.collectAsState()
    val o by Winlink.opts.collectAsState()
    Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
        AppIcon("wl")
        Text("Winlink", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        Tag(listOf(Adif.bandName(freq), mhz(freq)).filter { it.isNotEmpty() }.joinToString(" · "), Acc, Modifier.clickable { if (!Winlink.busy) open(WlPage.BAND) })
        val s = o.station
        val note by Winlink.note.collectAsState()
        val said = note.first.isNotEmpty() && now - note.second < 6000
        Text(when {
            said -> note.first
            Winlink.trouble.isNotEmpty() -> Winlink.trouble
            !Winlink.ready -> "Starting…"
            Winlink.busy -> ""
            Winlink.listening -> "Listening for calls"
            s == null -> "No gateway picked yet"
            s.dial <= 0 || kotlin.math.abs(freq - s.dial) <= 5 -> s.call
            else -> "${s.call} is on ${mhz(s.dial)}"             // the dial is locked, or you went elsewhere
        }, color = if (said) Amb else if (Winlink.trouble.isNotEmpty()) Red else if (Winlink.listening && !Winlink.busy) Grn else Dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        val n = remember(version) { Winlink.waiting }
        if (n > 0) Text("$n to send", color = Amb, fontSize = 12.5.sp, maxLines = 1)
        Btn("Write", Acc, false) { open(WlPage.WRITE) }
        if (Winlink.busy) Btn(if (Winlink.now.linked) "● Linked · ${Winlink.with}" else "Calling ${Winlink.with}…", Grn, true, tap = link)
        else Btn("Send / receive", Grn, true) { if (s == null) open(WlPage.STATIONS) else Winlink.call(s, false) }
        DriveTag(DriveApp.WINLINK)
    }
}

@Composable
private fun Folders(version: Int, box: WlBox, pick: (WlBox) -> Unit, open: (WlPage) -> Unit) {
    val count = remember(version) { mapOf(WlBox.IN to Winlink.unread, WlBox.OUT to Winlink.waiting) }
    Column(Modifier.width(118.dp).fillMaxHeight().clip(RoundedCornerShape(12.dp)).background(Card).border(1.dp, Line, RoundedCornerShape(12.dp)).padding(8.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            for (b in WlBox.entries) Row(Modifier.fillMaxWidth().height(38.dp).clip(RoundedCornerShape(9.dp)).background(if (b == box) Acc.copy(alpha = 0.18f) else Color.Transparent).clickable { pick(b) }.padding(horizontal = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(b.title, color = if (b == box) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
                val n = count[b] ?: 0
                if (n > 0) Text("$n", color = if (b == WlBox.OUT) Amb else Acc, fontSize = 12.sp, fontWeight = FontWeight.Bold)
            }
        }
        SmallButton("Gateways", Modifier.fillMaxWidth(), on = Winlink.listening) { open(WlPage.STATIONS) }
        SmallButton("Settings", Modifier.fillMaxWidth()) { open(WlPage.SETTINGS) }
    }
}

@Composable
private fun Mails(l: List<WlMail>, box: WlBox, mid: String, now: Long, modifier: Modifier, tap: (WlMail) -> Unit) {
    Box(modifier.fillMaxHeight().clip(RoundedCornerShape(12.dp)).background(Card).border(1.dp, Line, RoundedCornerShape(12.dp)).padding(6.dp)) {
        if (l.isEmpty()) Text(when (box) {
            WlBox.IN -> "No mail yet.\n\nSend / receive calls the gateway you picked and brings what's waiting for you."
            WlBox.OUT -> "Nothing to send.\n\nWhat you write waits here for the next link."
            WlBox.SENT -> "What went out is here."
            WlBox.ARCHIVE -> "Messages you put away."
        }, color = Dim, fontSize = 12.sp, modifier = Modifier.padding(10.dp))
        LazyColumn(Modifier.fillMaxSize()) {
            items(l, key = { it.mid }) { m ->
                Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(9.dp)).background(if (m.mid == mid) Acc.copy(alpha = 0.2f) else Color.Transparent).clickable { tap(m) }.padding(horizontal = 9.dp, vertical = 6.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (m.unread) Box(Modifier.size(8.dp).clip(CircleShape).background(Acc))
                        Text(m.who(), color = Txt, fontSize = 13.sp, fontWeight = if (m.unread) FontWeight.Bold else FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                        if (m.files.isNotEmpty()) Text("${m.files.size} file${if (m.files.size > 1) "s" else ""}", color = Dim, fontSize = 10.5.sp)
                        Text(WlText.day(m.date, now / 1000), color = Dim, fontSize = 11.sp)
                    }
                    Text(m.subject.ifEmpty { "(no subject)" }, color = if (m.unread) Txt else Color(0xFFB9C4D8), fontSize = 12.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (m.trouble.isNotEmpty()) Text(m.trouble, color = Red, fontSize = 11.sp, maxLines = 2)
                }
                Box(Modifier.fillMaxWidth().height(1.dp).background(Color(0x0FFFFFFF)))
            }
        }
    }
}

@Composable
private fun Message(m: WlMail?, now: Long, modifier: Modifier, show: (WlFile) -> Unit, write: () -> Unit) {
    var sure by remember(m?.mid) { mutableStateOf(false) }
    Column(modifier.fillMaxHeight().clip(RoundedCornerShape(12.dp)).background(Card).border(1.dp, Line, RoundedCornerShape(12.dp)).padding(horizontal = 12.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (m == null) { Text("Tap a message to read it.", color = Dim, fontSize = 12.sp); return@Column }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(m.subject.ifEmpty { "(no subject)" }, color = Txt, fontSize = 16.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            Text(WlText.day(m.date, now / 1000), color = Dim, fontSize = 12.sp)
        }
        Text(listOf(if (m.from.isNotEmpty() && m.from != Winlink.me) "from ${m.from}" else "to ${m.to.joinToString(", ")}", if (m.cc.isEmpty()) "" else "copy to ${m.cc.joinToString(", ")}", if (m.p2p) "station to station" else "").filter { it.isNotEmpty() }.joinToString("  ·  "),
            color = Acc, fontSize = 12.5.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
        SelectionContainer(Modifier.weight(1f).fillMaxWidth()) {
            Text(m.body.replace("\r\n", "\n").trimEnd(), color = Txt, fontSize = 14.sp, lineHeight = 21.sp, modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()))
        }
        if (m.trouble.isNotEmpty()) Text("It can't go like this: ${m.trouble}", color = Red, fontSize = 12.sp)
        if (m.files.isNotEmpty()) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            m.files.forEach { f -> Tag("${f.name} · ${WlText.size(f.size.toLong())}", Acc, Modifier.clickable { show(f) }) }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            fun draft(d: Winlink.Draft) { if (Winlink.draft.value.empty) { Winlink.draft.value = d; write() } else Winlink.say("Finish or throw away the message you're writing first (Write)") }
            if (m.box == WlBox.OUT) {
                Btn("Change", Acc, true) { if (Winlink.edit(m)) write() }
                val to = m.to.firstOrNull { WlText.isCall(it) }
                if (m.p2p && to != null && !Winlink.busy) Btn("Call $to", Grn, true) { Winlink.call(WlStation(to, "", 0, 0, 0L, 2300), true) }
            }
            else {
                Btn("Reply", Acc, true) { val r = WlText.reply(m, Winlink.me); draft(Winlink.Draft(to = r.first, subject = r.second, p2p = m.p2p)) }
                Btn("Forward", Txt, false) { val f = WlText.forward(m); draft(Winlink.Draft(subject = f.first, body = f.second, files = m.files)) }
                if (m.box == WlBox.ARCHIVE) Btn("Put back", Txt, false) { Winlink.restore(m) } else Btn("Archive", Txt, false) { Winlink.archive(m) }
            }
            Spacer(Modifier.weight(1f))
            Btn(if (sure) "Really delete" else "Delete", if (sure) Red else Txt, sure) { if (sure) Winlink.delete(m) else sure = true }
        }
    }
    LaunchedEffect(sure) { if (sure) { delay(4000); sure = false } }
}

/** An attachment: a picture or text shows, anything goes to another app. */
@Composable
private fun FileBox(f: WlFile, close: () -> Unit) {
    val ctx = LocalContext.current
    val bytes = remember(f) { try { Base64.decode(f.data, Base64.DEFAULT) } catch (_: IllegalArgumentException) { ByteArray(0) } }
    val kind = f.name.substringAfterLast('.', "").lowercase()
    val picture = remember(f) { if (kind in setOf("jpg", "jpeg", "png", "gif", "webp", "bmp")) picture(bytes) else null }
    Page(f.name, close, 760, sub = WlText.size(bytes.size.toLong()), buttons = { SmallButton("Open or share") { if (!hand(ctx, f.name, kind, bytes)) Winlink.say("That file can't be handed on") } }) {
        when {
            picture != null -> Image(picture.asImageBitmap(), null, Modifier.fillMaxWidth().heightIn(max = 280.dp), contentScale = ContentScale.Fit)
            kind in setOf("txt", "csv", "log", "md", "xml", "json", "adi", "gpx", "kml") -> SelectionContainer { Text(String(bytes, 0, minOf(bytes.size, 30_000)), color = Txt, fontSize = 12.sp) }
            else -> Note("This kind of file can't be shown here: Open or share gives it to another app.")
        }
    }
}
/** Never bigger than 1600: what somebody sent decides nothing about our memory. */
private fun picture(b: ByteArray): Bitmap? = try {
    ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(b))) { d, i, _ ->
        val big = maxOf(i.size.width, i.size.height)
        if (big > 1600) d.setTargetSize(maxOf(1, i.size.width * 1600 / big), maxOf(1, i.size.height * 1600 / big))
    }
} catch (_: IOException) { null }
private fun hand(ctx: Context, name: String, kind: String, b: ByteArray): Boolean = try {
    val f = File(ctx.cacheDir, "winlink-file").apply { writeBytes(b) }
    val safe = name.filter { it.isLetterOrDigit() || it in " ._-()" }.trimStart('.').takeLast(60).ifBlank { "file" }
    shareFile(ctx, f, android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(kind) ?: "application/octet-stream", safe).also { f.delete() }
} catch (_: IOException) { false }

/** A line to fill in, as it's typed; done: when the keyboard's Done or another field is tapped. */
@Composable
private fun Field(label: String, value: String, modifier: Modifier = Modifier, caps: Boolean = false, hidden: Boolean = false, mail: Boolean = false, hint: String = "", done: () -> Unit = {}, set: (String) -> Unit) {
    val focus = LocalFocusManager.current
    val fr = remember { FocusRequester() }
    val kb = LocalSoftwareKeyboardController.current
    Row(modifier.height(40.dp).clip(RoundedCornerShape(10.dp)).background(Color(0xFF0F1624)).border(1.dp, Line, RoundedCornerShape(10.dp)).clickable { fr.requestFocus(); kb?.show() }.padding(horizontal = 11.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(label, color = Dim, fontSize = 11.sp, maxLines = 1)
        BasicTextField(value, set, singleLine = true, textStyle = TextStyle(color = Txt, fontSize = 14.sp, fontWeight = FontWeight.Medium), cursorBrush = SolidColor(Acc),
            visualTransformation = if (hidden) PasswordVisualTransformation() else VisualTransformation.None,
            keyboardOptions = KeyboardOptions(capitalization = if (caps) KeyboardCapitalization.Characters else if (mail || hidden) KeyboardCapitalization.None else KeyboardCapitalization.Sentences,
                autoCorrectEnabled = !(caps || mail || hidden), keyboardType = if (hidden) KeyboardType.Password else if (mail) KeyboardType.Email else KeyboardType.Text, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { focus.clearFocus(); done() }), modifier = Modifier.weight(1f).focusRequester(fr),
            decorationBox = { field -> Box { if (value.isEmpty() && hint.isNotEmpty()) Text(hint, color = Dim.copy(alpha = 0.5f), fontSize = 13.sp, maxLines = 1); field() } })
    }
}

/** Writing: the whole screen, so there's room above the keyboard. */
@Composable
private fun Writer(side: Modifier, now: Long, close: () -> Unit) {
    val d by Winlink.draft
    var why by remember { mutableStateOf("") }
    var copy by remember { mutableStateOf(d.cc.isNotEmpty()) }
    var sure by remember { mutableStateOf(false) }
    var inBody by remember { mutableStateOf(false) }
    val tight = inBody && WindowInsets.ime.getBottom(LocalDensity.current) > 0       // the keyboard leaves half the screen: all of it for the text
    BackHandler(onBack = close)
    DisposableEffect(Unit) { onDispose { Winlink.saveDraft() } }
    LaunchedEffect(sure) { if (sure) { delay(4000); sure = false } }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { if (it != null) Winlink.attach(it) }
    Box(Modifier.fillMaxSize()) {
        // behind the page, never round it: a finger moves a little, and a move eaten here would cancel every tap
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        Column(side.imePadding().padding(horizontal = 10.dp, vertical = 5.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
                Text(if (tight) d.subject.ifEmpty { "New message" } else "New message", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 260.dp))
                val note by Winlink.note.collectAsState()
                Text(why.ifEmpty { if (now - note.second < 6000) note.first else WlText.size(d.body.length + d.files.sumOf { it.size.toLong() }) }, color = if (why.isEmpty()) Dim else Amb, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (!d.empty) Btn(if (sure) "Really throw away" else "Throw away", if (sure) Red else Txt, sure) { if (sure) { Winlink.draft.value = Winlink.Draft(); close() } else sure = true }
                if (!copy) Btn("Copy to…", Txt, false) { copy = true }
                Btn("Attach", Txt, false) { pick.launch(arrayOf("*/*")) }
                Btn("Into the outbox", Grn, true) { val w = Winlink.send(); if (w == null) close() else why = w }
            }
            fun set(x: Winlink.Draft) { why = ""; Winlink.draft.value = x }
            if (!tight) Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Field("To", d.to, Modifier.weight(1f), mail = true, hint = "callsign or e-mail") { set(d.copy(to = it)) }
                if (copy) Field("Copy", d.cc, Modifier.weight(0.8f), mail = true) { set(d.copy(cc = it)) }
                Field("Subject", d.subject, Modifier.weight(1.3f)) { set(d.copy(subject = it)) }
            }
            Box(Modifier.weight(1f).fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Card).border(1.dp, Line, RoundedCornerShape(10.dp)).padding(11.dp)) {
                BasicTextField(d.body, { set(d.copy(body = it)) }, textStyle = TextStyle(color = Txt, fontSize = 14.sp, lineHeight = 20.sp), cursorBrush = SolidColor(Acc), keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences), modifier = Modifier.fillMaxSize().onFocusChanged { inBody = it.isFocused },
                    decorationBox = { f -> if (d.body.isEmpty()) Text("Your message. Short ones go quickly: a page of text is about a minute on a good link.", color = Dim.copy(alpha = 0.6f), fontSize = 13.sp); f() })
            }
            if (!tight) Row(Modifier.horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Tag(if (d.p2p) "✓ Station to station only" else "Station to station only", if (d.p2p) Acc else Dim, Modifier.clickable { set(d.copy(p2p = !d.p2p)) })
                d.files.forEach { f -> Tag("${f.name} · ${WlText.size(f.size.toLong())}  ✕", Acc, Modifier.clickable { set(d.copy(files = d.files - f)) }) }
                Text(if (d.p2p) "It waits until you link with that station itself; no gateway gets it." else "Winlink mail isn't secret: anybody can read it on the air.", color = Dim, fontSize = 11.sp, maxLines = 1)
            }
        }
    }
}

/** Whom to call: the gateways, or a station like ours. */
@Composable
private fun Stations(version: Int, close: () -> Unit) {
    val o by Winlink.opts.collectAsState()
    var tab by remember { mutableStateOf(0) }
    var band by remember { mutableStateOf("") }
    LaunchedEffect(Winlink.ready) { Winlink.near() }
    val asked = remember(version) { Winlink.asked() }
    Page("Whom to call", close, 760, sub = if (Winlink.fetching) "Getting the list…" else if (tab == 0 && Winlink.listed > 0) "List of ${WlText.day(Winlink.listed, System.currentTimeMillis() / 1000)}" else "",
        buttons = { if (tab == 0) { SmallButton("Update: internet", enabled = !Winlink.fetching) { Winlink.fetch() }; SmallButton("Update: radio", on = asked != null) { Winlink.byRadio() } } }) {
        Seg(listOf("Winlink gateways", "Another station"), tab) { tab = it }
        if (tab == 1) { Peer(close); return@Page }
        when (asked) {
            WlBox.OUT -> Note("The new list is asked for at the next Send / receive (about 10 kB on the air: use a strong gateway).")
            WlBox.SENT -> if (!Winlink.unreadable) Note("The new list was asked for: Send / receive again after a few minutes brings it, and it goes in here by itself.")
            else -> {}
        }
        if (Winlink.unreadable && asked != WlBox.OUT) Note("A list came by radio, but the app couldn't read it: the old one stays.")
        val all = remember(Winlink.stations) { Winlink.stations.filter { it.dial < 30_000_000 && Adif.bandName(it.dial) != "CB" } }
        val bands = remember(all) { all.map { Adif.bandName(it.dial) }.filter { it.isNotEmpty() }.distinct().sortedBy { b -> all.first { Adif.bandName(it.dial) == b }.dial } }
        if (bands.isNotEmpty()) Chips {
            SmallButton("All", on = band.isEmpty()) { band = "" }
            bands.forEach { b -> SmallButton(b, on = band == b) { band = b } }
        }
        if (all.isEmpty()) Note(if (Winlink.fetching) "The list comes from Winlink over the internet; without it, the one that came with the app." else if (Station.grid.value.isEmpty()) "Your grid is missing (Apps → My station): with it the nearest come first." else "No list yet: Update gets it.")
        val shown = remember(all, band) { all.filter { band.isEmpty() || Adif.bandName(it.dial) == band }.sortedBy { if (it.km < 0) Int.MAX_VALUE else it.km }.take(120) }
        shown.forEach { s ->
            val on = o.station?.let { it.call == s.call && it.dial == s.dial } == true
            Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(9.dp)).background(if (on) Acc.copy(alpha = 0.2f) else Color(0x0DFFFFFF)).clickable { Winlink.pick(s); close() }.padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(s.call, color = if (on) Acc else Txt, fontSize = 13.5.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
                Text(s.grid, color = Dim, fontSize = 12.sp, modifier = Modifier.weight(0.7f))
                Text(if (s.km > 0) "${s.km} km ${WlText.way(s.deg)}" else "", color = Dim, fontSize = 12.sp, modifier = Modifier.weight(0.9f))
                Text(Adif.bandName(s.dial), color = Dim, fontSize = 12.sp, modifier = Modifier.weight(0.5f))
                Text("%.4f".format(Locale.US, s.dial / 1e6), color = Txt, fontSize = 13.sp, modifier = Modifier.weight(0.8f))
                Text("${s.width} Hz", color = Dim, fontSize = 12.sp, modifier = Modifier.weight(0.6f))
            }
        }
    }
}

@Composable
private fun ColumnScope.Peer(close: () -> Unit) {
    val freq by Radio.freq.collectAsState()
    var call by remember { mutableStateOf("") }
    var width by remember { mutableStateOf(1) }
    Note("Mail straight to another station with VARA or VerityRF, on a frequency you agreed on: no Winlink, no internet, no password. Only messages marked \"station to station\" go this way.")
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Field("Callsign", call, Modifier.weight(1f), caps = true) { t -> call = t.uppercase().filter { it.isLetterOrDigit() || it == '-' }.take(15) }
        Box(Modifier.weight(1f)) { Seg(listOf("500 Hz", "2300 Hz", "2750 Hz"), width) { width = it } }
        Btn("Call", Grn, true) { if (!WlText.isCall(call)) Winlink.say("That isn't a callsign (Winlink has none with a / in them)") else { close(); Winlink.call(WlStation(call, "", 0, 0, 0L, listOf(500, 2300, 2750)[width]), true) } }
    }
    // Winlink opens on the gateway's frequency: not the one agreed on
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text("Calls and listens on ${mhz(freq)} MHz", color = Amb, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
        AppRadio.found?.takeIf { kotlin.math.abs(it - freq) > 5 && !Winlink.busy }?.let { f -> SmallButton("Back to ${mhz(f)}") { if (Radio.status.value.locked) Winlink.say("The dial is locked") else Winlink.dial(f) } }
    }
    if (!Winlink.busy) OwnFreqRow("wl", Winlink::say, Winlink::dial) {}
    Toggle("Listen for calls", Winlink.listening, Modifier.fillMaxWidth(), sub = "A station that calls you is answered: your radio transmits by itself. Off again when Winlink closes.") { Winlink.listen(it) }
}

@Composable
private fun Settings(log: () -> Unit, close: () -> Unit) {
    val o by Winlink.opts.collectAsState()
    var pass by remember { mutableStateOf(Winlink.password()) }
    var aux by remember { mutableStateOf(o.aux) }
    val keep by rememberUpdatedState {
        if (pass != Winlink.password()) Winlink.setPassword(pass.trim())
        if (aux != o.aux) { val (_, bad) = WlText.addresses(aux); if (bad == null) Winlink.set(o.copy(aux = aux.trim())) else Winlink.say("$bad isn't a callsign or a tactical address") }
    }
    DisposableEffect(Unit) { onDispose { keep() } }
    Page("Winlink settings", close, 640, sub = if (Winlink.pat.isEmpty()) "" else "Pat ${Winlink.pat} · VerityRF") {
        Note("You are ${Winlink.me.ifEmpty { "nobody yet" }}${Station.grid.value.let { if (it.isEmpty()) "" else ", $it" }} (Apps → My station). Your address for e-mail: ${Winlink.me.lowercase().ifEmpty { "yourcall" }}@winlink.org")
        Field("Winlink password", pass, Modifier.fillMaxWidth(), hidden = true, done = { keep() }) { pass = it }
        Note("Of your Winlink account; it's kept locked on this phone. No account yet? Winlink makes one at your first link and sends you its password: keep that message.")
        Field("Also get mail for", aux, Modifier.fillMaxWidth(), mail = true, hint = "tactical addresses, if you have any", done = { keep() }) { aux = it }
        SmallButton("Everything that happened", onClick = log)
        Note("The mail part is Pat by Martin Hebnes Pedersen, LA5NTA. The modem is VerityRF: it talks with stations that use VARA.")
    }
}

/** What the mail part asks. */
@Composable
private fun Question(a: Winlink.Ask) {
    var text by remember(a.id) { mutableStateOf("") }
    var picked by remember(a.id) { mutableStateOf(a.options.filter { it.third }.map { it.first }.toSet()) }
    val no = when (a.kind) { "busy-channel" -> "abort"; else -> "" }
    Page(when (a.kind) {
        "password" -> "The password"
        "busy-channel" -> "The frequency is in use"
        "multi-select" -> "Which messages?"
        "account-activation" -> "Your new Winlink password is coming"
        "pre-account-activation" -> "Do you have a Winlink account?"
        else -> "Winlink"
    }, { Winlink.answer(a, no) }, 560, outside = false) {
        when (a.kind) {
            "password" -> {
                Note(a.text)
                Field("Password", text, Modifier.fillMaxWidth(), hidden = true) { text = it }
                Btn("OK", Grn, true) { Winlink.answer(a, text) }
            }
            "busy-channel" -> {
                Note("Somebody else is heard on it, or noise that looks like it. The call goes out by itself as soon as it's free.")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Btn("Don't call", Red, true) { Winlink.answer(a, "abort") }
                    Btn("Call anyway", Amb, false) { Winlink.answer(a, "continue") }
                    Btn("Ignore BUSY from now on", Txt, false) { Winlink.ignoreBusy(true) }
                }
            }
            "multi-select" -> {
                Note("These are big. What you don't take now stays at Winlink.")
                a.options.forEach { (v, t, _) -> Toggle(t, v in picked, Modifier.fillMaxWidth()) { on -> picked = if (on) picked + v else picked - v } }
                Btn("Get ${picked.size}", Grn, true) { Winlink.answer(a, picked.joinToString(",")) }
            }
            "account-activation" -> {
                Note("Winlink made an account for ${Winlink.me} and sends its password in a message now. Winlink sends it only once: read that message and type the password in Settings.")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Btn("Get it now", Grn, true) { Winlink.answer(a, "accept") }; Btn("Another time", Txt, false) { Winlink.answer(a, "") } }
            }
            "pre-account-activation" -> {
                Note("Winlink couldn't be asked whether ${Winlink.me} has an account. If not, one is made at this first link, and its password comes as a message.")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Btn("Go on", Grn, true) { Winlink.answer(a, "confirmed") }; Btn("Not now", Txt, false) { Winlink.answer(a, "") } }
            }
            else -> { Note(a.text); Btn("OK", Grn, true) { Winlink.answer(a, "") } }
        }
    }
}
