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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import java.time.Instant
import java.time.ZoneOffset
import kotlin.math.abs

/** What's open over the JS8 screen. */
internal enum class Js8Box { NONE, FREQ, TX, AUTO, INBOX, APRS, MORE, ASK, SAVED, STATION, SETTINGS, LOG, SORT }

/** The waterfall's own part, clear, under the top bar. */
private val STRIP = 56.dp

private val Panel = Color(0xFF080D17)
private val Mine = Color(0xFF0E3B31)
private val Theirs = Color(0xFF1B202B)

/** The JS8 screen, full size over the radio screen (picture A6; the views and the bottom row as FT8's). */
@Composable
internal fun Js8Screen(close: () -> Unit) {
    DisposableEffect(Unit) {
        Js8.open()
        onDispose { Js8.close() }
    }
    var box by remember { mutableStateOf(Js8Box.NONE) }
    BackHandler { if (Js8.chat.value.isNotEmpty() && Js8.view.value != Js8.View.MAP) Js8.pick("") else close() }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            Js8.poll()
            now = System.currentTimeMillis()
            delay(200)
        }
    }
    val version by Js8.version
    val o by Js8.opts.collectAsState()
    val view by Js8.view.collectAsState()
    val chat by Js8.chat.collectAsState()
    val freq by Radio.freq.collectAsState()
    val running = Radio.status.collectAsState().value.phase == Phase.RUNNING
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0 && box == Js8Box.NONE && Js8.logData == null
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize().pointerInput(Unit) { awaitPointerEventScope { while (true) { awaitPointerEvent(PointerEventPass.Initial); Js8.touch() } } }) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) {
            awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
        })
        // the waterfall runs on behind the lists and buttons (Randal, 2026-12-24, picture J1b: 30 % see-through)
        val see = view == Js8.View.CHAT && !typing
        if (see) Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)).padding(top = 44.dp)) {
            Waterfall(o, version, Modifier.fillMaxSize())
            Box(Modifier.fillMaxSize().padding(top = STRIP).background(Color(0xFF060A12).copy(alpha = 0.7f)))
        }
        ProvideTextStyle(if (see) TextStyle(shadow = Shadow(Color.Black, Offset(0f, 2f), 5f)) else TextStyle.Default) {
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)).then(if (typing) Modifier.imePadding() else Modifier)) {
            // the keyboard takes half the screen: only the chat stays above it
            if (!typing) TopBar(freq, now, running, version, close) { box = it }
            when (view) {
                Js8.View.CHAT -> if (see) Spacer(Modifier.fillMaxWidth().height(STRIP))
                Js8.View.MAP -> Js8Map(Modifier.weight(1f).fillMaxWidth(), true)
                Js8.View.SPLIT -> if (!typing) Js8Map(Modifier.fillMaxWidth().height(124.dp), false)
            }
            if (view != Js8.View.MAP) Row(Modifier.weight(1f).fillMaxWidth()) {
                if (!typing) {
                    Chats(Modifier.width(372.dp).fillMaxHeight().background(if (see) Color.Transparent else Color(0xFF070B14)), version, now, chat) { box = Js8Box.SORT }
                    Box(Modifier.width(1.dp).fillMaxHeight().background(if (see) Color(0x29FFFFFF) else Color(0x12FFFFFF)))
                }
                Column(Modifier.weight(1f).fillMaxHeight().background(if (see) Color.Transparent else Panel)) {
                    if (chat.isEmpty()) Activity(Modifier.weight(1f), version, o, now, typing) else Talk(Modifier.weight(1f), version, chat, now) { box = it }
                    Offers(version, chat)
                    Strip(version, chat, o, now, see)
                    Compose(chat, see) { box = it }
                }
            } else Strip(version, chat, o, now)
            if (!typing) BottomRow(view, version, see) { box = it }
        }
        }
        Js8Boxes(box, version, now) { box = it }
        AppAsk()
    } }
}

