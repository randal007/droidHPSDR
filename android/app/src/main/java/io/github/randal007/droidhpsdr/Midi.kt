// droidHPSDR - GPL v3 or later.
//
// M8 step 3, MIDI (Randal's pictures Q3 + Q4, 2026-12-06): controllers with
// knobs, wheels and buttons, by Bluetooth or USB. Android's MidiManager gives
// the same bytes for both; android/native/app/midi_app.c runs them through
// deskHPSDR's own MIDI code. Untested with a real controller (Randal has none).
//
// Controllers are connected while the radio runs. The ones the operator
// connected are remembered, and connected again when they come back.
package io.github.randal007.droidhpsdr

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.media.midi.MidiDevice
import android.media.midi.MidiDeviceInfo
import android.media.midi.MidiManager
import android.media.midi.MidiOutputPort
import android.media.midi.MidiReceiver
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.ParcelUuid
import android.os.SystemClock
import android.util.Log
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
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
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import java.util.UUID

/** One assignment: midi_app.c's 19 numbers (event, channel, note, type, action, invert, toggle, 12 wheel values). */
internal class MidiMap(val v: IntArray, val name: String) {
    val event get() = v[0]; val channel get() = v[1]; val note get() = v[2]; val type get() = v[3]; val action get() = v[4]
}

internal class MidiAction(val id: Int, val types: Int, val tx: Boolean, val name: String)

// All of the state below is the main thread's; only the bytes come on Android's MIDI threads.
@SuppressLint("MissingPermission")   // checked in hasBluetooth(); a refusal in between is caught
internal object Midi {
    const val NOTE = 1; const val CTRL = 2; const val PITCH = 3     // midi_layer.h MIDIevent
    const val KEY = 1; const val KNOB = 2; const val WHEEL = 4      // actions.h ACTIONtype
    private const val SLOTS = 4                                     // droid_app.h MIDI_DEVICES
    private const val F_TX = 0; private const val F_PAIRS = 1       // droid_app.h MIDIF_*
    private val SERVICE = UUID.fromString("03B80E5A-EDE8-4B33-A751-6CE34EC4C700")   // Bluetooth MIDI's

    enum class State { OFF, MISSING, FAILED, CONNECTING, ON }
    class Controller(val key: String, val name: String, val kind: String, val state: State)

    private lateinit var app: Context
    private lateinit var prefs: SharedPreferences
    private val main = Handler(Looper.getMainLooper())
    val mayTx = MutableStateFlow(false)
    val pairs = MutableStateFlow(false)
    val controllers = MutableStateFlow<List<Controller>>(emptyList())
    val connected = MutableStateFlow(0)
    val finding = MutableStateFlow(false)
    val note = MutableStateFlow("")

    private val manager: MidiManager? by lazy {
        if (app.packageManager.hasSystemFeature(PackageManager.FEATURE_MIDI)) app.getSystemService(MidiManager::class.java) else null
    }
    private val wanted = LinkedHashMap<String, String>()            // key to name: the operator connected these; saved
    private val present = LinkedHashMap<String, MidiDeviceInfo>()   // Android has these now
    private val found = LinkedHashMap<String, Pair<BluetoothDevice, String>>()   // seen over Bluetooth, not connected
    private val opening = HashMap<String, Long>()                   // since when
    private val retryAt = HashMap<String, Long>()
    private val failed = HashSet<String>()                          // the last try to connect didn't work
    private const val FULL = "No more than $SLOTS controllers at once (one with several ports counts for each)"
    private val open = HashMap<String, Opened>()
    private var active = false
    private var refusedThen = 0

    private class Rx(val slot: Int) : MidiReceiver() {
        @Volatile var dead = false
        override fun onSend(msg: ByteArray, offset: Int, count: Int, timestamp: Long) {
            if (!dead) engine.midiBytes(slot, msg, offset, count, timestamp)
        }
    }
    private class Port(val port: MidiOutputPort, val rx: Rx)
    private class Opened(val device: MidiDevice, val id: Int, val ports: List<Port>)

