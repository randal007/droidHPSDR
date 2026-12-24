// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.util.AtomicFile
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.util.Locale
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlin.math.roundToInt

/** A saved frequency: mode (Modes), its filter, AGC (AGC_NAMES; -1: left as it is). filter: deskHPSDR's preset 0..9, or lo..hi. */
data class Channel(val name: String, val hz: Long, val mode: Int, val filter: Int = -1, val lo: Int = 0, val hi: Int = 0, val agc: Int = -1)

/**
 * The channel list, OpenX6100's (Hany El Imam's): as many frequencies as you like with a name, in your own order. Kept on the phone as
 * channels.json, in the X6100's own format plus the filter, so a list goes from one to the other and back. Main thread.
 */
internal object Channels {
    val list = MutableStateFlow<List<Channel>>(emptyList())
    var error = ""
    var last: Channel? = null                      // the one tuned last: marked in the list
    private var file: AtomicFile? = null
    private val disk = Executors.newSingleThreadExecutor { Thread(it, "channels").apply { isDaemon = true } }

    fun init(ctx: Context) {
        val f = AtomicFile(File(ctx.filesDir, "channels.json"))
        try { if (f.baseFile.exists()) list.value = read(f.readFully().toString(Charsets.UTF_8)); file = f }
        catch (e: Exception) { error = "The list can't be read, so nothing is kept: ${e.message}" }      // broken: it isn't written over
    }
    fun set(l: List<Channel>) {
        list.value = l
        val f = file ?: return
        val t = text(l)
        disk.execute {
            var o: java.io.FileOutputStream? = null
            try { o = f.startWrite(); o.write(t.toByteArray()); f.finishWrite(o) } catch (e: IOException) { o?.let { f.failWrite(it) }; android.util.Log.e("droidHPSDR", "channels.json: $e") }
        }
    }

    /** What the radio is on now. */
    fun now() = Radio.status.value.let { Channel("", Radio.freq.value, it.shown, it.filter, it.filterLow, it.filterHigh, it.agc) }

    /** "" or why not (as a tap on a spot). */
    fun tune(c: Channel): String {
        if (Tx.v.value[Tx.ON_AIR] != 0.0) return "Not while transmitting"
        if (Radio.status.value.locked) return "The VFO is locked"
        if (Modes.isRade(c.mode) && !Radio.running) return "Start the radio first: ${Modes.name(c.mode)} needs it running"
        if (!Radio.canTune(c.hz)) return "The radio doesn't go there now"
        last = c
        Radio.tune(c.hz.toDouble(), exact = true)
        Radio.setMode(c.mode)
        if (Modes.isRade(c.mode)) { }   // it brings its own filter
        else if (c.filter in 0..9) Radio.filterPreset(c.filter) else if (c.hi > c.lo) Radio.setFilter(c.lo, c.hi)
        if (c.agc >= 0) Radio.agc(c.agc)
        return ""
    }

    // ---- the X6100's names
    private val MODES = listOf("LSB" to Modes.LSB, "USB" to Modes.USB, "LSB-D" to Modes.DIGL, "USB-D" to Modes.DIGU, "CW" to Modes.CWU, "CWR" to Modes.CWL, "AM" to Modes.AM, "NFM" to Modes.FM, "SAM" to Modes.SAM)
    fun text(l: List<Channel>): String = JSONObject().put("version", 1).put("channels", JSONArray().also { a ->
        for (c in l) a.put(JSONObject().put("name", c.name).put("frequency", c.hz).put("mode", if (c.mode == Modes.SAM) "AM" else if (Modes.isRade(c.mode)) "USB-D" else MODES.firstOrNull { it.second == c.mode }?.first ?: "USB")
            .put("agc", when (c.agc) { 0 -> "OFF"; 1, 2 -> "SLOW"; 4 -> "FAST"; else -> "AUTO" }).put("pre", false).put("att", false)
            .put("filter", c.filter).put("low", c.lo).put("high", c.hi).put("hpsdrAgc", c.agc).put("hpsdrMode", c.mode))
    }).toString(1)

    /** @throws JSONException it isn't one */
    fun read(t: String): List<Channel> {
        val a = JSONObject(t).getJSONArray("channels")
        return (0 until a.length()).mapNotNull { i ->
            val o = a.optJSONObject(i) ?: return@mapNotNull null
            val hz = o.optLong("frequency")
            if (hz !in 1..2_000_000_000L) return@mapNotNull null
            val mode = if (o.has("hpsdrMode")) o.getInt("hpsdrMode") else MODES.firstOrNull { it.first == o.optString("mode") }?.second ?: Modes.USB
            val agc = if (o.has("hpsdrAgc")) o.getInt("hpsdrAgc") else when (o.optString("agc")) { "OFF" -> 0; "SLOW" -> 2; "FAST" -> 4; else -> 3 }
            Channel(o.optString("name").take(40), hz, mode, o.optInt("filter", -1), o.optInt("low"), o.optInt("high"), agc.coerceIn(-1, 4))
        }
    }
}

