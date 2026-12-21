// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlin.math.roundToInt

/**
 * The stations FT8 has heard, for the map (pictures G2 and G7, Randal 2026-12-20). What shows and for how long is
 * OpenX6100's FT8 map: the last 15 minutes, fading; yellow for 2 minutes after a call to you; a grey line between two
 * stations in a QSO, both heard, for 2 minutes. "Worked" and your own QSO's red line come with the log and transmit.
 * Main thread.
 */
internal object Ft8Stations {
    class Heard(val call: String) {
        var band = 0
        var grid = ""
        var snr = 0
        var text = ""
        var cq = false
        var to = ""
        var at = 0L          // the times: SystemClock.elapsedRealtime()
        var toMeAt = 0L      // 0 = never
    }

    private const val HEARD = 15 * 60_000L
    private const val CALLING = 2 * 60_000L
    private const val LINK = 2 * 60_000L
    private const val KEEP = 500
    private val all = LinkedHashMap<String, Heard>()     // by call, the longest unheard first
    val version = mutableIntStateOf(0)
    val map = WorldMapState()

    /** A new decode. band: the metres the radio is on, 0 if it isn't on an FT8 band. */
    fun add(m: Ft8.Msg, band: Int, me: String) {
        val t = Ft8Text.parse(m.text) ?: return
        if (t.from == me) return
        val now = SystemClock.elapsedRealtime()
        val s = all.remove(t.from)?.takeIf { it.band == band } ?: Heard(t.from)
        all[t.from] = s
        s.band = band
        if (t.grid.isNotEmpty()) s.grid = t.grid
        s.snr = m.snr
        s.text = m.text
        s.cq = t.cq
        s.to = t.to
        s.at = now
        if (me.isNotEmpty() && t.to == me) s.toMeAt = now
        while (all.size > KEEP) all.remove(all.keys.first())
        version.intValue++
    }

    fun clear() {
        all.clear()
        map.picked = null
        version.intValue++
    }

    class Shown(val scene: MapScene, val heard: Map<String, Heard>, val cq: Int, val calling: Int, val dx: Pair<String, Double>?)

    /** What the map shows now. */
    fun shown(band: Int, me: String, grid: String): Shown {
        val now = SystemClock.elapsedRealtime()
        val here = all.values.filter { it.band == band && now - it.at < HEARD }
        val home = MapData.place(me, grid)
        val places = LinkedHashMap<String, MapPlace>()
        for (s in here) MapData.place(s.call, s.grid)?.let { places[s.call] = it }
        var cq = 0
        var calling = 0
        val marks = here.mapNotNull { s ->
            val toMe = s.toMeAt != 0L && now - s.toMeAt < CALLING
            if (toMe) calling++ else if (s.cq) cq++
            val p = places[s.call] ?: return@mapNotNull null
            // in eighths, as OpenX6100's: the squares don't change every second
            val alpha = 1f - 0.65f * ((now - s.at) * 8 / HEARD) / 8f
            when {
                toMe -> MapMark(s.call, p, CallingC, 1f, 2, CallingC)
                s.cq -> MapMark(s.call, p, CqSq, alpha, 1, Color(0xFFCFEED2))
                else -> MapMark(s.call, p, OtherC, alpha, 0, null)
            }
        }
        val done = HashSet<String>()
        val links = here.mapNotNull { s ->
            if (s.to.isEmpty() || s.to == me || now - s.at >= LINK) return@mapNotNull null
            val a = places[s.call] ?: return@mapNotNull null
            val b = places[s.to] ?: return@mapNotNull null
            if (!done.add(listOf(s.call, s.to).sorted().joinToString("|"))) return@mapNotNull null   // both heard: one line
            MapLink(a, b, LinkC, 1.2f)
        }
        val dx = home?.let { h -> places.map { (c, p) -> c to MapData.distance(h, p).first }.maxByOrNull { it.second } }
        return Shown(MapScene(home, me.ifEmpty { "you" }, MapData.continent(me, grid), marks, links), here.associateBy { it.call }, cq, calling, dx)
    }
}

private val CqSq = Color(0xFF22DD33)
private val CallingC = Color(0xFFFFDD22)
private val OtherC = Color(0xFF1F8A2A)
private val YouC = Color(0xFFFF9D1A)
private val LinkC = Color(0x8CDCDCE1)
private val Dark = Color(0xBF0A0A0E)

internal fun km(v: Double) = "%,d km".format(java.util.Locale.US, v.roundToInt()).replace(',', ' ')

