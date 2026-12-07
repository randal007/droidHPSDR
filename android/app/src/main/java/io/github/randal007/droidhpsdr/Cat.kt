// droidHPSDR - GPL v3 or later.
//
// M8 step 1, CAT (Randal's picture Q1, 2026-12-06): deskHPSDR's CAT server on
// the phone, so a logger or a digital program can run the radio. TCP only:
// Android gives an app no serial ports. Off, on this phone only and receive
// only until the operator says otherwise. The radio side is
// android/native/app/cat.c around deskHPSDR's rigctl.c.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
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
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import java.net.Inet4Address

internal object Cat {
    private lateinit var prefs: SharedPreferences
    val on = MutableStateFlow(false)
    val network = MutableStateFlow(false)     // false: this phone only
    val port = MutableStateFlow(DEFAULT_PORT)
    val mayTx = MutableStateFlow(false)
    val report = MutableStateFlow(false)
    val tuneBlock = MutableStateFlow(true)    // deskHPSDR's default
    val debug = MutableStateFlow(false)

    /** live: programs connected, and why the port couldn't be opened (errno, 0 = fine) */
    val clients = MutableStateFlow(0)
    val error = MutableStateFlow(0)

    const val DEFAULT_PORT = 19090            // deskHPSDR's

    // Native.catSet fields (droid_app.h CAT_*)
    private const val F_ON = 0; private const val F_NET = 1; private const val F_PORT = 2; private const val F_TX = 3
    private const val F_REPORT = 4; private const val F_TUNE_BLOCK = 5; private const val F_DEBUG = 6

    private val buf = DoubleArray(5)          // CATS_*: on, clients, error, refused, held after the TX timeout
    private var refusedThen = 0
    private var heldThen = 0

    fun init(ctx: Context) {
        prefs = ctx.getSharedPreferences("cat", Context.MODE_PRIVATE)
        on.value = prefs.getBoolean("on", false)
        network.value = prefs.getBoolean("network", false)
        port.value = prefs.getInt("port", DEFAULT_PORT)
        mayTx.value = prefs.getBoolean("mayTx", false)
        report.value = prefs.getBoolean("report", false)
        tuneBlock.value = prefs.getBoolean("tuneBlock", true)
        debug.value = prefs.getBoolean("debug", false)
    }

    private val live get() = Radio.running && !Radio.playback.value
    private fun b(v: Boolean) = if (v) 1.0 else 0.0
    private fun send(f: Int, v: Double) { if (live) Native.catSet(f, v) }

    /** After every start: the native side's server is off until this. */
    fun apply() {
        Native.catSet(F_TX, b(mayTx.value))
        Native.catSet(F_REPORT, b(report.value))
        Native.catSet(F_TUNE_BLOCK, b(tuneBlock.value))
        Native.catSet(F_DEBUG, b(debug.value))
        Native.catSet(F_NET, b(network.value))
        Native.catSet(F_PORT, port.value.toDouble())
        Native.catSet(F_ON, b(on.value))
    }

    private fun setB(flow: MutableStateFlow<Boolean>, key: String, field: Int, v: Boolean) {
        flow.value = v
        prefs.edit().putBoolean(key, v).apply()
        send(field, b(v))
    }
    fun setOn(v: Boolean) = setB(on, "on", F_ON, v)
    fun setNetwork(v: Boolean) = setB(network, "network", F_NET, v)
    fun setMayTx(v: Boolean) = setB(mayTx, "mayTx", F_TX, v)
    fun setReport(v: Boolean) = setB(report, "report", F_REPORT, v)
    fun setTuneBlock(v: Boolean) = setB(tuneBlock, "tuneBlock", F_TUNE_BLOCK, v)
    fun setDebug(v: Boolean) = setB(debug, "debug", F_DEBUG, v)
    fun setPort(p: Int) {
        if (p !in 1025..65535 || p == port.value) return
        port.value = p
        prefs.edit().putInt("port", p).apply()
        send(F_PORT, p.toDouble())
    }

    /** Radio's poll, a few times a second. */
    fun poll() {
        if (!live) { clients.value = 0; error.value = 0; return }
        Native.catGet(buf)
        clients.value = buf[1].toInt()
        error.value = buf[2].toInt()
        val r = buf[3].toInt()
        if (r > refusedThen) Tx.note.value = "A CAT program tried to transmit: allow it in ☰ → CAT" to System.currentTimeMillis()
        refusedThen = r
        val h = buf[4].toInt()
        if (h > heldThen) Tx.note.value = "The CAT program was stopped and keeps asking to transmit: it has to stop first" to System.currentTimeMillis()
        heldThen = h
    }

    /** The phone's address on the WiFi, for the other program; null without one. */
    fun wifiAddress(ctx: Context): String? {
        val cm = ctx.getSystemService(ConnectivityManager::class.java)
        @Suppress("DEPRECATION")
        val net = cm.allNetworks.firstOrNull { cm.getNetworkCapabilities(it)?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true }
            ?: return null
        return cm.getLinkProperties(net)?.linkAddresses?.map { it.address }?.firstOrNull { it is Inet4Address }?.hostAddress
    }
}

