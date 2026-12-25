// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.IOException
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.roundToInt

private val LogC = Color(0xFFD9A86C)
private const val KEYS = 34

/** The log inside another app: without the map (two of them at once don't work). */
@Composable
internal fun LogBox(close: () -> Unit) = LogScreen(map = false, close)

/** Every contact (Ft8Log): searched, edited, written by hand, brought in and out as ADIF, on the map. */
@Composable
internal fun LogScreen(map: Boolean, close: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val v by Ft8Log.version
    val all = remember(v) { Ft8Log.list() }
    var words by remember { mutableStateOf("") }
    var mode by remember { mutableStateOf("") }
    var band by remember { mutableStateOf(0) }
    val list = remember(all, words, mode, band) { Adif.find(all, words, mode, band) }
    var note by remember { mutableStateOf("") }
    var filter by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    var qrz by remember { mutableStateOf(false) }
    var onMap by remember { mutableStateOf(false) }
    var edit by remember { mutableStateOf<Qso?>(null) }
    var new by remember { mutableStateOf(false) }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        if (uri != null) scope.launch {
            note = try {
                withContext(Dispatchers.IO) { (ctx.contentResolver.openOutputStream(uri, "wt") ?: throw IOException("no file")).use { it.write(Ft8Log.text(list.asReversed()).toByteArray()) } }
                "exported ${list.size}"
            } catch (e: Exception) { "not exported: ${e.message}" }      // whatever the place it was sent to throws
        }
    }
    val import = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) scope.launch {
            note = try {
                val l = withContext(Dispatchers.IO) { Adif.read((ctx.contentResolver.openInputStream(uri) ?: throw IOException("no file")).use { it.readBytes() }.toString(Charsets.UTF_8)) }
                if (l.isEmpty()) "no contacts in that file" else { val n = Ft8Log.import(l); "$n new, ${l.size - n} were here already" }
            } catch (e: Exception) { "not brought in: ${e.message}" }
        }
    }
    BackHandler(onBack = close)
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            Row(Modifier.fillMaxWidth().height(48.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
                AppIcon("log")
                Text("Log", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                val stations = remember(list) { list.distinctBy { it.call }.size }
                Text(Ft8Log.error.ifEmpty { note.ifEmpty { "${list.size} QSO${if (list.size == 1) "" else "s"} · $stations station${if (stations == 1) "" else "s"}" } },
                    color = if (Ft8Log.error.isNotEmpty()) Amb else if (note.isNotEmpty()) Grn else Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Search(words) { words = it; note = "" }
                SmallButton(if (mode.isEmpty() && band == 0) "Filter" else listOf(mode, Adif.bandName(band)).filter { it.isNotEmpty() }.joinToString(" "), on = mode.isNotEmpty() || band > 0) { filter = true }
                if (map) SmallButton("Map", on = onMap) { onMap = !onMap }
                val waits = remember(list, Qrz.key) { if (Qrz.key.isEmpty()) 0 else list.count(QrzText::waits) }
                SmallButton(if (Qrz.total > 0) "QRZ ${Qrz.done}/${Qrz.total}" else if (Qrz.key.isNotEmpty() && waits > 0) "QRZ · $waits" else "QRZ", on = Qrz.total > 0) { qrz = true }
                SmallButton("Add") { new = true }
                SmallButton("•••") { more = true }
            }
            if (onMap) LogMap(list, Modifier.weight(1f).fillMaxWidth()) else {
                val w = if (list.any { it.stx > 0 || it.srx.isNotEmpty() }) listOf(138, 100, 96, 58, 64, 50, 64, 72, 72) else listOf(138, 100, 110, 58, 64, 50, 46, 46, 72)      // a contest's numbers
                Row(Modifier.padding(horizontal = 22.dp, vertical = 5.dp)) {
                    listOf("UTC", "CALL", "NAME", "GRID", "MODE", "BAND", "SENT", "GOT", "MHz", "PLACE, COMMENT").forEachIndexed { i, t -> Text(t, color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp, modifier = if (i < w.size) Modifier.width(w[i].dp) else Modifier.weight(1f)) }
                }
                if (list.isEmpty()) Text(if (all.isEmpty()) "No contacts yet. The apps log theirs here; Add is for one by voice or Morse; ••• brings in another program's log." else "None like that.", color = Dim, fontSize = 12.5.sp, modifier = Modifier.padding(horizontal = 22.dp, vertical = 8.dp))
                LazyColumn(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    items(list) { q ->
                        Row(Modifier.fillMaxWidth().height(34.dp).clip(RoundedCornerShape(8.dp)).background(Color(0x0DFFFFFF)).clickable { edit = q }.padding(horizontal = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                            listOf(Adif.typed(q.began).replace(" ", "  "), q.call, q.name, q.grid.take(6), q.mode, Adif.bandName(q.band), q.sent.replace('-', '−') + (if (q.stx > 0) " %03d".format(q.stx) else ""), q.rcvd.replace('-', '−') + (if (q.srx.isNotEmpty()) " ${q.srx}" else ""),
                                if (q.hz > 0) "%.4f".format(Locale.US, q.hz / 1e6) else "", listOf(q.qth, q.comment).filter { it.isNotEmpty() }.joinToString(" · ")).forEachIndexed { i, t ->
                                Text(t, color = if (i == 1) Acc else if (i == 9) Dim else Txt, fontSize = 12.5.sp, fontWeight = if (i == 1) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1, overflow = TextOverflow.Ellipsis,
                                    modifier = (if (i < w.size) Modifier.width(w[i].dp) else Modifier.weight(1f)).padding(end = 4.dp))
                            }
                            if (Qrz.key.isNotEmpty()) Adif.qrz(q).let { m -> Text(if (m == 'Y') "Q ✓" else if (m == 'M') "Q ↻" else "", color = if (m == 'Y') Grn else Amb, fontSize = 11.sp, maxLines = 1, modifier = Modifier.width(28.dp)) }
                        }
                    }
                }
            }
        }
        if (filter) Page("Show", { filter = false }, 640, buttons = { SmallButton("Everything") { mode = ""; band = 0; filter = false } }) {
            Head("MODE")
            Chips { all.map { it.mode }.distinct().sorted().forEach { m -> SmallButton(m, on = m == mode) { mode = if (m == mode) "" else m } } }
            Head("BAND")
            Chips { all.map { it.band }.distinct().filter { it > 0 }.sortedDescending().forEach { b -> SmallButton(Adif.bandName(b), on = b == band) { band = if (b == band) 0 else b } } }
        }
        if (more) Page("Log", { more = false }, 560) {
            Btn(if (list.size == all.size) "Export everything as ADIF" else "Export these ${list.size} as ADIF", LogC, false, Modifier.fillMaxWidth()) {
                if (list.isNotEmpty()) export.launch("droidhpsdr-${DateTimeFormatter.ofPattern("yyyyMMdd", Locale.US).format(java.time.LocalDate.now())}.adi")
                more = false
            }
            Btn("Bring in an ADIF file", LogC, false, Modifier.fillMaxWidth()) { import.launch(arrayOf("*/*")); more = false }
            Note("What's here already (same call, band and time) isn't taken twice. The log stays on this phone, also in Remote; it goes nowhere by itself. QRZ, at the top, sends it to your QRZ.com logbook when you say so.")
        }
        if (qrz) QrzBox(list, list.size < all.size) { qrz = false }
        edit?.let { q -> Entry(q, { edit = null }) }
        if (new) Entry(null, { new = false })
    } }
}

