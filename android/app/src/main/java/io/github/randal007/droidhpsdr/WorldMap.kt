// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.withContext
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.ln
import kotlin.math.roundToInt

/*
 * The apps' world map (docs/APPS-PLAN.md), shared by the apps that show stations on one (FT8 now; JS8 and WSPR later):
 * OpenX6100's GridTracker-style map, the base map drawn by its own code (apps/common/map, libdroidmap.so), the
 * stations, lines and labels here. An app hands over a MapScene. A finger drags it, two zoom, a tap picks a station.
 */

/** libdroidmap.so (apps/common/map/map_jni.cpp); only MapData calls it. */
internal object MapNative {
    init { System.loadLibrary("droidmap") }
    external fun load(map: ByteArray, cty: ByteArray): Boolean
    external fun place(call: String, grid: String): String
    external fun continent(call: String, grid: String): String
    external fun fit(lat: Double, lon: Double, pts: DoubleArray, w: Int, h: Int): DoubleArray
    external fun world(lon: Double, w: Int, h: Int): DoubleArray
    external fun path(lat1: Double, lon1: Double, lat2: Double, lon2: Double, n: Int): DoubleArray
    external fun distance(lat1: Double, lon1: Double, lat2: Double, lon2: Double): DoubleArray
    external fun render(lon: Double, merc: Double, px: Double, w: Int, h: Int, out: IntArray): Boolean
}

/** Where a station is. merc: its latitude as the map has it (Web Mercator y, in degrees). approx: by its callsign. */
data class MapPlace(val lat: Double, val lon: Double, val merc: Double, val approx: Boolean, val continent: String, val where: String)

/** The map's data (assets/map), loaded once, when a map is first shown. Main thread, but the loading. */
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
                fun file(n: String) = ctx.assets.open("map/$n").use { it.readBytes() }
                MapNative.load(file("js8_map.bin"), file("cty.dat"))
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

    /** The great circle from a to b, PATH + 1 points: longitude, merc, longitude, ...; longitudes run on past 180. */
    const val PATH = 48
    fun path(a: MapPlace, b: MapPlace): DoubleArray {
        if (paths.size > 1000) paths.clear()
        return paths.getOrPut("${a.lat},${a.lon},${b.lat},${b.lon}") { MapNative.path(a.lat, a.lon, b.lat, b.lon, PATH) }
    }

    /** km and the bearing from a to b */
    fun distance(a: MapPlace, b: MapPlace): Pair<Double, Double> = MapNative.distance(a.lat, a.lon, b.lat, b.lon).let { it[0] to it[1] }
}

/** A station's square. rank: the higher one is drawn over the lower and gets its label first. label: null = none. */
data class MapMark(val id: String, val place: MapPlace, val color: Color, val alpha: Float, val rank: Int, val label: Color?)
data class MapLink(val a: MapPlace, val b: MapPlace, val color: Color, val width: Float)
/** What an app shows: you, the stations, lines between places. continent: yours, "" unknown. */
data class MapScene(val home: MapPlace?, val homeLabel: String, val continent: String, val marks: List<MapMark>, val links: List<MapLink>)

/** A view: the longitude and merc in the middle, and pixels a degree of longitude. */
data class MapView(val lon: Double, val merc: Double, val px: Double)

/** AUTO: your continent while every station is on it, else all of them. HAND: moved by finger. */
enum class MapMode { WORLD, AUTO, CLOSE, HAND }

private fun turn(lon: Double): Double { var l = lon; while (l > 180) l -= 360; while (l < -180) l += 360; return l }

/** One map on the screen: its view, what draws it, the picked station. Kept by the app between showings. */
class WorldMapState(mode: MapMode = MapMode.AUTO) {
    var mode by mutableStateOf(mode)
    var picked by mutableStateOf<String?>(null)
    internal var size by mutableStateOf(IntSize.Zero)
    internal var view by mutableStateOf<MapView?>(null)
    internal class Base(val image: ImageBitmap, val view: MapView)
    internal var base by mutableStateOf<Base?>(null)
    private var viewSize = IntSize.Zero          // the size `view` was made for
    private var viewMode = MapMode.HAND          // and the mode

