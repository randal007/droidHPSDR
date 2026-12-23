// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlin.math.roundToInt

/**
 * JS8's stations, for the list and the map. The map is the one FT8 has (WorldMap.kt), with OpenX6100's JS8 rules:
 * everyone in the list, fading over 45 minutes; green a CQ in the last 5; blue, a line to who has said they hear you;
 * red, who you're talking to; grey, a line between two stations that talk, for 10; a yellow ring that flashes for 16 s
 * at a call to you; a name for 8 s at a station that's new. Main thread.
 */
internal object Js8Stations {
    val map = WorldMapState()
    var talks by mutableStateOf(true)            // the lines between other stations
    private const val FADE = 45 * 60_000L
    private const val CQ = 5 * 60_000L
    private const val TALK = 10 * 60_000L
    private const val FLASH = 16_000L
    private const val NEW = 8_000L

    class Entry(val s: Js8Station, val km: Double?, val approx: Boolean)

    /** Heard now, and the history's when that's switched on: once each. */
    private fun all(): List<Js8Station> {
        val b = Js8.book
        if (!Js8.ever) return b.stations.values.toList()
        return b.stations.values + b.ever.values.filter { it.call !in b.stations }
    }

    private fun home() = MapData.place(Js8.me(), Station.grid.value)

    fun sorted(by: Js8.Sort): List<Entry> {
        val home = home()
        val l = all().map { s ->
            val p = MapData.place(s.call, s.grid)
            Entry(s, if (home != null && p != null) MapData.distance(home, p).first else null, p?.approx == true)
        }.sortedByDescending { it.s.ms }
        return when (by) {
            Js8.Sort.TIME -> l
            Js8.Sort.HEARD_ME -> l.sortedByDescending { if (it.s.heardMe) it.s.heardMeMs.coerceAtLeast(1) else 0 }
            Js8.Sort.SNR -> l.sortedByDescending { it.s.snr }
            Js8.Sort.DISTANCE -> l.sortedByDescending { it.km ?: -1.0 }
            Js8.Sort.QSO -> l.sortedByDescending { it.s.qso }
        }
    }

    /** "FN42 · Massachusetts · 3 990 km · az 87 · -12 dB", as much as is known. */
    fun where(call: String): String {
        if (call.startsWith("@")) return if (call == "@ALLCALL") "everyone on this frequency" else "group"
        val s = Js8.book.stations[call] ?: Js8.book.ever[call]
        val p = MapData.place(call, s?.grid ?: "")
        val d = home()?.let { h -> p?.let { MapData.distance(h, it) } }
        return listOf(s?.grid ?: "", p?.where ?: "", d?.let { "${Js8.far(it.first)} · az ${it.second.roundToInt() % 360}" } ?: "",
            s?.let { "${Js8Text.db(it.snr)} dB" } ?: "not in the list now").filter { it.isNotEmpty() }.distinct().joinToString(" · ")
    }

    private fun strength(snr: Int) = ((snr + 28) / 30f).coerceIn(0.05f, 1f)          // JS8 goes down to -28

