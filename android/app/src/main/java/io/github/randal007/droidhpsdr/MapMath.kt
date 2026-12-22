// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.acos
import kotlin.math.asin
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

/*
 * The world map's sums (WorldMap.kt, MapGl.kt): the camera over the laid-back map, what two fingers mean, the sun, the
 * heat map. Nothing of Android in here: tested on the PC (./gradlew mapTest).
 */

internal const val RAD = PI / 180

/** A longitude brought to -180..180. */
internal fun turn(lon: Double): Double {
    val l = (lon + 180) % 360
    return (if (l < 0) l + 360 else l) - 180
}

/** 0..1 as v goes from a to b, eased. */
internal fun smooth(a: Double, b: Double, v: Double): Double { val t = ((v - a) / (b - a)).coerceIn(0.0, 1.0); return t * t * (3 - 2 * t) }

/** A view: the longitude and merc (latitude as Web Mercator y, in degrees) in the middle of the screen, pixels a degree
 *  there, and how the map lies: 90 = flat, seen from straight above; less = laid back. */
data class MapView(val lon: Double, val merc: Double, val px: Double, val tilt: Double = FLAT) {
    companion object {
        const val FLAT = 90.0
        const val LOW = 22.0        // the furthest it lies back
        const val BACK = 34.0       // what the 3D button gives (picture WM14)
    }
}

/**
 * The camera of a view on a w x h screen. The ground is the Web Mercator map in degrees, up is out of it, in the same
 * degrees. The shader has the same sums (MapGl.kt): what's drawn in Compose's place and what a finger touches agree.
 */
internal class MapCamera(val v: MapView, val w: Int, val h: Int) {
    val f = focal(w)
    val dist = f / v.px                          // from the eye to the middle, degrees
    val c = cos(v.tilt * RAD)
    val s = sin(v.tilt * RAD)
    /** how much things stand up: nothing on the flat map, and no higher than the camera when it's close */
    val lift = smooth(88.0, 62.0, v.tilt) * min(1.0, dist / 170.0)

    /** Screen x, y and the depth (over 0: in front of the eye) of a place z over the ground, into out. The longitude
     *  is taken within half a turn of the middle. */
    fun project(lon: Double, merc: Double, z: Double, out: DoubleArray): Boolean = projectX(turn(lon - v.lon), merc, z, out)

    /** The same for a longitude counted from the middle's, whole turns kept. */
    fun projectX(dx: Double, merc: Double, z: Double, out: DoubleArray): Boolean {
        val dy = merc - v.merc
        val depth = dist + dy * c - z * s
        out[2] = depth
        if (depth < dist * NEAR) return false
        out[0] = w / 2.0 + f * dx / depth
        out[1] = h / 2.0 - f * (dy * s + z * c) / depth
        return true
    }

    /** The ground under a point of the screen (longitude not brought to -180..180); null at the sky. */
    fun ground(x: Double, y: Double): DoubleArray? {
        val a = (x - w / 2.0) / f
        val b = (h / 2.0 - y) / f
        val down = s - b * c
        if (down < 0.02) return null
        val t = dist * s / down
        if (t > dist * 12) return null
        return doubleArrayOf(v.lon + a * t, v.merc - dist * c + t * (c + b * s))
    }

    companion object {
        const val NEAR = 0.06
        fun focal(w: Int) = 0.51 * w
    }
}

/** Where a finger holds the ground, from the middle of the screen, in map degrees: far up on a laid-back map, where a
 *  pixel is a continent, as if it were nearer. */
internal fun reach(v: MapView, x: Double, y: Double, w: Int, h: Int): DoubleArray {
    val cam = MapCamera(v, w, h)
    val a = (x - w / 2.0) / cam.f
    // down = s - b c: not less than what puts the ground 2.2 times as far as the middle
    val b = if (cam.c < 1e-6) (h / 2.0 - y) / cam.f else min((h / 2.0 - y) / cam.f, (cam.s - cam.s / 2.2) / cam.c)
    val t = cam.dist * cam.s / (cam.s - b * cam.c)
    return doubleArrayOf(a * t, -cam.dist * cam.c + t * (cam.c + b * cam.s))
}

/** The view that has the held place (longitude, merc) under the finger at x, y, at another scale. */
internal fun held(v: MapView, lon: Double, merc: Double, px: Double, x: Double, y: Double, w: Int, h: Int): MapView {
    val at = v.copy(px = px.coerceIn(w / 560.0, w / 8.0))
    val r = reach(at, x, y, w, h)
    return keptView(at.copy(lon = lon - r[0], merc = merc - r[1]), w, h)
}

/** What a pair of fingers is doing. */
enum class Two { NOT_YET, TILT, ZOOM }

/** Both the same way up or down, and about as far: tilt. Anything else: zoom and move. slop: pixels before it counts. */
internal fun twoFingers(ax: Float, ay: Float, bx: Float, by: Float, spanBefore: Float, spanNow: Float, slop: Float): Two {
    val far = max(max(abs(ax), abs(ay)), max(abs(bx), abs(by)))
    if (far < slop) return Two.NOT_YET
    val my = (ay + by) / 2
    val mx = (ax + bx) / 2
    val together = ay * by > 0 && min(abs(ay), abs(by)) > 0.35f * max(abs(ay), abs(by))
    if (together && abs(my) > 1.3f * abs(mx) && abs(spanNow - spanBefore) < 0.6f * abs(my)) return Two.TILT
    // one finger often starts before the other: a little more before it's called a zoom
    return if (far < 2 * slop && abs(spanNow - spanBefore) < 1.5f * slop && abs(my) > abs(mx)) Two.NOT_YET else Two.ZOOM
}

