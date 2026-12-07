// droidHPSDR - GPL v3 or later.
//
// M8 step 5, transverter bands (Randal's pictures R3 to R5, 2026-12-06):
// deskHPSDR's XVTR menu. Never tried with a transverter, so it says so each
// time the app runs. The radio side is android/native/app/xvtr.c.
package io.github.randal007.droidhpsdr

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import java.math.BigDecimal
import java.math.RoundingMode

/** One transverter band, Hz (band.c's BAND). */
internal data class XvtrBand(
    val slot: Int, val title: String, val min: Long, val max: Long, val lo: Long, val error: Long, val gain: Int,
    val disablePa: Boolean, val paCal: Double,
)

internal object Xvtr {
    const val SLOTS = 10          // band.h XVTRS
    /** the warning was accepted since the app started */
    var accepted = false
    /** the highest frequency the radio tunes */
    var radioMax = 0L

    fun read(): List<XvtrBand> {
        val l = Native.xvtrGet().lines()
        radioMax = l[0].toLongOrNull() ?: 0L
        return l.drop(1).mapNotNull {
            val p = it.split('|')
            if (p.size == 9) XvtrBand(p[0].toInt(), p[1], p[2].toLong(), p[3].toLong(), p[4].toLong(), p[5].toLong(), p[6].toInt(),
                p[7] != "0", p[8].toDouble()) else null
        }
    }

    fun save(b: XvtrBand) = Native.xvtrSet(b.slot, b.title, b.min, b.max, b.lo, b.error, b.gain, b.disablePa, b.paCal)
    fun remove(slot: Int) = Native.xvtrSet(slot, "", 0, 0, 0, 0, 0, true, 53.0)

    /** "144.2" MHz to Hz, exactly; null if it isn't a number. */
    fun hz(mhz: String): Long? = runCatching {
        BigDecimal(mhz.trim()).movePointRight(6).setScale(0, RoundingMode.HALF_UP).longValueExact()
    }.getOrNull()

    /** Hz to MHz, with three decimals or as many as it takes. */
    fun mhz(hz: Long): String = BigDecimal.valueOf(hz).movePointLeft(6).stripTrailingZeros().let { if (it.scale() < 3) it.setScale(3) else it }.toPlainString()
}

private class Preset(val name: String, val lo: Long, val min: Long, val max: Long)
private val PRESETS = listOf(   // the usual 28 MHz transverters
    Preset("4 m", 42, 70, 71), Preset("2 m", 116, 144, 148), Preset("1.25 m", 194, 222, 225), Preset("70 cm", 404, 432, 436),
    Preset("23 cm", 1268, 1296, 1300),
)