    internal fun x(v: MapView, lon: Double) = (turn(lon - v.lon) * v.px + size.width / 2.0).toFloat()
    internal fun y(v: MapView, merc: Double) = (-(merc - v.merc) * v.px + size.height / 2.0).toFloat()

    /** Never wider than the drawing can fill, never past the poles. */
    private fun kept(v: MapView): MapView {
        val px = v.px.coerceIn(size.width / 560.0, size.width / 8.0)
        val half = size.height / 2.0 / px
        return MapView(turn(v.lon), if (half >= 180) 0.0 else v.merc.coerceIn(half - 180, 180 - half), px)
    }

    /** The view the mode wants for the scene; bottom: pixels under the legend, kept free of stations. */
    private fun wanted(s: MapScene, bottom: Int): MapView {
        val w = size.width
        val h = maxOf(size.height - bottom, 1)
        val home = s.home
        if (mode == MapMode.WORLD || home == null) {
            val a = MapNative.world(home?.lon ?: 0.0, w, h)
            // a low strip can't hold it all: from Australia's north to Scandinavia
            return kept(if (a[2] < w / 560.0) MapView(a[0], 25.0, a[2]) else MapView(a[0], a[1] - bottom / 2.0 / a[2], a[2]))
        }
        val near = s.marks.filter { s.continent.isEmpty() || it.place.continent.isEmpty() || it.place.continent == s.continent }
        val show = if (mode == MapMode.AUTO) s.marks else near    // all near: the same either way
        val pts = DoubleArray(show.size * 2) { i -> show[i / 2].place.let { if (i % 2 == 0) it.lat else it.lon } }
        val a = MapNative.fit(home.lat, home.lon, pts, w, h)
        return kept(MapView(a[0], a[1] - bottom / 2.0 / a[2], a[2]))
    }

    /** Moves to what the mode wants. Stays where it is while every station shows and there's little to gain: the map
     *  mustn't jump at every slot. */
    internal suspend fun follow(s: MapScene, bottom: Int) {
        if (size.width <= 0 || size.height <= 0) return
        val now = view
        if (mode == MapMode.HAND && now != null) { if (viewSize != size) view = kept(now); viewSize = size; viewMode = mode; return }
        val to = wanted(s, bottom)
        if (now == null || viewSize != size) {
            view = to; viewSize = size; viewMode = mode
            return
        }
        if (viewMode == mode) {
            val m = size.height * 0.04f
            val inside = mode == MapMode.WORLD || s.marks.all { k ->
                (mode == MapMode.CLOSE && k.place.continent != s.continent) ||
                    x(now, k.place.lon) in m..size.width - m && y(now, k.place.merc) in m..size.height - bottom - m
            }
            val same = abs(ln(to.px / now.px)) < 0.03 && abs(turn(to.lon - now.lon)) * now.px < size.width * 0.03 &&
                abs(to.merc - now.merc) * now.px < size.height * 0.05
            if (same || (inside && to.px < now.px * 1.4 && mode != MapMode.WORLD)) return
        }
        viewMode = mode
        val dLon = turn(to.lon - now.lon)
        animate(0f, 1f, animationSpec = tween(450)) { t, _ ->
            view = MapView(turn(now.lon + dLon * t), now.merc + (to.merc - now.merc) * t, exp(ln(now.px) + ln(to.px / now.px) * t))
        }
    }

    internal fun byHand(at: Offset, pan: Offset, zoom: Float) {
        val v = view ?: return
        mode = MapMode.HAND
        val px = (v.px * zoom).coerceIn(size.width / 560.0, size.width / 8.0)
        val dx = at.x - size.width / 2.0
        val dy = at.y - size.height / 2.0
        // what was under the fingers stays under them
        view = kept(MapView(v.lon + dx / v.px - dx / px - pan.x / px, v.merc - dy / v.px + dy / px + pan.y / px, px))
    }

