// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs

private val DAY = DateTimeFormatter.ofPattern("MMM d  HH:mm", Locale.US)
private fun day(ms: Long) = if (ms <= 0) "–" else DAY.format(Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC))

/** The box JS8's and WSPR's pages are in: a title, buttons at its right, Close. */
@Composable
internal fun Page(title: String, close: () -> Unit, width: Int = 700, sub: String = "", buttons: @Composable RowScope.() -> Unit = {}, content: @Composable ColumnScope.() -> Unit) {
    BackHandler(onBack = close)
    HideKeyboard()
    Box(Modifier.fillMaxSize().background(Color(0x99000000)).clickable(onClick = close).imePadding(), contentAlignment = Alignment.Center) {
        Column(Modifier.padding(6.dp).widthIn(max = width.dp).fillMaxWidth().glass(16).background(Color(0xF50A0E1A)).clickable(enabled = false) {}.padding(14.dp), verticalArrangement = Arrangement.spacedBy(9.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(title, color = Txt, fontSize = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1)
                Text(sub, color = Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                buttons()
                SmallButton("Close", onClick = close)
            }
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp), content = content)
        }
    }
}

@Composable
private fun Line(t: String, sub: String = "", c: Color = Txt, on: Boolean = false, tap: () -> Unit) {
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(9.dp)).background(if (on) Acc.copy(alpha = 0.2f) else Color(0x0DFFFFFF)).clickable(onClick = tap).padding(horizontal = 12.dp, vertical = 8.dp)) {
        Text(t, color = c, fontSize = 13.sp, fontWeight = FontWeight.Medium)
        if (sub.isNotEmpty()) Text(sub, color = Dim, fontSize = 11.sp, lineHeight = 14.sp)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Chips(content: @Composable () -> Unit) = FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) { content() }

@Composable
internal fun Note(t: String) = Text(t, color = Dim, fontSize = 11.sp, lineHeight = 15.sp)

@Composable
internal fun Js8Boxes(box: Js8Box, version: Int, now: Long, open: (Js8Box) -> Unit) {
    val close = { open(Js8Box.NONE) }
    val chat by Js8.chat.collectAsState()
    when (box) {
        Js8Box.NONE -> {}
        Js8Box.FREQ -> FreqBox(close)
        Js8Box.TX -> TxBox(close)
        Js8Box.AUTO -> AutoBox(version, now, close)
        Js8Box.INBOX -> InboxBox(version, close)
        Js8Box.APRS -> AprsBox(close)
        Js8Box.MORE -> Page("JS8", close, 560) {
            Chips {
                SmallButton("Settings") { open(Js8Box.SETTINGS) }
                SmallButton("Saved messages") { open(Js8Box.SAVED) }
                SmallButton("Log") { open(Js8Box.LOG) }
                SmallButton("Ask everyone") { Js8.pick("@ALLCALL"); open(Js8Box.ASK) }
                SmallButton("Clear the list") { Js8.cmd("clear"); close() }
            }
            Note("Clear empties the messages and stations on the screen; the inbox, the history and the log stay.")
        }
        Js8Box.ASK -> AskBox(chat, close)
        Js8Box.SAVED -> SavedBox(chat, close)
        Js8Box.STATION -> StationBox(chat, version, close)
        Js8Box.SETTINGS -> SettingsBox(version, close)
        Js8Box.SORT -> Page("Stations", close, 460) {
            val by by Js8.sort.collectAsState()
            Head("FIRST IN THE LIST")
            Chips { Js8.Sort.entries.forEach { s -> SmallButton(s.label, on = by == s) { Js8.setSort(s); close() } } }
            Toggle("All time", Js8.ever, Modifier.fillMaxWidth(), sub = "stations from the history, on this band") { Js8.showEver(it) }
        }
        Js8Box.LOG -> LogBox(close)
    }
    Js8.logData?.let { LogEntry(it) }                      // "Log it" in the strip, "Log" in a chat
}

private fun chatless(c: String) = c.isEmpty() || c.startsWith("@")

