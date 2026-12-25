// droidHPSDR - GPL v3 or later.
//
// M6 (Randal's pick B, pictures F1/F2 in tools/mockups/layouts8.js): the
// HL2's lines of deskHPSDR's Radio menu as a section of the SDR Device sheet,
// and deskHPSDR's P1 Setup (reboot, EEPROM network settings) on its own page,
// over Ethernet only, behind a warning. See docs/M6-INVENTORY.md.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The HL2 settings (deskHPSDR keeps them in its props file; we keep them here and send them at every start). */
internal object Hl2 {
    private lateinit var prefs: SharedPreferences
    val codec = MutableStateFlow(true)        // HL2+ (AK4951); false = no codec
    val board = MutableStateFlow(0)           // filter board: 0 N2ADR (LPF RX + TX + HPF), 1 N2ADR (LPF TX only), 2 none
    val hpf = MutableStateFlow(true)          // "+RX: N2ADR HPF 3MHz" (TX only mode)
    val ppm = MutableStateFlow(0.0)           // Freq. Calibration (ppm factor)
    val adcCal = MutableStateFlow(ADC_CAL)    // ADC Gain Calibration (dB)
    val forceIob = MutableStateFlow(false)    // HL2 Force IO Board
    val splitOff = MutableStateFlow(false)    // Disable Split on Band Change
    val region60 = MutableStateFlow(0)        // 60 m channel markers: 0 None (VFO), 1 UK, 2 US, 3 WRC-15, 4 CA
    val beacons = MutableStateFlow(false)     // IARU protected beacon areas (Region 1)
    val contestFree = MutableStateFlow(false) // IARU contest-free areas (Region 1)
    /** The 60 m channels on the spectrum (Hz centre to Hz width), read from deskHPSDR's table. */
    val channels60 = MutableStateFlow<List<Pair<Long, Long>>>(emptyList())

    // engine.hl2Set fields (droid_app.h)
    private const val F_CODEC = 0
    private const val F_FILTER = 1
    private const val F_HPF = 2
    private const val F_PPM = 3
    private const val F_ADC = 4
    private const val ADC_CAL = 14   // deskHPSDR's for the HL2 (radio.c); 0 until 2026-12-25: the S-meter read 14 dB low
    private const val F_FORCE = 5
    private const val F_SPLIT_OFF = 6
    private const val F_REGION60 = 7
    private const val F_IARU = 8

    fun init(ctx: Context) {
        prefs = ctx.getSharedPreferences("radio", Context.MODE_PRIVATE)
        load()
    }

    /** The phone's own (Direct) values. */
    private fun load() {
        codec.value = prefs.getBoolean("hl2.codec", true)
        board.value = prefs.getInt("hl2.board", if (prefs.getBoolean("hl2.txOnly", false)) 1 else 0)
        hpf.value = prefs.getBoolean("hl2.hpf", true)
        ppm.value = prefs.getFloat("hl2.ppm", 0f).toDouble()
        adcCal.value = prefs.getInt("hl2.adcCal", ADC_CAL)
        forceIob.value = prefs.getBoolean("hl2.forceIob", false)
        splitOff.value = prefs.getBoolean("hl2.splitOff", false)
        region60.value = prefs.getInt("hl2.region60", 0)
        beacons.value = prefs.getBoolean("hl2.beacons", false)
        contestFree.value = prefs.getBoolean("hl2.contestFree", false)
    }

    /** After every start: the radio core begins with deskHPSDR's HL2 defaults. */
    fun apply() {
        engine.hl2Set(F_FORCE, if (forceIob.value) 1.0 else 0.0)
        engine.hl2Set(F_CODEC, if (codec.value) 1.0 else 0.0)
        engine.hl2Set(F_HPF, if (hpf.value) 1.0 else 0.0)
        // never chosen here: what the radio's settings file says (a copied deskHPSDR profile)
        if (!prefs.contains("hl2.board") && !prefs.contains("hl2.txOnly")) board.value = engine.ocGet().substringBefore('|').toIntOrNull() ?: 0
        engine.hl2Set(F_FILTER, board.value.toDouble())
        engine.hl2Set(F_PPM, ppm.value)
        engine.hl2Set(F_ADC, adcCal.value.toDouble())
        engine.hl2Set(F_SPLIT_OFF, if (splitOff.value) 1.0 else 0.0)
        engine.hl2Set(F_IARU, Radio.region.value.toDouble())
        engine.hl2Set(F_REGION60, region60.value.toDouble())
    }