    fun init(ctx: Context) {
        app = ctx.applicationContext
        prefs = ctx.getSharedPreferences("midi", Context.MODE_PRIVATE)
        mayTx.value = prefs.getBoolean("mayTx", false)
        pairs.value = prefs.getBoolean("pairs", false)
        prefs.getStringSet("wanted", emptySet())!!.sorted().forEach {
            val p = it.split('\t', limit = 2)
            if (p.size == 2) wanted[p[0]] = p[1]
        }
    }

    /** After every start of the radio, from its start thread; in Remote too: the controllers are this phone's, so its two
     *  switches go to the server (what each control does is kept with the radio's settings, there). */
    fun apply() {
        engine.midiSet(F_TX, if (mayTx.value) 1.0 else 0.0)
        engine.midiSet(F_PAIRS, if (pairs.value) 1.0 else 0.0)
        main.post {
            begin()
            for (o in open.values) for (p in o.ports) engine.midiOpen(p.rx.slot)   // a link that came back: a new engine
        }
    }

    fun setMayTx(v: Boolean) {
        mayTx.value = v
        prefs.edit().putBoolean("mayTx", v).apply()
        engine.midiSet(F_TX, if (v) 1.0 else 0.0)
    }

    fun setPairs(v: Boolean) {
        pairs.value = v
        prefs.edit().putBoolean("pairs", v).apply()
        engine.midiSet(F_PAIRS, if (v) 1.0 else 0.0)
    }

    /** Radio's poll, a few times a second. */
    fun poll() {
        val r = engine.midiRefused()
        if (r > refusedThen) Tx.note.value = "A MIDI controller tried to transmit: allow it in ☰ → MIDI" to System.currentTimeMillis()
        refusedThen = r
    }

    // ---- the assignments (midi_app.c)

    fun actions(): List<MidiAction> = engine.midiActions().lines().mapNotNull {
        val p = it.split('|', limit = 4)
        if (p.size == 4) MidiAction(p[0].toInt(), p[1].toInt(), p[2] == "1", p[3]) else null
    }

    fun maps(): List<MidiMap> = engine.midiList().lines().mapNotNull {
        val p = it.split('|', limit = 20)
        if (p.size == 20) MidiMap(IntArray(19) { i -> p[i].toInt() }, p[19]) else null
    }

    // ---- controllers coming and going

    private fun begin() {
        val mm = manager
        if (active || mm == null || !Radio.running || Radio.playback.value) return
        active = true
        present.clear()
        @Suppress("DEPRECATION") mm.registerDeviceCallback(devices, main)   // the newer ones need Android 13
        @Suppress("DEPRECATION") mm.devices.forEach(::arrived)
        // Bluetooth's own broadcasts don't come from the system's uid: they need "exported". Only the system can send them.
        app.registerReceiver(bluetooth, IntentFilter().apply {
            addAction(BluetoothDevice.ACTION_ACL_DISCONNECTED)
            addAction(BluetoothAdapter.ACTION_STATE_CHANGED)
        }, Context.RECEIVER_EXPORTED)
        main.post(tick)
    }

    /** The radio is switched off (RadioService). */
    fun end() {
        main.post {
            if (!active) return@post
            active = false
            main.removeCallbacks(tick)
            runCatching { manager?.unregisterDeviceCallback(devices) }
            runCatching { app.unregisterReceiver(bluetooth) }
            stopScan()
            open.keys.toList().forEach(::close)
            present.clear(); found.clear(); opening.clear(); retryAt.clear(); failed.clear()
            refresh()
        }
    }

    private val devices = object : MidiManager.DeviceCallback() {
        override fun onDeviceAdded(info: MidiDeviceInfo) { if (active) { arrived(info); work() } }
        override fun onDeviceRemoved(info: MidiDeviceInfo) {
            open.entries.filter { it.value.id == info.id }.map { it.key }.forEach(::close)
            val keys = present.filter { it.value.id == info.id }.keys.toSet()
            failed -= keys
            opening -= keys
            present.entries.removeAll { it.value.id == info.id }
            refresh()
        }
    }

