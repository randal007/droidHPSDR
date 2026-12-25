// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * The 3D looks and the waterfall's colours. A look's number is its place in the lists here and in gl_render.c, and what the settings keep:
 * new ones go at the end, the ORDER lists say how they're shown. Night Signal took the X6100's place, and Midnight Gold and Sunset came with it
 * (Randal's picks 1, 4 and 6, 2026-12-24).
 */
internal object Themes {
    class Look(val name: String, vararg val stops: Int)

    /** The same colours as gl_render.c's (ThemesTest.kt compares them): the apps' waterfalls are drawn here, not by the GPU. */
    val WATERFALL = listOf(
        Look("Night Signal", 0x06080b, 0x161c23, 0x2b3a47, 0x1fb0d0, 0xf4e04a, 0xff8a1f, 0xff2e2e),
        Look("AetherSDR", 0x010308, 0x04112e, 0x0a3a8c, 0x0f86d0, 0x2fe0e6, 0x7cf59a, 0xf6f27a),
        Look("deskHPSDR", 0x000818, 0x00208a, 0x0058e0, 0x00c8e0, 0x30e040, 0xf0f020, 0xff3010),
        Look("Ember", 0x020104, 0x1c0636, 0x560c5e, 0xa3204c, 0xe5532a, 0xffa828, 0xfff3b8),
        Look("Ice", 0x010409, 0x03142a, 0x073a66, 0x0f75a8, 0x43b8d8, 0xb0ecf4, 0xffffff),
        Look("Grey", 0x000000, 0x1a1a1a, 0x3a3a3a, 0x6a6a6a, 0xa0a0a0, 0xd8d8d8, 0xffffff),
        Look("Midnight Gold", 0x05070f, 0x0b1730, 0x1b3a5e, 0x5f6f78, 0xd39a2e, 0xffcf5a, 0xfff6d8),
        Look("Sunset", 0x04040f, 0x16104a, 0x4b1a8a, 0xa3259a, 0xef4f6e, 0xff9a4a, 0xffe9a0),
    )
    val WATERFALL_ORDER = listOf(6, 7, 0, 1, 2, 3, 4, 5)

    val STYLES = listOf(
        WATERFALL[0],
        Look("AetherSDR", 0x071040, 0x0e2cb8, 0x1658f0, 0x16c0ea, 0x3ae060, 0xf6e232, 0xff3a22),
        Look("Lit terrain", 0x071a6e, 0x0d2f9e, 0x1747c8, 0x1fa84a, 0xcfd52a, 0xf2862a, 0xff2d24),
        Look("Neon wire", 0x0b3a1c, 0x178a34, 0x2fc04a, 0xc9da2c, 0xf39030, 0xff3a2a, 0xffd0c0),
        WATERFALL[6],
        WATERFALL[7],
    )
    val STYLES_ORDER = listOf(4, 5, 0, 1, 2, 3)

    /** The looks made of lines, seen from a low height (the X6100's look 3): Night Signal, Midnight Gold, Sunset. */
    fun lines(style: Int) = style == 0 || style > 3

    /** 256 colours from the bottom to the top, as gl_render.c's make_palette(). */
    fun table(theme: Int): IntArray {
        val p = WATERFALL[theme.coerceIn(WATERFALL.indices)].stops
        return IntArray(256) { n ->
            val x = n / 255f * (p.size - 1)
            val i = x.toInt().coerceAtMost(p.size - 2)
            fun ch(s: Int): Int { val a = (p[i] shr s) and 255; val b = (p[i + 1] shr s) and 255; return (a + (b - a) * (x - i)).toInt() }
            (0xFF shl 24) or (ch(16) shl 16) or (ch(8) shl 8) or ch(0)
        }
    }
}

/** What's chosen, with its colours; a tap opens the list. The list opens in the sheet itself: a popup window would bring the system bars back. */
@Composable
internal fun LookField(look: Themes.Look?, none: String, open: Boolean, modifier: Modifier, toggle: () -> Unit) {
    Row(
        modifier.height(42.dp).clip(RoundedCornerShape(12.dp)).background(Color(0xFF0F1624))
            .border(1.dp, if (open) Acc.copy(alpha = 0.5f) else Line, RoundedCornerShape(12.dp)).clickable { toggle() }.padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (look != null) Colours(look)
        Text(look?.name ?: none, Modifier.weight(1f), color = Txt, fontSize = 14.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(if (open) "▴" else "▾", color = Dim, fontSize = 16.sp)
    }
}

/** The list under the [LookField]s, two beside each other so that all of them show: [order] says which of [looks]. */
@Composable
internal fun LookList(looks: List<Themes.Look>, order: List<Int>, selected: Int?, pick: (Int) -> Unit) {
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(Color(0xFF0B111D)).border(1.dp, Line, RoundedCornerShape(12.dp))) {
        for (pair in order.chunked(2)) Row(Modifier.fillMaxWidth()) {
            for (id in pair) {
                val on = id == selected
                Row(
                    Modifier.weight(1f).height(38.dp).background(if (on) Color(0x293FD0FF) else Color.Transparent).clickable { pick(id) }.padding(horizontal = 12.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Colours(looks[id])
                    Text(looks[id].name, Modifier.weight(1f), color = if (on) Acc else Txt, fontSize = 14.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (on) Text("✓", color = Acc, fontSize = 14.sp)
                }
            }
            if (pair.size == 1) Box(Modifier.weight(1f))
        }
    }
}

/** A look's colours, weak to strong. */
@Composable
private fun Colours(look: Themes.Look) = Box(Modifier.width(64.dp).height(14.dp).clip(RoundedCornerShape(4.dp))
    .background(Brush.horizontalGradient(look.stops.map { Color(0xFF000000.toInt() or it) })).border(1.dp, Line, RoundedCornerShape(4.dp)))