    /** A tap: the nearest square; where several are on one spot, the next one at every tap; nothing near: none picked. */
    internal fun tap(at: Offset, marks: List<MapMark>, reach: Float, together: Float) {
        val v = view ?: return
        fun far(m: MapMark) = hypot(x(v, m.place.lon) - at.x, y(v, m.place.merc) - at.y)
        val near = marks.minByOrNull(::far)?.takeIf { far(it) <= reach }
        if (near == null) { picked = null; return }
        val spot = marks.filter {
            hypot(x(v, it.place.lon) - x(v, near.place.lon), y(v, it.place.merc) - y(v, near.place.merc)) <= together
        }.sortedWith(compareByDescending<MapMark> { it.rank }.thenBy { it.id })
        picked = spot[(spot.indexOfFirst { it.id == picked } + 1) % spot.size].id
    }
}

private val Ocean = Color(0xFF232227)
private val You = Color(0xFFFF9D1A)

/** The map. detail: the picked station's line; bottom: dp at the bottom the app covers (its legend); labels: calls
 *  beside the squares that ask for one. */
@Composable
fun WorldMap(state: WorldMapState, scene: MapScene, modifier: Modifier = Modifier, bottom: Int = 0, square: Float = 8f, detail: (MapMark) -> String) {
    val ctx = LocalContext.current
    LaunchedEffect(Unit) { MapData.load(ctx) }
    val ready = MapData.state == MapData.Load.READY
    val size = state.size
    val density = androidx.compose.ui.platform.LocalDensity.current
    val bottomPx = with(density) { bottom.dp.roundToPx() }
    // where the stations are, not how old they are: that's all the view depends on
    val spots = scene.marks.map { it.place }.distinct()
    LaunchedEffect(ready, state.mode, size, bottomPx, spots, scene.home, scene.continent) { if (ready) state.follow(scene, bottomPx) }
    // the base map, drawn off the main thread for the newest view; the last one, moved and scaled, stands in meanwhile
    LaunchedEffect(ready, size) {
        if (!ready || size.width <= 0 || size.height <= 0) return@LaunchedEffect
        // three in turn: one on the screen, one that may still be on its way off it, one to draw in
        val maps = List(3) { Bitmap.createBitmap(size.width, size.height, Bitmap.Config.ARGB_8888) }
        val images = maps.map { it.asImageBitmap() }
        val px = IntArray(size.width * size.height)
        var i = 0
        snapshotFlow { state.view }.filterNotNull().conflate().collect { v ->
            withContext(Dispatchers.Default) {
                MapNative.render(v.lon, v.merc, v.px, size.width, size.height, px)
                maps[i].setPixels(px, 0, size.width, 0, 0, size.width, size.height)
            }
            state.base = WorldMapState.Base(images[i], v)
            i = (i + 1) % maps.size
        }
    }
    val text = rememberTextMeasurer(300)
    val now by rememberUpdatedState(scene)
    Canvas(
        modifier.fillMaxSize().onSizeChanged { state.size = it }
            .pointerInput(state) { detectTransformGestures { c, pan, zoom, _ -> state.byHand(c, pan, zoom) } }
            .pointerInput(state) { detectTapGestures { p -> state.tap(p, now.marks, 26.dp.toPx(), 5.dp.toPx()) } },
    ) {
        drawRect(Ocean)
        val v = state.view ?: return@Canvas
        if (state.size != IntSize(this.size.width.toInt(), this.size.height.toInt())) return@Canvas
        clipRect {
            state.base?.let { b ->
                val k = v.px / b.view.px
                val w = b.image.width * k
                val h = b.image.height * k
                drawImage(b.image, srcOffset = IntOffset.Zero, srcSize = IntSize(b.image.width, b.image.height),
                    dstOffset = IntOffset((state.x(v, b.view.lon) - w / 2).roundToInt(), (state.y(v, b.view.merc) - h / 2).roundToInt()),
                    dstSize = IntSize(w.roundToInt(), h.roundToInt()), filterQuality = FilterQuality.Low)
            }
            for (l in scene.links) {
                val p = MapData.path(l.a, l.b)
                // in one piece from the first point on, wherever the line goes
                val x0 = state.x(v, p[0])
                val path = Path()
                for (i in 0..MapData.PATH) {
                    val x = (x0 + (p[2 * i] - p[0]) * v.px).toFloat()
                    val y = state.y(v, p[2 * i + 1])
                    if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
                }
                drawPath(path, l.color, style = Stroke(l.width.dp.toPx()))
            }
            // a square grows with its grid square when zoomed in
            val sq = (v.px * 1.1).toFloat().coerceIn(square.dp.toPx(), 2 * square.dp.toPx())
            val taken = ArrayList<Rect>()
            fun mark(c: Offset, color: Color, alpha: Float, side: Float, hollow: Boolean) {
                val at = Offset(c.x - side / 2, c.y - side / 2)
                val rim = 1.dp.toPx()
                if (hollow) {
                    drawRect(Color.Black.copy(alpha = 0.6f * alpha), at, Size(side, side), style = Stroke(4 * rim))
                    drawRect(color.copy(alpha = alpha), at, Size(side, side), style = Stroke(2 * rim))
                } else {
                    drawRect(Color.Black.copy(alpha = 0.6f * alpha), Offset(at.x - rim, at.y - rim), Size(side + 2 * rim, side + 2 * rim))
                    drawRect(color.copy(alpha = alpha), at, Size(side, side))
                }
                taken.add(Rect(at, Size(side, side)))
            }
            fun at(p: MapPlace) = Offset(state.x(v, p.lon), state.y(v, p.merc))
            fun seen(c: Offset) = c.x > -sq && c.y > -sq && c.x < this.size.width + sq && c.y < this.size.height + sq
            /** beside the square where it's free: right, left, under, over */
            fun label(c: Offset, t: String, color: Color, sp: Float, force: Boolean) {
                val m = text.measure(t, TextStyle(color, sp.sp, FontWeight.Bold, shadow = Shadow(Color.Black, blurRadius = 5f)), maxLines = 1)
                val w = m.size.width.toFloat()
                val h = m.size.height.toFloat()
                val gap = sq / 2 + 3.dp.toPx()
                val spots = listOf(Offset(c.x + gap, c.y - h / 2), Offset(c.x - gap - w, c.y - h / 2),
                    Offset(c.x - w / 2, c.y + gap), Offset(c.x - w / 2, c.y - gap - h))
                val free = spots.firstOrNull { o ->
                    val r = Rect(o, Size(w, h))
                    r.left >= 0 && r.right <= this.size.width && r.top >= 0 && r.bottom <= this.size.height - bottomPx && taken.none { it.overlaps(r) }
                } ?: if (force) spots[0] else return
                taken.add(Rect(free, Size(w, h)))
                drawText(m, topLeft = free)
            }
            val shown = scene.marks.sortedBy { it.rank }.map { it to at(it.place) }.filter { seen(it.second) }
            for ((m, c) in shown) mark(c, m.color, m.alpha, sq, m.place.approx)
            val home = scene.home?.let(::at)
            if (home != null) mark(home, You, 1f, sq + 2.dp.toPx(), scene.home.approx)
            // the picked one: a red box, its line on a dark red one, under it (over it at the bottom)
            val pick = shown.firstOrNull { it.first.id == state.picked }
            if (pick != null) {
                val (m, c) = pick
                val b = sq + 10.dp.toPx()
                drawRect(Color(0xFFFF3B30), Offset(c.x - b / 2, c.y - b / 2), Size(b, b), style = Stroke(2.dp.toPx()))
                val t = text.measure(detail(m), TextStyle(Color.White, 12.sp, FontWeight.Bold), maxLines = 1)
                val w = t.size.width + 14.dp.toPx()
                val h = t.size.height + 4.dp.toPx()
                val x = (c.x - w / 2).coerceIn(0f, maxOf(this.size.width - w, 0f))
                val under = c.y + b / 2 + 3.dp.toPx()
                val y = if (under + h <= this.size.height - bottomPx) under else c.y - b / 2 - 3.dp.toPx() - h
                drawRoundRect(Color(0xF07A1414), Offset(x, y), Size(w, h), CornerRadius(3.dp.toPx()))
                drawText(t, topLeft = Offset(x + 7.dp.toPx(), y + 2.dp.toPx()))
                taken.add(Rect(Offset(x, y), Size(w, h)))
            }
            if (home != null) label(home, scene.homeLabel, You, 13f, true)
            for ((m, c) in shown.asReversed()) if (m.label != null && m.id != state.picked) label(c, m.id, m.label, 11f, false)
        }
    }
}