    fun scene(flash: Boolean, hears: List<HeardYou>, chat: String): MapScene {
        val b = Js8.book
        val now = Js8.now()
        val wall = SystemClock.elapsedRealtime()
        val me = Js8.me()
        val home = home()
        val list = all()
        val places = HashMap<String, MapPlace>()
        for (s in list) MapData.place(s.call, s.grid)?.let { places[s.call] = it }
        val recent = b.rows.values.filter { !it.info && now - it.ms < TALK }
        val cq = recent.filter { it.cq && !it.tx && now - it.ms < CQ }.map { it.from }.toSet()
        val fresh = recent.filter { it.isNew && now - it.ms < NEW }.map { it.from }.toSet()
        val with = recent.filter { !it.hb && !it.snrReport && !it.auto }.mapNotNull { if (it.tx) it.to else if (it.toMe) it.from else null }.toSet() + setOf(chat)
        val rings = hears.associateBy { it.call }
        val marks = list.mapNotNullTo(ArrayList()) { s ->
            val p = places[s.call] ?: return@mapNotNullTo null
            val alpha = if (s.now) 1f - 0.7f * ((now - s.ms).coerceIn(0, FADE) * 8 / FADE) / 8f else 0.25f
            val calling = Js8.called[s.call]?.let { wall - it < FLASH } == true
            val ring = if (calling) (if (flash) CallingC else null) else if (s.heardMe || s.call in rings) HearsC else null
            val k = strength(s.snr)
            when {
                calling -> MapMark(s.call, p, CallingC, 1f, 2, CallingC, k, ring)
                s.call in with -> MapMark(s.call, p, QsoC, 1f, 2, QsoC, k, ring)
                s.call in cq -> MapMark(s.call, p, CqSq, alpha, 1, Color(0xFFD6F7DD), k, ring)
                s.call in fresh -> MapMark(s.call, p, OtherC, 1f, 1, Txt, k, ring)
                else -> MapMark(s.call, p, if (s.now) OtherC else WorkedC, alpha, 0, null, k, ring, heard = s.now)
            }
        }
        val links = ArrayList<MapLink>()
        if (talks) {
            val done = HashSet<Pair<String, String>>()
            for (r in recent) {
                if (r.tx || r.to.isEmpty() || r.to == me) continue
                val a = places[r.from] ?: continue
                val c = places[r.to] ?: continue
                if (done.add(if (r.from < r.to) r.from to r.to else r.to to r.from)) links.add(MapData.link(a, c, Color(0xFFC8C8C8).copy(alpha = 0.7f * (1 - (now - r.ms).coerceIn(0, TALK).toFloat() / TALK) + 0.1f), 1.1f))
            }
        }
        if (home != null) {
            val mine = list.filter { it.heardMe && it.now }
            for (s in mine) places[s.call]?.let { links.add(MapData.link(home, it, HearsC.copy(alpha = 0.35f + 0.6f * strength(s.reported ?: -15)), 1.2f)) }
            val dim = if (rings.size <= 15) 1f else Math.pow(15.0 / rings.size, 0.65).toFloat()
            for (y in rings.values) if (mine.none { it.call == y.call }) {
                val p = places[y.call] ?: MapData.place(y.call, y.grid) ?: continue
                if (y.call !in places) marks.add(MapMark(y.call, p, HearsC, 1f, 0, null, strength(y.snr), heard = false))
                links.add(MapData.link(home, p, HearsC.copy(alpha = (0.35f + 0.6f * strength(y.snr)) * dim), 1.2f))
            }
            for (c in with) places[c]?.let { links.add(MapData.link(home, it, QsoC, 2.2f)) }
        }
        return MapScene(home, me.ifEmpty { "you" }, MapData.continent(me, Station.grid.value), marks, links)
    }
}

