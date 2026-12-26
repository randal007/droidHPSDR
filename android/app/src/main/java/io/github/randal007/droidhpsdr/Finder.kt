// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.flow.MutableStateFlow
import kotlin.math.abs
import kotlin.math.hypot

/**
 * The mode finder (Randal, 2026-12-24): the radio core names the digital modes in everything it receives (apps/finder), on the
 * phone in Direct, on the server in Remote; here they float on the waterfall, right under the band bar (his look M3, without its black
 * strip: that hid the waterfall). A tap goes there: the mode's
 * app opens on it, or the radio goes to CW. A mode without an app is grey and only named. Nothing is sent anywhere.
 */
internal object Finder {
    val on = MutableStateFlow(false)
    val list = MutableStateFlow<List<Heard>>(emptyList())
    /** An app to open (the Apps box's key): Screen shows it, AppsBox takes it. */
    val go = MutableStateFlow<String?>(null)
    /** The app is on the screen: in the background nobody sees the names, and it costs power. */
    @Volatile var seen = true

    private var prefs: SharedPreferences? = null
    private var told: Boolean? = null              // what the engine was told last, and which one
    private var toldTo: Engine? = null
    private var askedAt = 0L

    fun init(ctx: Context) {
        prefs = ctx.getSharedPreferences("finder", Context.MODE_PRIVATE)
        on.value = prefs?.getBoolean("on", false) == true
    }
    fun setOn(v: Boolean) { on.value = v; if (!v) list.value = emptyList(); prefs?.edit()?.putBoolean("on", v)?.apply() }

    /** With the radio's status (Radio's poll). */
    fun poll() {
        val want = on.value && seen
        if (want != told || toldTo !== engine) {
            if (want || told != null) engine.finderOn(want)
            told = want; toldTo = engine
        }
        val now = System.currentTimeMillis()
        if (!want || now - askedAt < 1000) return
        askedAt = now
        val l = FinderText.read(engine.finderList())
        if (on.value && l != list.value) list.value = l
    }
    /** Another engine, or the same one connected again: it knows nothing. */
    fun engineChanged() {
        if (engine !== Native) Native.finderOn(false)
        told = null
        list.value = emptyList()
    }

    // ---- going there
    fun tap(h: Heard) {
        Spots.beforeTune()
        val app = FinderText.app(h)
        val st = Radio.status.value
        val why = when {
            app == null -> "${h.label.trimEnd('?')}: named only, this app can't decode it yet"
            Tx.v.value[Tx.ON_AIR] != 0.0 -> "Not while transmitting"
            st.locked -> "The VFO is locked"
            !Radio.canTune(h.hz) -> "%.1f MHz: the radio doesn't go there".format(h.hz / 1e6)
            else -> ""
        }
        if (why.isNotEmpty() || app == null) { Tx.note.value = why to System.currentTimeMillis(); return }
        if (h.name == "RADE") {
            val m = if (h.kind == "V1") Modes.RADE1 else Modes.RADE2
            if (!Radio.running) { Tx.note.value = "Start the radio first" to System.currentTimeMillis(); return }
            if (st.shown != m) Radio.setMode(m)
            Radio.tune(FinderText.rade(h.hz).toDouble(), exact = true)
            return
        }
        if (app.isEmpty()) {
            if (st.shown != Modes.CWU && st.shown != Modes.CWL) Radio.setMode(Modes.CWU)
            Radio.tune(h.hz.toDouble(), exact = true)
            return
        }
        val dials = when (app) {
            "ft8" -> { val m = Ft8Mode.valueOf(h.name); Ft8.setMode(m); m.freqs.map { it.second } }
            "js8" -> Js8.FREQS.map { it.hz } + Js8.GHOSTNET.map { it.hz }
            "psk", "rtty", "oli", "hell" -> TextKind.entries.first { it.id == app }.bands(Radio.region.value).map { it.second }
            "jtty" -> JttyText.BANDS.map { it.second }
            "sstv" -> SstvText.bands(Radio.region.value).map { it.second }
            else -> emptyList()
        }
        if (app != "wspr") {                       // WSPR has one place on each band, and its app goes there
            val a = if (app == "sstv") FinderText.sstv(h, dials) else FinderText.aim(h, dials)
            if (app == "sstv") Sstv.aim(h.kind.endsWith("LSB"), a.dial)
            TextKind.entries.firstOrNull { it.id == app }?.let { k ->
                val m = Digi.modes.getValue(k)
                var o = m.opts.value.copy(hz = a.audio)
                if (k == TextKind.RTTY) FinderText.rtty(h.kind)?.let { (rate, shift, rev) -> o = o.copy(rate = rate, shift = shift, reverse = rev) }
                if (k == TextKind.OLIVIA) o = o.copy(olivia = h.kind)
                if (k == TextKind.HELL) o = o.copy(hell = o.hell.copy(kind = HellKinds.heard(h.kind), bw = 0, reverse = false))
                m.aim(o)
            }
            AppRadio.goTo = a.dial
        }
        go.value = app
    }
    fun takeGo(): String? = go.value.also { go.value = null }