/** The logbook on QRZ.com: its key, and one button that sends what isn't there yet. */
@Composable
private fun QrzBox(list: List<Qso>, some: Boolean, close: () -> Unit) = Page("QRZ.com logbook", close, 640) {
    val key = Qrz.key
    var other by remember { mutableStateOf(false) }
    val wait = remember(list) { list.filter(QrzText::waits) }
    val sending = Qrz.total > 0
    if (key.isEmpty() || other) {
        SpotField("API key, then Done", "", caps = true, clean = { t -> t.filter { it.isLetterOrDigit() || it == '-' || it == ' ' }.take(24) }, leave = { false }) { Qrz.use(it); other = false }
        Note("On qrz.com: your Logbook → Settings, the API access key. It goes with one logbook, and QRZ wants a paid subscription for it. The app doesn't need your password. The key stays on this phone and goes only to QRZ.")
    }
    if (key.isNotEmpty()) {
        if (!other) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Key ····-····-····-${key.takeLast(4)}", color = Txt, fontSize = 13.sp, modifier = Modifier.weight(1f))
            if (!sending) { SmallButton("Check it") { Qrz.check() }; SmallButton("Another") { other = true }; SmallButton("Forget it") { Qrz.use("") } }
        }
        if (sending) Btn("Stop · ${Qrz.done} of ${Qrz.total}", Red, true, Modifier.fillMaxWidth()) { Qrz.stop() }
        else Btn(if (wait.isEmpty()) "Everything ${if (some) "in this list " else ""}is there" else "Send ${wait.size} contact${if (wait.size == 1) "" else "s"} to QRZ${if (some) " (of this list)" else ""}", LogC, wait.isNotEmpty(), Modifier.fillMaxWidth()) { Qrz.send(wait) }
    }
    val there = remember(list) { list.count { Adif.qrz(it) == 'Y' } }
    var sure by remember { mutableStateOf(false) }
    if (key.isNotEmpty() && !sending && there > 0) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(if (sure) "$there wait again; what QRZ still has isn't doubled." else "$there there already. Another logbook, or emptied it?", color = Dim, fontSize = 12.sp, modifier = Modifier.weight(1f))
        if (sure) { SmallButton("No") { sure = false }; SmallButton("Yes, all again", on = true) { Ft8Log.againQrz(list); sure = false } } else SmallButton("Send all again") { sure = true }
    }
    if (Qrz.note.isNotEmpty()) Text(Qrz.note, color = if (Qrz.bad) Amb else Grn, fontSize = 12.5.sp)
    Qrz.refused.take(8).forEach { (q, why) -> Text("${q.call}  ${Adif.typed(q.began)}: $why", color = Amb, fontSize = 11.5.sp, maxLines = 2, overflow = TextOverflow.Ellipsis) }
    if (key.isNotEmpty()) {
        val not = remember(list) { list.count { !QrzText.fits(it) } }
        if (not > 0) Note("$not not on a ham band: not sent.")
        Note("Q ✓ in the list: it's there. One you correct here afterwards is sent again (Q ↻). One you delete here stays there, and with another call, time or band the old one does too: delete that on qrz.com.")
    }
}