/** The JS8 map: full = the Map view, else Split's strip. A tap on a station opens its chat; it sends nothing. */
@Composable
internal fun Js8Map(modifier: Modifier, full: Boolean) {
    val state = Js8Stations.map
    val version by Js8.version
    val chat by Js8.chat.collectAsState()
    val psk by Ft8Heard.on.collectAsState()
    val heardYou by Ft8Heard.version
    val load = MapData.state
    val me = Spots.call.collectAsState().value
    val grid = Station.grid.collectAsState().value
    var tick by remember { mutableLongStateOf(0L) }
    LaunchedEffect(Unit) { while (true) { delay(if (Js8.called.values.any { SystemClock.elapsedRealtime() - it < 17_000 }) 500 else 4000); tick++ } }
    val hears = if (psk) Ft8Heard.shown(Js8.band(), Js8.me(), "JS8") else emptyList()
    val scene = remember(version, tick, me, grid, load, chat, psk, heardYou, Js8Stations.talks, Js8.ever) { Js8Stations.scene(tick % 2 == 0L, hears, chat) }
    LaunchedEffect(state.picked) { state.picked?.let { if (it != Js8.chat.value && (it in Js8.book.stations || it in Js8.book.ever)) Js8.pick(it) } }
    var switches by remember { mutableStateOf(false) }
    Box(modifier.clipToBounds()) {
        WorldMap(state, if (full) scene else scene.copy(marks = scene.marks.map { if (it.rank == 2) it else it.copy(label = null) }), bottom = if (full) LEGEND else 0, small = !full) { m ->
            val s = Js8.book.stations[m.id] ?: Js8.book.ever[m.id]
            val y = s?.takeIf { it.heardMe }?.let { "  hears you${it.reported?.let { r -> " ${Js8Text.db(r)} dB" } ?: ""}" } ?: hears.firstOrNull { it.call == m.id }?.let { "  hears you ${Js8Text.db(it.snr)} dB" } ?: ""
            val d = scene.home?.let { h -> MapData.distance(h, m.place).let { "  ${Js8.far(it.first)}  az ${it.second.roundToInt() % 360}" } } ?: ""
            "${m.id}${s?.let { "  ${Js8Text.db(it.snr)} dB" } ?: ""}$y  ${m.place.where}$d"
        }
        if (load == MapData.Load.FAILED) Text("The map couldn't be loaded.", color = Amb, fontSize = 13.sp, modifier = Modifier.align(Alignment.Center))
        if (full) {
            Column(Modifier.align(Alignment.TopEnd).padding(top = 6.dp, end = 8.dp), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(2.dp)) {
                val l = Js8.book.stations.values
                Status("JS8 ${Js8.freqName(Radio.freq.collectAsState().value)} · ${l.size} station${if (l.size == 1) "" else "s"} · ${l.count { it.heardMe }} hear you")
                if (psk) Status(when (Ft8Heard.state.collectAsState().value) {
                    LinkState.CONNECTED -> "PSK Reporter: ${hears.size} heard you · last 15 min"
                    LinkState.NEEDS_CALL -> "who hears me: set your callsign in Apps → My station"
                    LinkState.NO_INTERNET -> "who hears me: no internet"
                    LinkState.FAILED -> "PSK Reporter: no connection, trying again"
                    LinkState.CONNECTING -> "PSK Reporter: connecting"
                    LinkState.OFF -> "who hears me: not on a ham band"
                }, HearsC)
                if (scene.home == null && load == MapData.Load.READY) Status("Your callsign or grid is missing: Apps → My station", Amb)
            }
            if (chat.isNotEmpty() && !chat.startsWith("@")) Text("Talk to $chat", color = Color.White, fontSize = 13.sp, modifier = Modifier.align(Alignment.TopStart).padding(8.dp)
                .background(Color(0xE60A7A5E), androidx.compose.foundation.shape.RoundedCornerShape(10.dp)).clickable { Js8.setView(Js8.View.CHAT) }.padding(horizontal = 16.dp, vertical = 9.dp))
            Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(LEGEND.dp).background(Color(0xB3060A14)).padding(start = 10.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(13.dp)) {
                Key(CqSq, "CQ"); Key(CallingC, "calling you"); Key(OtherC, "heard"); Key(QsoC, "talking to you", line = true); Key(HearsC, "hears you", line = true)
                if (Js8Stations.talks) Key(Color(0xFFC8C8C8), "talking", line = true)
                Key(YouC, "you")
                Text("hollow: by callsign", color = Dim, fontSize = 10.sp, maxLines = 1)
                Spacer(Modifier.weight(1f))
                MapButtons(state, switches) { switches = !switches }
            }
            if (switches) MapSwitches({ switches = false }) { Toggle("Others talking", Js8Stations.talks, Modifier.fillMaxWidth(), sub = "lines") { Js8Stations.talks = it } }
        } else if (state.mode == MapMode.HAND) MapBack(state, Modifier.align(Alignment.BottomEnd))
    }
}