    /** MidiManager's own news of a lost Bluetooth controller may be late or missing (Bluetooth switched off). */
    private val bluetooth = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            val gone = when (i.action) {
                BluetoothDevice.ACTION_ACL_DISCONNECTED -> {
                    @Suppress("DEPRECATION") val d: BluetoothDevice? = i.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE)
                    listOfNotNull(d?.let { "bt:${it.address}" })
                }
                BluetoothAdapter.ACTION_STATE_CHANGED -> {
                    val s = i.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.ERROR)
                    if (s != BluetoothAdapter.STATE_OFF && s != BluetoothAdapter.STATE_TURNING_OFF) return
                    scanEnded()
                    (open.keys + present.keys + found.keys).filter { it.startsWith("bt:") }
                }
                else -> return
            }
            gone.forEach { close(it); present.remove(it); found.remove(it); opening.remove(it); failed -= it }
            refresh()
        }
    }

    private fun keyOf(info: MidiDeviceInfo): String? {
        val p: Bundle = info.properties
        return when (info.type) {
            MidiDeviceInfo.TYPE_BLUETOOTH -> {
                @Suppress("DEPRECATION") val d: BluetoothDevice? = p.getParcelable(MidiDeviceInfo.PROPERTY_BLUETOOTH_DEVICE)
                d?.let { "bt:${it.address}" }
            }
            MidiDeviceInfo.TYPE_USB -> "usb:${nameOf(info)}:${p.getString(MidiDeviceInfo.PROPERTY_SERIAL_NUMBER) ?: ""}"
            else -> "app:${nameOf(info)}"
        }
    }

    private fun nameOf(info: MidiDeviceInfo): String =
        (info.properties.getString(MidiDeviceInfo.PROPERTY_NAME)
            ?: info.properties.getString(MidiDeviceInfo.PROPERTY_PRODUCT) ?: "MIDI controller").replace('\t', ' ')

    private fun kindOf(key: String) = when { key.startsWith("bt:") -> "Bluetooth"; key.startsWith("usb:") -> "USB"; else -> "app" }

    private fun arrived(info: MidiDeviceInfo) {
        if (info.outputPortCount == 0) return   // "output" is what it sends to us
        present[keyOf(info) ?: return] = info
    }

    /** Every 5 s: connect what is wanted and there; look for what is wanted and not. */
    private val tick = object : Runnable {
        override fun run() {
            if (!active) return
            work()
            main.postDelayed(this, 5000)
        }
    }

    private fun now() = SystemClock.elapsedRealtime()

    private fun work() {
        if (!active) return
        opening.entries.removeAll { now() - it.value > 20_000 }   // Android doesn't always say that it failed
        var missing = false
        for (key in wanted.keys.toList()) {
            if (key in open || key in opening) continue
            if (!tryOpen(key) && key.startsWith("bt:") && key !in present && key !in found) missing = true
        }
        if (missing && !scanning && opening.isEmpty() && now() - scanEndedAt > 15_000) startScan(ScanSettings.SCAN_MODE_LOW_POWER, 10_000)
        refresh()
    }

    /** False: it isn't there (or not yet again, after a failure). */
    private fun tryOpen(key: String): Boolean {
        val mm = manager ?: return false
        if (now() < (retryAt[key] ?: 0L)) return false
        val info = present[key]
        val bt = found[key]?.first
        if (info == null && bt == null) return false
        if (open.values.sumOf { it.ports.size } >= SLOTS) { note.value = FULL; return false }
        val since = now()
        opening[key] = since
        try {
            val done = MidiManager.OnDeviceOpenedListener { d -> opened(key, d) }
            if (info != null) mm.openDevice(info, done, main) else mm.openBluetoothDevice(bt!!, done, main)
        } catch (e: Exception) {
            Log.w("droidHPSDR", "MIDI: $key", e)
            failed(key)
        }
        return true
    }

    private fun failed(key: String) {
        opening.remove(key)
        if (key in present || key in found) failed += key   // else it left meanwhile
        found.remove(key)   // Bluetooth: to be seen again first
        retryAt[key] = now() + 8000
        refresh()
    }

    private fun opened(key: String, d: MidiDevice?) {
        opening.remove(key)
        if (d == null) { failed(key); return }
        if (!active || key !in wanted || key in open) { runCatching { d.close() }; refresh(); return }
        val ports = ArrayList<Port>()
        for (n in 0 until d.info.outputPortCount) {
            val used = open.values.flatMap { it.ports }.map { it.rx.slot } + ports.map { it.rx.slot }
            val slot = (0 until SLOTS).firstOrNull { it !in used }
            if (slot == null) { note.value = FULL; break }
            val p = d.openOutputPort(n) ?: continue
            val rx = Rx(slot)
            engine.midiOpen(slot)
            p.connect(rx)
            ports += Port(p, rx)
        }
        if (ports.isEmpty()) { runCatching { d.close() }; failed(key); return }
        Log.i("droidHPSDR", "MIDI: connected $key, ${ports.size} port(s)")
        open[key] = Opened(d, d.info.id, ports)
        retryAt.remove(key)
        failed -= key
        refresh()
    }

    private fun close(key: String) {
        val o = open.remove(key) ?: return
        if (note.value == FULL) note.value = ""
        for (p in o.ports) {
            p.rx.dead = true
            engine.midiGone(p.rx.slot)   // first: what it held on the air ends
            runCatching { p.port.disconnect(p.rx) }
            runCatching { p.port.close() }
        }
        runCatching { o.device.close() }
        found.remove(key)
        retryAt[key] = now() + 2000
        Log.i("droidHPSDR", "MIDI: $key is gone")
    }

    /** The page's Connect and Disconnect / Forget. */
    fun connect(c: Controller) {
        note.value = ""
        wanted[c.key] = c.name
        saveWanted()
        retryAt.remove(c.key)
        work()
    }

    fun disconnect(c: Controller) {
        wanted.remove(c.key)
        saveWanted()
        val bt = found[c.key]
        close(c.key)
        opening.remove(c.key)
        failed -= c.key
        bt?.let { found[c.key] = it }
        refresh()
    }

    private fun saveWanted() = prefs.edit().putStringSet("wanted", wanted.map { "${it.key}\t${it.value}" }.toSet()).apply()

    private fun refresh() {
        val keys = LinkedHashSet(wanted.keys) + present.keys + found.keys
        controllers.value = if (!active) emptyList() else keys.map { k ->
            val name = present[k]?.let(::nameOf) ?: found[k]?.second ?: wanted[k] ?: k
            Controller(k, name, kindOf(k), when {
                k in open -> State.ON
                k in opening && k in wanted -> State.CONNECTING
                k in wanted -> if (k in present || k in found || k in failed) State.FAILED else State.MISSING
                else -> State.OFF
            })
        }
        connected.value = open.size
    }

    // ---- finding Bluetooth controllers

    val bluetoothPermissions = arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT)
    fun hasBluetooth() = bluetoothPermissions.all { app.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }

    private var scanning = false
    private var scanEndedAt = -100_000L
    private val scanStop = Runnable { stopScan() }
    private fun scanner() = app.getSystemService(BluetoothManager::class.java)?.adapter?.takeIf { it.isEnabled }?.bluetoothLeScanner

    /** The page's button. */
    fun find() {
        note.value = ""
        if (!active) return
        if (!hasBluetooth()) { note.value = "Finding controllers needs the Nearby devices permission"; return }
        stopScan()
        found.clear()
        if (!startScan(ScanSettings.SCAN_MODE_LOW_LATENCY, 15_000)) { note.value = "Turn the phone's Bluetooth on first"; return }
        finding.value = true
        refresh()
    }

    private fun startScan(mode: Int, ms: Long): Boolean {
        if (!hasBluetooth()) return false
        return try {
            val s = scanner() ?: return false
            val filters = listOf(ScanFilter.Builder().setServiceUuid(ParcelUuid(SERVICE)).build()) +
                wanted.keys.filter { it.startsWith("bt:") }.map { ScanFilter.Builder().setDeviceAddress(it.removePrefix("bt:")).build() }
            s.startScan(filters, ScanSettings.Builder().setScanMode(mode).build(), scan)
            scanning = true
            main.postDelayed(scanStop, ms)
            true
        } catch (e: Exception) {
            Log.w("droidHPSDR", "MIDI: scan", e)
            false
        }
    }

    private fun scanEnded() {
        main.removeCallbacks(scanStop)
        scanning = false
        finding.value = false
        scanEndedAt = now()
        failed.removeAll { it.startsWith("bt:") && it !in found && it !in opening }   // not seen: it's off, or away
    }

    private fun stopScan() {
        if (!scanning) return
        runCatching { scanner()?.stopScan(scan) }
        scanEnded()
    }

    private val scan = object : ScanCallback() {
        override fun onScanFailed(errorCode: Int) {
            main.post {
                if (finding.value) note.value = "Bluetooth couldn't search just now: try again in half a minute"
                scanEnded()
            }
        }

        override fun onScanResult(callbackType: Int, result: ScanResult) {
            main.post {
                if (!active) return@post
                val key = "bt:${result.device.address}"
                if (key in open || key in opening) return@post
                val name = result.scanRecord?.deviceName ?: runCatching { result.device.name }.getOrNull() ?: wanted[key] ?: "Bluetooth controller"
                found[key] = result.device to name.replace('\t', ' ')
                if (key in wanted) work() else refresh()
            }
        }
    }
}

