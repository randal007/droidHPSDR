// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.ln

/*
 * The apps' world map (docs/APPS-PLAN.md), shared by the apps that show stations on one (FT8 now; JS8 and WSPR later):
 * the Earth as it is now, drawn by the GPU (MapGl.kt); where stations are is OpenX6100's code (apps/common/map,
 * libdroidmap.so). An app hands over a MapScene. One finger moves the map; two zoom and move it, and both up or down
 * together lay it back or stand it up; a tap picks a station (Randal, 2026-12-21).
 */

/** libdroidmap.so (apps/common/map/map_jni.cpp); only MapData calls it. */
internal object MapNative {
    init { System.loadLibrary("droidmap") }
    external fun load(cty: ByteArray): Boolean
    external fun place(call: String, grid: String): String
    external fun continent(call: String, grid: String): String
    external fun country(call: String): String
    external fun fit(lat: Double, lon: Double, pts: DoubleArray, w: Int, h: Int): DoubleArray
    external fun world(lon: Double, w: Int, h: Int): DoubleArray
    external fun path(lat1: Double, lon1: Double, lat2: Double, lon2: Double, n: Int): DoubleArray
    external fun distance(lat1: Double, lon1: Double, lat2: Double, lon2: Double): DoubleArray
}

/** Where a station is. merc: its latitude as the map has it (Web Mercator y, in degrees). approx: by its callsign. */
data class MapPlace(val lat: Double, val lon: Double, val merc: Double, val approx: Boolean, val continent: String, val where: String)

/** The country file (assets/map), loaded once, when a map is first shown. Main thread, but the loading. */
object MapData {
    enum class Load { NO, READY, FAILED }
    var state by mutableStateOf(Load.NO)
        private set
    private val places = HashMap<String, MapPlace?>()
    private val paths = HashMap<String, DoubleArray>()

    suspend fun load(ctx: Context) {
        if (state != Load.NO) return
        val ok = withContext(Dispatchers.IO) {
            runCatching {
                MapNative.load(ctx.assets.open("map/cty.dat").use { it.readBytes() })
            }.getOrElse { android.util.Log.e("droidHPSDR", "map: $it"); false }
        }
        state = if (ok) Load.READY else Load.FAILED
    }

    fun place(call: String, grid: String): MapPlace? {
        if (state != Load.READY) return null
        if (places.size > 4000) places.clear()
        return places.getOrPut("$call|$grid") {
            val f = MapNative.place(call, grid).split('\t')
            if (f.size < 6) null else MapPlace(f[0].toDouble(), f[1].toDouble(), f[2].toDouble(), f[3] == "1", f[4], f[5])
        }
    }

    fun continent(call: String, grid: String): String = if (state == Load.READY) MapNative.continent(call, grid) else ""

    /** The country of a callsign, as the country file counts them (Hawaii is one); "" unknown. */
    fun country(call: String): String {
        if (state != Load.READY) return ""
        if (countries.size > 4000) countries.clear()
        return countries.getOrPut(call) { MapNative.country(call).let { SHORT[it] ?: it } }
    }
    private val countries = HashMap<String, String>()
    private val SHORT = mapOf("United States" to "USA", "Fed. Rep. of Germany" to "Germany", "European Russia" to "Russia (EU)", "Asiatic Russia" to "Russia (AS)")

    /** The great circle from a to b, PATH + 1 points: longitude, merc, longitude, ...; longitudes run on past 180. */
    const val PATH = 48
    fun path(a: MapPlace, b: MapPlace): DoubleArray {
        if (paths.size > 1000) paths.clear()
        return paths.getOrPut("${a.lat},${a.lon},${b.lat},${b.lon}") { MapNative.path(a.lat, a.lon, b.lat, b.lon, PATH) }
    }

    fun link(a: MapPlace, b: MapPlace, color: Color, width: Float) = distance(a, b).let { (km, az) ->
        MapLink(path(a, b), km / 6371.0, color, width, ((km * 0.0137 + az * 0.071) % 1.0))
    }

    /** km and the bearing from a to b */
    fun distance(a: MapPlace, b: MapPlace): Pair<Double, Double> = MapNative.distance(a.lat, a.lon, b.lat, b.lon).let { it[0] to it[1] }
}

/** A station. rank: the higher one is drawn over the lower and gets its label first; over 0 it's drawn bigger. label:
 *  its colour, null = none. strength: its signal, 0..1. ring: a ring round it in that colour. heard:
 *  received here (it warms the heat map). */
data class MapMark(val id: String, val place: MapPlace, val color: Color, val alpha: Float, val rank: Int, val label: Color?,
                   val strength: Float = 0.5f, val ring: Color? = null, val heard: Boolean = true)
