package io.github.randal007.droidhpsdr

import java.io.File
import kotlin.math.abs

/** AmpView's frame in Remote: what the server packs (tools/ps/frame.txt, checked there by tools/ps/build.sh) comes out right. ./gradlew psTest */
fun main() {
    var bad = 0
    fun ck(n: String, ok: Boolean) { println((if (ok) "PASS " else "FAIL ") + n); if (!ok) bad++ }
    val t = generateSequence(File("").absoluteFile) { it.parentFile }.map { File(it, "tools/ps/frame.txt") }.first { it.exists() }.readText().trim()
    val d = PsD.unpack(t)
    ck("a frame of 20 dots and 8 correction points", d != null && d[0] == 20f && d[1] == 8f && d[2] == -12.5f)
    if (d != null) {                                // ym and ymc as they are drawn: times the x that came
        fun near(a: Float, b: Float, m: Float) = abs(a - b) < m / 30000
        ck("the dots, one of them far off the graph", (0 until 20).all { i -> val x = i / 20f
            near(d[PsD.X + i], x, 1f) && near(d[PsD.YM + i] * d[PsD.X + i], if (i == 3) 2f else (1.5f - x) * x, 2f) && near(d[PsD.YC + i], x - .5f, 1f) && near(d[PsD.YS + i], -x, 1f) })
        ck("the correction", (0 until 8).all { i -> val x = i / 8f
            near(d[PsD.XM_COR + i], x, 1f) && near(d[PsD.YM_COR + i] * d[PsD.XM_COR + i], (1 + x) * x, 2f) && near(d[PsD.XA_COR + i], x, 1f) && near(d[PsD.YA_COR + i], 170 * x - 90, 90f) })
    }
    ck("none, cut or nonsense: nothing", listOf(null, "", "0", t.dropLast(8), t.replaceFirst("20,", "21,"), t.replaceFirst("20,", "-1,"), "$t,1", t.dropLast(1) + "%").all { PsD.unpack(it) == null })
    if (bad > 0) kotlin.system.exitProcess(1)
}
