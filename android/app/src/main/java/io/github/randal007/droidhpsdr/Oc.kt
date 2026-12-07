// droidHPSDR - GPL v3 or later.
//
// M8 step 4, the OC outputs (Randal's pictures R1 + R2, 2026-12-06):
// deskHPSDR's OC menu. With the HL2's filter board they are only shown, since
// it uses all seven; they can be set with "None". The radio side is
// android/native/app/oc.c.
package io.github.randal007.droidhpsdr

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

private class OcBand(val band: Int, val title: String, val rx: Int, val tx: Int)
private class OcState(val board: Int, val tune: Int, val fullMs: Int, val memoryMs: Int, val useMemory: Boolean, val now: Int, val bands: List<OcBand>)

// Native.ocSet fields (droid_app.h OC_*); RX, TX, TUNE: the bit to change over
private const val RX = 0; private const val TX = 1; private const val TUNE = 2; private const val FULL_MS = 3
private const val MEMORY_MS = 4; private const val USE_MEMORY = 5; private const val ALL_OFF = 6

private fun readOc(): OcState? {
    val l = Native.ocGet().lines()
    val h = l[0].split('|').mapNotNull { it.toIntOrNull() }
    if (h.size != 6) return null
    return OcState(h[0], h[1], h[2], h[3], h[4] != 0, h[5], l.drop(1).mapNotNull {
        val p = it.split('|')
        if (p.size == 4) OcBand(p[0].toInt(), p[1].removeSuffix("kHz"), p[2].toInt(), p[3].toInt()) else null
    })
}

/** The filter board's choice, here and on the SDR Device page. Only with the radio running: the choice in its settings
 *  file counts, and leaving None clears outputs in the radio core. "None", and leaving it, asks first. */
@Composable
internal fun FilterBoard(h: Int = 34) {
    val board by Hl2.board.collectAsState()
    val tx by Tx.v.collectAsState()
    val status by Radio.status.collectAsState()
    val playing by Radio.playback.collectAsState()
    val can = status.phase == Phase.RUNNING && !playing && tx[Tx.ON_AIR] == 0.0
    var ask by remember { mutableStateOf(-1) }   // the choice that asks first: None, and back from it
    Seg(listOf("RX + TX + HPF", "TX only", "None"), board, enabled = can, h = h) {
        if (it == board) ask = -1 else if (it == 2 || board == 2) ask = it else { ask = -1; Hl2.setBoard(it) }
    }
    if (ask >= 0) Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).border(1.dp, Amb, RoundedCornerShape(10.dp)).padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(if (ask == 2) "Does your radio really have no filter board? With one fitted, None can make it transmit through the wrong filter."
            else "This clears the OC outputs you set by hand (not the transverter bands').",
            color = Amb, fontSize = 11.sp, lineHeight = 14.sp)
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Btn("Cancel", Modifier.weight(1f)) { ask = -1 }
            Btn(if (ask == 2) "It has none" else "Clear them", Modifier.weight(1f), color = Amb, enabled = can) { Hl2.setBoard(ask); ask = -1 }
        }
    }
}