@Composable
internal fun Search(value: String, set: (String) -> Unit) {
    val fr = remember { FocusRequester() }
    val focus = LocalFocusManager.current
    Row(Modifier.width(190.dp).height(34.dp).clip(RoundedCornerShape(17.dp)).background(Color(0xFF1B202B)).clickable { fr.requestFocus() }.padding(start = 14.dp, end = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) {
            if (value.isEmpty()) Text("search", color = Dim.copy(alpha = 0.6f), fontSize = 13.sp)
            BasicTextField(value, { set(it.take(40)) }, singleLine = true, textStyle = TextStyle(color = Txt, fontSize = 14.sp), cursorBrush = SolidColor(Acc),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }),
                modifier = Modifier.fillMaxWidth().focusRequester(fr))
        }
        if (value.isNotEmpty()) Text("✕", color = Dim, fontSize = 13.sp, modifier = Modifier.clickable { set(""); focus.clearFocus() }.padding(horizontal = 8.dp, vertical = 6.dp))
    }
}

/** One contact: changed, deleted, or (q == null) written by hand with what the radio is on now, or with what [begin] has. */
@Composable
internal fun Entry(q: Qso?, close: () -> Unit, begin: Qso? = null, saved: (String) -> Unit = {}) {
    val now = remember { System.currentTimeMillis() / 1000 }
    val on = Radio.status.collectAsState().value.shown
    val was = remember { q ?: begin ?: Qso("", "", "59", "59", now, now, if (Radio.running) Radio.freq.value else 0, 0,
        when (on) { Modes.CWL, Modes.CWU -> "CW"; Modes.AM, Modes.SAM -> "AM"; Modes.FM -> "FM"; Modes.RADE1, Modes.RADE2 -> "FREEDV"; else -> "SSB" }, Spots.call.value.trim().uppercase(), Station.grid.value).let { if (it.mode == "CW") it.copy(sent = "599", rcvd = "599") else it } }
    var call by remember { mutableStateOf(was.call) }
    var at by remember { mutableStateOf(Adif.typed(was.began)) }
    var mhz by remember { mutableStateOf(if (was.hz > 0) "%.4f".format(Locale.US, was.hz / 1e6) else "") }
    var mode by remember { mutableStateOf(was.mode) }
    var sent by remember { mutableStateOf(was.sent) }
    var got by remember { mutableStateOf(was.rcvd) }
    var name by remember { mutableStateOf(was.name) }
    var qth by remember { mutableStateOf(was.qth) }
    var grid by remember { mutableStateOf(was.grid) }
    var comment by remember { mutableStateOf(was.comment) }
    var pota by remember { mutableStateOf(was.myPota) }
    var sota by remember { mutableStateOf(was.mySota) }
    var sure by remember { mutableStateOf(false) }
    val plain = { t: String -> t.filter { it in ' '..'~' }.take(60) }
    val t = Adif.typed(at)
    val same = was.hz > 0 && mhz == "%.4f".format(Locale.US, was.hz / 1e6)      // the box shows 100 Hz steps: not touched, it stays to the hertz
    val hz = if (same) was.hz else mhz.toDoubleOrNull()?.let { Math.round(it * 1e6) } ?: 0
    val bad = when { call.length < 3 -> "a callsign"; t == null -> "a time like 2026-12-23 18:05"; mhz.isNotEmpty() && Adif.band(hz) == 0 && !(same && q != null) -> "a frequency in a ham band or CB, MHz"; mode.isBlank() -> "a mode"; else -> "" }
    fun save() {
        if (t == null || bad.isNotEmpty()) return
        // the minute isn't changed: the seconds stay, and with them what makes it that contact
        val began = if (at == Adif.typed(was.began)) was.began else t
        Ft8Log.set(q, was.copy(call = call, began = began, ended = if (q == null) began else maxOf(began, was.ended + began - was.began), hz = hz, band = if (hz > 0 && !(same && q != null)) Adif.band(hz) else was.band, mode = mode, sub = if (mode == was.mode) was.sub else "",
            sent = sent.trim(), rcvd = got.trim(), name = name.trim(), qth = qth.trim(), grid = grid, comment = comment.trim(), myPota = pota.trim(), mySota = sota.trim())) { e -> saved(e.ifEmpty { "$call is in the log" }) }
        close()
    }
    // something typed: a tap beside the box doesn't throw it away (code review)
    val asWas = listOf(call, mode, sent, got, name, qth, grid, comment, pota, sota) == listOf(was.call, was.mode, was.sent, was.rcvd, was.name, was.qth, was.grid, was.comment, was.myPota, was.mySota) && at == Adif.typed(was.began) && (same || (was.hz <= 0 && mhz.isEmpty()))
    // as the call is typed (Randal, 2026-12-24); in the title's line, which the keyboard leaves in view
    val had = if (q != null) "" else remember(call, Ft8Log.version.intValue) { Adif.before(Ft8Log.list(), call, now) }
    Page(if (q == null) "A contact" else "Contact", close, 760, had, LogC, outside = asWas, buttons = {
        if (q != null) {
            if (sure) { SmallButton("Keep") { sure = false }; SmallButton("Really delete") { Ft8Log.remove(q); close() } } else SmallButton("Delete") { sure = true }
        }
        if (bad.isEmpty()) SmallButton("Save", on = true) { save() } else Text("needs $bad", color = Amb, fontSize = 11.5.sp)
    }) {
        @Composable fun Two(a: @Composable () -> Unit, b: @Composable () -> Unit) = Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Box(Modifier.weight(1f)) { a() }; Box(Modifier.weight(1f)) { b() } }
        Two({ SpotField("Call", call, caps = true, clean = { x -> x.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' || it == '/' }.take(15) }, live = true) { call = it } },
            { SpotField("UTC", at, clean = { it.take(16) }, live = true) { at = it } })
        Two({ SpotField("MHz", mhz, number = true, clean = { x -> x.filter { it.isDigit() || it == '.' }.take(10) }, live = true) { mhz = it } },
            { SpotField("Mode", mode, caps = true, clean = { x -> x.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' }.take(12) }, live = true) { mode = it } })
        Two({ SpotField("Report given", sent, clean = { it.take(6) }, live = true) { sent = it } }, { SpotField("Report got", got, clean = { it.take(6) }, live = true) { got = it } })
        Two({ SpotField("Name", name, clean = plain, live = true) { name = it } }, { SpotField("Place", qth, clean = plain, live = true) { qth = it } })
        Two({ SpotField("Grid", grid, caps = true, clean = { x -> x.uppercase().filter { it.isLetterOrDigit() }.take(8) }, live = true) { grid = it } }, { SpotField("Comment", comment, clean = plain, live = true) { comment = it } })
        Two({ SpotField("Your park (POTA)", pota, caps = true, clean = { it.uppercase().take(14) }, live = true) { pota = it } }, { SpotField("Your summit (SOTA)", sota, caps = true, clean = { it.uppercase().take(14) }, live = true) { sota = it } })
        if (was.stx > 0 || was.srx.isNotEmpty() || was.sub.isNotEmpty()) Note(listOf(was.sub, if (was.stx > 0) "number sent %03d".format(was.stx) else "", if (was.srx.isNotEmpty()) "received ${was.srx}" else "").filter { it.isNotEmpty() }.joinToString(" · "))
    }
}

private val logMap = WorldMapState()

/** The stations of the list where they are, with a line to each of the newest. */
@Composable
private fun LogMap(list: List<Qso>, modifier: Modifier) {
    val ctx = LocalContext.current
    LaunchedEffect(Unit) { MapData.load(ctx) }
    val load = MapData.state
    val me = Spots.call.collectAsState().value.trim().uppercase()
    val grid = Station.grid.collectAsState().value
    val by = remember(list) { list.groupBy { it.call }.entries.take(1500).associate { it.key to it.value } }          // the newest first
    val far = remember(load, me, grid, by) {
        val home = MapData.place(me, grid)
        by.entries.mapNotNull { (c, l) -> MapData.place(c, l.first().grid)?.let { p -> Triple(c, p, home?.let { MapData.distance(it, p).first } ?: 0.0) } }
    }
    val scene = remember(far) {
        val home = MapData.place(me, grid)
        val top = far.maxByOrNull { it.third }?.first
        MapScene(home, me.ifEmpty { "you" }, MapData.continent(me, grid), far.map { (c, p, _) -> MapMark(c, p, LogC, 1f, if (c == top) 1 else 0, if (far.size <= 40 || c == top) Txt else null, 0.7f) },
            if (home == null) emptyList() else far.take(60).map { MapData.link(home, it.second, LogC.copy(alpha = 0.55f), 1.2f) })
    }
    var switches by remember { mutableStateOf(false) }
    Box(modifier.clipToBounds()) {
        WorldMap(logMap, scene, bottom = KEYS) { m ->
            val l = by[m.id] ?: emptyList()
            "${m.id}  ${l.firstOrNull()?.name ?: ""}  ${l.size} QSO${if (l.size == 1) "" else "s"}: ${l.map { "${it.mode} ${Adif.bandName(it.band)}".trim() }.distinct().take(4).joinToString(", ")}  ${m.place.where}" +
                (scene.home?.let { h -> MapData.distance(h, m.place).let { "  ${Wspr.far(it.first)}  az ${it.second.roundToInt() % 360}" } } ?: "")
        }
        if (load == MapData.Load.FAILED) Text("The map couldn't be loaded.", color = Amb, fontSize = 13.sp, modifier = Modifier.align(Alignment.Center))
        Column(Modifier.align(Alignment.TopEnd).padding(top = 6.dp, end = 8.dp), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Status("${far.size} stations" + if (by.size > far.size) ", ${by.size - far.size} without a place" else "")
            far.maxByOrNull { it.third }?.takeIf { it.third > 0 }?.let { Status("farthest: ${it.first} ${Wspr.far(it.third)}") }
            if (scene.home == null && load == MapData.Load.READY) Status("Your callsign or grid is missing: Apps → My station", Amb)
        }
        Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(KEYS.dp).background(Color(0xB3060A14)).padding(start = 10.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(13.dp)) {
            Key(LogC, "in the log")
            Key(YouC, "you")
            Spacer(Modifier.weight(1f))
            MapButtons(logMap, switches) { switches = !switches }
        }
        if (switches) MapSwitches({ switches = false }, "") {}
    }
}