@Composable
private fun TopBar(freq: Long, now: Long, running: Boolean, version: Int, close: () -> Unit, open: (Js8Box) -> Unit) {
    val b = Js8.book
    val o by Js8.opts.collectAsState()
    val js8 = now + b.clock
    val sp = Js8Text.SPEEDS[o.speed]
    Row(
        Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
        Box(Modifier.size(28.dp).clip(RoundedCornerShape(8.dp)).background(Brush.linearGradient(listOf(Js8C, Color(0xFF0A7A5E)))),
            contentAlignment = Alignment.Center) { Text("JS8", color = Color.White, fontSize = 9.sp, fontWeight = FontWeight.Bold) }
        val name = Js8.freqName(freq)
        Tag("${if (name.isEmpty()) "" else "$name · "}${"%.3f".format(freq / 1e6)}", Acc, Modifier.clickable { open(Js8Box.FREQ) })
        val mode = Radio.status.collectAsState().value.mode
        if (mode != Modes.DIGU) Tag(Modes.name(mode), Amb)
        Tag("${sp.name} · ${o.hz} Hz", if (o.hold) Amb else Txt, Modifier.clickable { open(Js8Box.TX) })
        // what sends by itself, always in sight
        if (b.on("auto")) Tag("AUTO${if (b.on("idle")) " · idle" else ""}", if (b.on("idle")) Amb else Grn, Modifier.clickable { open(Js8Box.AUTO) })
        if (b.on("hb")) Tag(if (b.num("paused") > js8) "heartbeat paused" else "heartbeat ${if (b.num("hbnext") > 0) Js8Text.mmss(b.num("hbnext") - js8) else ""}",
            if (b.num("paused") > js8) Amb else Grn, Modifier.clickable { open(Js8Box.AUTO) })
        if (b.on("cq")) Tag("CQ ${if (b.num("cqnext") > 0) Js8Text.mmss(b.num("cqnext") - js8) else ""}", Grn, Modifier.clickable { open(Js8Box.AUTO) })
        Spacer(Modifier.weight(1f))
        val setup = b.switches["setup"] ?: "-1"
        when {
            !running -> Text("the radio isn't running", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            b.on("muted") -> Text("AF all the way down: nothing to decode", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            !setup.startsWith("-1") -> Text("decoder's one-time setup $setup", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            b.on("search") -> Text("searching for the time", color = Amb, fontSize = 11.5.sp, maxLines = 1)
            abs(b.drift) >= 100 -> Text("time %+.1f s".format(b.drift / 1000.0), color = Dim, fontSize = 11.sp, maxLines = 1)
        }
        val into = Math.floorMod(js8, sp.period * 1000L) / (sp.period * 1000f)
        Box(Modifier.width(64.dp).height(7.dp).clip(RoundedCornerShape(4.dp)).background(Color(0x1AFFFFFF))) {
            Box(Modifier.fillMaxHeight().fillMaxWidth(into).background(Js8C))
        }
        val utc = Instant.ofEpochMilli(js8).atZone(ZoneOffset.UTC)
        Text("%02d:%02d:%02d".format(utc.hour, utc.minute, utc.second), color = Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium)
    }
}

/** How strong the sync is: weak, medium, strong; decoded (OpenX6100's colours: JS8Call's red is the TX box here). */
private val MARKS = listOf(Color(0xFF008CA0), Color(0xFF00E6FF), Color.White, Color(0xFFFFD600))

/** The shared waterfall: a tap moves your signal there; a long press picks the station heard there. */
@Composable
private fun Waterfall(o: Js8.Opts, version: Int, modifier: Modifier) {
    val b = Js8.book
    val sp = Js8Text.SPEEDS[o.speed]
    val marks = remember(version, o.marks) {
        if (!o.marks) emptyList() else b.marks.map { WaterfallMark((it[0] - b.drift) / 1000.0, it[1].toInt(), Js8Text.SPEEDS[Js8Text.speedOf(it[2].toInt())].width,
            MARKS[it[3].toInt().coerceIn(0, 3)]) }
    }
    AudioWaterfall(AudioWaterfallState.long, modifier, txHz = o.hz, width = sp.width, slot = sp.period.toDouble(), shift = b.drift / 1000.0, marks = marks, strip = STRIP,
        onHold = { hz -> b.stations.values.filter { hz - it.hz in -10..Js8Text.SPEEDS[Js8Text.speedOf(it.submode)].width + 10 }.maxByOrNull { it.ms }?.let { Js8.pick(it.call, it.hz) } ?: Js8.say("No station was heard at $hz Hz") },
        onTap = { Js8.set(o.copy(hz = it - sp.width / 2)) })
}

/** The left side: everything, your groups, the stations. */
@Composable
private fun Chats(modifier: Modifier, version: Int, now: Long, chat: String, sort: () -> Unit) {
    val by by Js8.sort.collectAsState()
    val o by Js8.opts.collectAsState()
    val logged by Ft8Log.version
    val load = MapData.state
    val ctx = androidx.compose.ui.platform.LocalContext.current
    LaunchedEffect(Unit) { MapData.load(ctx) }              // the distances need it too
    val list = remember(version, by, Js8.ever, load, o.miles, Js8.me(), Js8.grid()) { Js8Stations.sorted(by) }
    val groups = remember(o.groups) { groupsOf(o) }
    Column(modifier) {
        // everything, and your groups: always in sight
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 3.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (g in listOf("") + groups) Text(g.ifEmpty { "Everything" } + (if (g.isEmpty()) "" else Js8.book.rows.values.lastOrNull { it.to == g }?.let { " · " + Js8Text.ago(now + Js8.book.clock - it.ms) } ?: ""), color = if (g == chat) Color(0xFF7BEFC4) else Dim, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1,
                modifier = Modifier.clip(RoundedCornerShape(9.dp)).background(if (g == chat) Color(0xFF0E3B31) else Color(0x0EFFFFFF)).clickable { Js8.pick(g) }.padding(horizontal = 12.dp, vertical = 7.dp))
        }
        Text("${if (Js8.ever) "all time · " else ""}${by.label} ▾", color = Acc, fontSize = 12.sp, maxLines = 1, modifier = Modifier.clickable(onClick = sort).padding(horizontal = 12.dp, vertical = 8.dp))
        }
        Row(Modifier.fillMaxWidth().height(20.dp).padding(horizontal = 14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(list.count { it.s.now }.let { if (it == 1) "1 STATION" else "$it STATIONS" }, color = Dim, fontSize = 9.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
            @Composable fun H(t: String, w: Dp) = Text(t, color = Dim, fontSize = 9.5.sp, maxLines = 1, softWrap = false, textAlign = TextAlign.End, modifier = Modifier.width(w))
            H("SIGNAL", SIG); H("DISTANCE", DIST); H("HEARS YOU", HEARS); H("AGO", AGO)
        }
        LazyColumn(Modifier.fillMaxSize(), state = atTop(list.firstOrNull()?.s?.call ?: "")) {
            items(list, key = { "s${it.s.call}" }) { e ->
                val s = e.s
                val worked = remember(s.call, logged) { Ft8Log.isWorked(s.call) }
                StationRow(s, worked, e.km?.let { (if (e.approx) "≈" else "") + Js8.far(it) } ?: "", Js8Text.ago(now + Js8.book.clock - s.ms), Js8.unread(s.call), chat == s.call)
            }
        }
    }
}

private val SIG = 38.dp
private val DIST = 74.dp
private val HEARS = 56.dp
private val AGO = 42.dp

/** Green, yellow, orange: how well one is heard. */
private fun strong(db: Int) = if (db >= -8) Color(0xFF6DF0A0) else if (db >= -15) Color(0xFFFFE07A) else Color(0xFFFFA26B)

/** One station, a line of the table (picture J1): signal and distance big enough to read. */
@Composable
private fun StationRow(s: Js8Station, worked: Boolean, far: String, ago: String, unread: Int, on: Boolean) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 5.dp).height(32.dp).clip(RoundedCornerShape(8.dp)).background(if (on) Color(0xD90E3B31) else Color.Transparent)
        .clickable { Js8.pick(s.call) }.padding(horizontal = 9.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
            Text(s.call, color = if (s.now) Txt else Dim, fontSize = if (s.call.length > 7) 12.5.sp else 14.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
            if (worked) Text("✓", color = Grn, fontSize = 12.sp)
            if (unread > 0) Text("$unread", color = Color(0xFF04150E), fontSize = 10.sp, fontWeight = FontWeight.Bold, modifier = Modifier.clip(RoundedCornerShape(7.dp)).background(Js8C).padding(horizontal = 6.dp))
        }
        Text(if (s.now || s.heardMe || s.snr != 0) Js8Text.db(s.snr) else "", color = if (s.now) strong(s.snr) else Dim, fontSize = 14.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, textAlign = TextAlign.End, modifier = Modifier.width(SIG))
        Text(far, color = if (s.now) Txt else Dim, fontSize = 13.5.sp, maxLines = 1, softWrap = false, textAlign = TextAlign.End, modifier = Modifier.width(DIST))
        if (s.heardMe) Text(s.reported?.let { Js8Text.db(it) } ?: "yes", color = HearsC, fontSize = 14.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, textAlign = TextAlign.End, modifier = Modifier.width(HEARS))
        else Text(if (s.via.isNotEmpty()) "via ${s.via}" else if (s.gate) "APRS" else "", color = Dim, fontSize = 10.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.End, modifier = Modifier.width(HEARS))
        Text(ago, color = Dim, fontSize = 11.5.sp, maxLines = 1, softWrap = false, textAlign = TextAlign.End, modifier = Modifier.width(AGO))
    }
}

private fun utc(ms: Long) = Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC).let { "%02d:%02d".format(it.hour, it.minute) }

