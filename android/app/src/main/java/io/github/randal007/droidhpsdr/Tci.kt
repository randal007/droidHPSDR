// droidHPSDR - GPL v3 or later.
//
// M8 step 2, TCI (Randal's picture Q2, 2026-12-06, with sliders for the two
// audio levels): deskHPSDR's TCI server on the phone. It carries the audio
// both ways, so a digital program needs no sound card. Off, on this phone
// only and receive only until the operator says otherwise; its own "may
// transmit", apart from CAT's. The radio side is android/native/app/tci_app.c
// around deskHPSDR's tci.c.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow

internal object Tci {
    private lateinit var prefs: SharedPreferences
    val on = MutableStateFlow(false)
    val network = MutableStateFlow(false)     // false: this phone only
    val port = MutableStateFlow(DEFAULT_PORT)
    val mayTx = MutableStateFlow(false)
    val rxGain = MutableStateFlow(0.0)        // dB, audio to the program
    val txGain = MutableStateFlow(-3.0)       // dB, audio from the program (deskHPSDR's default)
    val txOnly = MutableStateFlow(false)
    val iqSwap = MutableStateFlow(false)
    val iqConj = MutableStateFlow(false)
    val upper = MutableStateFlow(false)
    val debug = MutableStateFlow(false)

    /** live */
    val clients = MutableStateFlow(0)
    val error = MutableStateFlow(false)

    const val DEFAULT_PORT = 40001            // deskHPSDR's

    // Native.tciSet fields (droid_app.h TCIF_*)
    private const val F_ON = 0; private const val F_NET = 1; private const val F_PORT = 2; private const val F_TX = 3
    private const val F_RX_GAIN = 4; private const val F_TX_GAIN = 5; private const val F_TX_ONLY = 6
    private const val F_IQ_SWAP = 7; private const val F_IQ_CONJ = 8; private const val F_UPPER = 9; private const val F_DEBUG = 10

    private val buf = DoubleArray(5)          // TCIS_*: on, clients, error, refused, held after the TX timeout
    private var refusedThen = 0
    private var heldThen = 0

    fun init(ctx: Context) {
        prefs = ctx.getSharedPreferences("tci", Context.MODE_PRIVATE)
        on.value = prefs.getBoolean("on", false)
        network.value = prefs.getBoolean("network", false)
        port.value = prefs.getInt("port", DEFAULT_PORT)
        mayTx.value = prefs.getBoolean("mayTx", false)
        rxGain.value = prefs.getFloat("rxGain", 0f).toDouble()
        txGain.value = prefs.getFloat("txGain", -3f).toDouble()
        txOnly.value = prefs.getBoolean("txOnly", false)
        iqSwap.value = prefs.getBoolean("iqSwap", false)
        iqConj.value = prefs.getBoolean("iqConj", false)
        upper.value = prefs.getBoolean("upper", false)
        debug.value = prefs.getBoolean("debug", false)
    }

    private val live get() = Radio.running && !Radio.playback.value
    private fun b(v: Boolean) = if (v) 1.0 else 0.0
    private fun send(f: Int, v: Double) { if (live) Native.tciSet(f, v) }

    /** After every start: the native side's server is off until this. */
    fun apply() {
        Native.tciSet(F_TX, b(mayTx.value))
        Native.tciSet(F_RX_GAIN, rxGain.value)
        Native.tciSet(F_TX_GAIN, txGain.value)
        Native.tciSet(F_TX_ONLY, b(txOnly.value))
        Native.tciSet(F_IQ_SWAP, b(iqSwap.value))
        Native.tciSet(F_IQ_CONJ, b(iqConj.value))
        Native.tciSet(F_UPPER, b(upper.value))
        Native.tciSet(F_DEBUG, b(debug.value))
        Native.tciSet(F_NET, b(network.value))
        Native.tciSet(F_PORT, port.value.toDouble())
        Native.tciSet(F_ON, b(on.value))
    }

    private fun setB(flow: MutableStateFlow<Boolean>, key: String, field: Int, v: Boolean) {
        flow.value = v
        prefs.edit().putBoolean(key, v).apply()
        send(field, b(v))
    }
    fun setOn(v: Boolean) = setB(on, "on", F_ON, v)
    fun setNetwork(v: Boolean) = setB(network, "network", F_NET, v)
    fun setMayTx(v: Boolean) = setB(mayTx, "mayTx", F_TX, v)
    fun setTxOnly(v: Boolean) = setB(txOnly, "txOnly", F_TX_ONLY, v)
    fun setIqSwap(v: Boolean) = setB(iqSwap, "iqSwap", F_IQ_SWAP, v)
    fun setIqConj(v: Boolean) = setB(iqConj, "iqConj", F_IQ_CONJ, v)
    fun setUpper(v: Boolean) = setB(upper, "upper", F_UPPER, v)
    fun setDebug(v: Boolean) = setB(debug, "debug", F_DEBUG, v)

