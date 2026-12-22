// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import kotlin.math.abs
import kotlin.math.hypot

/** The world map's sums on the PC: cd android; ./gradlew mapTest */
fun main() {
    var bad = 0
    var all = 0
    fun check(ok: Boolean, what: String) { all++; if (!ok) { bad++; println("FAIL $what") } }
    val w = 2955; val h = 1095
    val p = DoubleArray(3)

    // the flat map: plain Web Mercator
    val flat = MapView(-123.0, 57.0, 8.0)
    MapCamera(flat, w, h).project(-113.0, 67.0, 0.0, p)
    check(abs(p[0] - (w / 2.0 + 80)) < 1e-6 && abs(p[1] - (h / 2.0 - 80)) < 1e-6, "flat: ${p[0]}, ${p[1]}")
    check(MapCamera(flat, w, h).lift == 0.0, "nothing stands up on the flat map")
    // there and back, at every tilt
    for (t in listOf(90.0, 60.0, 34.0, 22.0)) for (x in listOf(10.0, 1500.0, 2900.0)) for (y in listOf(400.0, 700.0, 1090.0)) {
        val cam = MapCamera(MapView(170.0, 20.0, 9.0, t), w, h)
        val g = cam.ground(x, y)
        if (g == null) { check(t < 40 && y < 500, "tilt $t: sky at $x, $y"); continue }
        check(cam.projectX(g[0] - 170.0, g[1], 0.0, p) && hypot(p[0] - x, p[1] - y) < 1e-6, "tilt $t: $x, $y came back ${p[0]}, ${p[1]}")
    }
    check(MapCamera(MapView(0.0, 0.0, 6.0, 22.0), 1000, 1000).ground(500.0, 0.0) == null, "the sky over a map laid back far, on a tall screen")

    // fingers
    check(twoFingers(2f, 60f, -3f, 52f, 300f, 303f, 20f) == Two.TILT, "both down")
    check(twoFingers(4f, -48f, 2f, -70f, 300f, 296f, 20f) == Two.TILT, "both up")
    check(twoFingers(0f, -50f, 0f, 50f, 300f, 400f, 20f) == Two.ZOOM, "apart, one over the other")
    check(twoFingers(-50f, 5f, 50f, 5f, 300f, 400f, 20f) == Two.ZOOM, "apart, side by side")
    check(twoFingers(60f, 10f, 55f, 8f, 300f, 300f, 20f) == Two.ZOOM, "both sideways: moves it")
    check(twoFingers(5f, 6f, 1f, 9f, 300f, 300f, 20f) == Two.NOT_YET, "hardly moved")
    check(twoFingers(0f, 25f, 0f, 3f, 300f, 300f, 20f) == Two.NOT_YET, "one ahead of the other")

    // what a finger holds stays under it, moved and zoomed, flat and laid back
    for (t in listOf(90.0, 34.0)) {
        val v = MapView(-100.0, 30.0, 20.0, t)
        val r = reach(v, 900.0, 700.0, w, h)
        val lon = v.lon + r[0]; val m = v.merc + r[1]
        MapCamera(v, w, h).project(lon, m, 0.0, p)
        check(hypot(p[0] - 900, p[1] - 700) < 1e-6, "tilt $t: holds what it touches")
        val to = held(v, lon, m, 31.0, 1200.0, 640.0, w, h)
        MapCamera(to, w, h).project(lon, m, 0.0, p)
        check(to.px == 31.0 && to.tilt == t && hypot(p[0] - 1200, p[1] - 640) < 1e-6, "tilt $t: held, ${p[0]}, ${p[1]}")
    }
    check(abs(reach(MapView(0.0, 0.0, 6.0, 22.0), 1500.0, 2.0, 3000, 3000)[1]) < 1000, "near the sky a finger still holds something near")

    // laid back, everything asked for still shows
    val pts = doubleArrayOf(-123.0, 57.0, -71.0, 47.0, 139.0, 38.0, 145.0, -40.0, -47.0, -24.0, 13.0, 61.0)
    for (t in listOf(90.0, 60.0, 34.0, 22.0)) for (hh in listOf(1095, 465)) {
        if (t >= 60.0 && hh == 465) continue   // a low strip can't hold all of it so flat, at the widest it goes
        val v = keptView(laidBack(MapView(-110.0, 20.0, 5.4), t, pts, w, hh, 112), w, hh)
        val cam = MapCamera(v, w, hh)
        for (i in 0 until pts.size / 2) check(cam.project(pts[2 * i], pts[2 * i + 1], 0.0, p) && p[0] in 0.0..w.toDouble() && p[1] in 0.0..hh.toDouble(),
            "tilt $t, $hh high: point $i at ${p[0].toInt()}, ${p[1].toInt()} ($v)")
    }

    // the sun: 2026-12-21 20:50 UTC is the solstice; the equinox 2026-03-20 14:46
    val s = sunAt(1797882600000L + 3000000L)     // 2026-12-21 20:40
    check(abs(s.first + 23.44) < 0.05, "solstice ${s.first}")
    check(abs(turn(s.second + 130.5)) < 1.0, "sun at 20:40 UTC over ${s.second}")
    val e = sunAt(1774017960000L)
    check(abs(e.first) < 0.05, "equinox ${e.first}")

    // the heat: warm at the station, over the date line too, cold far away, more for more
    fun at(m: ByteArray, la: Int, lo: Int) = m[(89 - la) * HEAT_W + Math.floorMod(lo + 180, HEAT_W)].toInt() and 255
    val one = heatMap(doubleArrayOf(50.5, 179.5, 1.0))
    check(at(one, 50, 179) in 140..160 && at(one, 50, -178) > 100 && at(one, 50, 100) == 0 && at(one, -50, 179) == 0, "one station: ${at(one, 50, 179)}, ${at(one, 50, -178)}")
    val three = heatMap(doubleArrayOf(50.5, 179.5, 1.0, 50.5, 179.5, 1.0, 50.5, 179.5, 1.0))
    check(at(three, 50, 179) > 230, "three stations")
    val t0 = System.nanoTime()
    heatMap(DoubleArray(900) { i -> when (i % 3) { 0 -> (i * 7 % 140) - 70.0; 1 -> (i * 13 % 360) - 180.0; else -> 0.6 } })
    println("300 stations' heat: ${(System.nanoTime() - t0) / 1_000_000} ms")
    println("Map sums: ${all - bad}/$all")
    if (bad > 0) kotlin.system.exitProcess(1)
}