private val ChanC = Color(0xFF8D7BFF)
private val ROW = 42.dp

/** The list: a tap tunes the radio and closes; the handle on the left moves one. */
@Composable
internal fun ChannelsScreen(back: () -> Unit, done: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val all by Channels.list.collectAsState()
    var words by remember { mutableStateOf("") }
    val list = remember(all, words) { val w = words.uppercase(); all.filter { w.isEmpty() || w in it.name.uppercase() || w in mhz(it.hz) } }
    var note by remember { mutableStateOf("") }
    var no by remember { mutableStateOf(false) }
    var edit by remember { mutableStateOf<Pair<Int, Channel>?>(null) }      // where (-1: new), what
    var more by remember { mutableStateOf(false) }
    val freq by Radio.freq.collectAsState()
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        if (uri != null) scope.launch {
            no = false
            note = try { withContext(Dispatchers.IO) { (ctx.contentResolver.openOutputStream(uri, "wt") ?: throw IOException("no file")).use { it.write(Channels.text(all).toByteArray()) } }; "exported ${all.size}" }
            catch (e: Exception) { "not exported: ${e.message}" }
        }
    }
    val import = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) scope.launch {
            no = false
            note = try {
                val l = withContext(Dispatchers.IO) { Channels.read((ctx.contentResolver.openInputStream(uri) ?: throw IOException("no file")).use { it.readBytes() }.toString(Charsets.UTF_8)) }
                val have = Channels.list.value.mapTo(HashSet()) { it.name to it.hz }
                val new = l.filter { have.add(it.name to it.hz) }
                Channels.set(Channels.list.value + new)
                "${new.size} new, ${l.size - new.size} were here already"
            } catch (_: JSONException) { "that isn't a channel list" } catch (e: Exception) { "not brought in: ${e.message}" }
        }
    }
    BackHandler(onBack = back)
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            Row(Modifier.fillMaxWidth().height(48.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = back).padding(horizontal = 6.dp))
                AppIcon("chan")
                Text("Channels", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                Text(note.ifEmpty { Channels.error.ifEmpty { "${all.size}" } }, color = if (note.isNotEmpty()) (if (no) Amb else Grn) else if (Channels.error.isNotEmpty()) Amb else Dim, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Search(words) { words = it }
                SmallButton("Add ${mhz(freq)}") { edit = -1 to Channels.now() }
                SmallButton("•••") { more = true }
            }
            if (list.isEmpty()) Text(if (all.isEmpty()) "Nothing kept yet. Add keeps the frequency, mode, filter and AGC the radio is on now." else "None like that.", color = Dim, fontSize = 12.5.sp, modifier = Modifier.padding(16.dp))
            // moving one: it follows the finger, the others make room
            val px = with(LocalDensity.current) { (ROW + 4.dp).toPx() }
            var held by remember { mutableStateOf<Channel?>(null) }
            var by by remember { mutableFloatStateOf(0f) }
            var order by remember(list) { mutableStateOf(list) }
            val ids = remember(list) { java.util.IdentityHashMap<Channel, Int>().also { m -> list.forEachIndexed { i, c -> m[c] = i } } }      // the one that's held keeps its finger as it moves
            val state = rememberLazyListState()
            LazyColumn(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), state = state, verticalArrangement = Arrangement.spacedBy(4.dp), userScrollEnabled = held == null) {
                itemsIndexed(order, key = { i, c -> ids[c] ?: (-1 - i) }) { i, c ->
                    val up = held === c
                    val here = abs(c.hz - freq) < 10
                    Row(Modifier.zIndex(if (up) 1f else 0f).offset { IntOffset(0, if (up) by.roundToInt() else 0) }.fillMaxWidth().height(ROW).clip(RoundedCornerShape(10.dp)).background(if (up) Color(0xFF3A3115) else if (here) Color(0xFF14202F) else Color(0xFF0D1320))
                        .border(1.dp, if (up) Amb else if (c === Channels.last) ChanC.copy(alpha = 0.7f) else Color.Transparent, RoundedCornerShape(10.dp)).clickable { val why = Channels.tune(c); if (why.isEmpty()) done() else { note = why; no = true } }, verticalAlignment = Alignment.CenterVertically) {
                        if (words.isEmpty()) Box(Modifier.width(44.dp).fillMaxHeight().pointerInput(c, list) {
                            detectDragGestures(onDragStart = { held = c; by = 0f }, onDragEnd = { held = null; if (order != list) Channels.set(order) }, onDragCancel = { held = null; order = list }) { ch, d ->
                                ch.consume()
                                by += d.y
                                val at = order.indexOfFirst { it === c }
                                val to = (at + (by / px).roundToInt()).coerceIn(0, order.size - 1)
                                if (at >= 0 && to != at) { state.requestScrollToItem(state.firstVisibleItemIndex, state.firstVisibleItemScrollOffset); order = order.toMutableList().also { it.add(to, it.removeAt(at)) }; by -= (to - at) * px }
                            }
                        }, contentAlignment = Alignment.Center) { Text("≡", color = Dim, fontSize = 18.sp) }
                        Text("${i + 1}", color = Dim, fontSize = 11.5.sp, textAlign = TextAlign.End, modifier = Modifier.width(30.dp).padding(end = 10.dp))
                        Text(c.name.ifEmpty { "–" }, color = if (c.name.isEmpty()) Dim else Txt, fontSize = 14.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                        Text(mhz(c.hz), color = Acc, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.End, modifier = Modifier.width(110.dp))
                        Text(Modes.name(c.mode), color = Dim, fontSize = 12.sp, textAlign = TextAlign.Center, modifier = Modifier.width(66.dp))
                        Text(if (c.hi > c.lo) width(c) else "", color = Dim, fontSize = 11.5.sp, modifier = Modifier.width(62.dp))
                        Text("edit", color = Dim, fontSize = 12.sp, modifier = Modifier.clickable { edit = all.indexOfFirst { it === c } to c }.padding(horizontal = 16.dp, vertical = 12.dp))
                    }
                }
            }
        }
        edit?.let { (i, c) -> Entry(i, c, all) { edit = null } }
        if (more) Page("Channels", { more = false }, 560) {
            Btn("Sort by frequency", ChanC, false, Modifier.fillMaxWidth()) { Channels.set(all.sortedBy { it.hz }); more = false }
            Btn("Sort by name", ChanC, false, Modifier.fillMaxWidth()) { Channels.set(all.sortedBy { it.name.lowercase() }); more = false }
            Btn("Export the list", ChanC, false, Modifier.fillMaxWidth()) { if (all.isNotEmpty()) export.launch("channels.json"); more = false }
            Btn("Bring in a list", ChanC, false, Modifier.fillMaxWidth()) { import.launch(arrayOf("*/*")); more = false }
            Note("The list is an X6100's channels.json (OpenX6100): one from there works here, and this one there.")
        }
    } }
}