@Composable
private fun FreqBox(close: () -> Unit) {
    val f by Radio.freq.collectAsState()
    val o by Js8.opts.collectAsState()
    Page("Frequencies", close, 640) {
        @Composable fun row(l: List<Js8.Freq>) = Chips {
            l.forEach { q ->
                val on = abs(f - q.hz) < 500
                Column(Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF)).border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp))
                    .clickable { Js8.tune(q.hz); close() }.padding(horizontal = 18.dp, vertical = 7.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(q.name, color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                    Text("%.3f".format(Locale.US, q.hz / 1e6), color = Dim, fontSize = 10.5.sp)
                }
            }
        }
        Head("JS8CALL"); row(Js8.FREQS)
        Head("GHOSTNET"); row(Js8.GHOSTNET + listOf(o.custom).filter { it > 0 }.map { Js8.Freq("yours", it) })
        SpotField("Your own, kHz", if (o.custom > 0) "%.1f".format(Locale.US, o.custom / 1e3) else "", number = true, clean = { t -> t.filter { it.isDigit() || it == '.' }.take(9) }) { t ->
            if (t.isEmpty()) Js8.set(o.copy(custom = 0)) else Aprs.hz(t)?.let { Js8.set(Js8.opts.value.copy(custom = it)); Js8.tune(it) }
        }
    }
}

@Composable
private fun TxBox(close: () -> Unit) {
    val o by Js8.opts.collectAsState()
    val tx by Tx.v.collectAsState()
    Page("Speed and your signal", close, 640) {
        Head("SPEED · slower gets through weaker")
        Chips {
            Js8Text.SPEEDS.withIndex().sortedByDescending { it.value.period }.forEach { (i, s) ->
                if (i != 4 || o.ultra || o.speed == 4) SmallButton("${s.name} · ${s.period} s", on = o.speed == i) { Js8.set(o.copy(speed = i)) }
            }
        }
        Head("YOUR FREQUENCY IN THE WATERFALL")
        Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
            fun by(d: Int) = Js8.set(o.copy(hz = o.hz + d))
            SmallButton("−50") { by(-50) }; SmallButton("−10") { by(-10) }
            Text("${o.hz} Hz", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.padding(horizontal = 6.dp))
            SmallButton("+10") { by(10) }; SmallButton("+50") { by(50) }
        }
        Toggle("Hold", o.hold, Modifier.fillMaxWidth(), sub = "off: picking a station moves you to its frequency") { Js8.set(o.copy(hold = it)) }
        Setting("Drive", tx[Tx.DRIVE], 0f..100f, 1.0, { Tx.driveLabel(it, false) }) { Tx.set(Tx.DRIVE, it) }
    }
}

@Composable
private fun AutoBox(version: Int, now: Long, close: () -> Unit) {
    val b = Js8.book
    val o by Js8.opts.collectAsState()
    val js8 = now + b.clock
    val wide = Modifier.fillMaxWidth()
    Page("What JS8 sends by itself", close, 620, sub = "all off again when you leave JS8") {
        Toggle("AUTO", b.on("auto"), wide, sub = "answers questions to you: SNR?, GRID?, INFO?, messages held for others") { Js8.auto(it) }
        if (b.on("idle")) Note("AUTO waits: nobody has touched the phone for an hour. It goes on when you do.")
        Toggle("Auto heartbeat", b.on("hb"), wide, sub = "every ${o.hbMin} min" + if (b.on("hb") && b.num("hbnext") > 0) ", next in ${Js8Text.mmss(b.num("hbnext") - js8)}" else "") { Js8.autoHb(it) }
        if (b.num("paused") > js8) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("paused while you talk, ${Js8Text.mmss(b.num("paused") - js8)} more", color = Amb, fontSize = 11.5.sp); SmallButton("Go on now") { Js8.cmd("resume") }
        }
        Chips { listOf(5, 10, 15, 20, 30).forEach { m -> SmallButton("$m min", on = o.hbMin == m) { Js8.set(o.copy(hbMin = m)) } } }
        Toggle("Answer heartbeats", b.on("hback"), wide, sub = "tells them how you hear them; needs AUTO and Auto heartbeat on too") { Js8.hbAck(it) }
        Toggle("Auto CQ", b.on("cq"), wide, sub = "${o.cqMin} min after the last one, until somebody answers") { Js8.autoCq(it) }
        Chips { listOf(1, 2, 3, 5, 10, 15, 30).forEach { m -> SmallButton("$m min", on = o.cqMin == m) { Js8.set(o.copy(cqMin = m)) } } }
        Note("High SWR switches all of these off.")
    }
}