/** A path (MapData.link). angle: how far round the Earth it goes, radians; phase: where its moving light starts. */
class MapLink(val path: DoubleArray, val angle: Double, val color: Color, val width: Float, val phase: Double)
/** What an app shows: you, the stations, lines between places. continent: yours, "" unknown. */
data class MapScene(val home: MapPlace?, val homeLabel: String, val continent: String, val marks: List<MapMark>, val links: List<MapLink>)

/** AUTO: your continent while every station is on it, else all of them. HAND: moved by finger. */
enum class MapMode { WORLD, AUTO, CLOSE, HAND }

/** How every map looks, kept on the phone: what shows, and how far it lies back. */
object MapLook {
    private var prefs: SharedPreferences? = null
    var layers by mutableStateOf(MapLayers())
        private set
    var tilt by mutableStateOf(MapView.BACK)
        private set

    fun init(ctx: Context) {
        if (prefs != null) return
        val p = ctx.getSharedPreferences("map", Context.MODE_PRIVATE)
        prefs = p
        layers = MapLayers(p.getBoolean("heat", false), p.getBoolean("columns", false), p.getBoolean("motion", true))
        tilt = p.getFloat("tilt", MapView.BACK.toFloat()).toDouble().coerceIn(MapView.LOW, MapView.FLAT)
    }

    fun set(l: MapLayers) {
        layers = l
        prefs?.edit()?.putBoolean("heat", l.heat)?.putBoolean("columns", l.columns)?.putBoolean("motion", l.motion)?.apply()
    }

    /** Nearly flat is flat. */
    fun lay(t: Double) {
        tilt = if (t > 84) MapView.FLAT else t.coerceIn(MapView.LOW, MapView.FLAT)
        prefs?.edit()?.putFloat("tilt", tilt.toFloat())?.apply()
    }
}

/** One map on the screen: its view, the picked station. Kept by the app between showings. */
class WorldMapState(mode: MapMode = MapMode.AUTO) {
    var mode by mutableStateOf(mode)
    var picked by mutableStateOf<String?>(null)
    internal var size by mutableStateOf(IntSize.Zero)
    internal var view by mutableStateOf<MapView?>(null)
    internal var touched by mutableStateOf(false)          // fingers on it: nothing else moves it
    private var viewSize = IntSize.Zero          // the size `view` was made for
    private var viewMode = MapMode.HAND          // and the mode

    /** The view the mode wants for the scene; bottom: pixels under the legend, kept free of stations. */
    private fun wanted(s: MapScene, bottom: Int): MapView {
        val w = size.width
        val h = maxOf(size.height - bottom, 1)
        val home = s.home
        val tilt = MapLook.tilt
        if (mode == MapMode.WORLD || home == null) {
            val a = MapNative.world(home?.lon ?: 0.0, w, h)
            // laid back: picture WM14's view
            if (tilt < 80) return keptView(MapView(a[0], 22.0, w / 328.0, tilt), w, size.height)
            // a low strip can't hold it all: from Australia's north to Scandinavia
            return keptView((if (a[2] < w / 560.0) MapView(a[0], 25.0, a[2]) else MapView(a[0], a[1] - bottom / 2.0 / a[2], a[2])).copy(tilt = tilt), w, size.height)
        }
        val near = s.marks.filter { s.continent.isEmpty() || it.place.continent.isEmpty() || it.place.continent == s.continent }
        val show = if (mode == MapMode.AUTO) s.marks else near    // all near: the same either way
        val pts = DoubleArray(show.size * 2) { i -> show[i / 2].place.let { if (i % 2 == 0) it.lat else it.lon } }
        val a = MapNative.fit(home.lat, home.lon, pts, w, h)
        val flat = MapView(a[0], a[1] - bottom / 2.0 / a[2], a[2])
        val all = DoubleArray(show.size * 2 + 2) { i -> (if (i < 2) home else show[i / 2 - 1].place).let { if (i % 2 == 0) it.lon else it.merc } }
        return keptView(laidBack(flat, tilt, all, w, size.height, bottom), w, size.height)
    }