private fun groupsOf(o: Js8.Opts) = (listOf("@ALLCALL") + o.groups.split(' ', ',').filter { it.length > 1 && it.startsWith("@") }).distinct()

/** Everything heard, a line each, the newest at the bottom; a tap opens that station's chat. */
@Composable
private fun Activity(modifier: Modifier, version: Int, o: Js8.Opts, now: Long, typing: Boolean) {
    val minute = now / 60_000
    val show by Js8.show.collectAsState()
    val kept = remember(version, o.msgKeep, minute) { Js8.book.rows.values.filter { o.msgKeep == 0 || now + Js8.book.clock - it.ms < o.msgKeep * 60_000L }.reversed() }
    val groups = remember(o.groups) { groupsOf(o) }
    val rows = remember(kept, version, show, groups) { kept.filter { r -> Js8Text.shows(r, show, r.id in Js8.book.hearsMe, groups) } }
    Column(modifier) {
    if (!typing) Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 3.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        for (s in Js8Text.Show.entries) Text(s.label, color = if (s == show) Color(0xFF7BEFC4) else Dim, fontSize = 12.sp, fontWeight = FontWeight.SemiBold,
            modifier = Modifier.clip(RoundedCornerShape(9.dp)).background(if (s == show) Color(0xFF0E3B31) else Color(0x0EFFFFFF)).clickable { Js8.setShow(s) }.padding(horizontal = 12.dp, vertical = 7.dp))
    }
    val list = Modifier.weight(1f)
    if (rows.isEmpty()) Box(list.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Text(if (kept.isEmpty()) "Messages show here as they come in, all speeds at once.\nTap one to open that station's chat." else "None of the ${kept.size} messages is in \"${show.label}\"" + if (typing) "." else ": tap All to see them.", color = Dim, fontSize = 12.sp, lineHeight = 17.sp)
    } else LazyColumn(list.fillMaxWidth().padding(horizontal = 5.dp), state = atTop(rows.first().id), reverseLayout = true) {
        items(rows, key = { it.id }) { r ->
            val (c, bg) = when {
                r.info -> Dim to Color.Transparent
                r.tx -> SentC to Color(0x24FFB341)
                r.toMe -> Color(0xFFFF9B9B) to Color(0x38FF4D4D)
                r.cq -> Color(0xFF6DF0A0) to Color(0x1C3EE07A)
                r.hb || r.low -> Dim to Color.Transparent
                else -> Txt to Color.Transparent
            }
            Row(Modifier.fillMaxWidth().padding(vertical = 0.5.dp).clip(RoundedCornerShape(7.dp)).background(if (bg == Color.Transparent) bg else Color(0x73050911)).background(bg).clickable(enabled = !r.info && (if (r.tx) r.to else r.from).isNotEmpty()) { Js8.pick(if (r.tx) r.to else r.from, if (r.tx) 0 else r.hz) }
                .padding(horizontal = 8.dp, vertical = 3.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(utc(r.ms), color = Dim, fontSize = 12.sp, modifier = Modifier.width(35.dp))
                if (!r.info) {
                    Text(if (r.tx) "TX" else Js8Text.db(r.snr), color = if (r.tx) SentC else strong(r.snr), fontSize = 12.sp, modifier = Modifier.width(26.dp))
                    Text("${r.hz}", color = Dim, fontSize = 12.sp, modifier = Modifier.width(33.dp))
                    Text(Js8Text.SPEEDS[Js8Text.speedOf(r.submode)].name.take(1), color = Dim, fontSize = 12.sp, modifier = Modifier.width(10.dp))
                }
                Text(r.text + tail(r), color = c, fontSize = 14.sp, fontWeight = if (r.info) FontWeight.Normal else FontWeight.Medium, lineHeight = 17.sp, modifier = Modifier.weight(1f))
            }
        }
    }
    }
}