/** Questions and messages for the station (or everyone): at once, or started on the line you type on. */
@Composable
private fun AskBox(chat: String, close: () -> Unit) {
    val all = chatless(chat)
    Page(if (all) "Ask everyone" else "Ask $chat", close, 640) {
        fun type(t: String) { Js8.write(t); close() }
        if (!all) {
            Head("SENT AT ONCE")
            Chips {
                listOf(0 to "SNR?", 1 to "Send their SNR", 2 to "GRID?", 3 to "Send my grid", 4 to "INFO?", 5 to "STATUS?", 6 to "HEARING?", 7 to "AGN?", 8 to "RR", 9 to "73").forEach { (q, t) ->
                    SmallButton(t) { Js8.query(q, chat); close() }
                }
                SmallButton("HW CPY?") { Js8.go("$chat HW CPY?"); close() }
                SmallButton("Any messages for me?") { Js8.go("$chat QUERY MSGS"); close() }
            }
            Head("YOU TYPE THE REST")
            Line("A message for their inbox", "they can read it later") { type("$chat MSG ") }
            Line("A message for somebody else, left with them", "type their call, a space, the message") { type("$chat MSG TO:") }
            Line("Relay through them", "passed on at once: type the call it's for, a space, the message") { type("$chat>") }
            Line("Fetch message number …", "one that $chat holds for you") { type("$chat QUERY MSG ") }
            Line("Can they hear …?", "type a call") { type("$chat QUERY CALL ") }
        }
        Head("EVERYONE")
        Chips {
            SmallButton("Who has messages for me?") { Js8.go("@ALLCALL QUERY MSGS"); close() }
            SmallButton("Who can hear …?") { type("@ALLCALL QUERY CALL ") }
        }
    }
}

@Composable
private fun SavedBox(chat: String, close: () -> Unit) {
    val l by Js8.saved.collectAsState()
    var edit by remember { mutableStateOf(false) }
    Page("Saved messages", close, 620, buttons = { SmallButton(if (edit) "Done" else "Edit", on = edit) { edit = !edit } }) {
        if (edit) {
            l.forEachIndexed { i, t -> SpotField("${i + 1}", t, caps = true, clean = Js8Text::clean) { n -> Js8.setSaved(l.toMutableList().also { it[i] = n }) } }
            if (l.size < 10) SpotField("new", "", caps = true, clean = Js8Text::clean) { n -> if (n.isNotBlank()) Js8.setSaved(l + n) }
            Note("These are filled in: <CALL> <SNR> <TDELTA> of the station you talk to; <MYCALL> <MYGRID4> <MYGRID12> <MYINFO> <MYSTATUS> <MYCQ> <MYHB> <MYREPLY> <MYVERSION> <MYIDLE>. An empty line goes away.")
        } else {
            if (l.isEmpty()) Note("None yet: Edit adds them.")
            l.forEach { t -> Line(t) { Js8.macro(t); close() } }
            Note("A tap puts it on the line you type on; nothing is sent yet.")
        }
    }
}