    /** Moves to what the mode wants. Stays where it is while every station shows and there's little to gain: the map
     *  mustn't jump at every slot. */
    internal suspend fun follow(s: MapScene, bottom: Int) {
        if (size.width <= 0 || size.height <= 0 || touched) return
        val now = view
        val tilt = MapLook.tilt
        val to = when {
            mode != MapMode.HAND || now == null -> wanted(s, bottom)
            viewSize != size -> { view = keptView(now, size.width, size.height); viewSize = size; viewMode = mode; return }
            else -> keptView(now.copy(tilt = tilt), size.width, size.height)
        }
        if (now == null || viewSize != size) {
            view = to; viewSize = size; viewMode = mode
            return
        }
        val leaning = abs(tilt - now.tilt) > 0.5
        if (viewMode == mode && !leaning) {
            if (mode == MapMode.HAND) return
            val m = size.height * 0.04
            val cam = MapCamera(now, size.width, size.height)
            val p = DoubleArray(3)
            val inside = mode == MapMode.WORLD || s.marks.all { k ->
                (mode == MapMode.CLOSE && k.place.continent != s.continent) || cam.project(k.place.lon, k.place.merc, 0.0, p) &&
                    p[0] in m..size.width - m && p[1] in m..size.height - bottom - m
            }
            val same = abs(ln(to.px / now.px)) < 0.03 && abs(turn(to.lon - now.lon)) * now.px < size.width * 0.03 &&
                abs(to.merc - now.merc) * now.px < size.height * 0.05
            if (same || (inside && to.px < now.px * 1.4 && mode != MapMode.WORLD)) return
        }
        val dLon = turn(to.lon - now.lon)
        animate(0f, 1f, animationSpec = tween(650)) { t, _ ->
            if (!touched) view = MapView(turn(now.lon + dLon * t), now.merc + (to.merc - now.merc) * t, exp(ln(now.px) + ln(to.px / now.px) * t),
                now.tilt + (to.tilt - now.tilt) * t)
        }
        viewMode = mode          // there; stopped on the way (a touch), it's still to go
    }

    /** A tap: the nearest station; where several are on one spot, the next one at every tap; nothing near: none picked. */
    internal fun tap(at: Offset, marks: List<MapMark>, reach: Float, together: Float) {
        val cam = MapCamera(view ?: return, size.width, size.height)
        val p = DoubleArray(3)
        val all = marks.mapNotNull { m -> if (cam.project(m.place.lon, m.place.merc, 0.0, p)) m to Offset(p[0].toFloat(), p[1].toFloat()) else null }
        fun far(a: Offset, b: Offset) = hypot(a.x - b.x, a.y - b.y)
        // the top of a column, where its name is, counts too
        val tops = if (!MapLook.layers.columns) emptyList() else marks.mapNotNull { m ->
            if (cam.project(m.place.lon, m.place.merc, columnTop(m.strength, cam), p)) m.id to Offset(p[0].toFloat(), p[1].toFloat()) else null }
        val near = all.minByOrNull { far(it.second, at) }?.takeIf { far(it.second, at) <= reach }
            ?: tops.minByOrNull { far(it.second, at) }?.takeIf { far(it.second, at) <= reach }?.let { t -> all.firstOrNull { it.first.id == t.first } }
        if (near == null) { picked = null; return }
        val spot = all.filter { far(it.second, near.second) <= together }.map { it.first }.sortedWith(compareByDescending<MapMark> { it.rank }.thenBy { it.id })
        picked = spot[(spot.indexOfFirst { it.id == picked } + 1) % spot.size].id
    }
}

/** One finger moves, two zoom and move or tilt, a tap picks. */
private suspend fun PointerInputScope.mapFingers(state: WorldMapState, tap: (Offset) -> Unit) = awaitEachGesture {
    val slop = viewConfiguration.touchSlop
    val first = awaitFirstDown()
    val began = first.uptimeMillis
    var many = false            // there was a second finger
    var moving = false
    var two = Two.NOT_YET
    var hold: DoubleArray? = null          // the ground under the finger(s): longitude, merc
    var span0 = 0f; var px0 = 0.0; var tilt0 = 0.0
    var starts = emptyMap<androidx.compose.ui.input.pointer.PointerId, Offset>()
    var ids = setOf(first.id)
    fun take(v: MapView, p: Offset) { hold = reach(v, p.x.toDouble(), p.y.toDouble(), state.size.width, state.size.height).let { doubleArrayOf(v.lon + it[0], v.merc + it[1]) } }
    fun put(p: Offset, px: Double) {
        val v = state.view ?: return
        val g = hold ?: return
        state.mode = MapMode.HAND
        state.view = held(v, g[0], g[1], px, p.x.toDouble(), p.y.toDouble(), state.size.width, state.size.height)
    }
    var from = first.position              // where the one finger on it began
    state.view?.let { take(it, from) }
    try {
        while (true) {
            val e = awaitPointerEvent()
            val down = e.changes.filter { it.pressed }
            if (down.isEmpty()) {
                if (!many && !moving && e.changes.first().uptimeMillis - began < 400) tap(first.position)
                break
            }
            val v = state.view ?: continue
            val now = down.map { it.id }.toSet()
            if (now != ids) {                                    // a finger more or less: hold the ground afresh
                ids = now
                if (down.size >= 2) {
                    many = true
                    state.touched = true
                    if (two != Two.TILT) two = Two.NOT_YET
                    starts = down.take(2).associate { it.id to it.position }
                    span0 = (down[0].position - down[1].position).getDistance()
                    px0 = v.px; tilt0 = v.tilt
                    take(v, (down[0].position + down[1].position) / 2f)
                } else { from = down[0].position; take(v, from) }
            }
            if (down.size >= 2) {
                val a = down[0]; val b = down[1]
                val da = a.position - (starts[a.id] ?: a.position)
                val db = b.position - (starts[b.id] ?: b.position)
                val span = (a.position - b.position).getDistance()
                if (two == Two.NOT_YET) {
                    two = twoFingers(da.x, da.y, db.x, db.y, span0, span, slop)
                    if (two == Two.ZOOM) { span0 = span; take(v, (a.position + b.position) / 2f) }      // from here on: no jump
                    if (two == Two.TILT) starts = mapOf(a.id to a.position, b.id to b.position)
                } else if (two == Two.TILT) {
                    // up lays it back: the whole way in 220 dp
                    val t = tilt0 + (da.y + db.y) / 2 / 220.dp.toPx() * (MapView.FLAT - MapView.LOW)
                    state.view = keptView(v.copy(tilt = t), state.size.width, state.size.height)
                } else put((a.position + b.position) / 2f, px0 * span / maxOf(span0, 1f))
            } else if (two != Two.TILT) {
                val p = down[0].position
                // after a zoom it goes on at once; else, one or two fingers resting on it don't move it (code review)
                if (!moving && two != Two.ZOOM && (p - from).getDistance() > slop) { moving = true; state.touched = true; take(v, p) }
                if (moving || two == Two.ZOOM) put(p, v.px)
            }
            e.changes.forEach { it.consume() }
        }
    } finally {
        if (two == Two.TILT) state.view?.let { MapLook.lay(it.tilt) }
        state.touched = false
    }
}

