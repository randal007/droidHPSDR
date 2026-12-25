// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.io.File
import kotlin.system.exitProcess

/** The colours here and in gl_render.c are the same ones, in the same order; every look is in its list once. */
fun main() {
    var bad = 0
    fun ck(what: String, ok: Boolean) { println((if (ok) "  ok    " else "  FAIL  ") + what); if (!ok) bad++ }
    val c = File("../native/app/gl_render.c").readText()
    fun pal(name: String) = Regex("""\*$name\[\] = \{([^}]*)\}""").find(c)?.let { m -> Regex("#([0-9a-f]{6})").findAll(m.groupValues[1]).map { it.groupValues[1].toInt(16) }.toList() }
    fun names(what: String) = Regex("""$what = \{([^}]*)\}""").find(c)?.groupValues?.get(1)?.split(',')?.map { it.trim() } ?: emptyList()
    val wf = names("""wf\[WF_THEMES\]""")
    ck("waterfall: as many here as there", wf.size == Themes.WATERFALL.size && "#define WF_THEMES ${wf.size} " in c)
    wf.zip(Themes.WATERFALL).forEach { (n, l) -> ck("waterfall: ${l.name} is $n", pal(n) == l.stops.toList()) }
    ck("3D: as many here as there", "#define STYLES ${Themes.STYLES.size} " in c)
    for ((i, n) in listOf(1 to "PAL_AETHER", 2 to "PAL_X6100", 3 to "PAL_X6100LINE")) ck("3D: ${Themes.STYLES[i].name} is $n", pal(n) == Themes.STYLES[i].stops.toList())
    for ((i, w) in listOf(0 to 0, 4 to 6, 5 to 7)) ck("3D: ${Themes.STYLES[i].name} is its waterfall's", Themes.STYLES[i] === Themes.WATERFALL[w] && "pal_surf[$i] = pal_wf[$w];" in c)
    ck("every one is in the lists once", Themes.WATERFALL_ORDER.sorted() == Themes.WATERFALL.indices.toList() && Themes.STYLES_ORDER.sorted() == Themes.STYLES.indices.toList())
    val t = Themes.table(0)
    ck("a table goes from the first colour to the last", t[0] == 0xFF06080B.toInt() && t[255] == 0xFFFF2E2E.toInt() && Themes.table(99).size == 256)
    println("Themes: ${if (bad == 0) "all right" else "$bad wrong"}")
    if (bad > 0) exitProcess(1)
}