@Composable
internal fun XvtrSheet(close: () -> Unit) {
    var accepted by remember { mutableStateOf(Xvtr.accepted) }
    if (!accepted) {
        Text("XVTR has never been tested", color = Amb, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        Text("Nobody has tried this with a real transverter yet. Too much power can damage one, and the paddle keys the radio whatever the app says.",
            color = Txt, fontSize = 14.sp, lineHeight = 20.sp)
        Text("Proceed at your own risk.", color = Txt, fontSize = 14.sp, fontWeight = FontWeight.Bold)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Btn("Cancel", Modifier.weight(1f)) { close() }
            Btn("I understand, go on", Modifier.weight(1.4f), on = true) { Xvtr.accepted = true; accepted = true }
        }
        return
    }
    val status by Radio.status.collectAsState()
    val playing by Radio.playback.collectAsState()
    val tx by Tx.v.collectAsState()
    val running = status.phase == Phase.RUNNING && !playing
    var list by remember { mutableStateOf<List<XvtrBand>>(emptyList()) }
    var loaded by remember { mutableStateOf(false) }
    var slot by remember { mutableStateOf(-1) }   // the one on the right
    LaunchedEffect(running) { while (running) { list = Xvtr.read(); loaded = true; delay(300) } }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        SheetTitle("XVTR")
        Text("bands above the radio, through a transverter", color = Dim, fontSize = 11.sp)
    }
    if (!running || !loaded) {
        Text("Start the radio first: the bands are kept with its settings.", color = Amb, fontSize = 12.sp)
        return
    }
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.width(220.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            Label("YOUR TRANSVERTER BANDS")
            list.forEach { b ->
                val on = b.slot == slot
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(if (on) Color(0x333FD0FF) else Color(0x0DFFFFFF))
                        .clickable { slot = b.slot }.padding(horizontal = 11.dp, vertical = 9.dp),
                    horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(b.title, color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                    Text("%.0f – %.0f MHz".format(b.min / 1e6, b.max / 1e6), color = Dim, fontSize = 11.sp)
                }
            }
            val free = (0 until Xvtr.SLOTS).firstOrNull { s -> list.none { it.slot == s } }
            if (free != null) Btn("+ Add a band", Modifier.fillMaxWidth(), on = true) { slot = free }
            Text("Never tested with a transverter. At your own risk.", color = Amb, fontSize = 11.sp, lineHeight = 14.sp,
                modifier = Modifier.fillMaxWidth().border(1.dp, Amb.copy(alpha = 0.5f), RoundedCornerShape(10.dp)).padding(9.dp))
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (slot < 0) Text("Pick a band on the left, or add one.", color = Dim, fontSize = 12.sp)
            else androidx.compose.runtime.key(slot) {
                XvtrEdit(slot, list.firstOrNull { it.slot == slot }, tx[Tx.ON_AIR] != 0.0) { b ->
                    list = (list.filter { it.slot != slot } + listOfNotNull(b)).sortedBy { it.slot }   // now: "Add" looks for a free slot
                    slot = -1
                }
            }
        }
    }
}