/** The map. detail: the picked station's line; bottom: dp at the bottom the app covers (its legend); small: a strip. */
@Composable
fun WorldMap(state: WorldMapState, scene: MapScene, modifier: Modifier = Modifier, bottom: Int = 0, small: Boolean = false, detail: (MapMark) -> String) {
    val ctx = LocalContext.current
    remember { MapLook.init(ctx.applicationContext) }
    LaunchedEffect(Unit) { MapData.load(ctx) }
    val ready = MapData.state == MapData.Load.READY
    val density = LocalDensity.current
    val bottomPx = with(density) { bottom.dp.roundToPx() }
    var failed by remember { mutableStateOf<String?>(null) }
    // where the stations are, not how old they are: that's all the view depends on
    val spots = scene.marks.map { it.place }.distinct()
    LaunchedEffect(ready, state.mode, state.size, state.touched, MapLook.tilt, bottomPx, spots, scene.home, scene.continent) {
        if (ready) state.follow(scene, bottomPx)
    }
    val layers = MapLook.layers
    // where signals come from: only when it shows, and not on the main thread
    val warm = if (layers.heat) scene.marks.filter { it.heard }.map { Triple(it.place.lat, it.place.lon, it.strength) } else null
    val heat by produceState<ByteArray?>(null, warm) {
        value = if (warm == null) null else withContext(Dispatchers.Default) {
            heatMap(DoubleArray(warm.size * 3) { i -> warm[i / 3].let { (a, b, c) -> when (i % 3) { 0 -> a; 1 -> b; else -> maxOf(c, 0.15f).toDouble() } } })
        }
    }
    val gl = remember { MapGlView(ctx) { why: String? -> android.os.Handler(android.os.Looper.getMainLooper()).post { failed = why } } }
    val now by rememberUpdatedState(scene)
    val text by rememberUpdatedState(scene.marks.firstOrNull { it.id == state.picked }?.let(detail) ?: "")
    val under by rememberUpdatedState(bottomPx)
    val strip by rememberUpdatedState(small)
    LaunchedEffect(gl) {
        snapshotFlow { state.view?.let { MapFrame(it, now, state.picked, text, MapLook.layers, heat, under, density.density, strip) } }
            .collect { if (it != null) gl.show(it) }
    }
    // the moving lights, 30 times a second; without them, once in a while for the sun
    LaunchedEffect(gl, layers.motion) { while (true) { delay(if (layers.motion) 33 else 20_000); gl.requestRender() } }
    Box(modifier.onSizeChanged { state.size = it }) {
        AndroidView(factory = { gl }, modifier = Modifier.fillMaxSize())
        Box(Modifier.fillMaxSize().pointerInput(state) { mapFingers(state) { p -> state.tap(p, now.marks, 26.dp.toPx(), 5.dp.toPx()) } })
        if (failed != null) Text("The map couldn't be drawn.", color = Amb, fontSize = 13.sp, modifier = Modifier.align(Alignment.Center))
    }
}