// ---------------------------------------------------------------- the page

@Composable
internal fun Btn(label: String, modifier: Modifier = Modifier, on: Boolean = false, enabled: Boolean = true, color: Color = Txt, click: () -> Unit) {
    Box(
        modifier.height(36.dp).clip(RoundedCornerShape(10.dp)).background(if (on) Color(0x333FD0FF) else Color(0x14FFFFFF))
            .clickable(enabled = enabled, onClick = click).padding(horizontal = 4.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = if (!enabled) Dim.copy(alpha = 0.5f) else if (on) Acc else color, fontSize = 12.sp,
            fontWeight = FontWeight.Medium, maxLines = 1)
    }
}

private fun kind(type: Int) = when (type) { Midi.KEY -> "Button"; Midi.KNOB -> "Knob"; else -> "Wheel" }
private fun where(event: Int, note: Int) = when (event) { Midi.NOTE -> "Note $note"; Midi.CTRL -> "CC $note"; else -> "Pitch wheel" }

@Composable
internal fun MidiSheet() {
    val status by Radio.status.collectAsState()
    val running = status.phase == Phase.RUNNING && !Radio.playback.value
    var edit by remember { mutableStateOf<MidiMap?>(null) }
    var adding by remember { mutableStateOf(false) }
    val actions = remember { Midi.actions() }
    if (running && (adding || edit != null)) {
        MidiEdit(edit, actions) { edit = null; adding = false }
        return
    }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        SheetTitle("MIDI")
        Text("knobs, wheels and buttons, by Bluetooth or USB", color = Dim, fontSize = 11.sp)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) { MidiControllers(running) }
        Column(Modifier.weight(1.15f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            var maps by remember(running) { mutableStateOf(Midi.maps()) }
            var sure by remember { mutableStateOf(false) }
            if (running && inRemote()) LaunchedEffect(Unit) { while (true) { delay(1000); maps = Midi.maps() } }   // the server's, as they come
            LaunchedEffect(sure) { if (sure) { delay(4000); sure = false } }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Label("WHAT EACH CONTROL DOES")
                if (running && maps.isNotEmpty()) Text(if (sure) "Tap again to delete all" else "Delete all", color = if (sure) Red else Dim, fontSize = 11.sp,
                    modifier = Modifier.clickable {
                        if (sure) { engine.midiClear(); Radio.save(); maps = Midi.maps() }
                        sure = !sure
                    })
            }
            if (running && inRemote()) Text("In Remote these are the server's own: set them up here once more.", color = Dim, fontSize = 10.5.sp)
            if (!running) Text("Start the radio first: the controls are kept with its settings.", color = Amb, fontSize = 12.sp)
            else {
                val tx = remember { actions.filter { it.tx }.map { it.id }.toSet() }
                maps.forEach { m ->
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Color(0x0DFFFFFF))
                            .clickable { edit = m }.padding(horizontal = 11.dp, vertical = 8.dp),
                        horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Text(kind(m.type), color = Txt, fontSize = 13.sp)
                            Text(where(m.event, m.note) + if (m.channel < 0) " · any ch" else " · ch ${m.channel + 1}", color = Dim, fontSize = 10.5.sp)
                        }
                        Text(m.name, color = if (m.action in tx) Red else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
                Btn("+ Add a control", Modifier.fillMaxWidth(), on = true) { adding = true }
            }
        }
    }
}

