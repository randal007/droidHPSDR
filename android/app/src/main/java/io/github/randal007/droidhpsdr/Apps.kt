package io.github.randal007.droidhpsdr

import android.annotation.SuppressLint
import android.content.Context
import android.content.SharedPreferences
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Fill
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.flow.MutableStateFlow

/*
 * The Apps box (APPS-PLAN.md; Randal picked A1 + A2 on 2026-12-06 and AP4 on 2026-12-19): the OpenX6100 project's
 * apps, built in and redrawn for the phone, in three groups, the ones not built yet with a SOON badge; "My station"
 * (callsign and grid, once for every app); and the web page card (deskHPSDR's Extras → "User defined Window with
 * Webaccess"), e.g. the ATU-100 tuner's page.
 */

/** My station, for every app; the callsign is the one Spots already asks for. */
internal object Station {
    private lateinit var prefs: SharedPreferences
    val grid = MutableStateFlow("")
    /** For the keyboard modes' macros: <MYNAME>, <MYQTH>. */
    val name = MutableStateFlow("")
    val qth = MutableStateFlow("")
    val webName = MutableStateFlow("")
    val webUrl = MutableStateFlow("")

    fun init(ctx: Context) {
        if (::prefs.isInitialized) return
        prefs = ctx.getSharedPreferences("station", Context.MODE_PRIVATE)
        grid.value = prefs.getString("grid", "") ?: ""
        name.value = prefs.getString("name", "") ?: ""
        qth.value = prefs.getString("qth", "") ?: ""
        webName.value = prefs.getString("webName", "") ?: ""
        webUrl.value = prefs.getString("webUrl", "") ?: ""
    }

    private fun put(flow: MutableStateFlow<String>, key: String, v: String) {
        if (v == flow.value) return
        flow.value = v
        prefs.edit().putString(key, v).apply()
    }
    /** Maidenhead: AA00 or AA00aa; anything else isn't taken */
    fun setGrid(v: String) { if (v.isEmpty() || GRID.matches(v)) put(grid, "grid", v) }
    fun setName(v: String) = put(name, "name", v.trim())
    fun setQth(v: String) = put(qth, "qth", v.trim())
    fun setWebName(v: String) = put(webName, "webName", v.trim())
    fun setWebUrl(v: String) = put(webUrl, "webUrl", webAddress(v))

    private val GRID = Regex("[A-R]{2}[0-9]{2}([a-x]{2})?")
    /** what the box shows for a grid as typed: field letters up, subsquare letters down */
    fun gridClean(t: String): String {
        val s = t.filter { it.isLetterOrDigit() }.take(6)
        return s.mapIndexed { i, c -> if (i < 2) c.uppercaseChar() else if (i >= 4) c.lowercaseChar() else c }.joinToString("")
    }
    /** an address typed without http:// or https:// gets http:// (a tuner's page on the shack network) */
    fun webAddress(v: String): String {
        val t = v.trim()
        if (t.isEmpty()) return ""
        return if (t.startsWith("http://", true) || t.startsWith("https://", true)) t else "http://$t"
    }
}

/** One app: its card, two colours for the tile, its picture (an SVG path on a 24 x 24 grid; FT8 is text). */
private class AppCard(val name: String, val what: String, val c1: Long, val c2: Long, val path: String,
                      val fill: String = "", val built: Boolean = false)