    // ---- the names on the waterfall
    private val hits = ArrayList<Pair<Rect, List<Heard>>>()        // where the labels were drawn last (the screen's thread)
    private var hzpx = 1.0
    private var left = 0.0

    /** The signal whose label is at [p]; of several under one label, the nearest to the finger. */
    fun at(p: Offset, reach: Float): Heard? {
        val (_, l) = hits.minByOrNull { (r, _) -> far(r, p) }?.takeIf { far(it.first, p) < reach } ?: return null
        return l.minByOrNull { abs((it.lo + it.hi) / 2 - (left + p.x * hzpx)) }
    }
    private fun far(r: Rect, p: Offset) = hypot(maxOf(r.left - p.x, 0f, p.x - r.right), maxOf(r.top - p.y, 0f, p.y - r.bottom))
    fun noTags() = hits.clear()
    /** Where a text of this width can stand between [a] and [end] without lying under a name; null: nowhere. */
    fun beside(a: Float, end: Float, y: Float, w: Float, gap: Float): Float? {
        var x = a
        for ((r, _) in hits) if (r.top < y && r.bottom > y && r.left < x + w + gap && r.right + gap > x) x = r.right + gap      // they're sorted
        return x.takeIf { x == a || x + w <= end }
    }

    private const val ROWS = 4                     // names on top of each other at most, in a crowd
    private val LABEL = TextStyle(fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)

    fun DrawScope.drawTags(m: TextMeasurer, all: List<Heard>, lo: Double, span: Double, y: Float) {
        hits.clear()
        val h = 24.dp.toPx()
        hzpx = span / size.width; left = lo
        fun x(f: Long) = ((f - lo) / hzpx).toFloat()
        val pad = 7.dp.toPx()
        for (s in all) {                           // each signal's own place, whether its label fits or not
            val a = x(s.lo); val b = maxOf(x(s.hi), a + 2.dp.toPx())
            if (b <= 0 || a >= size.width) continue
            val rim = 1.dp.toPx(); val top = y + h - 2.5.dp.toPx()
            drawRect(Color(0xCC060A14), Offset(a - rim, top - rim), Size(b - a + 2 * rim, 2.5.dp.toPx() + 2 * rim))
            drawRect(color(s), Offset(a, top), Size(b - a, 2.5.dp.toPx()))
        }
        for (t in FinderText.place(all, size.width, 3.dp.toPx(), ROWS, ::x) { m.measure(it, LABEL, maxLines = 1).size.width + 2 * pad }) {
            val s = t.of[0]
            val top = y + t.row * h
            val r = Rect(t.x0, top + 1.5.dp.toPx(), t.x1, top + h - 4.dp.toPx())
            val rim = 1.dp.toPx()                  // dark around it, and behind a pale one: readable on a bright waterfall
            drawRoundRect(Color(0xCC060A14), Offset(r.left - rim, r.top - rim), Size(r.width + 2 * rim, r.height + 2 * rim), CornerRadius(5.dp.toPx()))
            drawRoundRect(if (s.sure) color(s) else color(s).copy(alpha = 0.38f), r.topLeft, r.size, CornerRadius(4.dp.toPx()))
            val l = m.measure(t.text, LABEL, maxLines = 1)
            drawText(l, if (s.sure) Color(0xFF081020) else Color(0xFFEAF1FA), Offset(r.center.x - l.size.width / 2f, r.center.y - l.size.height / 2f))
            hits += r to t.of
        }
    }

    /** A colour for each mode that can be opened, grey for the others. */
    fun color(h: Heard): Color = if (FinderText.app(h) == null) Color(0xFF9FB0C8) else when (h.name) {
        "CW" -> Color(0xFFFFD54A)
        "FT8" -> Color(0xFF4DE08A)
        "FT4" -> Color(0xFFA5E86A)
        "FT2" -> Color(0xFF5FE0C8)
        "JS8" -> Color(0xFFFF9C5A)
        "PSK31" -> Color(0xFF5AD1FF)
        "RTTY" -> Color(0xFFFF6F91)
        "RADE" -> Color(0xFF7FA8FF)
        "SSTV" -> Color(0xFFFF8AE0)
        "JTTY" -> Color(0xFFFFB3A0)
        "Olivia" -> Color(0xFFC58CFF)
        else -> Color(0xFFF2F27A)
    }
}