/** A switch with a line under its name saying what it does. */
@Composable
internal fun SwitchRow(label: String, sub: String, on: Boolean, set: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 46.dp).clip(RoundedCornerShape(11.dp)).background(Color(0x0DFFFFFF))
            .clickable { set(!on) }.padding(horizontal = 12.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(label, color = Txt, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            if (sub.isNotEmpty()) Text(sub, color = Dim, fontSize = 10.sp, lineHeight = 12.sp)
        }
        Box(Modifier.width(30.dp).height(18.dp).clip(RoundedCornerShape(9.dp)).background(if (on) Acc.copy(alpha = 0.55f) else Color(0x29FFFFFF))) {
            Box(Modifier.padding(2.dp).offset(x = if (on) 12.dp else 0.dp).size(14.dp).clip(CircleShape)
                .background(if (on) Color.White else Color(0xFF9AA6BB)))
        }
    }
}

@Composable
internal fun CatSheet() {
    val ctx = LocalContext.current
    val on by Cat.on.collectAsState()
    val network by Cat.network.collectAsState()
    val port by Cat.port.collectAsState()
    val mayTx by Cat.mayTx.collectAsState()
    val report by Cat.report.collectAsState()
    val tuneBlock by Cat.tuneBlock.collectAsState()
    val debug by Cat.debug.collectAsState()
    val clients by Cat.clients.collectAsState()
    val error by Cat.error.collectAsState()
    val status by Radio.status.collectAsState()
    var wifi by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { while (true) { wifi = Cat.wifiAddress(ctx); delay(2000) } }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        SheetTitle("CAT control")
        Text("lets a logger or digital program run the radio", color = Dim, fontSize = 11.sp)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            SwitchRow("CAT server", "off until you turn it on", on) { Cat.setOn(it) }
            Label("WHO CAN CONNECT")
            Seg(listOf("This phone only", "My network too"), if (network) 1 else 0) { Cat.setNetwork(it == 1) }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(11.dp)).background(Color(0x0DFFFFFF)).padding(horizontal = 12.dp, vertical = 7.dp)) {
                Text("In the other program: Kenwood TS-2000, network", color = Dim, fontSize = 10.sp)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(if (network) wifi ?: "no WiFi" else "127.0.0.1", color = Txt, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                    Text(":", color = Dim, fontSize = 17.sp)
                    PortField(port) { Cat.setPort(it) }
                }
            }
            val running = status.phase == Phase.RUNNING
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                val (c, t) = when {
                    !on -> Dim to "Off"
                    !running || Radio.playback.value -> Amb to "Starts with the radio"
                    error != 0 -> Red to "Port $port is in use: pick another"
                    clients > 0 -> Grn to if (clients == 1) "1 program connected" else "$clients programs connected"
                    else -> Acc to "Waiting for a program"
                }
                Box(Modifier.size(9.dp).clip(CircleShape).background(c))
                Text(t, color = Txt, fontSize = 12.sp)
            }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            SwitchRow("CAT may transmit", "and change the drive. Transmit enabled and the TX timeout still apply", mayTx) { Cat.setMayTx(it) }
            SwitchRow("Auto report", "sends frequency changes by itself, to programs that connect from now on", report) { Cat.setReport(it) }
            SwitchRow("Ignore CAT during TUNE", "so a program can't drop the tune carrier", tuneBlock) { Cat.setTuneBlock(it) }
            SwitchRow("Debug log", "every command, in the phone's log", debug) { Cat.setDebug(it) }
        }
    }
}

/** The port, typed; deskHPSDR's range. Takes effect on Done or on leaving the field: each change restarts the server. */
@Composable
internal fun PortField(port: Int, set: (Int) -> Unit) {
    var text by remember(port) { mutableStateOf("$port") }
    val ok = (text.toIntOrNull() ?: 0) in 1025..65535
    val focus = androidx.compose.ui.platform.LocalFocusManager.current
    val apply by androidx.compose.runtime.rememberUpdatedState { text.toIntOrNull()?.let(set) }
    androidx.compose.runtime.DisposableEffect(Unit) { onDispose { apply() } }
    Box(Modifier.width(72.dp).clip(RoundedCornerShape(8.dp)).background(Color(0xFF0F1624))
        .border(1.dp, if (ok) Line else Red, RoundedCornerShape(8.dp)).padding(horizontal = 8.dp, vertical = 2.dp)) {
        BasicTextField(
            value = text,
            onValueChange = { t -> text = t.filter { it.isDigit() }.take(5) },
            singleLine = true,
            textStyle = TextStyle(color = Txt, fontSize = 17.sp, fontWeight = FontWeight.SemiBold),
            cursorBrush = SolidColor(Acc),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = androidx.compose.ui.text.input.ImeAction.Done),
            keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { apply(); focus.clearFocus() }),
            modifier = Modifier.onFocusChanged { if (!it.isFocused) apply() },
        )
    }
}