private val APPS = mapOf(
    "ft8" to AppCard("FT8", "FT8, FT4 and FT2", 0xFF1FA2FF, 0xFF1152C4, "", built = true),
    "js8" to AppCard("JS8", "keyboard chat, weak signals", 0xFF22C98A, 0xFF0A7A5E, "M4 5h16v11H10l-4 4v-4H4z M8 9h8M8 12.3h5", built = true),
    "psk" to AppCard("PSK31", "keyboard chat", 0xFF9B6BFF, 0xFF5A2FC0, "M2 12c2-6 4-6 6 0s4 6 6 0 M14 12c2 6 4 6 8 0", built = true),
    "rtty" to AppCard("RTTY", "teletype", 0xFFFF9A3D, 0xFFC2571A, "M2 16h4V8h4v8h4V8h4v8h4", built = true),
    "oli" to AppCard("Olivia", "chat in heavy noise", 0xFFB6C93A, 0xFF6C7F12, "M4 18v-3M8 18V9M12 18v-6M16 18V6M20 18v-8", built = true),
    "hell" to AppCard("Hell", "letters drawn on paper", 0xFFFF7A4A, 0xFFB3341A, "M6 5v14M18 5v14M6 12h12M9 5H6M18 19h-3", built = true),
    "jtty" to AppCard("JTTY", "contest messages", 0xFFF06BA8, 0xFFA82A6B,
        "M5 7h14a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2z M7 11h.01M11 11h.01M15 11h.01M8 14h8", built = true),
    "wspr" to AppCard("WSPR", "who can hear whom", 0xFF31C7D9, 0xFF0E7386,
        "M10 12a2 2 0 1 0 4 0a2 2 0 1 0-4 0 M7.5 16.5a6.4 6.4 0 0 1 0-9M16.5 7.5a6.4 6.4 0 0 1 0 9M4.6 19.4a10.5 10.5 0 0 1 0-14.8M19.4 4.6a10.5 10.5 0 0 1 0 14.8", built = true),
    "sstv" to AppCard("SSTV", "send and get pictures", 0xFFFF5F7A, 0xFFB3213F,
        "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z M6.9 10a1.6 1.6 0 1 0 3.2 0a1.6 1.6 0 1 0-3.2 0 M4 18l5.5-5 3.5 3 3-2.5 4 4", built = true),
    "wl" to AppCard("Winlink", "e-mail over the radio", 0xFFFF9D3F, 0xFFB3400F, "M4 6h16v12H4z M4 6.5l8 6 8-6", built = true),
    "aprs" to AppCard("APRS", "the radio for APRSdroid", 0xFF5FD98A, 0xFF1B7A45, "M12 21c4-5 6-8 6-11a6 6 0 1 0-12 0c0 3 2 6 6 11z M12 12.2a2.2 2.2 0 1 0 0-4.4a2.2 2.2 0 0 0 0 4.4z", built = true),
    "fax" to AppCard("WeFax", "weather maps", 0xFF5C9DFF, 0xFF2B4FA8, "M7 17a4 4 0 0 1 .6-7.9 5.2 5.2 0 0 1 10 1.4A3.4 3.4 0 0 1 17.4 17z", built = true),
    "nav" to AppCard("NAVTEX", "sea warnings", 0xFF2FB5A6, 0xFF136A66, "M10 5a2 2 0 1 0 4 0a2 2 0 1 0-4 0 M12 7v13M8 11h8M4 14c0 4 4 6 8 6s8-2 8-6", built = true),
    "dsc" to AppCard("DSC", "ship calls", 0xFF7F93B5, 0xFF3F506F, "M3 16h18l-2.5 4h-13z M6 16v-5h9l3 5M9 11V6h3v5", built = true),
    "cw" to AppCard("CW reader", "Morse to text", 0xFFFFC93D, 0xFFC08A10, "M3 12h1M8 12h7M19 12h1", built = true),
    "rec" to AppCard("Recorder", "record what you hear", 0xFFFF4D4D, 0xFF9C1D1D, "M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0",
        fill = "M8.6 12a3.4 3.4 0 1 0 6.8 0a3.4 3.4 0 1 0-6.8 0", built = true),
    "chan" to AppCard("Channels", "saved frequencies", 0xFF8D7BFF, 0xFF4A3CB0, "M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01", built = true),
    "log" to AppCard("Log", "all your contacts", 0xFFA8845C, 0xFF654626, "M5 4h12a2 2 0 0 1 2 2v14H7a2 2 0 0 1-2-2z M9 9h6M9 13h6", built = true),
    "web" to AppCard("Web page", "", 0xFF5B6B85, 0xFF2C374B,
        "M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0 M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18", built = true),
)
private val TALK = listOf("ft8", "js8", "psk", "rtty", "oli", "hell", "jtty", "wspr", "sstv", "wl")
private val LISTEN = listOf("fax", "nav", "dsc", "cw")
private val TOOLS = listOf("rec", "chan", "log", "aprs")       // APRS here: a sixth row of TALK would need scrolling
private val SOON_C = Color(0xFFFFB341)

/** The app's tile: rounded square, two-colour gradient, white picture. */
@Composable
private fun AppTile(app: AppCard, size: Dp, radius: Dp) {
    val stroke = remember(app.path) { if (app.path.isEmpty()) null else PathParser().parsePathString(app.path).toPath() }
    val fill = remember(app.fill) { if (app.fill.isEmpty()) null else PathParser().parsePathString(app.fill).toPath() }
    Box(
        Modifier.size(size).shadow(4.dp, RoundedCornerShape(radius)).clip(RoundedCornerShape(radius))
            .background(Brush.linearGradient(listOf(Color(app.c1), Color(app.c2)))),
        contentAlignment = Alignment.Center,
    ) {
        if (stroke == null) {
            Text(app.name, color = Color.White, fontSize = (size.value * 0.3f).sp, fontWeight = FontWeight.Bold, maxLines = 1)
        } else {
            Canvas(Modifier.size(size * 0.62f)) {
                scale(size.toPx() * 0.62f / 24f, pivot = Offset.Zero) {
                    drawPath(stroke, Color.White, style = Stroke(1.9f, cap = StrokeCap.Round, join = StrokeJoin.Round))
                    if (fill != null) drawPath(fill, Color.White, style = Fill)
                }
            }
        }
    }
}