@Composable
private fun InboxBox(version: Int, close: () -> Unit) {
    var held by remember { mutableStateOf(false) }
    var id by remember { mutableStateOf<Int?>(null) }
    var leave by remember { mutableStateOf(false) }
    val b = Js8.book
    val list = (if (held) b.held else b.mail).values.toList().asReversed()
    val m = id?.let { (if (held) b.held else b.mail)[it] }
    Page(if (m == null) "Inbox" else "From ${m.from}", { if (m != null) id = null else close() }, buttons = {
        if (m == null) {
            SmallButton("To me", on = !held) { held = false }
            SmallButton("Held for others${if (b.held.isEmpty()) "" else " ${b.held.size}"}", on = held) { held = true }
        }
    }) {
        if (m != null) {
            Text(m.text, color = Txt, fontSize = 16.sp, lineHeight = 22.sp)
            Note("${day(m.ms)} UTC · ${if (held) "for ${m.to}" else "from ${m.from}"}${if (m.path.isNotEmpty() && m.path != m.from) " · by way of ${m.path}" else ""}" +
                if (held) (if (m.group) " · ${m.got} got it" else if (m.read) " · delivered" else " · waiting for them") else "")
            if (held) SmallButton("Delete") { Js8.cmd("unhold", m.id); id = null } else {
                val path = m.path.ifEmpty { m.from }
                val sig = Js8Text.signature(m.text)
                fun write(to: String, t: String) { Js8.pick(if ('>' in to) to.substringBefore('>') else to); Js8.write(t); Js8.setView(Js8.View.CHAT); close() }
                Chips {
                    SmallButton("Reply to $path") { write(path, "$path MSG ") }
                    if (sig != null) {
                        val (who, next) = sig
                        if (who != path) { SmallButton("Reply to $who") { write(who, "$who MSG ") }; SmallButton("Leave a reply for $who with $path") { write(path, "$path MSG TO:$who ") } }
                        if (next > 0) SmallButton("Fetch the next one, number $next") { Js8.go("$path QUERY MSG $next"); close() }
                    }
                    Aprs.sender(m.text)?.let { s ->
                        val sms = Aprs.smsFrom(m.text, s)
                        SmallButton(if (sms != null) "Text back to ${sms.drop(1)}" else "APRS message to $s") { Js8.pick(""); Js8.write(Aprs.head(s) + if (sms != null) "$sms " else ""); Js8.setView(Js8.View.CHAT); close() }
                    }
                    SmallButton("Delete") { Js8.cmd("delete", m.id); id = null }
                }
            }
        } else {
            if (list.isEmpty()) Note(if (held) "Messages others left here (MSG TO:), and yours below, are given out when they ask or call." else "Messages sent to your inbox (MSG) stay here until you delete them.")
            list.forEach { x -> Line("${if (held) "for ${x.to}" else x.from}  ·  ${x.text}", day(x.ms) + if (held) (if (x.read) " · delivered" else "") else if (!x.read) " · new" else "", if (!held && !x.read) Js8C else Txt) {
                id = x.id; if (!held && !x.read) Js8.cmd("read", x.id) } }
            if (held) {
                if (leave) HoldEntry { leave = false } else SmallButton("Keep a message here for somebody") { leave = true }
            }
        }
    }
}

@Composable
private fun HoldEntry(done: () -> Unit) {
    var to by remember { mutableStateOf("") }
    var t by remember { mutableStateOf("") }
    SpotField("For (a call, or a @group)", to, caps = true, clean = { x -> x.uppercase().filter { it.isLetterOrDigit() || it in "/@" }.take(12) }, live = true) { to = it }
    SpotField("Message", t, caps = true, clean = Js8Text::clean, live = true) { t = it }
    SmallButton("Keep it", enabled = to.isNotEmpty() && t.isNotEmpty()) { Js8.cmd("hold", to, t); done() }
}

/** The phone's own place, asked once each time: null + why, if there's none. */
private fun locate(ctx: Context, got: (Location?, String) -> Unit) {
    val lm = ctx.getSystemService(LocationManager::class.java)
    val by = listOf(LocationManager.GPS_PROVIDER, LocationManager.FUSED_PROVIDER, LocationManager.NETWORK_PROVIDER).firstOrNull { runCatching { lm.isProviderEnabled(it) }.getOrDefault(false) }
    if (by == null) { got(null, "Location is switched off on this phone"); return }
    try {
        lm.getLastKnownLocation(by)?.takeIf { System.currentTimeMillis() - it.time < 60_000 }?.let { got(it, ""); return }
        lm.getCurrentLocation(by, null, ctx.mainExecutor) { l: Location? -> got(l, if (l == null) "No GPS position now: try outside" else "") }
    } catch (_: SecurityException) { got(null, "Allow the precise location for DroidHPSDR in the phone's settings") }
}