@Composable
private fun MidiControllers(running: Boolean) {
    val list by Midi.controllers.collectAsState()
    val finding by Midi.finding.collectAsState()
    val note by Midi.note.collectAsState()
    val mayTx by Midi.mayTx.collectAsState()
    val pairs by Midi.pairs.collectAsState()
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { Midi.find() }
    Label("CONTROLLERS")
    list.forEach { c ->
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Color(0x0DFFFFFF)).padding(start = 11.dp, top = 5.dp, bottom = 5.dp),
            horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                    Text(c.name, color = Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.weight(1f, fill = false))
                    Text(c.kind, color = Dim, fontSize = 10.sp)
                }
                val (col, t) = when (c.state) {
                    Midi.State.ON -> Grn to "Connected"
                    Midi.State.CONNECTING -> Acc to "Connecting"
                    Midi.State.MISSING -> Amb to if (c.kind == "Bluetooth") "Not here: connects when it's on" else "Not plugged in"
                    Midi.State.FAILED -> Amb to "Couldn't connect: trying again"
                    Midi.State.OFF -> Dim to "Off"
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Box(Modifier.size(8.dp).clip(CircleShape).background(col))
                    Text(t, color = Dim, fontSize = 11.sp)
                }
            }
            val off = c.state == Midi.State.OFF
            Text(if (off) "Connect" else if (c.state == Midi.State.MISSING) "Forget" else "Disconnect", color = Acc, fontSize = 12.sp,
                modifier = Modifier.clickable { if (off) Midi.connect(c) else Midi.disconnect(c) }.padding(horizontal = 11.dp, vertical = 9.dp))
        }
    }
    Btn(if (finding) "Looking…" else "Find Bluetooth controllers", Modifier.fillMaxWidth(), enabled = running && !finding) {
        if (Midi.hasBluetooth()) Midi.find() else ask.launch(Midi.bluetoothPermissions)
    }
    if (note.isNotEmpty()) Text(note, color = Amb, fontSize = 11.sp)
    SwitchRow("MIDI may transmit", "PTT, TUNE, VOX, CW key, and the drive (in red)", mayTx) { Midi.setMayTx(it) }
    SwitchRow("Ignore controller pairs", "for controllers that send everything twice", pairs) { Midi.setPairs(it) }
}