    /** The region's 60 m channels, as deskHPSDR has them now (Radio's poll calls this about once a second). */
    fun readChannels() {
        val l = engine.channels60m().split(";").filter { it.contains(':') }
            .map { it.substringBefore(':').toLong() to it.substringAfter(':').toLong() }
        if (l != channels60.value) channels60.value = l
    }

    fun sendIaru() { send(F_IARU, Radio.region.value.toDouble()) }

    private fun send(f: Int, v: Double) { if (Radio.running) engine.hl2Set(f, v); remoteSetMs = RemoteEngine.nowMs() }
    /** Kept on the phone in Direct only: in Remote these are the server's (read back by [pollRemote]). */
    private fun keep(edit: SharedPreferences.Editor.() -> Unit) { if (engine === Native) prefs.edit().apply(edit).apply() }
    fun setCodec(on: Boolean) { codec.value = on; keep { putBoolean("hl2.codec", on) }; send(F_CODEC, if (on) 1.0 else 0.0) }
    fun setBoard(b: Int) { board.value = b; keep { putInt("hl2.board", b) }; if (!Radio.playback.value) send(F_FILTER, b.toDouble()); Radio.save() }   // not from the demo: the next start sends it
    fun setHpf(on: Boolean) { hpf.value = on; keep { putBoolean("hl2.hpf", on) }; send(F_HPF, if (on) 1.0 else 0.0) }
    fun setPpm(v: Double) { ppm.value = v; keep { putFloat("hl2.ppm", v.toFloat()) }; send(F_PPM, v) }
    fun setAdcCal(v: Int) { adcCal.value = v; keep { putInt("hl2.adcCal", v) }; send(F_ADC, v.toDouble()) }
    fun setSplitOff(on: Boolean) { splitOff.value = on; keep { putBoolean("hl2.splitOff", on) }; send(F_SPLIT_OFF, if (on) 1.0 else 0.0) }
    fun setRegion60(r: Int) {
        region60.value = r
        keep { putInt("hl2.region60", r) }
        remoteSetMs = RemoteEngine.nowMs()
        if (Radio.running) engine.hl2Set(F_REGION60, r.toDouble())   // the poll picks up the new table
        else channels60.value = emptyList()   // the next start sends it and reads the new table
    }
    fun setBeacons(on: Boolean) { beacons.value = on; prefs.edit().putBoolean("hl2.beacons", on).apply() }   // the phone's drawing only
    fun setContestFree(on: Boolean) { contestFree.value = on; prefs.edit().putBoolean("hl2.contestFree", on).apply() }
    fun setForceIob(on: Boolean) { forceIob.value = on; keep { putBoolean("hl2.forceIob", on) }; send(F_FORCE, if (on) 1.0 else 0.0) }

    // ---- Remote (2026-12-19, Randal): the sheet shows the server's values, which it keeps in its own settings ----
    @Volatile private var remoteSetMs = 0L   // RemoteEngine's clock: the phone's time sync may set the wall clock back
    private val engineLock = Any()

    /** Remote connected / back to Direct (Remote.kt): the server's values come with the next poll; Direct's own again
     *  (under the lock the poll takes: a poll already under way can't put the server's back after this, code review). */
    fun engineChanged(remote: Boolean) {
        synchronized(engineLock) { if (!remote) { load(); Radio.directRegion() } }
    }

    /** Remote: the server's values (its "hl2set" list), unless the sheet has just set one (its answer is on the way). */
    fun pollRemote(e: RemoteEngine) { synchronized(engineLock) { pollLocked(e) } }