@Composable
private fun AprsBox(close: () -> Unit) {
    var page by remember { mutableStateOf("") }
    val ctx = LocalContext.current
    fun type(t: String, hint: String) { Js8.pick(""); Js8.write(t); if (Js8.view.value == Js8.View.MAP) Js8.setView(Js8.View.CHAT); Js8.say(hint); close() }
    when (page) {
        "POTA", "SOTA" -> { SpotForm(page == "SOTA", { page = "" }, close); return }
        "GRID", "GPS" -> { Beacon(page == "GPS", { page = "" }, close); return }
        "MORE" -> {
            val g = Js8.grid()
            Page("APRS services", { page = "" }, sub = "the answers come to the Inbox") {
                Aprs.SERVICES.forEach { s -> Line(s.name, s.hint) { if ("%s" in s.text && g.length < 4) Js8.say("Your grid is missing: Apps → My station").also { close() } else type(Aprs.head(s.to) + s.text.replace("%s", g), s.hint) } }
            }
            return
        }
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { ok -> if (ok[Manifest.permission.ACCESS_FINE_LOCATION] == true) page = "GPS" else { Js8.say("Allow the precise location for DroidHPSDR in the phone's settings"); close() } }
    Page("APRS", close, sub = "a JS8Call station with an internet gateway has to hear you") {
        Head("WHERE YOU ARE")
        Chips {
            SmallButton("My grid") { page = "GRID" }
            SmallButton("My GPS position") { if (ctx.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED) page = "GPS" else ask.launch(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)) }
            SmallButton("POTA spot") { page = "POTA" }
            SmallButton("SOTA spot") { page = "SOTA" }
        }
        Head("MESSAGES · 67 characters")
        Line("Text message (SMS)", "10-digit number, a space, the message") { type(Aprs.head("SMS") + "@", "SMS: 10-digit number, a space, the message") }
        Line("Email", "address, a space, the message") { type(Aprs.head("EMAIL-2"), "Email: address, a space, the message") }
        Head("WINLINK · in three steps; spot your grid first")
        Chips {
            SmallButton("1 · To and subject") { type(Aprs.head("WLNK-1") + "SP ", "Winlink: address (or call), a space, the subject") }
            SmallButton("2 · A line of text") { type(Aprs.head("WLNK-1"), "Winlink: one line of the message; again for more") }
            SmallButton("3 · Send it") { Js8.go(Aprs.head("WLNK-1") + "/EX"); close() }
        }
        Line("More services", "weather, repeaters, a callsign, the next ISS pass …") { page = "MORE" }
    }
}