/** The same, small, in an app's top bar. */
@Composable
internal fun AppIcon(key: String) = AppTile(APPS.getValue(key), 28.dp, 8.dp)

/** A card in the box (A2): tile, name, what it's for; not built yet: a SOON badge in the corner (AP4). */
@Composable
private fun AppCardView(key: String, modifier: Modifier = Modifier, onTap: (String) -> Unit) {
    val app = APPS.getValue(key)
    Box(modifier) {
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(Color(0x0EFFFFFF))
                .clickable { onTap(key) }.padding(horizontal = 10.dp, vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            AppTile(app, 36.dp, 11.dp)
            Column {
                Text(app.name, color = Txt, fontSize = 13.5.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                Text(app.what, color = Dim, fontSize = 10.5.sp, maxLines = 1)
            }
        }
        if (!app.built) {
            Text("SOON", color = Color(0xFF04150E), fontSize = 8.5.sp, fontWeight = FontWeight.Bold,
                modifier = Modifier.align(Alignment.TopEnd).offset(x = 4.dp, y = (-4).dp)
                    .clip(RoundedCornerShape(7.dp)).background(SOON_C).padding(horizontal = 5.dp, vertical = 1.dp))
        }
    }
}

@Composable
private fun Section(t: String) = Text(t, color = Acc, fontSize = 10.5.sp, fontWeight = FontWeight.SemiBold,
    letterSpacing = 1.sp, modifier = Modifier.padding(bottom = 7.dp))

private enum class AppsView { GRID, STATION, WEB, FT8, JS8, WSPR, PSK, RTTY, OLIVIA, HELL, JTTY, SSTV, WINLINK, APRS, FAX, NAVTEX, DSC, CW, LOG, CHANNELS, RECORDER }

private val VIEWS = mapOf("ft8" to AppsView.FT8, "js8" to AppsView.JS8, "wspr" to AppsView.WSPR, "psk" to AppsView.PSK, "rtty" to AppsView.RTTY, "oli" to AppsView.OLIVIA, "hell" to AppsView.HELL, "jtty" to AppsView.JTTY, "sstv" to AppsView.SSTV, "wl" to AppsView.WINLINK, "aprs" to AppsView.APRS, "dsc" to AppsView.DSC, "fax" to AppsView.FAX, "cw" to AppsView.CW, "nav" to AppsView.NAVTEX, "log" to AppsView.LOG, "rec" to AppsView.RECORDER, "chan" to AppsView.CHANNELS)

/** ☰ → Apps: the box (A2 / AP4), My station, and the web page. */
@Composable
internal fun AppsBox(close: () -> Unit, done: () -> Unit) {
    val sent = remember { Finder.takeGo()?.let { VIEWS[it] } }      // opened by a tap on one of the mode finder's names: closing it goes back to the spectrum
    var view by remember { mutableStateOf(sent ?: AppsView.GRID) }
    val back = { if (sent != null) done() else view = AppsView.GRID }
    var note by remember { mutableStateOf("") }
    val webUrl by Station.webUrl.collectAsState()
    if (view == AppsView.WEB && webUrl.isNotEmpty()) { WebPage { view = AppsView.GRID }; return }
    if (view == AppsView.FT8) { Ft8Screen(back); return }
    if (view == AppsView.JS8) { Js8Screen(back); return }
    if (view == AppsView.WSPR) { WsprScreen(back); return }
    if (view == AppsView.PSK) { TextScreen(TextKind.PSK, back); return }
    if (view == AppsView.RTTY) { TextScreen(TextKind.RTTY, back); return }
    if (view == AppsView.CHANNELS) { ChannelsScreen({ view = AppsView.GRID }, done); return }
    if (view == AppsView.RECORDER) { RecorderScreen(back); return }
    if (view == AppsView.LOG) { LogScreen(map = true, back); return }
    if (view == AppsView.OLIVIA) { TextScreen(TextKind.OLIVIA, back); return }
    if (view == AppsView.HELL) { TextScreen(TextKind.HELL, back); return }
    if (view == AppsView.JTTY) { JttyScreen(back); return }
    if (view == AppsView.SSTV) { SstvScreen(back); return }
    if (view == AppsView.WINLINK) { WinlinkScreen(back); return }
    if (view == AppsView.APRS) { AprsScreen(back); return }
    if (view == AppsView.DSC) { DscScreen(back); return }
    if (view == AppsView.FAX) { WefaxScreen(back); return }
    if (view == AppsView.CW) { CwReaderScreen(back); return }
    if (view == AppsView.NAVTEX) { NavtexScreen(back); return }
    BackHandler(enabled = view == AppsView.STATION) { view = AppsView.GRID }
    val tap: (String) -> Unit = { k ->
        when {
            k == "web" -> view = if (webUrl.isEmpty()) AppsView.STATION else AppsView.WEB
            k in VIEWS -> view = VIEWS.getValue(k)
            else -> note = "${APPS.getValue(k).name} isn't built yet"
        }
    }
    Box(Modifier.fillMaxSize().background(Color(0x66000000)).clickable(onClick = close)) {
        BoxWithConstraints(Modifier.align(Alignment.Center).padding(horizontal = 6.dp, vertical = 3.dp)) {
            val narrow = maxWidth < 600.dp
            Column(
                Modifier.widthIn(max = 820.dp).fillMaxWidth().glass(18).background(Color(0xF50A0E1A))
                    .clickable(enabled = false) {}.padding(horizontal = 16.dp),
            ) {
                // stays at the top when the rest scrolls: the box covers nearly all of the screen, and it's the way out (Randal, 2026-12-24)
                Row(Modifier.fillMaxWidth().padding(top = 5.dp, bottom = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("‹ Back", color = Acc, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.clip(RoundedCornerShape(10.dp)).background(Acc.copy(alpha = 0.14f))
                        .clickable { if (view == AppsView.STATION) view = AppsView.GRID else close() }.padding(horizontal = 22.dp, vertical = 7.dp))
                    Spacer(Modifier.width(14.dp))
                    Text(if (view == AppsView.STATION) "My station" else "Apps", color = Txt, fontSize = 17.sp, fontWeight = FontWeight.Medium)
                    Spacer(Modifier.weight(1f))
                    Text(if (view == AppsView.STATION) "used by every app" else note,
                        color = if (note.isNotEmpty() && view == AppsView.GRID) Amb else Dim, fontSize = 10.5.sp)
                }
                Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(bottom = 6.dp)) {
                if (view == AppsView.STATION) { StationSetup { view = AppsView.GRID }; return@Column }
                val talk = @Composable { m: Modifier ->
                    Column(m) {
                        Section("TALK")
                        TALK.chunked(2).forEach { pair ->
                            Row(Modifier.padding(bottom = 4.dp), horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                                pair.forEach { AppCardView(it, Modifier.weight(1f), tap) }
                                if (pair.size == 1) Spacer(Modifier.weight(1f))
                            }
                        }
                    }
                }
                val group = @Composable { m: Modifier, title: String, keys: List<String> ->
                    Column(m) {
                        Section(title)
                        keys.forEach { AppCardView(it, Modifier.fillMaxWidth().padding(bottom = 4.dp), tap) }
                    }
                }
                if (narrow) {
                    talk(Modifier.fillMaxWidth())
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        group(Modifier.weight(1f), "LISTEN", LISTEN); group(Modifier.weight(1f), "TOOLS", TOOLS)
                    }
                } else {
                    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        talk(Modifier.weight(2f)); group(Modifier.weight(1f), "LISTEN", LISTEN); group(Modifier.weight(1f), "TOOLS", TOOLS)
                    }
                }
                StationRow(narrow, open = { view = AppsView.STATION }, web = { tap("web") })
                }
            }
        }
    }
}

