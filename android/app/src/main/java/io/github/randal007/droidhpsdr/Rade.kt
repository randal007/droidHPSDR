// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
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
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * RADE V1 and V2, FreeDV's digital voice, as modes in the mode list (Modes.RADE1, RADE2). The radio side is
 * android/native/apps/rade/: for deskHPSDR it's USB-D with a filter as wide as the signal. Here: what it says about itself.
 */
internal object Rade {
    /** rade_mode.h's droid_rade_state(). filter: 1 the receive filter is narrower than the signal. */
    data class State(val version: Int = 0, val sync: Boolean = false, val snr: Int = 0, val off: Int = 0, val mistune: Int = 0, val overs: Int = 0,
                     val mic: Int = -60, val air: Int = 0, val filter: Int = 0, val muted: Boolean = false, val calls: Int = 0, val call: String = "")

    val state = MutableStateFlow(State())
    /** How much of the band is heard while nobody is decoded: 0 all of it, 1 quiet, 2 nothing. */
    val between = MutableStateFlow(0)
    /** The last station's callsign and when it was last there (ms), kept for a while after its over. */
    val last = MutableStateFlow("" to 0L)
    var syncSince = 0L
        private set
    /** The microphone's peak, held through the pauses between words: a second and a half, then down 20 dB a second. */
    val mic = MutableStateFlow(-60)
    private var micAt = 0L
    private var micPeak = -60
    var airSince = 0L
        private set
    private var prefs: SharedPreferences? = null
    private var told = ""
    private var toldTo: Any? = null

    fun init(ctx: Context) {
        prefs = ctx.getSharedPreferences("rade", Context.MODE_PRIVATE)
        between.value = (prefs?.getInt("between", 0) ?: 0).coerceIn(0, 2)
    }
    fun setBetween(i: Int) { between.value = i.coerceIn(0, 2); prefs?.edit()?.putInt("between", between.value)?.apply() }

    fun read(s: String): State {
        val w = s.trim().split(' ')
        fun n(i: Int) = w.getOrNull(i)?.toIntOrNull() ?: 0
        if (w.size < 12) return State(version = if (n(0) in 1..2) n(0) else 0)
        return State(n(0).coerceIn(0, 2), n(1) != 0, n(2), n(3), n(4), n(5), n(6), n(7), n(8), n(9) != 0, n(10), w[11].takeIf { it != "-" } ?: "")
    }

    /** With the radio's status (Radio's poll). The callsign and the setting go to the radio when they're new to it. */
    fun poll() {
        val s = read(engine.radeState())
        val now = System.currentTimeMillis()
        if (s.sync && !state.value.sync) { syncSince = now; last.value = "" to 0L }
        if (s.calls != state.value.calls && s.call.isNotEmpty() || s.sync && last.value.first.isNotEmpty()) last.value = (s.call.ifEmpty { last.value.first }) to now
        val fallen = micPeak - ((now - micAt - 1500).coerceAtLeast(0) / 50).toInt()
        if (s.air != 1) { micPeak = -60; micAt = now; mic.value = -60 }
        else if (s.mic >= fallen) { micPeak = s.mic; micAt = now; mic.value = s.mic }
        else mic.value = fallen.coerceAtLeast(-60)
        if (s.air == 1 && state.value.air != 1) airSince = now
        state.value = s
        if (s.version == 0) { told = ""; return }
        val call = Spots.call.value.trim().uppercase()
        val say = "$call ${between.value}"
        if (say != told || toldTo !== engine) {
            told = say
            toldTo = engine
            engine.radeCmd("call $call")
            engine.radeCmd("between " + when (between.value) { 0 -> "1"; 1 -> "0.15"; else -> "0" })
        }
    }
    /** Another engine, or the same one connected again: it knows nothing. */
    fun engineChanged() { told = ""; state.value = State() }
}

private val RadeC = Color(0xFFB79CFF)