@Composable
private fun Beacon(gps: Boolean, back: () -> Unit, close: () -> Unit) {
    val ctx = LocalContext.current
    var msg by remember { mutableStateOf("") }
    var at by remember { mutableStateOf<Triple<String, Double, Double>?>(null) }
    var why by remember { mutableStateOf(if (gps) "Waiting for the GPS…" else "") }
    LaunchedEffect(gps) {
        if (gps) locate(ctx) { l, w -> if (l != null) at = Triple(Aprs.grid(l.latitude, l.longitude, 10), l.latitude, l.longitude); why = w }
        else Js8.grid().let { g -> Aprs.place(g)?.let { (a, o) -> at = Triple(g, a, o) } ?: run { why = "Your grid is missing: Apps → My station" } }
    }
    Page(if (gps) "My GPS position on APRS" else "My grid on APRS", back, 560) {
        val p = at
        if (p == null) Text(why, color = Amb, fontSize = 13.sp) else {
            Text(p.first, color = Txt, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
            SpotField("Message, if you like", msg, caps = true, clean = { Js8Text.clean(it).take(60) }, live = true) { msg = it }
            val t = Aprs.beacon(p.first, p.second, p.third, msg)
            Note("Goes out as: $t")
            Btn("Send", Js8C, true) { Js8.go(t); close() }
        }
    }
}

@Composable
private fun SpotForm(sota: Boolean, back: () -> Unit, close: () -> Unit) {
    val o by Js8.opts.collectAsState()
    val dial by Radio.freq.collectAsState()
    val modes = if (sota) Aprs.SOTA_MODES else Aprs.POTA_MODES
    val mode = o.spotMode.takeIf { it in modes } ?: "DATA"
    val typed = o.spotTyped && o.spotHz > 0
    val hz = if (typed) o.spotHz else dial
    val note = o.spotNote.ifEmpty { if (typed) "" else "JS8" }
    val ref = if (sota) o.sota else o.pota
    Page(if (sota) "SOTA spot" else "POTA spot", back, 620, sub = if (sota) "needs your call registered for APRS2SOTA" else "needs a pota.app account") {
        SpotField(if (sota) "Summit" else "Park", ref, caps = true, clean = { t -> t.uppercase().filter { it.isLetterOrDigit() || it in "/-" }.take(14) }) { Js8.set(if (sota) Js8.opts.value.copy(sota = it) else Js8.opts.value.copy(pota = it)) }
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            SmallButton("JS8 dial ${Aprs.mhz(dial)}", on = !typed) { Js8.set(o.copy(spotTyped = false)) }
            if (o.spotHz > 0) SmallButton("${Aprs.mhz(o.spotHz)} MHz", on = typed) { Js8.set(o.copy(spotTyped = true)) }
        }
        SpotField("Another frequency, kHz", "", number = true, clean = { t -> t.filter { it.isDigit() || it == '.' }.take(9) }) { t -> Aprs.hz(t)?.let { Js8.set(Js8.opts.value.copy(spotHz = it, spotTyped = true)) } }
        Chips { modes.forEach { m -> SmallButton(m, on = m == mode) { Js8.set(o.copy(spotMode = m)) } } }
        SpotField("Comment", o.spotNote, caps = true, clean = { Js8Text.clean(it).take(40) }) { Js8.set(Js8.opts.value.copy(spotNote = it)) }
        val t = if (sota) Aprs.sota(ref.ifEmpty { "?" }, hz, mode, Js8.me(), note) else Aprs.pota(ref.ifEmpty { "?" }, hz, mode, note)
        Note("Goes out as: ${t.substringAfter(':')}. The gateway's answer goes to APRS, not here.")
        Btn("Send spot", Js8C, ref.isNotEmpty()) { if (ref.isNotEmpty()) { Js8.go(t); close() } }
    }
}

/** What the history has of a station: when it was heard, its INFO and STATUS, the talks with it. */
@Composable
private fun StationBox(call: String, version: Int, close: () -> Unit) {
    val p = Js8.book.past?.takeIf { it.call == call }
    val whole = remember(p, version) { p?.whole == true }      // p is filled in as it comes: the page has to see that change
    var talk by remember { mutableStateOf<Js8Past.Talk?>(null) }
    val t = talk
    Page(if (t == null) call else "$call · ${day(t.start)}", { if (t != null) talk = null else close() }, sub = if (t == null) Js8Stations.where(call) else "${t.band} · UTC") {
        if (p == null || !whole) { Note("Looking it up…"); return@Page }
        if (t != null) {
            t.text.forEach { r -> Text("${day(r.ms).takeLast(5)}  ${if (r.tx) "you: " else ""}${r.text}", color = if (r.tx) SentC else Txt, fontSize = 13.sp, lineHeight = 17.sp) }
            return@Page
        }
        Note(if (p.last <= 0) "Not in the history on this band." else "On this band: first contact ${day(p.first)}, last ${day(p.last)}${if (p.snr != 0 || p.heardMe > 0) " at ${Js8Text.db(p.snr)} dB" else ""}" +
            if (p.heardMe > 0) "; last heard you ${day(p.heardMe)}${p.reported?.let { " at ${Js8Text.db(it)} dB" } ?: ""}." else ".")
        if (p.info.isNotEmpty()) Text("INFO  ${p.info}", color = Txt, fontSize = 13.sp)
        if (p.status.isNotEmpty()) Text("STATUS  ${p.status}", color = Txt, fontSize = 13.sp)
        Head("TALKS")
        if (p.talks.isEmpty()) Note("None yet; heartbeats don't count.")
        p.talks.forEach { x -> Line("${day(x.start)} · ${x.band}", "${x.lines} message${if (x.lines == 1) "" else "s"}${if (x.logged) " · logged" else ""}") { talk = x } }
    }
}