@Composable
internal fun OcSheet() {
    val status by Radio.status.collectAsState()
    val tx by Tx.v.collectAsState()
    val running = status.phase == Phase.RUNNING && !Radio.playback.value
    var oc by remember { mutableStateOf<OcState?>(null) }
    var picked by remember { mutableStateOf(-1) }
    LaunchedEffect(running) { while (running) { oc = readOc(); delay(200) } }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        SheetTitle("OC outputs")
        Text("seven switches that follow the band", color = Dim, fontSize = 11.sp)
    }
    val o = oc
    if (!running || o == null) {
        Text("Start the radio first.", color = Amb, fontSize = 12.sp)
        return
    }
    val b = o.bands.firstOrNull { it.band == picked } ?: o.bands.firstOrNull { it.band == o.now } ?: o.bands.first()
    val onAir = tx[Tx.ON_AIR] != 0.0
    val can = o.board == 2 && !onAir
    val xvtr = b.band >= Radio.XVTR0   // the filter board doesn't set these
    val canBand = (o.board == 2 || xvtr) && !onAir
    fun set(field: Int, band: Int, value: Int) { Native.ocSet(field, band, value); Radio.save() }
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.width(232.dp)) {
            Row(Modifier.padding(start = 9.dp, bottom = 2.dp)) {
                Text("BAND", color = Dim, fontSize = 10.sp, modifier = Modifier.width(44.dp))
                Text("RX 1–7", color = Grn, fontSize = 10.sp, modifier = Modifier.width(92.dp))
                Text("TX 1–7", color = Red, fontSize = 10.sp)
            }
            o.bands.forEach { r ->
                val on = r.band == b.band
                Row(
                    Modifier.fillMaxWidth().height(24.dp).clip(RoundedCornerShape(7.dp)).background(if (on) Color(0x333FD0FF) else Color.Transparent)
                        .clickable { picked = r.band }.padding(start = 9.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(r.title, color = if (on) Acc else Txt, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.width(44.dp))
                    Dots(r.rx, Grn)
                    Spacer(Modifier.width(12.dp))
                    Dots(r.tx, Red)
                }
            }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            Label("FILTER BOARD")
            FilterBoard()
            Text(
                if (onAir && (o.board == 2 || xvtr)) "Not while transmitting."
                else if (o.board != 2 && xvtr) "A transverter band: pick the filter for the frequency the radio itself tunes."
                else if (o.board != 2) "The filter board uses all seven, so they are only shown here."
                else "Choose None only if your radio has no filter board.",
                color = if (o.board == 2 || onAir && xvtr) Amb else Dim, fontSize = 11.sp,
            )
            val name = if (b.title.firstOrNull()?.isDigit() == true && b.title.length < 3 || b.title == "160") "${b.title} M" else b.title
            fun now(which: Boolean) = if (b.band == o.now && which) " · on now" else ""
            Label("$name, RECEIVE${now(!onAir)}")
            Pins(b.rx, Grn, canBand) { set(RX, b.band, it) }
            Label("$name, TRANSMIT")
            Pins(b.tx, Red, canBand) { set(TX, b.band, it) }
            Label("ALL BANDS, ADDED DURING TUNE")
            Pins(if (o.board == 2) o.tune else 0, Amb, can) { set(TUNE, 0, it) }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                TuneTime("Full tune", o.fullMs, !o.useMemory, can, Modifier.weight(1f), { set(USE_MEMORY, 0, 0) }) { set(FULL_MS, 0, it) }
                TuneTime("Memory tune", o.memoryMs, o.useMemory, can, Modifier.weight(1f), { set(USE_MEMORY, 0, 1) }) { set(MEMORY_MS, 0, it) }
            }
            if (o.board == 2) {
                Text("How long they stay on in TUNE: tap the one to use. 0 ms: as long as TUNE is on.", color = Dim, fontSize = 10.sp, lineHeight = 12.sp)
                var sure by remember { mutableStateOf(false) }
                LaunchedEffect(sure) { if (sure) { delay(4000); sure = false } }
                Btn(if (sure) "Tap again: all bands off" else "Switch all off", Modifier.fillMaxWidth(), color = if (sure) Red else Txt, enabled = can) {
                    if (sure) set(ALL_OFF, 0, 0)
                    sure = !sure
                }
            }
        }
    }
}

@Composable
private fun Dots(mask: Int, color: Color) {
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        repeat(7) { Box(Modifier.size(8.dp).clip(CircleShape).background(if (mask shr it and 1 != 0) color else Color(0x1FFFFFFF))) }
    }
}

@Composable
private fun Pins(mask: Int, color: Color, enabled: Boolean, toggle: (Int) -> Unit) {
    Row(Modifier.fillMaxWidth().alpha(if (enabled) 1f else 0.5f), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        repeat(7) {
            val on = mask shr it and 1 != 0
            Box(
                Modifier.weight(1f).height(36.dp).clip(RoundedCornerShape(9.dp)).background(if (on) color.copy(alpha = 0.25f) else Color(0x0FFFFFFF))
                    .border(1.dp, if (on) color.copy(alpha = 0.55f) else Color.Transparent, RoundedCornerShape(9.dp))
                    .clickable(enabled = enabled) { toggle(1 shl it) },
                contentAlignment = Alignment.Center,
            ) { Text("${it + 1}", color = if (on) color else Dim, fontSize = 14.sp, fontWeight = FontWeight.SemiBold) }
        }
    }
}

/** A time in ms, 0..9999; takes effect on Done or on leaving the field. */
@Composable
private fun TuneTime(label: String, ms: Int, chosen: Boolean, enabled: Boolean, modifier: Modifier, choose: () -> Unit, set: (Int) -> Unit) {
    var text by remember(ms) { mutableStateOf("$ms") }
    val focus = LocalFocusManager.current
    val apply by rememberUpdatedState { text.toIntOrNull()?.let { if (it != ms && enabled) set(it) }; Unit }
    DisposableEffect(Unit) { onDispose { apply() } }
    Row(
        modifier.alpha(if (enabled) 1f else 0.5f).clip(RoundedCornerShape(8.dp)).background(Color(0x0DFFFFFF))
            .border(1.dp, if (chosen && enabled) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(8.dp))
            .clickable(enabled = enabled, onClick = choose).padding(horizontal = 9.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = if (chosen && enabled) Acc else Dim, fontSize = 11.sp, modifier = Modifier.weight(1f))
        BasicTextField(
            value = text, enabled = enabled, singleLine = true,
            onValueChange = { t -> text = t.filter { it.isDigit() }.take(4) },
            textStyle = TextStyle(color = Txt, fontSize = 12.sp, textAlign = TextAlign.End),
            cursorBrush = SolidColor(Acc),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { apply(); focus.clearFocus() }),
            modifier = Modifier.width(38.dp).onFocusChanged { if (!it.isFocused) apply() },
        )
        Text(" ms", color = Dim, fontSize = 11.sp)
    }
}