/** Never wider than the drawing can fill, never past the poles. */
internal fun keptView(v: MapView, w: Int, h: Int): MapView {
    val px = v.px.coerceIn(w / 560.0, w / 8.0)
    val tilt = v.tilt.coerceIn(MapView.LOW, MapView.FLAT)
    val half = min(h / 2.0 / px, 180.0)
    // laid back, the far edge of the world may come into view (the sky begins there); flat, it may not
    val top = 180 - half * smooth(50.0, 88.0, tilt)
    return MapView(turn(v.lon), if (half >= 180) 0.0 else v.merc.coerceIn(min(half - 180, 0.0), max(top, 0.0)), px, tilt)
}

/** The view v (made to show pts) laid back by tilt, or flat, so that they really show, with room round them: pts = lon, merc pairs; bottom =
 *  pixels at the bottom that are covered. */
internal fun laidBack(v: MapView, tilt: Double, pts: DoubleArray, w: Int, h: Int, bottom: Int): MapView {
    var now = v.copy(tilt = tilt)
    if (pts.size < 2) return now
    val p = DoubleArray(3)
    val left = w * 0.07
    val top = h * if (tilt > 80) 0.10 else 0.16
    val wide = w - 2 * left
    val high = h - bottom - h * 0.08 - top
    repeat(40) {
        val cam = MapCamera(now, w, h)
        var x0 = 1e9; var x1 = -1e9; var y0 = 1e9; var y1 = -1e9
        var behind = false
        for (i in 0 until pts.size / 2) {
            if (!cam.project(pts[2 * i], pts[2 * i + 1], 0.0, p)) { behind = true; continue }
            x0 = min(x0, p[0]); x1 = max(x1, p[0]); y0 = min(y0, p[1]); y1 = max(y1, p[1])
        }
        if (behind) { now = now.copy(px = now.px * 0.8); return@repeat }
        val k = min(wide / max(x1 - x0, 1.0), high / max(y1 - y0, 1.0)).coerceIn(0.85, 1.12)
        val a = cam.ground((x0 + x1) / 2, (y0 + y1) / 2)
        val b = cam.ground(left + wide / 2, top + high / 2)
        val dl = if (a != null && b != null) a[0] - b[0] else 0.0
        val dm = if (a != null && b != null) a[1] - b[1] else 0.0
        now = MapView(turn(now.lon + dl), (now.merc + dm).coerceIn(-150.0, 150.0), min(now.px * k, v.px * 1.15), tilt)
    }
    // flat, a low strip can't hold it all: one world wide, more of your side of it (the first point is you)
    if (tilt > 80 && now.px < w / 400.0) now = now.copy(px = w / 400.0, merc = if (h < 0.25 * w) pts[1] * 0.6 else now.merc)
    return now
}

/** Where the sun is overhead (latitude, longitude) at a time (UTC, ms); good to a fraction of a degree. */
internal fun sunAt(ms: Long): Pair<Double, Double> {
    val d = ms / 86_400_000.0 - 10957.5                       // days from noon, 2000-01-01
    val g = (357.529 + 0.98560028 * d) * RAD                  // the Almanac's short formula
    val q = 280.459 + 0.98564736 * d
    val l = (q + 1.915 * sin(g) + 0.020 * sin(2 * g)) * RAD
    val e = 23.439 * RAD
    val lat = asin(sin(e) * sin(l)) / RAD
    val ra = atan2(cos(e) * sin(l), cos(l)) / RAD
    return lat to turn(ra - (280.46062 + 360.98564737 * d) % 360)
}

/** A place on the ball. */
internal fun ball(lat: Double, lon: Double) = doubleArrayOf(cos(lat * RAD) * cos(lon * RAD), cos(lat * RAD) * sin(lon * RAD), sin(lat * RAD))

/** Where signals come from: a 360 x 180 picture (row 0 = the north pole, column 0 = 180 west), 0..255. Each station
 *  warms what's within some 700 km, by how strong it is; pts = lat, lon, strength (0..1) for each. */
internal const val HEAT_W = 360
internal const val HEAT_H = 180
internal fun heatMap(pts: DoubleArray): ByteArray {
    val sum = FloatArray(HEAT_W * HEAT_H)
    val wide = 24.0                                             // degrees: nothing left to add beyond
    for (i in 0 until pts.size / 3) {
        val la = pts[3 * i]; val lo = pts[3 * i + 1]; val k = pts[3 * i + 2]
        val p = ball(la, lo)
        for (r in max(0, floor(90 - la - wide).toInt())..min(HEAT_H - 1, floor(90 - la + wide).toInt())) {
            val lat = 89.5 - r
            // how far round at this latitude; near a pole, all the way
            val edge = min(90.0, max(abs(lat), abs(la)) + wide / 2)
            val half = if (edge > 80) 180 else min(180, (wide / cos(edge * RAD)).toInt() + 1)
            val cl = cos(lat * RAD); val sl = sin(lat * RAD)
            val at = floor(lo + 180).toInt()
            for (c in at - half until at + half) {
                val lon = (c - 179.5) * RAD
                val dot = cl * cos(lon) * p[0] + cl * sin(lon) * p[1] + sl * p[2]
                val a = acos(dot.coerceIn(-1.0, 1.0)) / RAD
                if (a < wide) sum[r * HEAT_W + Math.floorMod(c, HEAT_W)] += (k * exp(-a * a / 90)).toFloat()
            }
        }
    }
    return ByteArray(sum.size) { ((1 - exp(-sum[it] * 0.9)) * 255 + 0.5).toInt().toByte() }
}