@Composable
private fun LogEntry(d: Js8LogData) {
    val o by Js8.opts.collectAsState()
    var grid by remember(d) { mutableStateOf(d.grid) }
    var sent by remember(d) { mutableStateOf(d.sent.ifEmpty { d.heard }) }
    var got by remember(d) { mutableStateOf(d.rcvd) }
    var name by remember(d) { mutableStateOf("") }
    var note by remember(d) { mutableStateOf("") }
    val hz = Radio.freq.collectAsState().value + o.hz
    val done = { Js8.logData = null; if (Js8.logAsk == d.call) Js8.logAsk = null }
    val report = { t: String -> t.filter { it.isDigit() || it in "+-" }.take(3) }
    Page("Log ${d.call}", done, 640, sub = "${day(d.start)} UTC · ${Adif.band(hz)} m") {
        if (!d.twoWay) Text("You haven't both been heard in this QSO yet.", color = Amb, fontSize = 11.5.sp)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Box(Modifier.weight(1f)) { SpotField("Report sent", sent, clean = report, live = true) { sent = it } }
            Box(Modifier.weight(1f)) { SpotField("Got", got, clean = report, live = true) { got = it } }
            Box(Modifier.weight(1f)) { SpotField("Grid", grid, caps = true, clean = Station::gridClean, live = true) { grid = it } }
        }
        SpotField("Name", name, clean = { it.take(40) }, live = true) { name = it }
        SpotField("Comment", note, clean = { it.take(80) }, live = true) { note = it }
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            listOf("Not activating", "I'm at ${o.pota.ifEmpty { "a park" }}", "I'm at ${o.sota.ifEmpty { "a summit" }}").forEachIndexed { i, t -> SmallButton(t, on = o.at == i) { Js8.set(o.copy(at = i)) } }
        }
        if (o.at == 1) SpotField("Park", o.pota, caps = true, clean = { t -> t.uppercase().take(14) }) { Js8.set(Js8.opts.value.copy(pota = it)) }
        if (o.at == 2) SpotField("Summit", o.sota, caps = true, clean = { t -> t.uppercase().take(14) }) { Js8.set(Js8.opts.value.copy(sota = it)) }
        SpotField("Operator, if not ${Js8.me()}", o.op, caps = true, clean = { t -> t.uppercase().filter { it.isLetterOrDigit() || it == '/' }.take(12) }) { Js8.set(Js8.opts.value.copy(op = it)) }
        Btn("Save in the log", Js8C, true) {
            // what's still being typed in a field goes in as the box closes: a moment later
            android.os.Handler(android.os.Looper.getMainLooper()).post {
                val x = Js8.opts.value
                if (Ft8Log.add(Qso(d.call, grid, sent, got, d.start / 1000, Js8.now() / 1000, hz, Adif.band(hz), "JS8", Js8.me(), Station.grid.value, name, note,
                        if (x.at == 1) x.pota else "", if (x.at == 2) x.sota else "", x.op))) { Js8.say("Logged: ${d.call}"); Js8.cmd("logged", d.call, hz) } else Js8.say("${d.call} is in the log already")
                done()
            }
        }
    }
}