@Composable
private fun XvtrEdit(slot: Int, old: XvtrBand?, onAir: Boolean, done: (XvtrBand?) -> Unit) {
    var name by remember { mutableStateOf(old?.title ?: "") }
    var lo by remember { mutableStateOf(old?.let { Xvtr.mhz(it.lo) } ?: "") }
    var from by remember { mutableStateOf(old?.let { Xvtr.mhz(it.min) } ?: "") }
    var to by remember { mutableStateOf(old?.let { Xvtr.mhz(it.max) } ?: "") }
    var error by remember { mutableStateOf("${old?.error ?: 0}") }
    var gain by remember { mutableStateOf("${old?.gain ?: 0}") }
    var paCal by remember { mutableStateOf("%.1f".format(java.util.Locale.ROOT, old?.paCal ?: 53.0)) }
    var disablePa by remember { mutableStateOf(old?.disablePa ?: true) }
    var refused by remember { mutableStateOf(false) }
    var sure by remember { mutableStateOf(false) }
    LaunchedEffect(sure) { if (sure) { delay(4000); sure = false } }

    val presets = PRESETS.map { it.name } + "Other"
    Label("START FROM")
    Seg(presets, presets.indexOf(name).let { if (it < 0) presets.size - 1 else it }) { i ->
        val p = PRESETS.getOrNull(i)
        name = p?.name ?: ""
        lo = p?.let { Xvtr.mhz(it.lo * 1_000_000) } ?: ""
        from = p?.let { Xvtr.mhz(it.min * 1_000_000) } ?: ""
        to = p?.let { Xvtr.mhz(it.max * 1_000_000) } ?: ""
    }
    @Composable fun pair(a: @Composable (Modifier) -> Unit, b: @Composable (Modifier) -> Unit) =
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { a(Modifier.weight(1f)); b(Modifier.weight(1f)) }
    pair({ Field("Name", name, "", it, number = false) { t -> name = t.filter { c -> c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c in " .-" }.take(6) } },
        { Field("LO", lo, "MHz", it) { t -> lo = number(t, 13) } })
    pair({ Field("From", from, "MHz", it) { t -> from = number(t, 13) } }, { Field("To", to, "MHz", it) { t -> to = number(t, 13) } })
    pair({ Field("LO error", error, "Hz", it) { t -> error = number(t, 8) } }, { Field("Gain", gain, "dB", it) { t -> gain = number(t, 4) } })
    Field("PA calibration (lower: more power)", paCal, "dB", Modifier.fillMaxWidth()) { t -> paCal = number(t, 5) }
    SwitchRow("Disable PA", "on: only the HL2's low-power output (RF1) transmits", disablePa) { disablePa = it }

    // what it comes to
    val loHz = Xvtr.hz(lo); val a = Xvtr.hz(from); val b = Xvtr.hz(to); val e = error.toLongOrNull(); val g = gain.toIntOrNull(); val c = paCal.toDoubleOrNull()
    val r = if (loHz != null && e != null) loHz + e else null
    val problem = when {
        name.isBlank() -> "Give it a name"
        loHz == null || a == null || b == null || e == null || g == null || c == null -> "Fill in every field"
        a <= 0 || b <= a -> "\"To\" has to be above \"From\""
        kotlin.math.abs(e) > 1_000_000 -> "The LO error is too big"
        g !in -100..100 -> "The gain is too big"
        c !in 38.8..70.0 -> "PA calibration: 38.8 to 70"
        a - r!! < 0 || b - r > Xvtr.radioMax -> "The radio would have to tune %s to %s MHz: it can't".format(Xvtr.mhz(a - r), Xvtr.mhz(b - r))
        else -> null
    }
    if (problem == null) {
        Text("✓ The radio will tune ${Xvtr.mhz(a!! - r!!)} to ${Xvtr.mhz(b!! - r)} MHz", color = Grn, fontSize = 12.sp)
        if (a < Xvtr.radioMax) Text("It covers frequencies the radio tunes by itself: there, the transverter band wins.", color = Amb, fontSize = 11.sp)
    } else Text(problem, color = Amb, fontSize = 12.sp)
    if (!disablePa) Text("The PA is on: up to 5 W into the transverter.", color = Red, fontSize = 12.sp)
    if (refused) Text("The radio didn't take it.", color = Red, fontSize = 12.sp)
    if (onAir) Text("Not while transmitting.", color = Amb, fontSize = 12.sp)
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        if (old != null) Btn(if (sure) "Tap again" else "Remove", Modifier.weight(1f), color = Red, enabled = !onAir) {
            if (sure) { Xvtr.remove(slot); done(null) } else sure = true
        }
        Btn("Save", Modifier.weight(2f), on = true, enabled = problem == null && !onAir) {
            val x = XvtrBand(slot, name.trim(), a!!, b!!, loHz!!, e!!, g!!, disablePa, c!!)
            if (Xvtr.save(x)) done(x) else refused = true
        }
    }
}

/** Digits, one point, a minus in front. */
private fun number(t: String, max: Int): String {
    val s = t.replace(',', '.').filterIndexed { i, c -> c.isDigit() && c in '0'..'9' || c == '.' || c == '-' && i == 0 }
    val p = s.indexOf('.')
    return (if (p < 0) s else s.take(p + 1) + s.drop(p + 1).replace(".", "")).take(max)
}

@Composable
private fun Field(label: String, value: String, unit: String, modifier: Modifier, number: Boolean = true, set: (String) -> Unit) {
    Row(
        modifier.height(36.dp).clip(RoundedCornerShape(10.dp)).background(Color(0x0DFFFFFF)).padding(horizontal = 11.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Text(label, color = Dim, fontSize = 11.sp, maxLines = 1)
        BasicTextField(
            value = value, onValueChange = set, singleLine = true, modifier = Modifier.weight(1f),
            textStyle = TextStyle(color = Txt, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.End),
            cursorBrush = SolidColor(Acc),
            keyboardOptions = KeyboardOptions(keyboardType = if (number) KeyboardType.Text else KeyboardType.Ascii),
        )
        if (unit.isNotEmpty()) Text(unit, color = Dim, fontSize = 10.5.sp)
    }
}