private fun tail(r: Js8Row) = when {
    r.tx && r.state == 1 -> "  · sending ${r.frame}/${r.frames}"
    r.tx && r.state == 2 -> "  · stopped"
    r.partial -> " …"
    r.bad -> "  · checksum doesn't match"
    r.low -> "  ?"
    else -> ""
}

/** One station's chat, or a group's: bubbles, the newest at the bottom. */
@Composable
private fun Talk(modifier: Modifier, version: Int, chat: String, now: Long, open: (Js8Box) -> Unit) {
    val rows = remember(version, chat) { Js8.book.rows.values.filter { Js8Text.inChat(it, chat) }.reversed() }
    val me = Js8.me()
    Column(modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth().height(30.dp).background(Color(0x0AFFFFFF)).padding(start = 14.dp, end = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(chat, color = Txt, fontSize = 13.5.sp, fontWeight = FontWeight.SemiBold)
            Text(Js8Stations.where(chat), color = Dim, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            if (!chat.startsWith("@")) {
                Text("History", color = Acc, fontSize = 11.5.sp, modifier = Modifier.clickable { Js8.cmd("history", chat); open(Js8Box.STATION) }.padding(horizontal = 8.dp, vertical = 6.dp))
                Text("Log", color = Acc, fontSize = 11.5.sp, modifier = Modifier.clickable { Js8.cmd("logdata", chat) }.padding(horizontal = 8.dp, vertical = 6.dp))
            }
        }
        if (rows.isEmpty()) Text(if (chat.startsWith("@")) "Nothing to $chat heard yet." else "Nothing from $chat in this list yet.", color = Dim, fontSize = 12.sp, modifier = Modifier.padding(16.dp))
        LazyColumn(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 10.dp), state = atTop(rows.firstOrNull()?.id ?: 0), reverseLayout = true) {
            items(rows, key = { it.id }) { r ->
                val other = !r.tx && !r.toMe && !chat.startsWith("@")          // what they say to somebody else
                Box(Modifier.fillMaxWidth().padding(vertical = 3.dp), contentAlignment = if (r.tx) Alignment.CenterEnd else Alignment.CenterStart) {
                    Column(Modifier.widthIn(max = 460.dp).clip(RoundedCornerShape(13.dp, 13.dp, if (r.tx) 2.dp else 13.dp, if (r.tx) 13.dp else 2.dp)).background(if (r.tx) Mine else Theirs.copy(alpha = if (other) 0.55f else 1f))
                        .clickable(enabled = chat.startsWith("@") && !r.tx && r.from.isNotEmpty()) { Js8.pick(r.from, r.hz) }.padding(horizontal = 12.dp, vertical = 6.dp)) {
                        if (chat.startsWith("@") && !r.tx) Text(r.from, color = Js8C, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                        Text(Js8Text.bubble(r, chat, me) + if (r.partial) " ▌" else "", color = if (other || r.hb || r.low) Dim else Txt, fontSize = 14.sp, lineHeight = 18.sp)
                        val under = if (r.tx) when (r.state) { 1 -> "sending ${r.frame}/${r.frames}"; 2 -> "stopped"; else -> if (r.auto) "sent by AUTO" else "sent" }
                            else "${Js8Text.db(r.snr)} dB" + if (r.partial) " · arriving now…" else if (r.bad) " · checksum doesn't match" else if (r.low) " · not sure" else ""
                        Text("${utc(r.ms)} · $under", color = if (r.bad) Amb else Dim, fontSize = 10.sp, modifier = if (r.tx) Modifier.align(Alignment.End) else Modifier)
                    }
                }
            }
        }
    }
}

/** What AUTO would have answered: yours to send, or not. */
@Composable
private fun Offers(version: Int, chat: String) {
    val l = remember(version, chat) { Js8.book.offers.values.sortedByDescending { it.call == chat }.take(4) }
    if (l.isEmpty()) return
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 3.dp), horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        l.forEach { o ->
            Row(Modifier.height(32.dp).clip(RoundedCornerShape(10.dp)).background(Amb.copy(alpha = 0.16f)).border(1.dp, Amb.copy(alpha = 0.5f), RoundedCornerShape(10.dp)), verticalAlignment = Alignment.CenterVertically) {
                Text("Answer  ${o.text}", color = Txt, fontSize = 12.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = 330.dp).clickable { Js8.offer(o) }.padding(start = 12.dp, top = 8.dp, bottom = 8.dp, end = 4.dp))
                Text("edit", color = Acc, fontSize = 11.sp, modifier = Modifier.clickable { Js8.pick(o.call); Js8.write(o.text); Js8.cmd("nooffer", o.id) }.padding(8.dp))
                Text("✕", color = Dim, fontSize = 12.sp, modifier = Modifier.clickable { Js8.cmd("nooffer", o.id) }.padding(start = 6.dp, end = 11.dp, top = 8.dp, bottom = 8.dp))
            }
        }
    }
}