@Composable
private fun SettingsBox(version: Int, close: () -> Unit) {
    val o by Js8.opts.collectAsState()
    val b = Js8.book
    val wide = Modifier.fillMaxWidth()
    var sure by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { Js8.cmd("historycount") }
    fun set(f: (Js8.Opts) -> Js8.Opts) = Js8.set(f(Js8.opts.value))
    Page("JS8 settings", close, 700, sub = "your callsign and grid: Apps → My station") {
        Head("WHAT AUTO ANSWERS WITH")
        SpotField("INFO", o.info, caps = true, clean = Js8Text::clean) { t -> set { it.copy(info = t) } }
        SpotField("STATUS", o.status, caps = true, clean = Js8Text::clean) { t -> set { it.copy(status = t) } }
        SpotField("Your groups (@…)", o.groups, caps = true, clean = { t -> t.uppercase().filter { it.isLetterOrDigit() || it in "@ /" }.take(120) }) { t ->
            set { x -> x.copy(groups = t.split(' ').map { "@" + it.trimStart('@') }.filter { it.length > 1 && it != "@ALLCALL" }.distinct().joinToString(" ")) } }
        Toggle("Relay", o.relay, wide, sub = "pass messages on, and hold them for others") { v -> set { it.copy(relay = v) } }
        Head("DECODING")
        Toggle("All speeds at once", o.allSpeeds, wide, sub = "off: only the speed you send in") { v -> set { it.copy(allSpeeds = v) } }
        Toggle("Ultra", o.ultra, wide, sub = "an experimental fifth speed, 4 s") { v -> set { it.copy(ultra = v, speed = if (!v && it.speed == 4) 0 else it.speed) } }
        Toggle("Decode marks", o.marks, wide, sub = "what the decoder tried, on the waterfall; red: decoded") { v -> set { it.copy(marks = v) } }
        Head("TIME · now %+.2f s".format(b.drift / 1000.0))
        Toggle("Follow the stations heard", o.timeAuto, wide, sub = "JS8's own clock only") { v -> set { it.copy(timeAuto = v) } }
        Chips {
            SmallButton(if (b.on("search")) "Stop searching" else "Search: the clock is far off", on = b.on("search")) { Js8.cmd("search", if (b.on("search")) 0 else 1) }
            SmallButton("Back to the ${if (engine === Native) "phone" else "server"}'s clock") { Js8.cmd("nodrift") }
        }
        Head("ALERTS")
        listOf(Js8.BEEP to "Beep", Js8.TO_ME to "A message to me", Js8.INBOX to "A message in the inbox", Js8.CQS to "Someone calls CQ", Js8.NEW to "A new station, not in the log").chunked(2).forEach { r ->
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { r.forEach { (bit, t) -> Toggle(t, o.alerts and bit != 0, Modifier.weight(1f)) { v -> set { it.copy(alerts = if (v) it.alerts or bit else it.alerts and bit.inv()) }; if (v && bit == Js8.BEEP) Js8.beep(1, true) } } }
        }
        SpotField("Words and calls to look for", o.words, caps = true, clean = { it.uppercase().take(120) }) { t -> set { it.copy(words = t) } }
        Toggle("Ask to log a QSO when it ends", o.askLog, wide) { v -> set { it.copy(askLog = v) } }
        Head("STATIONS STAY IN THE LIST")
        Chips { Js8.KEEP.forEach { (m, t) -> SmallButton(t, on = o.keep == m) { set { it.copy(keep = m) } } } }
        Head("MESSAGES STAY")
        Chips { Js8.MSG_KEEP.forEach { (m, t) -> SmallButton(t, on = o.msgKeep == m) { set { it.copy(msgKeep = m) } } } }
        Toggle("Miles", o.miles, wide, sub = "off: km") { v -> set { it.copy(miles = v) } }
        Head("HISTORY · ${Js8.historyCount?.let { "$it stations" } ?: "…"}")
        SmallButton(if (sure) "Really? It can't be brought back" else "Clear the history", on = sure) { if (sure) { Js8.cmd("historyclear"); sure = false } else sure = true }
    }
}