    private fun pollLocked(e: RemoteEngine) {
        if (Engines.current !== e) return
        if (RemoteEngine.nowMs() - remoteSetMs < 1500) return
        val v = e.hl2Settings().split("|").map { it.toDoubleOrNull() }
        if (v.size != 9 || v.any { it == null }) return
        codec.value = v[F_CODEC] != 0.0
        board.value = v[F_FILTER]!!.toInt()
        hpf.value = v[F_HPF] != 0.0
        ppm.value = v[F_PPM]!!
        adcCal.value = v[F_ADC]!!.toInt()
        forceIob.value = v[F_FORCE] != 0.0
        splitOff.value = v[F_SPLIT_OFF] != 0.0
        region60.value = v[F_REGION60]!!.toInt()
        Radio.remoteRegion(v[F_IARU]!!.toInt())
    }
}

/** What old_protocol.c's IO board detection found. */
private data class IoInfo(val iob: Boolean, val pico: Boolean, val lpf: String, val gateware: Int)

private fun ioInfo(): IoInfo {
    val p = engine.hl2Info().split("|")
    return IoInfo(p[0] == "1", p[1] == "1", p.getOrElse(2) { "" }, p.getOrElse(3) { "0" }.toIntOrNull() ?: 0)
}

/** deskHPSDR's SDR Device (Radio) menu, the HL2's lines (picture F1). */
@Composable
internal fun SdrDeviceSheet(st: Status, openSetup: () -> Unit) {
    val region by Radio.region.collectAsState()
    val codec by Hl2.codec.collectAsState()
    val board by Hl2.board.collectAsState()
    val hpf by Hl2.hpf.collectAsState()
    val ppm by Hl2.ppm.collectAsState()
    val adc by Hl2.adcCal.collectAsState()
    val force by Hl2.forceIob.collectAsState()
    var io by remember { mutableStateOf(IoInfo(false, false, "", 0)) }
    LaunchedEffect(st.phase) { while (true) { io = ioInfo(); delay(1000) } }
    SheetTitle("SDR Device")
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            Label("BAND PLAN REGION")
            Seg(listOf("Region 1", "Region 2", "Region 3"), region - 1, h = 30) { Radio.setRegion(it + 1) }
            val r60 by Hl2.region60.collectAsState()
            val bea by Hl2.beacons.collectAsState()
            val cf by Hl2.contestFree.collectAsState()
            Label("60 M CHANNEL MARKERS")
            Seg(listOf("None", "UK", "US", "WRC-15", "CA"), r60, h = 30) { Hl2.setRegion60(it) }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Toggle("Beacon areas", bea, Modifier.weight(1f), enabled = region == 1, sub = "Region 1") { Hl2.setBeacons(it) }
                Toggle("Contest-free", cf, Modifier.weight(1f), enabled = region == 1, sub = "Region 1") { Hl2.setContestFree(it) }
            }
            Label("HL2 · IO BOARD")
            IoStatus(st, io, force)
            Toggle("Force IO board", force, Modifier.fillMaxWidth(), sub = "if it isn't found") { Hl2.setForceIob(it) }
            Label("HL2+ AUDIO CODEC")
            Seg(listOf("HL2+ (AK4951)", "None"), if (codec) 0 else 1, h = 30) { Hl2.setCodec(it == 0) }
            val delayMs by Radio.rowDelayMs.collectAsState()
            Setting("Tuning delay trim (test): 0 = automatic", delayMs.toDouble(), -100f..200f, 5.0,
                { if (it == 0.0) "auto" else "%+.0f ms".format(it) }) { Radio.setRowDelay(it.toInt()) }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            Label("FILTER BOARD")
            FilterBoard(h = 30)
            Toggle("3 MHz HPF on receive", hpf, Modifier.fillMaxWidth(), enabled = board == 1, sub = "TX only mode") { Hl2.setHpf(it) }
            Label("CALIBRATION")
            Setting("FREQUENCY", ppm, -10f..10f, 0.1, { "%+.1f ppm".format(it) }) { Hl2.setPpm(it) }
            Setting("ADC GAIN (S-meter and spectrum)", adc.toDouble(), -20f..20f, 1.0, { "%+.0f dB".format(it) }) {
                Hl2.setAdcCal(it.toInt())
            }
            val remote = inRemote()
            Box(
                Modifier.fillMaxWidth().padding(top = 4.dp).clip(RoundedCornerShape(10.dp))
                    .border(1.dp, Amb.copy(alpha = if (remote) 0.2f else 0.5f), RoundedCornerShape(10.dp))
                    .clickable(enabled = !remote, onClick = openSetup).padding(vertical = 8.dp),
                contentAlignment = Alignment.Center,
            ) { Text("HL2 setup: reboot, network  ›", color = if (remote) Dim.copy(alpha = 0.4f) else Amb, fontSize = 13.sp, fontWeight = FontWeight.Medium) }
            if (remote) NotInRemote("Not in Remote: only from the phone, on the USB Ethernet link to the radio")
            else Text("Ethernet only · behind a warning", color = Dim, fontSize = 10.sp)
        }
    }
}

