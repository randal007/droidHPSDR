// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.abs
import kotlinx.coroutines.flow.MutableStateFlow

/** The frequencies one has typed in an app that works with the radio's sound (Randal, 2026-12-24: not only the list and −1k / +1k), each
 *  app its own. They stay in its frequency box, and the app doesn't move the radio off one when it opens (AppRadio). */
internal object OwnFreqs {
    const val MOST = 8
    private val lists = HashMap<String, MutableStateFlow<List<Long>>>()
    private var prefs: SharedPreferences? = null

    fun init(ctx: Context) { prefs = ctx.getSharedPreferences("ownfreqs", Context.MODE_PRIVATE) }
    fun of(app: String) = lists.getOrPut(app) { MutableStateFlow(read(prefs?.getString(app, null) ?: "")) }
    fun add(app: String, hz: Long) = set(app, plus(of(app).value, hz))
    fun remove(app: String, hz: Long) = set(app, of(app).value - hz)
    private fun set(app: String, l: List<Long>) { of(app).value = l; prefs?.edit()?.putString(app, l.joinToString(","))?.apply() }

    fun read(t: String) = t.split(',').mapNotNull { it.toLongOrNull() }.take(MOST)
    /** The newest first; the oldest goes when there are too many. */
    fun plus(l: List<Long>, hz: Long) = (listOf(hz) + (l - hz)).take(MOST)
    /** What's typed: MHz up to the HL2's 61 and transverters' ("14.085"), else kHz ("14085", "474.2"). can: the radio has it. Null: not a frequency. */
    fun hz(t: String, can: (Long) -> Boolean): Long? {
        val v = t.trim().replace(',', '.').toDoubleOrNull() ?: return null
        // 144.174 without a transverter for it isn't 144 kHz
        val vhf = v in 144.0..148.0 || v in 222.0..225.0 || v in 420.0..450.0 || v in 902.0..928.0
        return listOfNotNull(Math.round(v * 1e6), Math.round(v * 1e3).takeIf { !vhf }).firstOrNull(can)
    }
}

/** A frequency to tap, as all the apps' boxes have them. remove: a cross beside it. */
@Composable
internal fun FreqChip(name: String, hz: Long, on: Boolean, remove: (() -> Unit)? = null, tap: () -> Unit) {
    Row(Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) Acc.copy(alpha = 0.22f) else Color(0x12FFFFFF)).border(1.dp, if (on) Acc.copy(alpha = 0.6f) else Color.Transparent, RoundedCornerShape(10.dp)),
        verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.clickable(onClick = tap).padding(start = 18.dp, end = if (remove == null) 18.dp else 8.dp, top = 7.dp, bottom = 7.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(name, color = if (on) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
            Text(ft8Mhz(hz), color = Dim, fontSize = 10.5.sp)
        }
        if (remove != null) Text("×", color = Dim, fontSize = 17.sp, modifier = Modifier.clickable(onClick = remove).padding(start = 8.dp, end = 13.dp, top = 8.dp, bottom = 8.dp))
    }
}

/** Whether it would send on CB: deskHPSDR's band check, which one can switch off. */
@Composable
internal fun CbNote() {
    val v by Tx.v.collectAsState()
    Radio.status.collectAsState().value                        // follows the radio starting and stopping
    Note(if (!AppRadio.live()) "On CB the radio transmits only with Transmit out of band on (☰ → TX)." else if (v[Tx.OUT_OF_BAND] != 0.0) "Transmit out of band is on (☰ → TX): the radio would send on CB too." else "CB is for listening: outside the ham bands the radio doesn't transmit.")
}

/** Type a frequency and go there; the ones typed before. tune: the app's own way (it may refuse: sending); done: the box closes. */
@Composable
internal fun OwnFreqRow(app: String, say: (String) -> Unit, tune: (Long) -> Unit, done: () -> Unit) {
    val l by OwnFreqs.of(app).collectAsState()
    val freq by Radio.freq.collectAsState()
    fun go(hz: Long) { if (Radio.status.value.locked) say("The dial is locked") else tune(hz) }
    // only by Done: closing the box with half a number in it goes nowhere
    SpotField("Any other: kHz or MHz, then Done", "", number = true, clean = { t -> t.filter { it.isDigit() || it == '.' || it == ',' }.take(10) }, leave = { false }) { t ->
        val hz = OwnFreqs.hz(t, Radio::canTune)
        if (hz == null) { if (t.isNotBlank()) say("$t: not a frequency this radio has") }
        else { OwnFreqs.add(app, hz); go(hz); done() }
    }
    if (l.isNotEmpty()) Chips { l.forEach { hz -> FreqChip(Adif.bandName(hz).ifEmpty { "yours" }, hz, abs(freq - hz) < 20, { OwnFreqs.remove(app, hz) }) { go(hz); done() } } }
}