/** The FT8 map: full = the Map view (G2: legend, status, calls at the CQs); else Split's strip (G7). */
@Composable
internal fun Ft8Map(modifier: Modifier, full: Boolean, freq: Long) {
    val me = Spots.call.collectAsState().value
    val grid = Station.grid.collectAsState().value
    val state = Ft8Stations.map
    val version by Ft8Stations.version
    var tick by remember { mutableLongStateOf(0L) }          // the squares age with no new decodes too
    LaunchedEffect(Unit) { while (true) { delay(5000); tick++ } }
    val band = Ft8.bandFreq(freq)?.first ?: 0
    val load = MapData.state
    val shown = remember(version, tick, me, grid, band, load) { Ft8Stations.shown(band, me, grid) }
    val scene = shown.scene.let { s -> if (full) s else s.copy(marks = s.marks.map { if (it.rank == 2) it else it.copy(label = null) }) }
    Box(modifier.clipToBounds()) {
        WorldMap(state, scene, bottom = if (full) LEGEND else 0, square = if (full) 8f else 7f) { m ->
            val s = shown.heard[m.id]
            val h = scene.home
            val d = if (h != null) MapData.distance(h, m.place).let { "  ${km(it.first)}  az ${it.second.roundToInt() % 360}" } else ""
            val what = s?.let { (if (it.cq) "  ${it.text.substringBefore(" ${m.id}").substringBefore(" <")}" else "") + "  ${it.snr} dB".replace('-', '−') } ?: ""
            // no grid heard: say where its call puts it
            "${m.id}$what  ${m.place.where}$d"
        }
        if (load == MapData.Load.FAILED) Text("The map couldn't be loaded.", color = Amb, fontSize = 13.sp, modifier = Modifier.align(Alignment.Center))
        if (full) {
            val last = Ft8.msgs.lastOrNull()?.slot
            Column(Modifier.align(Alignment.TopEnd).padding(top = 6.dp, end = 8.dp), horizontalAlignment = Alignment.End,
                verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Status("FT8${if (band > 0) " $band m" else ""}${last?.let { " · decoded ${hms(it)}" } ?: ""} · ${shown.heard.size} stations")
                Status("${shown.cq} CQ · ${shown.calling} calling you${shown.dx?.let { " · DX ${it.first} ${km(it.second)}" } ?: ""}")
                if (scene.home == null && load == MapData.Load.READY) Status("Your callsign or grid is missing: Apps → My station", Amb)
            }
            Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(LEGEND.dp).background(Color(0xC70A0A0E)).padding(start = 10.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Key(CqSq, "CQ"); Key(CallingC, "calling you"); Key(OtherC, "other"); Key(LinkC, "QSOs heard", line = true); Key(YouC, "you")
                Text("hollow: placed by callsign", color = Dim, fontSize = 10.sp, maxLines = 1)
                Spacer(Modifier.weight(1f))
                Row(Modifier.height(26.dp).border(1.dp, Color(0x4DFFFFFF), RoundedCornerShape(5.dp)).clip(RoundedCornerShape(5.dp))) {
                    listOf(MapMode.WORLD to "World", MapMode.AUTO to "Auto", MapMode.CLOSE to "Close").forEach { (m, t) ->
                        val on = state.mode == m
                        Box(Modifier.fillMaxHeight().background(if (on) Acc.copy(alpha = 0.22f) else Color.Transparent)
                            .clickable { state.mode = m }.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                            Text(t, color = if (on) Acc else Txt, fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
                        }
                    }
                }
            }
        } else if (state.mode == MapMode.HAND) {
            // moved by finger in the strip, where there's no World / Auto / Close: the way back
            Box(Modifier.align(Alignment.BottomEnd).padding(6.dp).clip(RoundedCornerShape(5.dp)).background(Dark)
                .border(1.dp, Color(0x4DFFFFFF), RoundedCornerShape(5.dp)).clickable { state.mode = MapMode.AUTO }.padding(horizontal = 14.dp, vertical = 6.dp)) {
                Text("Auto", color = Txt, fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
            }
        }
    }
}

private const val LEGEND = 30   // dp

@Composable
private fun Status(t: String, c: Color = Txt) = Text(t, color = c, fontSize = 11.sp, modifier = Modifier.background(Dark).padding(horizontal = 6.dp, vertical = 1.dp))

@Composable
private fun Key(c: Color, t: String, line: Boolean = false) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Box((if (line) Modifier.width(14.dp).height(2.dp) else Modifier.size(9.dp)).background(c))
        Text(t, color = Txt, fontSize = 10.5.sp, maxLines = 1)
    }
}