@Composable
private fun IoStatus(st: Status, io: IoInfo, force: Boolean) {
    val live = st.phase == Phase.RUNNING
    val (dot, text, sub) = when {
        !live -> Triple(Dim, "Start the radio to detect it", "")
        io.pico -> Triple(Grn, "Pico found", "IO board controller (your XPA125B firmware)")
        io.iob && force -> Triple(Amb, "Forced on", "detection skipped")
        io.iob -> Triple(Grn, "N2ADR IO board found", "")
        else -> Triple(Red, "No IO board found", "try Force IO board")
    }
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(11.dp)).background(dot.copy(alpha = 0.08f))
            .border(1.dp, dot.copy(alpha = 0.35f), RoundedCornerShape(11.dp)).padding(horizontal = 10.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(Modifier.size(8.dp).clip(CircleShape).background(dot))
        Column(Modifier.weight(1f)) {
            Text(text, color = Txt, fontSize = 12.sp)
            if (sub.isNotEmpty()) Text(sub, color = Dim, fontSize = 10.sp)
        }
        if (live && io.pico && io.lpf.isNotEmpty()) Text("LPF ${io.lpf}", color = Dim, fontSize = 10.5.sp)
    }
}

/** deskHPSDR's P1 Setup for the HL2 (picture F2): Ethernet only, every action asks first. */
@Composable
internal fun Hl2SetupSheet(st: Status, onStart: () -> Unit, onStop: () -> Unit) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf("") }
    var result by remember { mutableStateOf("") }
    var ask by remember { mutableStateOf<Pair<String, suspend () -> String>?>(null) }
    var mac by remember { mutableStateOf("") }
    val wired = st.network == "Ethernet"
    val gw = remember(st.phase) { ioInfo().gateware }
    SheetTitle("HL2 setup")
    Text(
        "These change the HL2 itself. Only over the USB Ethernet link, never WiFi. The radio stops while " +
            "they run. Network settings take effect after a reboot.",
        color = Color(0xFFFFB0B0), fontSize = 11.sp,
        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(11.dp)).background(Color(0x1FFF4D4D))
            .border(1.dp, Color(0x73FF4D4D), RoundedCornerShape(11.dp)).padding(10.dp),
    )
    Text(
        if (wired) "● Ethernet  ${Radio.wiredIp.value}" + (if (gw > 0) " · gateware ${gw / 10}.${gw % 10}" else "")
        else "Connect the USB Ethernet adapter and start the radio once: setup is Ethernet only.",
        color = if (wired) Grn else Amb, fontSize = 12.sp,
    )
    // every action: ask, stop the radio, run it off the main thread, say what happened
    fun run(question: String, action: suspend () -> String) { ask = question to action }
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Label("REBOOT")
            SmallButton("Reboot HL2, then find it again", Modifier.fillMaxWidth()) {
                if (wired && busy.isEmpty()) run("Reboot the HL2? The radio stops and starts again in about 15 s.") {
                    val e = Native.hl2Reboot()
                    if (e.isEmpty()) {
                        withContext(Dispatchers.Main) { busy = "HL2 rebooting… starting again in 15 s" }
                        delay(15_000)
                        withContext(Dispatchers.Main) { onStart() }
                        "Rebooted. Starting the radio again."
                    } else e
                }
            }
            Label("GATEWARE")
            Text("Updating the gateware from the phone comes as its own step: a failed flash needs a JTAG recovery, " +
                "so it gets tested on its own first.", color = Dim, fontSize = 10.5.sp)
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Label("NETWORK (EEPROM, after a reboot)")
            SmallButton("Prefer DHCP", Modifier.fillMaxWidth()) {
                if (wired && busy.isEmpty()) run("Write \"prefer DHCP\" to the HL2's EEPROM (and switch a static IP off)?") {
                    Native.hl2Dhcp().ifEmpty { "DHCP preference saved. Reboot the HL2 to use it." }
                }
            }
            Label("ALTERNATE MAC (last two bytes, HH:HH)")
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(mac, { mac = it.take(5).uppercase() }, Modifier.weight(1f), singleLine = true,
                    placeholder = { Text("13:DD", color = Dim) },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Ascii))
                SmallButton("Save", Modifier.padding(start = 2.dp)) {
                    val m = Regex("^([0-9A-F]{2}):([0-9A-F]{2})$").find(mac)
                    if (m == null) result = "Enter the last two MAC bytes as HH:HH (hexadecimal)."
                    else if (wired && busy.isEmpty()) {
                        val a = m.groupValues[1].toInt(16); val b = m.groupValues[2].toInt(16)
                        run("Write the alternate MAC …:$mac to the HL2's EEPROM? A DHCP reservation for the old MAC stops matching.") {
                            Native.hl2Mac(a, b).ifEmpty { "Alternate MAC saved. Reboot the HL2 to use it." }
                        }
                    }
                }
            }
            Label("STATIC IP")
            Text("Not offered: it switches DHCP off, so the HL2 can't be found on WiFi any more.", color = Dim, fontSize = 10.5.sp)
        }
    }
    if (busy.isNotEmpty()) Text(busy, color = Amb, fontSize = 12.sp)
    if (result.isNotEmpty()) Text(result, color = if (result.contains("saved") || result.startsWith("Rebooted")) Grn else Red, fontSize = 12.sp)
    ask?.let { (q, action) ->
        AlertDialog(
            onDismissRequest = { ask = null },
            title = { Text("HL2 setup") },
            text = { Text(q) },
            confirmButton = {
                TextButton({
                    ask = null
                    busy = "Working…"
                    result = ""
                    scope.launch {
                        if (Radio.running) { onStop(); delay(1500) }
                        val r = withContext(Dispatchers.IO) { action() }
                        busy = ""
                        result = r
                    }
                }) { Text("Yes, do it", color = Red) }
            },
            dismissButton = { TextButton({ ask = null }) { Text("Cancel") } },
        )
    }
}