/** One line of what's going on: sending, a notice, what's typed as it goes out, or what to do. */
@Composable
private fun Strip(version: Int, chat: String, o: Js8.Opts, now: Long, see: Boolean = false) {
    val s = remember(version) { Js8.book.sending }
    val note by Js8.note.collectAsState()
    val log = Js8.logAsk
    val typed = Js8.draft(chat).text.isNotBlank()
    val p = Js8.preview
    Row(Modifier.fillMaxWidth().height(28.dp).background(if (s.state == 2) Color(0xFF4A1016) else if (s.state == 1) Color(0xFF241016) else if (see) Color.Transparent else Color(0xFF0B101C)).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        when {
            s.state != 0 -> {
                Text((if (s.state == 2) "▲ " else "") + s.text, color = Color.White, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (s.state == 2) {
                    val tx = Tx.v.collectAsState().value
                    val left = (s.frames - s.frame) * Js8Text.SPEEDS[s.speed.coerceIn(0, 4)].period
                    Text("${s.frame}/${s.frames}${if (left > 0) " · $left s more" else ""} · %.1f W · SWR %.1f".format(tx[Tx.FWD], tx[Tx.SWR]), color = if (tx[Tx.HIGH_SWR] != 0.0) Red else Txt, fontSize = 11.5.sp, maxLines = 1)
                } else Text("goes out in ${((s.next - now - Js8.book.clock) / 1000).coerceAtLeast(0)} s", color = Dim, fontSize = 11.5.sp, maxLines = 1)
                Mini("Stop", Red) { Js8.stop() }
            }
            log != null -> {
                Text("QSO with $log finished: log it?", color = Grn, fontSize = 12.sp, maxLines = 1, modifier = Modifier.weight(1f))
                Mini("Log it", Js8C) { Js8.cmd("logdata", log) }
                Mini("✕", Dim) { Js8.logAsk = null }
            }
            now - note.second < 7000 && note.first.isNotEmpty() -> Text(note.first, color = Amb, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            typed && p.text.isNotEmpty() -> {
                Text(p.text, color = if (p.ok) Dim else Amb, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (p.ok) Text("${p.frames} frame${if (p.frames == 1) "" else "s"} · %.0f s on the air".format(p.seconds), color = Txt, fontSize = 11.5.sp, maxLines = 1)
            }
            else -> {
                val st = Js8.book.stations[chat]
                val theirs = st?.let { Js8Text.speedOf(it.submode) }
                if (theirs != null && theirs != o.speed) {
                    // they may only listen to their own speed
                    Text("$chat was heard in ${Js8Text.SPEEDS[theirs].name}, you send in ${Js8Text.SPEEDS[o.speed].name}", color = Amb, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
                    if (theirs != 4 || o.ultra) Mini("Use ${Js8Text.SPEEDS[theirs].name}", Amb) { Js8.set(o.copy(speed = theirs)) }
                } else Text(when {
                    chat.isEmpty() -> "tap a station to talk to it, or CQ; what you type here goes to everybody"
                    chat.startsWith("@") -> "goes to everybody${if (chat == "@ALLCALL") "" else " in $chat"}"
                    else -> "type to $chat, or use the buttons"
                }, color = Dim, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
            }
        }
    }
}

/** The line you type on; its buttons are the usual questions. */
@Composable
private fun Compose(chat: String, see: Boolean, open: (Js8Box) -> Unit) {
    val d = Js8.draft(chat)
    val focus = remember { FocusRequester() }
    val away = LocalFocusManager.current
    val send = { away.clearFocus(); Js8.send() }          // it takes a while: the whole screen again
    LaunchedEffect(d.text, chat) {
        Js8.cmd("typing", if (d.text.isBlank()) 0 else 1)                 // AUTO's answers wait
        delay(250)
        Js8.ask(d.text)
        if (d.text.isNotBlank()) { delay(60_000); Js8.cmd("typing", 0) }  // left there: it's no longer typing
    }
    DisposableEffect(Unit) { onDispose { Js8.cmd("typing", 0) } }          // the map instead: AUTO goes on
    Row(Modifier.fillMaxWidth().height(48.dp).background(if (see) Color.Transparent else Color(0xFF0A0F1B)).padding(horizontal = 8.dp, vertical = 5.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        if (chat.isNotEmpty() && !chat.startsWith("@")) {
            SmallButton("SNR?") { Js8.query(0, chat) }
            SmallButton("My SNR") { Js8.query(1, chat) }
            SmallButton("More") { open(Js8Box.ASK) }
        }
        SmallButton("Saved") { open(Js8Box.SAVED) }
        Box(Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(19.dp)).background(Color(0xFF1B202B)).clickable { focus.requestFocus() }.padding(horizontal = 16.dp), contentAlignment = Alignment.CenterStart) {
            if (d.text.isEmpty()) Text(if (chat.isEmpty()) "message to everybody" else "message to $chat", color = Dim.copy(alpha = 0.6f), fontSize = 13.sp)
            BasicTextField(
                value = d, onValueChange = { v -> Js8.drafts[chat] = v.copy(text = Js8Text.clean(v.text)) }, singleLine = true,
                textStyle = TextStyle(color = Txt, fontSize = 15.sp, fontWeight = FontWeight.Medium), cursorBrush = SolidColor(Js8C),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Send),
                keyboardActions = KeyboardActions(onSend = { send() }), modifier = Modifier.fillMaxWidth().focusRequester(focus),
            )
        }
        Btn("Send", Js8C, d.text.isNotBlank(), Modifier.width(76.dp)) { send() }
    }
}

@Composable
private fun BottomRow(view: Js8.View, version: Int, see: Boolean, open: (Js8Box) -> Unit) {
    val b = Js8.book
    Row(
        Modifier.fillMaxWidth().height(48.dp).background(if (see) Color.Transparent else Color(0xF7080C16)).padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        Btn("CQ", Acc, false, Modifier.width(54.dp)) { Js8.cq() }
        Btn("HB", Acc, false, Modifier.width(54.dp)) { Js8.heartbeat() }
        val by = b.on("auto") || b.on("hb") || b.on("cq")
        Btn(if (by) "Auto ✓" else "Auto", Grn, by, Modifier.width(74.dp)) { open(Js8Box.AUTO) }
        Btn("Stop", Red, b.sending.state != 0, Modifier.width(62.dp)) { Js8.stop() }
        val mail = b.mail.values.count { !it.read }
        SmallButton(if (mail > 0) "Inbox $mail" else "Inbox", on = mail > 0) { open(Js8Box.INBOX) }
        SmallButton("APRS") { open(Js8Box.APRS) }
        SmallButton("•••") { open(Js8Box.MORE) }
        Spacer(Modifier.weight(1f))
        Row(Modifier.clip(RoundedCornerShape(10.dp)).background(Color(0x0FFFFFFF)).padding(2.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            Js8.View.entries.forEach { v ->
                val on = v == view
                Text(v.label, color = if (on) Acc else Dim, fontSize = 12.sp, fontWeight = FontWeight.Medium,
                    modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(if (on) Acc.copy(alpha = 0.2f) else Color.Transparent)
                        .clickable { Js8.setView(v) }.padding(horizontal = 14.dp, vertical = 8.dp))
            }
        }
        SmallButton("Band") { open(Js8Box.FREQ) }
    }
}