/** The line above the chips while RADE is on: who is heard, how to tune, what goes out. */
@Composable
internal fun RadeLine(modifier: Modifier = Modifier) {
    val s by Rade.state.collectAsState()
    val st by Radio.status.collectAsState()
    val last by Rade.last.collectAsState()
    val my by Spots.call.collectAsState()
    val level by Rade.mic.collectAsState()
    if (s.version == 0 || st.phase != Phase.RUNNING) return
    val now = System.currentTimeMillis()               // the status, about 30 times a second, brings it along
    val short = s.filter != 0
    var fix: (() -> Unit)? = null
    var dot = Dim
    var c = Txt
    val text = when {
        s.air == 2 -> { dot = Red; "sending the end of the over…" }
        s.air == 1 -> {
            dot = Red
            val low = level < -30 && now - Rade.airSince > 2000       // not before the first word
            val mic = when { level > -1 -> "too loud: MIC GAIN down"; low -> "speak up, or MIC GAIN up"; else -> "microphone good" }
            if (level > -1 || low) c = Amb
            (if (s.version == 2) (if (my.isBlank()) "no callsign to send (☰ → Apps, My station)" else "sends ${my.trim().uppercase()} along") + " · " else "") + mic
        }
        s.muted -> { c = Amb; "AF is at 0: nothing can be decoded" }
        short -> { c = Amb; fix = { Radio.setMode(20 + s.version) }; "the filter cuts the signal: tap to put it right" }
        s.sync -> {
            dot = Grn
            listOf(last.first.ifEmpty { if (s.version == 2) "a station" else "a station (V1 callsigns can't be shown yet)" }, if (now - Rade.syncSince > 1500) "${s.snr} dB" else "", if (s.off in -5..5) "" else "%+d Hz".format(s.off)).filter { it.isNotEmpty() }.joinToString(" · ")
        }
        s.mistune != 0 -> { c = Amb; fix = { Radio.tune(Radio.freq.value + 50.0 * s.mistune, exact = true) }; if (s.mistune > 0) "▲ a station is a little higher: tap to tune up 50 Hz" else "▼ a station is a little lower: tap to tune down 50 Hz" }
        last.first.isNotEmpty() && now - last.second < 60_000 -> { c = Dim; "${last.first} · ${(now - last.second) / 1000} s ago" }
        else -> { c = Dim; "listening for a station" }
    }
    Row(modifier.clip(RoundedCornerShape(8.dp)).background(Color(0xB3050A14)).then(fix?.let { f -> Modifier.clickable { f() } } ?: Modifier).padding(horizontal = 10.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("RADE V${s.version}", color = RadeC, fontSize = 12.sp, fontWeight = FontWeight.Bold)
        Box(Modifier.size(8.dp).clip(CircleShape).background(dot))
        Text(text, color = c, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
        if (s.air == 1) MicBar(level)
    }
}

/** -40..0 dB: green, amber from -6, red at the top. */
@Composable
private fun MicBar(db: Int) {
    val f = ((db + 40) / 40f).coerceIn(0f, 1f)
    Box(Modifier.width(110.dp).height(9.dp).clip(RoundedCornerShape(4.dp)).background(Color(0x26FFFFFF))) {
        Box(Modifier.fillMaxHeight().fillMaxWidth(f).background(if (db > -1) Red else if (db > -6) Amb else Grn))
    }
}

/** In the mode sheet, while it's on. */
@Composable
internal fun RadeSettings() {
    val s by Rade.state.collectAsState()
    if (s.version == 0) return
    val b by Rade.between.collectAsState()
    val my by Spots.call.collectAsState()
    Column(Modifier.fillMaxWidth().padding(top = 10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("RADE V${s.version} · digital voice · upper sideband on every band, ${if (s.version == 2) "about 0.9" else "about 1.5"} kHz wide", color = RadeC, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
        Text("While nobody is decoded you hear", color = Dim, fontSize = 12.sp)
        Seg(listOf("the band", "the band, quiet", "nothing"), b) { Rade.setBetween(it) }
        Text(if (s.version == 2) (if (my.isBlank()) "Your callsign isn't sent: put it in at ☰ → Apps, My station." else "${my.trim().uppercase()} is sent along with your voice.") else "V1 is the older one. FreeDV uses V2 now.", color = Dim, fontSize = 12.sp)
        Text("The microphone's level is MIC GAIN (TX chip). VOX is off in RADE.", color = Dim, fontSize = 12.sp)
        Spacer(Modifier.height(2.dp))
    }
}