/**
 * deskHPSDR's ANT menu for an HL2 with its IO board (picture H1): per band,
 * the main antenna or the board's separate RX input (any RX antenna but ANT1
 * switches the board's RF mode, old_protocol.c). Kept in the props file.
 */
@Composable
internal fun AntSheet() {
    SheetTitle("Ant")
    val st by Radio.status.collectAsState()
    val playing by Radio.playback.collectAsState()
    val live = st.phase == Phase.RUNNING && !playing
    if (!live) {
        Text("Start the radio first: the antennas are deskHPSDR's band settings.", color = Dim, fontSize = 12.sp)
        return
    }
    Text("Your IO board switches receive to its separate RX input on the bands set to \"RX in\". TX antenna comes with M7.",
        color = Dim, fontSize = 11.sp)
    val hf = remember(live) { Radio.bands().filter { it.index in 2..13 || it.index >= Radio.XVTR0 } }
    var ants by remember(live) { mutableStateOf(hf.associate { it.index to engine.bandRxAnt(it.index) }) }
    hf.chunked(2).forEach { pair ->
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            pair.forEach { b ->
                Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(b.title, color = Txt, fontSize = 12.sp, modifier = Modifier.width(40.dp))
                    Box(Modifier.weight(1f)) {
                        Seg(listOf("ANT1", "RX in"), if ((ants[b.index] ?: 0) == 0) 0 else 1, h = 28) {
                            val a = if (it == 0) 0 else 3   // EXT1: any non-ANT1 choice is the IO board's RX input
                            engine.setBandRxAnt(b.index, a)
                            ants = ants + (b.index to a)
                        }
                    }
                }
            }
            if (pair.size == 1) Box(Modifier.weight(1f))
        }
    }
}