private fun mhz(hz: Long) = "%d.%03d.%03d".format(Locale.US, hz / 1_000_000, hz / 1000 % 1000, hz % 1000)
private fun width(c: Channel) = (c.hi - c.lo).let { if (it >= 1000) "%.1fk".format(Locale.US, it / 1000.0) else "$it Hz" }

@Composable
private fun Entry(at: Int, c: Channel, all: List<Channel>, close: () -> Unit) {
    var name by remember { mutableStateOf(c.name) }
    var khz by remember { mutableStateOf("%.3f".format(Locale.US, c.hz / 1e3).trimEnd('0').trimEnd('.')) }
    var mode by remember { mutableStateOf(c.mode) }
    var now by remember { mutableStateOf(c) }                                // its filter and AGC
    var sure by remember { mutableStateOf(false) }
    val hz = khz.toDoubleOrNull()?.let { Math.round(it * 1000) } ?: 0
    Page(if (at < 0) "Keep this frequency" else "Channel ${at + 1}", close, 640, buttons = {
        if (at >= 0) { if (sure) { SmallButton("Keep it") { sure = false }; SmallButton("Really delete") { Channels.set(all.filterIndexed { i, _ -> i != at }); close() } } else SmallButton("Delete") { sure = true } }
    }) {
        SpotField("Name", name, clean = { it.take(31) }, live = true) { name = it }
        SpotField("kHz", khz, number = true, clean = { t -> t.filter { it.isDigit() || it == '.' }.take(11) }, live = true) { khz = it }
        Chips { Modes.picker.forEach { m -> SmallButton(Modes.name(m), on = m == mode) { mode = m } } }
        val f = if (mode != c.mode && now === c) "the filter that mode had last" else if (now.hi > now.lo) "filter ${width(now)}" else "the filter that mode had last"
        Note("Comes back with: $f, AGC ${AGC_NAMES.getOrElse(now.agc) { "as it is" }}.")
        if (at >= 0 && Radio.running) SmallButton("Take over what the radio is on now") { Channels.now().let { n -> now = n; mode = n.mode; khz = "%.3f".format(Locale.US, n.hz / 1e3).trimEnd('0').trimEnd('.') } }
        Btn(if (Radio.canTune(hz)) "Save" else "Not a frequency the radio has", ChanC, Radio.canTune(hz), Modifier.fillMaxWidth()) {
            if (!Radio.canTune(hz)) return@Btn
            val own = mode == now.mode
            val n = Channel(name.trim(), hz, mode, if (own) now.filter else -1, if (own) now.lo else 0, if (own) now.hi else 0, now.agc)
            Channels.set(if (at < 0) all + n else all.mapIndexed { i, x -> if (i == at) n else x })
            close()
        }
    }
}