/** Picture Q4: a new control ([old] null: the one that is moved), or one of the list. */
@Composable
private fun MidiEdit(old: MidiMap?, actions: List<MidiAction>, done: () -> Unit) {
    var event by remember { mutableStateOf(old?.event ?: 0) }
    var note by remember { mutableStateOf(old?.note ?: 0) }
    var heard by remember { mutableStateOf(old?.channel ?: 0) }      // the channel it sends on
    var any by remember { mutableStateOf(old != null && old.channel < 0) }
    var type by remember { mutableStateOf(old?.type ?: Midi.KEY) }
    var action by remember { mutableStateOf(old?.action ?: 0) }
    var invert by remember { mutableStateOf(old != null && old.v[5] != 0) }
    var toggle by remember { mutableStateOf(old != null && old.v[6] != 0) }
    var wheel by remember { mutableStateOf(old?.v?.copyOfRange(7, 19) ?: WHEEL_DEFAULT) }
    var live by remember { mutableStateOf("") }
    var before by remember { mutableStateOf(old) }                   // the assignment this one replaces
    var failed by remember { mutableStateOf(false) }

    var chosen by remember { mutableStateOf(old != null) }           // the operator set something: another control that moves doesn't take over

    // nothing the controller does runs meanwhile; with the app in the background it all runs as usual
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle) {
        val obs = LifecycleEventObserver { _, e ->
            if (e == Lifecycle.Event.ON_RESUME) engine.midiLearn(true) else if (e == Lifecycle.Event.ON_PAUSE) engine.midiLearn(false)
        }
        lifecycle.addObserver(obs)   // it hears ON_RESUME at once
        onDispose { lifecycle.removeObserver(obs); engine.midiLearn(false) }
    }
    BackHandler { done() }
    LaunchedEffect(Unit) {
        val l = IntArray(7)   // count, event, channel, note, value, lowest, highest
        var seen = 0
        while (true) {
            engine.midiLearned(l)
            if (l[0] == 0) seen = 0   // learning started again
            if (l[0] != seen && l[0] > 0) {
                seen = l[0]
                val same = l[1] == event && l[3] == note && (l[2] == heard || any)
                // a wheel's touch sensor sends a note when it is let go: only a press chooses (the highest value: a quick
                // tap is over by the time this looks)
                val choose = !chosen && !same && !(l[1] == Midi.NOTE && l[6] == 0)
                if (choose) {
                    event = l[1]; heard = l[2]; note = l[3]
                    val known = Midi.maps().filter { it.event == event && it.note == note }
                        .let { m -> m.firstOrNull { it.channel == heard } ?: m.firstOrNull { it.channel < 0 } }
                    before = known
                    any = known != null && known.channel < 0
                    type = known?.type ?: if (event == Midi.NOTE) Midi.KEY else Midi.KNOB
                    action = known?.action ?: 0
                    invert = known != null && known.v[5] != 0
                    toggle = known != null && known.v[6] != 0
                    wheel = known?.v?.copyOfRange(7, 19) ?: WHEEL_DEFAULT
                    live = ""
                }
                if (choose || same) live = when (event) {
                    Midi.NOTE -> if (l[4] != 0) "pressed" else "released"
                    else -> "value ${l[4]}, so far ${l[5]} to ${l[6]}"
                }
            }
            delay(80)
        }
    }

    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        SheetTitle(if (old == null) "MIDI: add a control" else "MIDI: change a control")
        Text(if (old == null) "turn or press it, then choose what it does" else "", color = Dim, fontSize = 11.sp)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Color(0x1F3FD0FF))
                .border(1.dp, Acc.copy(alpha = 0.5f), RoundedCornerShape(10.dp)).padding(horizontal = 12.dp, vertical = 7.dp)) {
                if (event == 0) {
                    Text("Turn or press a control", color = Txt, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                    Text("on a connected controller", color = Dim, fontSize = 11.sp)
                } else {
                    Text(if (old == null) "This one moved" else "This control", color = Dim, fontSize = 10.sp)
                    Text(where(event, note).replace("CC", "Controller") + if (heard < 0) "" else " · channel ${heard + 1}",
                        color = Txt, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                    Text(listOfNotNull(before?.takeIf { old == null }?.let { "now: ${it.name}" }, live.ifEmpty { null }).joinToString(" · "),
                        color = Dim, fontSize = 11.sp)
                    if (old == null && chosen) Text("Choose another control", color = Acc, fontSize = 12.sp,
                        modifier = Modifier.clickable { chosen = false }.padding(vertical = 4.dp))
                }
            }
            if (event != 0) {
                Label("IT IS A")
                val kinds = when (event) { Midi.NOTE -> listOf(Midi.KEY); Midi.PITCH -> listOf(Midi.KNOB); else -> listOf(Midi.KEY, Midi.KNOB, Midi.WHEEL) }
                Seg(kinds.map(::kind), kinds.indexOf(type)) { i ->
                    type = kinds[i]; chosen = true
                    if (actions.none { it.id == action && it.types and type != 0 }) action = 0
                }
                if (heard >= 0) {
                    Label("LISTEN ON")
                    Seg(listOf("Channel ${heard + 1}", "Any channel"), if (any) 1 else 0) { any = it == 1; chosen = true }
                }
                if (event == Midi.CTRL && type == Midi.KEY)
                    SwitchRow("Toggle button", "for one that sends on, then off at the next press", toggle) { toggle = it; chosen = true }
                if (event != Midi.NOTE && !(type == Midi.KEY && toggle))
                    SwitchRow(if (type == Midi.KEY) "Reverse (pressed is 0)" else "Reverse direction", "", invert) { invert = it; chosen = true }
                if (type == Midi.WHEEL) {
                    Label("WHEEL VALUES (from, to)")
                    listOf("Left" to 4, "Right" to 6, "Fast left" to 2, "Fast right" to 8, "Very fast left" to 0, "Very fast right" to 10).chunked(2).forEach { r ->
                        Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                            r.forEach { (t, i) ->
                                Row(Modifier.weight(1f).clip(RoundedCornerShape(8.dp)).background(Color(0x0DFFFFFF)).padding(horizontal = 8.dp, vertical = 4.dp),
                                    verticalAlignment = Alignment.CenterVertically) {
                                    Text(t, color = Dim, fontSize = 10.sp, lineHeight = 11.sp, modifier = Modifier.weight(1f))
                                    ValueField(wheel[i], "$event $note $heard $i") { v -> chosen = true; wheel = wheel.copyOf().also { it[i] = v } }
                                    Text("–", color = Dim, fontSize = 11.sp)
                                    ValueField(wheel[i + 1], "$event $note $heard ${i + 1}") { v -> chosen = true; wheel = wheel.copyOf().also { it[i + 1] = v } }
                                }
                            }
                        }
                    }
                }
            }
        }
        Column(Modifier.weight(1.15f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Label("WHAT IT DOES")
            Column(Modifier.fillMaxWidth().height(186.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                if (event == 0) Text("First turn or press the control.", color = Dim, fontSize = 12.sp)
                else actions.filter { it.types and type != 0 }.chunked(3).forEach { row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                        row.forEach { a -> Btn(a.name, Modifier.weight(1f), on = a.id == action, color = if (a.tx) Red else Txt) { action = a.id; chosen = true } }
                        repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
            if (failed) Text("That combination isn't possible.", color = Red, fontSize = 11.sp)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Btn("Cancel", Modifier.weight(1f)) { done() }
                if (before != null) Btn("Delete", Modifier.weight(1f), color = Red) {
                    before!!.let { engine.midiDelete(it.event, it.channel, it.note) }
                    Radio.save()
                    done()
                }
                Btn("Save", Modifier.weight(2f), on = true, enabled = event != 0 && action != 0) {
                    val w = wheel.copyOf()
                    for (i in 0 until 12 step 2) if (w[i] < 0 || w[i + 1] < 0) { w[i] = -1; w[i + 1] = -1 }
                    val channel = if (any) -1 else heard
                    val v = intArrayOf(event, channel, note, type, action, if (invert) 1 else 0, if (toggle) 1 else 0) + w
                    if (engine.midiAssign(v)) {
                        before?.let { if (it.channel != channel) engine.midiDelete(it.event, it.channel, it.note) }
                        Radio.save()
                        done()
                    } else failed = true
                }
            }
        }
    }
}

// very fast left, fast left, left, right, fast right, very fast right: from, to (midi_menu.c's defaults)
private val WHEEL_DEFAULT = intArrayOf(-1, -1, -1, -1, 0, 63, 65, 127, -1, -1, -1, -1)

/** 0..127, or empty (-1). */
@Composable
private fun ValueField(value: Int, key: String, set: (Int) -> Unit) {
    var text by remember(key) { mutableStateOf(if (value < 0) "" else "$value") }
    BasicTextField(
        value = text,
        onValueChange = { t ->
            text = t.filter { it.isDigit() }.take(3).let { if ((it.toIntOrNull() ?: 0) > 127) "127" else it }
            set(text.toIntOrNull() ?: -1)
        },
        singleLine = true,
        textStyle = TextStyle(color = Txt, fontSize = 12.sp, textAlign = TextAlign.Center),
        cursorBrush = SolidColor(Acc),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
        modifier = Modifier.width(28.dp).clip(RoundedCornerShape(5.dp)).background(Color(0xFF0F1624)).padding(vertical = 3.dp),
    )
}