/** The bottom row: My station, the web page card, Change. */
@Composable
private fun StationRow(narrow: Boolean, open: () -> Unit, web: () -> Unit) {
    val call by Spots.call.collectAsState()
    val grid by Station.grid.collectAsState()
    val webName by Station.webName.collectAsState()
    val webUrl by Station.webUrl.collectAsState()
    Row(
        Modifier.fillMaxWidth().padding(top = 5.dp).clip(RoundedCornerShape(12.dp)).background(Color(0x0EFFFFFF))
            .padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text("My station", color = Txt, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold)
        val who = listOf(call.ifEmpty { "no callsign yet" }, grid.ifEmpty { "no grid" }).joinToString(" · ")
        Text(if (narrow) who else "$who · used by every app", color = if (call.isEmpty()) Amb else Dim, fontSize = 12.5.sp,
            maxLines = 1, modifier = Modifier.weight(1f))
        // the web page card (deskHPSDR's Extras → web window)
        Row(
            Modifier.clip(RoundedCornerShape(10.dp)).background(Acc.copy(alpha = 0.10f))
                .border(1.dp, Acc.copy(alpha = 0.45f), RoundedCornerShape(10.dp)).clickable(onClick = web)
                .padding(start = 6.dp, end = 10.dp, top = 5.dp, bottom = 5.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            AppTile(APPS.getValue("web"), 26.dp, 8.dp)
            Text(webName.ifEmpty { if (webUrl.isEmpty()) "Web page" else webUrl.substringAfter("://").take(24) },
                color = Txt, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            Text(if (webUrl.isEmpty()) "set it up" else "web page", color = Dim, fontSize = 10.sp, maxLines = 1)
        }
        Text("Change", color = Acc, fontSize = 12.sp, modifier = Modifier.clickable(onClick = open).padding(6.dp))
    }
}

/** Change: callsign (shared with Spots), grid, and the web page's name and address. */
@Composable
private fun StationSetup(back: () -> Unit) {
    val call by Spots.call.collectAsState()
    val grid by Station.grid.collectAsState()
    val webName by Station.webName.collectAsState()
    val webUrl by Station.webUrl.collectAsState()
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Column(Modifier.weight(1f)) {
                SpotField("Callsign", call, caps = true,
                    clean = { t -> t.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' || it == '/' || it == '-' }.take(15) }) { Spots.setCall(it) }
            }
            Column(Modifier.weight(1f)) {
                SpotField("Grid (e.g. CN89 or CN89ab)", grid, caps = true, clean = Station::gridClean) { Station.setGrid(it) }
            }
        }
        val name by Station.name.collectAsState()
        val qth by Station.qth.collectAsState()
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Column(Modifier.weight(1f)) { SpotField("Name (PSK31, RTTY, Olivia, Hell say it)", name, clean = { it.take(31) }) { Station.setName(it) } }
            Column(Modifier.weight(1f)) { SpotField("Place", qth, clean = { it.take(31) }) { Station.setQth(it) } }
        }
        Text("The callsign is the same one Spots uses. A grid that isn't 4 or 6 characters (two letters, two digits, two letters) isn't kept.",
            color = Dim, fontSize = 10.5.sp)
        Text("WEB PAGE", color = Acc, fontSize = 10.5.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 1.sp,
            modifier = Modifier.padding(top = 4.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Column(Modifier.weight(1f)) { SpotField("Name", webName, clean = { it.take(20) }) { Station.setWebName(it) } }
            Column(Modifier.weight(1.6f)) { SpotField("Address", webUrl, clean = { it.trim().take(200) }) { Station.setWebUrl(it) } }
        }
        Text("A page to open from the Apps box, such as the ATU-100 tuner's (deskHPSDR's web window in Extras). " +
            "It opens inside this app; the radio keeps running. Leave the address empty to remove it.", color = Dim, fontSize = 10.5.sp)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) { SmallButton("Done", onClick = back) }
    }
}

/** The web page, full screen, with a bar to go back; the radio keeps running behind it. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun WebPage(close: () -> Unit) {
    val name by Station.webName.collectAsState()
    val url by Station.webUrl.collectAsState()
    var web by remember { mutableStateOf<WebView?>(null) }
    BackHandler { web?.let { if (it.canGoBack()) it.goBack() else close() } ?: close() }
    // a layer under the page takes the touches nothing on the page wants (the bar's empty parts), so the main screen
    // below doesn't tune or open ☰; it's a sibling, not a parent, so the WebView's drags aren't cancelled (code review)
    Box(Modifier.fillMaxSize()) {
    Box(Modifier.fillMaxSize().background(Bg).pointerInput(Unit) {
        awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
    })
    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            SmallButton("‹ Back", onClick = close)
            AppTile(APPS.getValue("web"), 28.dp, 8.dp)
            Text(name.ifEmpty { "Web page" }, color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            Text(url, color = Dim, fontSize = 11.sp, maxLines = 1, modifier = Modifier.weight(1f))
            SmallButton("Reload") { web?.reload() }
        }
        AndroidView(
            factory = { ctx ->
                WebView(ctx).apply {
                    settings.javaScriptEnabled = true
                    settings.domStorageEnabled = true
                    webViewClient = WebViewClient()
                    loadUrl(url)
                    web = this
                }
            },
            onRelease = { it.destroy() },
            modifier = Modifier.fillMaxSize(),
        )
    }
    }
}