    private fun setD(flow: MutableStateFlow<Double>, key: String, field: Int, v: Double) {
        if (v == flow.value) return
        flow.value = v
        prefs.edit().putFloat(key, v.toFloat()).apply()
        send(field, v)
    }
    fun setRxGain(v: Double) = setD(rxGain, "rxGain", F_RX_GAIN, v)
    fun setTxGain(v: Double) = setD(txGain, "txGain", F_TX_GAIN, v)

    fun setPort(p: Int) {
        if (p !in 1025..65535 || p == port.value) return
        port.value = p
        prefs.edit().putInt("port", p).apply()
        send(F_PORT, p.toDouble())
    }

    /** Radio's poll, a few times a second. */
    fun poll() {
        if (!live) { clients.value = 0; error.value = false; return }
        Native.tciGet(buf)
        clients.value = buf[1].toInt()
        error.value = buf[2] != 0.0
        val r = buf[3].toInt()
        if (r > refusedThen) Tx.note.value = "A TCI program tried to transmit: allow it in ☰ → TCI" to System.currentTimeMillis()
        refusedThen = r
        val h = buf[4].toInt()
        if (h > heldThen) Tx.note.value = "The TCI program was stopped and keeps asking to transmit: it has to stop first" to System.currentTimeMillis()
        heldThen = h
    }
}

@Composable
internal fun TciSheet() {
    val ctx = LocalContext.current
    val on by Tci.on.collectAsState()
    val network by Tci.network.collectAsState()
    val port by Tci.port.collectAsState()
    val mayTx by Tci.mayTx.collectAsState()
    val rxGain by Tci.rxGain.collectAsState()
    val txGain by Tci.txGain.collectAsState()
    val txOnly by Tci.txOnly.collectAsState()
    val iqSwap by Tci.iqSwap.collectAsState()
    val iqConj by Tci.iqConj.collectAsState()
    val upper by Tci.upper.collectAsState()
    val debug by Tci.debug.collectAsState()
    val clients by Tci.clients.collectAsState()
    val error by Tci.error.collectAsState()
    val status by Radio.status.collectAsState()
    var wifi by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { while (true) { wifi = Cat.wifiAddress(ctx); delay(2000) } }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        SheetTitle("TCI")
        Text("control and audio for digital programs, no cables", color = Dim, fontSize = 11.sp)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            SwitchRow("TCI server", "off until you turn it on", on) { Tci.setOn(it) }
            Label("WHO CAN CONNECT")
            Seg(listOf("This phone only", "My network too"), if (network) 1 else 0) { Tci.setNetwork(it == 1) }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(11.dp)).background(Color(0x0DFFFFFF)).padding(horizontal = 12.dp, vertical = 7.dp)) {
                Text("In the other program: TCI server address", color = Dim, fontSize = 10.sp)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(if (network) wifi ?: "no WiFi" else "127.0.0.1", color = Txt, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                    Text(":", color = Dim, fontSize = 17.sp)
                    PortField(port) { Tci.setPort(it) }
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                val (c, t) = when {
                    !on -> Dim to "Off"
                    status.phase != Phase.RUNNING || Radio.playback.value -> Amb to "Starts with the radio"
                    error -> Red to "Port $port is in use: pick another"
                    clients > 0 -> Grn to if (clients == 1) "1 program connected" else "$clients programs connected"
                    else -> Acc to "Waiting for a program"
                }
                Box(Modifier.size(9.dp).clip(CircleShape).background(c))
                Text(t, color = Txt, fontSize = 12.sp)
            }
            SwitchRow("TCI may transmit", "and change the drive. Separate from CAT's switch", mayTx) { Tci.setMayTx(it) }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Setting("AUDIO TO THE PROGRAM (receive)", rxGain, -40f..20f, 1.0, { "%+.0f dB".format(it) }) { Tci.setRxGain(it) }
            Text("The AF volume changes this too, as in deskHPSDR.", color = Dim, fontSize = 10.sp)
            Setting("AUDIO FROM THE PROGRAM (transmit)", txGain, -40f..0f, 1.0, { "%+.0f dB".format(it) }) { Tci.setTxGain(it) }
            SwitchRow("Report TX frequency only", "for split: programs see where you transmit", txOnly) { Tci.setTxOnly(it) }
            SwitchRow("RumLogNG compatibility", "CW commands in capitals", upper) { Tci.setUpper(it) }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.weight(1f)) { SwitchRow("I/Q swap", "", iqSwap) { Tci.setIqSwap(it) } }
                Box(Modifier.weight(1f)) { SwitchRow("I/Q conjugate", "", iqConj) { Tci.setIqConj(it) } }
            }
            SwitchRow("Debug log", "every command, in the phone's log", debug) { Tci.setDebug(it) }
        }
    }
}
