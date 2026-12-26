// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.Manifest
import android.content.Context
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/**
 * M7, transmit (step 1: SSB voice, drive, PTT, TUNE). The fields are numbered
 * as in droid_app.h (TX_* settings, TXS_* live state); the native side is
 * android/native/app/transmit.c around deskHPSDR's transmitter.c.
 *
 * Randal's picks (docs/M7-INVENTORY.md, pictures m7-round1): one PTT chip,
 * held to transmit; one TX chip that opens the transmit panel (M5b); the
 * meter card becomes the TX meter while on the air (A); TX and PA pages in
 * the menu; mic from the HL2+ jack, the phone or a Bluetooth headset; TX
 * timeout 2 min; VOX off at every start; "Transmit enabled" off until he
 * switches it on.
 */
object Tx {
    const val ENABLED = 0; const val TIMEOUT = 1; const val PTT = 2; const val TUNE = 3; const val DRIVE = 4
    const val TUNE_DRIVE = 5; const val TUNE_USE_DRIVE = 6; const val DRIVE_PER_BAND = 7; const val MIC_GAIN = 8
    const val MIC_BOOST = 9; const val MIC_LOCAL = 10; const val FILTER_LOW = 11; const val FILTER_HIGH = 12
    const val USE_RX_FILTER = 13; const val SWR_PROT = 14; const val SWR_ALARM = 15; const val OUT_OF_BAND = 16
    const val MUTE_RX = 17; const val PA = 18; const val PA_POWER = 19; const val PA_CAL0 = 20
    const val INHIBIT_EN = 44; const val XIT_ON = 45; const val XIT = 46; const val PA_FILE = 47
    const val ON_AIR = 48; const val FWD = 49; const val REV = 50; const val SWR = 51; const val ALC = 52
    const val MIC = 53; const val HIGH_SWR = 54; const val SECONDS = 55; const val TIMEOUTS = 56; const val REFUSED = 57
    const val RADIO_PTT = 58; const val UNDERRUN = 59; const val OVERRUN = 60; const val OUT_OF_BAND_NOW = 61
    const val MAX_W = 62; const val PICO = 63; const val INHIBITED = 64; const val PA_FILE_OK = 65; const val VOX_PEAK = 66; const val APP_DRIVE = 70; const val APP_TUNE = 71
    const val VOX_REFUSED = 67; const val TX_MODE = 68; const val SCREEN_PTT = 69
    /** the live fields, the radio's and never the UI's: [LIVE] until [LIVE_END] */
    private const val LIVE = ON_AIR
    private const val LIVE_END = 72

    // step 2, the TX audio chain (droid_app.h TXA_*); "per mode" ones are kept per mode by deskHPSDR
    const val COMP = 72; const val COMP_LEVEL = 73; const val LEV = 74; const val LEV_GAIN = 75; const val LEV_DECAY = 76
    const val CESSB = 77; const val PHROT = 78; const val PHROT_STAGES = 79; const val PHROT_FREQ = 80
    const val CFC = 81; const val CFC_EQ = 82; const val EQ = 83; const val CTFMODE = 84
    const val DEXP = 85; const val DEXP_TRIGGER = 86; const val DEXP_EXP = 87; const val DEXP_ATTACK = 88
    const val DEXP_RELEASE = 89; const val DEXP_HOLD = 90; const val DEXP_TAU = 91; const val DEXP_HYST = 92
    const val DEXP_FILTER = 93; const val DEXP_FILTER_LOW = 94; const val DEXP_FILTER_HIGH = 95
    const val VOX = 96; const val VOX_THRESH = 97; const val VOX_HANG = 98
    const val MON = 99; const val MON_GAIN = 100; const val MON_POST = 101; const val ADDGAIN = 102; const val ADDGAIN_GAIN = 103
    /** 13 each: [0] added gain / unused / Pre Comp / Post Gain, [1..12] the points */
    const val EQ_GAIN0 = 104; const val EQ_FREQ0 = 117; const val CFC_FREQ0 = 130; const val CFC_LVL0 = 143; const val CFC_POST0 = 156
    // step 4, PureSignal (droid_app.h TXP_* / TXPS_*, puresignal.c = deskHPSDR's ps_menu.c)
    const val PS_ENABLE = 169; const val PS_RESET = 170; const val PS_RESUME = 171; const val PS_TWOTONE = 172
    const val PS_NOISE = 173; const val PS_NOISE_LEVEL = 174; const val PS_AUTO = 175; const val PS_ATT = 176
    const val PS_MON = 177; const val PS_ONESHOT = 178; const val PS_TOLERANCE = 179; const val PS_DELAY = 180
    const val PS_SETPK = 181; const val PS_ZERO_WARN = 182; const val PS_VOICE_ATT = 183
    /** live, the radio's: [PS_FEEDBACK] until [COUNT] */
    const val PS_FEEDBACK = 184; const val PS_COR_COUNT = 185; const val PS_SLN_CHECK = 186; const val PS_DG_COUNT = 187
    const val PS_CORRECTING = 188; const val PS_STATE = 189; const val PS_GETPK = 190; const val PS_WARN = 191
    const val PS_GEN_REFUSED = 192; const val PS_BAND = 193
    // step 3, CW (droid_app.h TXC_* / TXCS_*, cw.c = deskHPSDR's cw_menu.c for the HL2+'s keyer)
    const val CW_SPEED = 194; const val CW_MODE = 195; const val CW_WEIGHT = 196; const val CW_SPACING = 197
    const val CW_REVERSED = 198; const val CW_HANG = 199; const val CW_PTT_DELAY = 200; const val CW_SIDE_LEVEL = 201
    const val CW_PITCH = 202; const val CW_ZB_CORR = 203; const val CW_ZB_START = 204; const val CW_REARM = 205
    /** live, the radio's: [CW_ARMED] until [COUNT] */
    const val CW_ARMED = 206; const val CW_LOCK = 207; const val CW_ZB_ACTIVE = 208; const val CW_ZB_DONE = 209
    const val CW_ZB_HZ = 210; const val CW_NOW = 211
    const val COUNT = 212
    /** the audio chain's fields: set only while the radio runs (they belong to the mode it is in), never kept for later */
    private const val AUDIO = COMP

    /** deskHPSDR's band numbers (band.h) of the HL2's HF bands, for the PA page */
    val PA_BANDS = listOf("160m" to 2, "80m" to 3, "60m" to 4, "40m" to 5, "30m" to 6, "20m" to 7, "17m" to 8,
        "15m" to 9, "12m" to 10, "10m" to 11, "6m" to 13)
    val TIMEOUTS_MIN = listOf(1, 2, 3, 5, 10, 0)
    val MIC_SOURCES = listOf("HL2+ jack", "Phone", "Bluetooth")

    val v = MutableStateFlow(DoubleArray(COUNT).also {
        it[TIMEOUT] = 120.0; it[DRIVE] = 50.0; it[TUNE_DRIVE] = 2.0; it[DRIVE_PER_BAND] = 1.0; it[SWR_ALARM] = 3.0
        it[FILTER_LOW] = 100.0; it[FILTER_HIGH] = 2900.0; it[MUTE_RX] = 1.0; it[PA] = 1.0; it[PA_POWER] = 1.0
        it[MAX_W] = 8.0; it[SWR] = 1.0; it[ALC] = -100.0; it[MIC] = -100.0; it[VOX_HANG] = 250.0; it[VOX_THRESH] = 0.001
        it[MON_GAIN] = -6.0; it[MON_POST] = 1.0
        it[PS_TOLERANCE] = 2.0; it[PS_DELAY] = 150.0; it[PS_SETPK] = 0.24; it[PS_ZERO_WARN] = 1.0
        // radio.c's CW defaults
        it[CW_SPEED] = 16.0; it[CW_MODE] = 1.0; it[CW_WEIGHT] = 50.0; it[CW_HANG] = 500.0; it[CW_PTT_DELAY] = 30.0
        it[CW_SIDE_LEVEL] = 50.0; it[CW_PITCH] = 800.0; it[CW_ZB_CORR] = 15.0
        for (b in 0 until 24) it[PA_CAL0 + b] = 38.8
    })
    /** the safety switch (TX page): off until Randal turns it on; kept across starts */
    val enabled = MutableStateFlow(false)
    /** 0 HL2+ jack, 1 phone, 2 Bluetooth */
    val micSource = MutableStateFlow(0)
    /** a message for the screen (refusals, the timeout), with when it was set */
    val note = MutableStateFlow("" to 0L)
    /** PureSignal was switched on with TX ATT 0 (deskHPSDR's warning dialog) */
    val psWarn = MutableStateFlow(false)

    private lateinit var prefs: SharedPreferences
    private lateinit var appCtx: Context
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    @Volatile private var lastSetMs = 0L
    /** settings changed while the radio was stopped, field to value: sent at the next start (code review) */
    private val pending = LinkedHashMap<Int, Double>()
    private var pttJob: Job? = null
    /** the finger is down; checked and sent under [pttLock], so a repeat can't follow the release */
    private var pttHeld = false
    private val pttLock = Any()
    private var lastTimeouts = 0
    private var lastVoxRefused = 0
    private var lastPsWarn = 0
    private var lastGenRefused = 0
    private var lastZbDone = 0
    /** whose counters the last* are: a new engine's (Direct ↔ the server) start where they are (code review) */
    private var countedOn: Engine? = null
    /** VOX as the radio last reported it: only its own switch-off (timeout, stop) overrides a fresh tap (code review) */
    private var nativeVox = 0.0
    private var lastRefusedAt = 0.0

    fun init(ctx: Context) {
        if (::prefs.isInitialized) return
        appCtx = ctx.applicationContext
        prefs = ctx.getSharedPreferences("tx", Context.MODE_PRIVATE)
        enabled.value = prefs.getBoolean("enabled", false)
        micSource.value = prefs.getInt("micSource", 0)
    }

    private val running get() = Radio.running && !Radio.playback.value

    fun set(field: Int, value: Double) {
        if (field >= AUDIO && !running) return   // the drawer says "start the radio"
        val a = v.value.copyOf()
        a[field] = value
        v.value = a
        lastSetMs = System.currentTimeMillis()
        // the choice under the lock: apply() empties it once the app says it runs
        synchronized(pending) {
            if (running) {
                pending.remove(field)   // one from just before the start is out of date now
                engine.txSet(field, value)
            }
            // events and the VFO's XIT are never kept for later: they'd land on the radio at the next start
            else if (field != PTT && field != TUNE && field != PA_FILE && field != XIT && field != XIT_ON && field < LIVE)   // not AUDIO either
                pending[field] = value
        }
    }

    fun setEnabled(on: Boolean) {
        enabled.value = on
        // Remote: the switch is the server's (off at every connection), not the phone's saved Direct one
        if (engine === Native) prefs.edit().putBoolean("enabled", on).apply() else lastSetMs = System.currentTimeMillis()
        // also while stopped: the native side takes it at once, so the CW keyer's gate has it at the next start (code review)
        engine.txSet(ENABLED, if (on) 1.0 else 0.0)
    }

    /** The radio has just started, before the app says so: its poll would otherwise bring back the old values first. */
    fun sendPending() {
        synchronized(pending) { pending.forEach { (f, x) -> engine.txSet(f, x) }; pending.clear() }
        lastSetMs = System.currentTimeMillis()   // the poll doesn't overwrite them with the props' values meanwhile
    }

    /** After every start: the safety switch and the mic (the rest comes back from deskHPSDR's props file). */
    fun apply() {
        engine.txSet(ENABLED, if (enabled.value) 1.0 else 0.0)
        sendPending()   // again: set between the first time and the app saying it runs
        applyMic()
    }

    /** Remote connected / gone back to Direct (Remote.kt): the switch shown is the server's (off at every
     *  connection, until its first values come) or the phone's own again. */
    private val engineLock = Any()
    fun engineChanged(remote: Boolean) {
        synchronized(engineLock) { enabled.value = if (remote) false else prefs.getBoolean("enabled", false) }
        if (!remote) remoteOnAir(false)
    }

    private var remoteOnAirWas = false
    /** Remote: the server is on the air, so the GPU view draws the TX spectrum the server sends (gl_render.c) */
    private fun remoteOnAir(on: Boolean) {
        if (on == remoteOnAirWas) return
        remoteOnAirWas = on
        Native.setRemoteOnAir(on)
    }

    private var monNoted = false
    /** Remote: MON comes in the receive sound, which is silent while the phone's mic is open (remote_sound.c). It
     *  plays only into headphones: from the speaker the mic would send it, and the band, out again (code review). */
    private fun remoteMon(on: Boolean) {
        val play = on && onHeadphones()
        Native.remoteMonitor(play)
        val blocked = on && !play && synchronized(pttLock) { pttHeld }
        if (blocked && !monNoted) note.value = "MON needs headphones in Remote" to System.currentTimeMillis()
        monNoted = blocked
    }

    /** Where Android plays our sound now is a headset. A Bluetooth speaker looks like Bluetooth headphones. */
    private fun onHeadphones(): Boolean {
        val am = appCtx.getSystemService(AudioManager::class.java)
        val out = if (Build.VERSION.SDK_INT >= 33)
            am.getAudioDevicesForAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build())
        else am.getDevices(AudioManager.GET_DEVICES_OUTPUTS).filter { it.type in HEADPHONES }
        return out.isNotEmpty() && out.all { it.type in HEADPHONES }
    }

    private val HEADPHONES = setOf(
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_USB_HEADSET,
        AudioDeviceInfo.TYPE_USB_DEVICE, AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_BLE_HEADSET, AudioDeviceInfo.TYPE_HEARING_AID)

    /** The radio stopped (service): no Bluetooth call mode left behind, no on-air state on the screen. */
    fun stopped() {
        remoteOnAir(false)
        runCatching { appCtx.getSystemService(AudioManager::class.java).clearCommunicationDevice() }
        clearLive()
    }

    private fun clearLive() {
        val a = v.value.copyOf()
        for (i in LIVE until LIVE_END) if (i != MAX_W && i != TIMEOUTS) a[i] = 0.0
        a[PTT] = 0.0; a[TUNE] = 0.0; a[SWR] = 1.0; a[ALC] = -100.0; a[MIC] = -100.0; a[VOX] = 0.0   // the radio switches VOX off when it stops
        // PureSignal's status, and Two Tone / Noise (stopping ends them); the counters stay for the next run's compare
        for (i in PS_FEEDBACK..PS_GETPK) a[i] = 0.0
        a[PS_TWOTONE] = 0.0; a[PS_NOISE] = 0.0
        a[CW_ARMED] = 0.0; a[CW_ZB_ACTIVE] = 0.0   // the CW lock reason stays: the drawer shows why when it restarts
        if (!a.contentEquals(v.value)) v.value = a
    }

    // ---- the microphone: HL2+ jack, the phone's, or a Bluetooth headset ----

    fun hasMicPermission(ctx: Context) =
        ctx.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    fun setMicSource(src: Int) {
        micSource.value = src
        prefs.edit().putInt("micSource", src).apply()
        applyMic()
    }

    /** Remote just connected (link 8): the server starts on the phone's mic; tell it the pick. */
    fun remoteMic(e: Engine) = e.txSet(MIC_LOCAL, if (micSource.value == 0) 0.0 else 1.0)

    internal fun applyMic() {
        val am = appCtx.getSystemService(AudioManager::class.java)
        val src = micSource.value
        val remote = engine is RemoteEngine
        if (src == 0 || !hasMicPermission(appCtx)) {
            am.clearCommunicationDevice()
            Native.micRoute(0, false)   // Remote voice opens this route: not a Bluetooth headset no longer set up (code review)
            // Remote: the HL2+ jack only when it's picked; no permission keeps the phone's (silent, the note says why)
            if (running || remote) engine.txSet(MIC_LOCAL, if (remote && src != 0) 1.0 else 0.0)
            if (src != 0) note.value = "The phone mic needs the microphone permission" to System.currentTimeMillis()
            RadioService.micInUse(appCtx)   // the service drops the microphone type again
            return
        }
        var id = 0
        if (src == 2) {
            // a Bluetooth headset's mic: make it Android's communication device (SCO or LE audio)
            val bt = am.availableCommunicationDevices.firstOrNull {
                it.type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO || it.type == AudioDeviceInfo.TYPE_BLE_HEADSET
            }
            if (bt == null || !am.setCommunicationDevice(bt)) {
                note.value = "No Bluetooth headset connected: using the phone's mic" to System.currentTimeMillis()
            } else {
                id = am.getDevices(AudioManager.GET_DEVICES_INPUTS).firstOrNull {
                    (it.type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO || it.type == AudioDeviceInfo.TYPE_BLE_HEADSET) &&
                        it.productName == bt.productName
                }?.id ?: 0
            }
        } else {
            am.clearCommunicationDevice()
            id = am.getDevices(AudioManager.GET_DEVICES_INPUTS).firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_MIC }?.id ?: 0
        }
        Native.micRoute(id, src == 2 && id != 0)
        if (remote) {
            engine.txSet(MIC_LOCAL, 1.0)   // the phone reopens its own mic (remote_mic.c); the server needs only the pick
        } else if (running) {
            // a new device: close and open the input again
            engine.txSet(MIC_LOCAL, 0.0)
            engine.txSet(MIC_LOCAL, 1.0)
        }
        RadioService.micInUse(appCtx)   // Android stops a background mic unless the service says it uses one
    }

    // ---- PTT: held. The chip repeats it every 250 ms while the finger is down;
    //      the native side goes back to receive if the repeats stop (transmit.c) ----

    fun pttDown() {
        if (pttJob?.isActive == true) return
        synchronized(pttLock) { pttHeld = true }
        pttJob = scope.launch {
            while (isActive) {
                synchronized(pttLock) { if (pttHeld && running) engine.txSet(PTT, 1.0) }
                delay(250)
            }
        }
    }

    fun pttUp() {
        // the release goes after any repeat already on its way (the native queue keeps PTT events in order)
        synchronized(pttLock) {
            val was = pttHeld
            pttHeld = false
            if (was) engine.txSet(PTT, 0.0)   // also with the radio stopped: after a TX timeout it waits for this
        }
        pttJob?.cancel()
        pttJob = null
    }

    fun tune(on: Boolean) = set(TUNE, if (on) 1.0 else 0.0)

    /** Radio's poll loop (every 50 ms while running). */
    fun poll(buf: DoubleArray) {
        if (!running) { clearLive(); remoteOnAir(false); return }
        val e = engine   // one engine for the whole poll (code review: Remote.disconnect() switches it on its own thread)
        if (e.txGet(buf) != COUNT) return
        AppDrive.poll(buf[APP_DRIVE])
        remoteOnAir(e !== Native && buf[ON_AIR] != 0.0)
        if (e !== Native) remoteMon(buf[MON] != 0.0)
        val fresh = System.currentTimeMillis() - lastSetMs > 800
        // Remote: show the switch that decides; under the lock engineChanged() takes, and only if still connected
        if (fresh && e !== Native) synchronized(engineLock) { if (engine === e) enabled.value = buf[ENABLED] != 0.0 }
        val a = if (fresh) buf.copyOf() else v.value.copyOf().also {
            for (i in LIVE until LIVE_END) it[i] = buf[i]
            it[PTT] = buf[PTT]; it[TUNE] = buf[TUNE]
            if (nativeVox != 0.0 && buf[VOX] == 0.0) it[VOX] = 0.0   // the timeout switched VOX off
            for (i in PS_FEEDBACK until CW_SPEED) it[i] = buf[i]   // the CW settings in between are the UI's for now
            for (i in CW_ARMED until COUNT) it[i] = buf[i]
            if (buf[PS_AUTO] != 0.0) it[PS_ATT] = buf[PS_ATT]   // Auto Attenuate moves it
        }
        if (e !== countedOn) {   // the server's counts aren't the phone's: no warning or note for what came before
            countedOn = e
            lastVoxRefused = a[VOX_REFUSED].toInt(); lastPsWarn = a[PS_WARN].toInt(); lastGenRefused = a[PS_GEN_REFUSED].toInt()
            lastZbDone = a[CW_ZB_DONE].toInt(); lastTimeouts = a[TIMEOUTS].toInt()
        }
        val voxWent = nativeVox != 0.0 && buf[VOX] == 0.0
        nativeVox = buf[VOX]
        val vr = a[VOX_REFUSED].toInt()
        if (vr > lastVoxRefused) note.value = "VOX can't transmit: out of band, or the key or PTT on the radio is held down" to System.currentTimeMillis()
        lastVoxRefused = vr
        val pw = a[PS_WARN].toInt()
        if (pw > lastPsWarn && a[PS_ZERO_WARN] != 0.0) psWarn.value = true
        lastPsWarn = pw
        val gr = a[PS_GEN_REFUSED].toInt()
        if (gr > lastGenRefused) note.value = refusalOf(a[REFUSED].toInt()).ifEmpty { "Two Tone / Noise can't transmit now" } + (if (voxWent) ". VOX is off" else "") to
            System.currentTimeMillis()
        lastGenRefused = gr
        val zb = a[CW_ZB_DONE].toInt()
        if (zb > lastZbDone) {
            val hz = a[CW_ZB_HZ].toInt()
            note.value = when (hz) {
                99999 -> "Zero beat works with the receiver in CWU / CWL, while receiving"   // cw.c CW_ZB_REFUSED
                0 -> "Zero beat: no clear CW tone near the pitch, or already on it"
                else -> "Zero beat: moved %+d Hz".format(hz)
            } to
                System.currentTimeMillis()
        }
        lastZbDone = zb
        val t = a[TIMEOUTS].toInt()
        if (t > lastTimeouts) note.value = "TX timeout (${timeoutLabel(a[TIMEOUT])}): back to receive" +
            (if (v.value[VOX] != 0.0) ", VOX off" else "") +
            (if (a[CW_LOCK].toInt() == 5) ", CW keyer off: arm it again in the CW drawer" else "") to System.currentTimeMillis()
        lastTimeouts = t
        if (!a.contentEquals(v.value)) v.value = a
    }

    /** Why the last PTT/TUNE didn't transmit (transmit.c TXR_*); read once per press. */
    fun refusal(): String = refusalOf(v.value[REFUSED].toInt())

    internal fun refusalOf(r: Int): String = when (r) {
        1 -> "Transmit is off: turn it on in ☰ → TX"
        2 -> "External TX inhibit input (IO1) is active: see ☰ → TX"
        4 -> "Out of band: no transmit here"
        5 -> "TX timeout: let go of PTT, then press again"
        6 -> "The key or PTT on the radio is held down: let it go first"
        7 -> "Back to receive: the band or frequency changed. Let go of PTT, then press again"
        8 -> "Back to receive: the server lost the link to the phone. Let go of PTT, then press again"
        9 -> "Stopped: high SWR. For the antenna tuner, use the radio's own TUNE"
        else -> ""
    }

    fun timeoutLabel(s: Double) = if (s <= 0) "off" else "${(s / 60).roundToInt()} min"
    /** deskHPSDR's drive slider on an HL2 reads watts as drive / 20 (sliders.c). */
    fun watts(drive: Double) = drive / 20.0
    /** The HL2 makes the paddle's carrier itself: only its own 7.5 dB drive steps apply, not the sample
     *  scaling, so CW never goes below about 1 W (1.01 W measured at 2 % drive, 2026-12-06). */
    const val CW_MIN_W = 1.0
    fun driveLabel(drive: Double, cw: Boolean) =
        if (cw && watts(drive) < CW_MIN_W) "%.0f %% · ≈%.0f W, CW minimum".format(drive, CW_MIN_W)
        else "%.0f %% · ≈%.1f W".format(drive, watts(drive))
}

// ---------------------------------------------------------------- the PTT chip

/** Hold to transmit (Randal's pick): ON AIR with the time left before the timeout. */
@Composable
internal fun PttChip(modifier: Modifier = Modifier) {
    val v by Tx.v.collectAsState()
    val enabled by Tx.enabled.collectAsState()
    val onAir = v[Tx.ON_AIR] != 0.0
    val held = v[Tx.PTT] != 0.0 || v[Tx.RADIO_PTT] != 0.0
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val ui = rememberCoroutineScope()
    val ctx = androidx.compose.ui.platform.LocalContext.current
    // Remote voice sends the phone's mic whatever the TX page's mic is: ask for it at the first press (code review)
    val askMic = androidx.activity.compose.rememberLauncherForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) { ok ->
        if (ok) Tx.applyMic()   // the mic the TX page picked (a Bluetooth headset's route), now that it may (code review)
        Tx.note.value = (if (ok) "Microphone allowed: press PTT again" else "Remote voice needs the microphone permission") to System.currentTimeMillis()
    }
    // the app going to the background with the finger down, or the chip leaving the screen: release
    DisposableEffect(lifecycle) {
        val obs = LifecycleEventObserver { _, e -> if (e == Lifecycle.Event.ON_PAUSE) Tx.pttUp() }
        lifecycle.addObserver(obs)
        onDispose { lifecycle.removeObserver(obs); Tx.pttUp() }
    }
    val shape = RoundedCornerShape(13.dp)
    val base = modifier.height(46.dp).width(132.dp).clip(shape)
    val look = when {
        onAir -> base.background(Color(0xEBFF4D4D)).border(1.dp, Color(0xCCFFC8C8), shape)
        !enabled -> base.glass(13)
        else -> base.glass(13).border(1.5.dp, Color(0xCCFF4D4D), shape)
    }
    Column(
        look.pointerInput(Unit) {
            detectTapGestures(onPress = {
                if (Remote.engine != null && Tx.micSource.value != 0 && !Tx.hasMicPermission(ctx)) {   // the HL2+ jack needs no phone mic
                    askMic.launch(android.Manifest.permission.RECORD_AUDIO)
                    return@detectTapGestures
                }
                Tx.pttDown()
                // refused (transmit off, out of band, CW, timeout): say why once the radio has answered
                val check = ui.launch {
                    delay(400)
                    if (Tx.v.value[Tx.ON_AIR] == 0.0) Tx.refusal().takeIf { it.isNotEmpty() }?.let { Tx.note.value = it to System.currentTimeMillis() }
                }
                tryAwaitRelease()
                Tx.pttUp()
                if (check.isActive) {   // a quick tap: still say why, after the radio answered
                    check.cancel()
                    ui.launch {
                        delay(300)
                        Tx.refusal().takeIf { it.isNotEmpty() }?.let { Tx.note.value = it to System.currentTimeMillis() }
                    }
                }
            })
        },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        when {
            onAir -> {
                val limit = v[Tx.TIMEOUT]
                val left = if (limit > 0) (limit - v[Tx.SECONDS]).coerceAtLeast(0.0).toInt() else -1
                val paddle = v[Tx.CW_NOW] != 0.0 && v[Tx.RADIO_PTT] != 0.0 && v[Tx.SCREEN_PTT] == 0.0   // the HL2+'s keyer (C4)
                Text(if (v[Tx.TUNE] != 0.0) "TUNE" else if (paddle) "PADDLE" else if (held) "ON AIR" else "TX", color = Color.White,
                    fontSize = 10.sp)
                Text(if (left >= 0) "%d:%02d".format(left / 60, left % 60) else "on", color = Color.White,
                    fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            }
            !enabled -> {
                Text("PTT", color = Dim, fontSize = 10.sp)
                Text("🔒 TX off", color = Dim, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            }
            else -> {
                Text("HOLD", color = Color(0xFFFF9D9D), fontSize = 10.sp, letterSpacing = 0.4.sp)
                Text("PTT", color = Color(0xFFFF6B6B), fontSize = 17.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 1.sp)
            }
        }
    }
}

// ---------------------------------------------------------------- the TX meter (pick A)

/** While on the air the meter card turns into this: thick PWR bar, SWR, ALC, MIC (Randal's X6100 pick). */
@Composable
internal fun TxMeterCard(modifier: Modifier) {
    val v by Tx.v.collectAsState()
    val maxW = v[Tx.MAX_W].coerceAtLeast(1.0)
    val fwd = v[Tx.FWD]
    Column(modifier.width(236.dp).glass().border(1.dp, Color(0x80FF4D4D), RoundedCornerShape(14.dp))
        .padding(horizontal = 11.dp, vertical = 9.dp)) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            Text(if (fwd < 10) "%.1f W".format(fwd) else "%.0f W".format(fwd), color = Txt, fontSize = 22.sp, fontWeight = FontWeight.Medium)
            Text("HL2 out", color = Dim, fontSize = 10.5.sp)
        }
        Spacer(Modifier.height(4.dp))
        SegBar(fwd / maxW, 15, 24) { p -> if (p < 0.8) Grn else if (p < 0.92) Amb else Red }
        Row(Modifier.fillMaxWidth().padding(top = 2.dp), horizontalArrangement = Arrangement.SpaceBetween) {
            for (i in 0..4) {
                val t = "%.0f".format(maxW * i / 4)
                Text(if (i == 4) "$t W" else t, color = Dim, fontSize = 8.5.sp)
            }
        }
        val swr = v[Tx.SWR]
        MeterRow("SWR", "%.1f".format(swr), ((swr - 1.0) / 2.0).coerceIn(0.0, 1.0)) { p -> if (p < 0.4) Grn else if (p < 0.6) Amb else Red }
        // ALC and MIC by what they mean (Randal's pick D, 2026-12-14: bars evenly by dB over -30/-40..0 made -20 dB,
        // 1 % of the power, look like plenty): ALC -20..0 dB, MIC -30..+10 dB; grey = too quiet (under -10), green =
        // right, red (the top segment) = what the word calls FULL / HOT
        val alc = v[Tx.ALC]
        val alcW = if (alc < -90) null else if (alc < -10) LvWord.LOW else if (alc < -0.5) LvWord.OK else LvWord.FULL
        MeterRow("ALC", if (alc < -90) "—" else "%.0f dB".format(alc), ((alc + 20.0) / 20.0).coerceIn(0.0, 1.0), alcW, target = true) { p -> zone(p) }
        if (Rade.state.collectAsState().value.air != 0) return@Column   // MIC here would be the RADE signal; the voice is on RadeLine
        val cw = v[Tx.CW_NOW] != 0.0 && v[Tx.TUNE] == 0.0   // M7 step 3 (C4): the paddle sends, no mic
        if (cw) { CwMeterRow(v); return@Column }
        // A voice too quiet to send: 2 s on the air and nothing in this transmission has reached -10 dB on the ALC.
        // The first peak that does clears it for the rest of the transmission (no flicker; pauses and the quiet between
        // syllables can't bring it back). Not in TUNE or PureSignal's Two Tone / Noise: the mic isn't what goes out.
        // (Simplified after two review rounds: speech detection on the MIC meter failed, that meter is after MIC GAIN.)
        val mic = v[Tx.MIC]
        val now = System.currentTimeMillis()
        val st = remember { longArrayOf(now, 0L) }   // when this transmission began, a peak reached -10 dB (0/1)
        val voice = v[Tx.TUNE] == 0.0 && v[Tx.PS_TWOTONE] == 0.0 && v[Tx.PS_NOISE] == 0.0 && alc > -90
        if (!voice) st[0] = now                       // the 2 s count from when the voice goes out
        else if (alc >= -10) st[1] = 1L
        if (voice && st[1] == 0L && now - st[0] > 2000) {
            Box(Modifier.padding(top = 7.dp).fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(Color(0x24FFB341))
                .border(1.dp, Color(0x73FFB341), RoundedCornerShape(8.dp)).padding(horizontal = 8.dp, vertical = 5.dp)) {
                Column {
                    Text("Mic low: almost no power goes out", color = Amb, fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
                    Text("Raise MIC GAIN in the TX drawer until ALC shows OK", color = Color(0xFFE8C88E), fontSize = 10.sp)
                }
            }
            return@Column
        }
        val micW = if (mic < -90) null else if (mic < -10) LvWord.LOW else if (mic <= 8) LvWord.OK else LvWord.HOT
        MeterRow("MIC", if (mic < -90) "—" else "%+.0f dB".format(mic), ((mic + 30.0) / 40.0).coerceIn(0.0, 1.0), micW) { p -> zone(p) }
    }
}

/** What an ALC or MIC level means, beside its number. */
private enum class LvWord(val text: String, val fg: Color, val bg: Color) {
    LOW("LOW", Color(0xFFC9D2E3), Color(0x804A5468)),
    OK("OK", Grn, Color(0x2E3EE07A)),
    FULL("FULL", Red, Color(0x33FF5A50)),
    HOT("HOT", Red, Color(0x33FF5A50)),
}

/** The level bars' zones, by segment (SegBar's col(i / (n - 1))): the lower half grey (too quiet: under -10 dB on both
 * bars), then green, only the top segment red (ALC from -0.8 dB, MIC from +8.3 dB: the words' FULL / HOT). */
private fun zone(p: Double): Color = if (p < 0.5) Color(0xFF4A5468) else if (p < 0.999) Grn else Red

@Composable
private fun MeterRow(name: String, value: String, frac: Double, word: LvWord? = null, target: Boolean = false, col: (Double) -> Color) {
    Spacer(Modifier.height(6.dp))
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        Text(name, color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp)
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(value, color = Txt, fontSize = 12.sp, fontWeight = FontWeight.Medium)
            if (word != null) {
                Spacer(Modifier.width(6.dp))
                Text(word.text, color = word.fg, fontSize = 10.sp, fontWeight = FontWeight.Bold, letterSpacing = 0.6.sp,
                    modifier = Modifier.clip(RoundedCornerShape(5.dp)).background(word.bg).padding(horizontal = 6.dp, vertical = 1.dp))
            }
        }
    }
    Spacer(Modifier.height(3.dp))
    if (!target) SegBar(frac, 7, 24, col)
    else Box {   // the ALC's target, -10..0 dB, outlined: "aim here"
        SegBar(frac, 7, 24, col)
        Row(Modifier.matchParentSize()) {
            Spacer(Modifier.weight(1f))
            Box(Modifier.weight(1f).fillMaxSize().border(1.dp, Color(0xB33EE07A), RoundedCornerShape(2.dp)))
        }
    }
}

@Composable
private fun SegBar(frac: Double, h: Int, n: Int, col: (Double) -> Color) {
    Canvas(Modifier.fillMaxWidth().height(h.dp)) {
        val gap = 2.dp.toPx()
        val sw = (size.width - gap * (n - 1)) / n
        for (i in 0 until n) {
            val fill = (frac * n - i).coerceIn(0.0, 1.0).toFloat()
            val x0 = i * (sw + gap)
            drawRect(Color(0x14FFFFFF), Offset(x0, 0f), Size(sw, size.height))
            if (fill > 0f) drawRect(col(i / (n - 1.0)), Offset(x0, 0f), Size(sw * fill, size.height))
        }
    }
}

/** What goes out, in an app's own line while it sends: power, SWR, and the ALC (Randal, 2026-12-26: Olivia gave a quarter of FT8's
 * power and nothing said so). The ALC only ever turns down: near 0 dB the transmitter is full, under -3 dB (amber) the app sends
 * too quietly and power is lost, whatever the drive. The highest of the last 3 s: Hell and Olivia go up and down all the time. */
@Composable
internal fun AirLine(before: String = "", watts: String = "%.1f") {
    val v = Tx.v.collectAsState().value
    val now = System.currentTimeMillis()
    val last = remember { ArrayDeque<Pair<Long, Double>>() }
    val since = remember { longArrayOf(0L) }
    if (v[Tx.ALC] > -90) { if (since[0] == 0L) since[0] = now; last.addLast(now to v[Tx.ALC]) }
    while (last.isNotEmpty() && now - last.first().first > 3000) last.removeFirst()
    val alc = last.maxOfOrNull { it.second } ?: -100.0
    val c = if (alc < -3) Amb else Grn
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("$before$watts W · SWR %.1f".format(java.util.Locale.US, v[Tx.FWD], v[Tx.SWR]), color = if (v[Tx.HIGH_SWR] != 0.0) Red else Txt, fontSize = 11.5.sp, maxLines = 1)
        if (alc < -90 || alc < -3 && now - since[0] < 1000) return@Row      // the over is only beginning
        Text("ALC", color = Dim, fontSize = 10.sp, maxLines = 1)
        Box(Modifier.width(46.dp)) { SegBar(((alc + 20) / 20).coerceIn(0.0, 1.0), 8, 10) { c } }
        Text("%.1f dB".format(java.util.Locale.US, if (alc > -0.05) 0.0 else alc), color = c, fontSize = 11.5.sp, maxLines = 1)
    }
}

// ---------------------------------------------------------------- warnings (M8)

/** High SWR (drive dropped to 0), the timeout, a refused PTT: briefly, over the spectrum. */
@Composable
internal fun TxWarnings(modifier: Modifier) {
    val v by Tx.v.collectAsState()
    val note by Tx.note.collectAsState()
    var now by androidx.compose.runtime.remember { androidx.compose.runtime.mutableLongStateOf(System.currentTimeMillis()) }
    androidx.compose.runtime.LaunchedEffect(note) { while (true) { now = System.currentTimeMillis(); delay(500) } }
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (v[Tx.HIGH_SWR] != 0.0) {
            Text("HIGH SWR %.1f%s".format(v[Tx.SWR], if (v[Tx.SWR_PROT] != 0.0) " · drive set to 0" else ""),
                color = Color.White, fontSize = 12.sp, fontWeight = FontWeight.SemiBold,
                modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(Color(0xEBDC2828)).padding(horizontal = 10.dp, vertical = 3.dp))
        }
        if (v[Tx.ON_AIR] != 0.0 && (v[Tx.UNDERRUN] != 0.0 || v[Tx.OVERRUN] != 0.0)) {
            Text(if (v[Tx.UNDERRUN] != 0.0) "TX underrun" else "TX overrun", color = Amb, fontSize = 11.sp,
                modifier = Modifier.glass(8).padding(horizontal = 8.dp, vertical = 2.dp))
        }
        if (note.first.isNotEmpty() && now - note.second < 4000) {
            Text(note.first, color = Txt, fontSize = 12.5.sp,
                modifier = Modifier.clip(RoundedCornerShape(12.dp)).background(Color(0xE61E1406))
                    .border(1.dp, Amb.copy(alpha = 0.7f), RoundedCornerShape(12.dp)).padding(horizontal = 14.dp, vertical = 8.dp))
        }
    }
}

// ---------------------------------------------------------------- the transmit panel (M5b)

/** From the TX chip: drive, mic, tune drive and TUNE, beside the spectrum like LEVELS (no dimming). */
@Composable
internal fun TxPanel(close: () -> Unit) {
    val v by Tx.v.collectAsState()
    val src by Tx.micSource.collectAsState()
    val ctx = androidx.compose.ui.platform.LocalContext.current
    val ui = rememberCoroutineScope()
    val askMic = androidx.activity.compose.rememberLauncherForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.RequestPermission(),
    ) { ok -> if (ok) Tx.setMicSource(Tx.micSource.value) else Tx.setMicSource(0) }
    Box(Modifier.fillMaxSize().clickable(interactionSource = null, indication = null, onClick = close)) {
        Column(
            Modifier.align(Alignment.TopEnd).padding(top = 8.dp, end = 8.dp, bottom = 64.dp).width(290.dp)
                .clip(RoundedCornerShape(16.dp)).background(Color(0xEB0A0E1A)).border(1.dp, Line, RoundedCornerShape(16.dp))
                .clickable(enabled = false) {}.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text("Transmit", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.Medium)
                Text("✕", color = Dim, fontSize = 16.sp, modifier = Modifier.clickable(onClick = close).padding(4.dp))
            }
            Setting("DRIVE", v[Tx.DRIVE], 0f..100f, 1.0, { Tx.driveLabel(it, v[Tx.CW_NOW] != 0.0) }) { Tx.set(Tx.DRIVE, it) }
            Toggle("Per band", v[Tx.DRIVE_PER_BAND] != 0.0, Modifier.fillMaxWidth()) { Tx.set(Tx.DRIVE_PER_BAND, if (it) 1.0 else 0.0) }
            Label("MICROPHONE")
            val remote = inRemote()
            Seg(Tx.MIC_SOURCES, src, h = 30) { s ->
                if (s != 0 && !Tx.hasMicPermission(ctx)) { Tx.micSource.value = s; askMic.launch(android.Manifest.permission.RECORD_AUDIO) }
                else Tx.setMicSource(s)
            }
            if (remote && src == 0) Text("Remote: the mic plugged into the HL2+ at the radio; PTT from this screen (or the mic's own button)",
                color = Dim, fontSize = 10.sp, lineHeight = 13.sp, modifier = Modifier.padding(horizontal = 2.dp))
            val noMic = ByMode.micGain(ByMode.txShown(v, Radio.status.collectAsState().value))
            Setting("MIC GAIN", v[Tx.MIC_GAIN], -12f..50f, 1.0, { "%+.0f dB".format(it) }, noMic.isEmpty()) { Tx.set(Tx.MIC_GAIN, it) }
            WhyNot(noMic)
            Toggle("Mic Boost", v[Tx.MIC_BOOST] != 0.0, Modifier.fillMaxWidth(), enabled = src == 0, sub = "+20 dB, HL2+ jack") {
                Tx.set(Tx.MIC_BOOST, if (it) 1.0 else 0.0)
            }
            Spacer(Modifier.height(4.dp))
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).border(1.dp, Color(0x99FFD27A), RoundedCornerShape(12.dp))
                .padding(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Label("TUNE")
                val useDrive = v[Tx.TUNE_USE_DRIVE] != 0.0
                Setting("TUNE DRIVE", v[Tx.TUNE_DRIVE], 0f..100f, 1.0, { "%.0f %% · ≈%.1f W".format(it, Tx.watts(it)) }, !useDrive) {
                    Tx.set(Tx.TUNE_DRIVE, it)
                }
                if (useDrive) Text("Follows DRIVE (TX page: Tune uses TX drive)", color = Dim, fontSize = 10.sp)
                val tuning = v[Tx.TUNE] != 0.0
                Box(
                    Modifier.fillMaxWidth().height(34.dp).clip(RoundedCornerShape(12.dp))
                        .background(if (tuning) Color(0xEBFF4D4D) else Color(0xFF0F1624))
                        .border(1.dp, Color(0x99FF4D4D), RoundedCornerShape(12.dp))
                        .clickable {
                            Tx.tune(!tuning)
                            if (!tuning) ui.launch {   // refused (transmit off, out of band, inhibit): say why
                                delay(400)
                                val why = Tx.refusal()
                                if (why.isNotEmpty() && Tx.v.value[Tx.TUNE] == 0.0) Tx.note.value = why to System.currentTimeMillis()
                            }
                        },
                    contentAlignment = Alignment.Center,
                ) { Text(if (tuning) "TUNE · tap to stop" else "TUNE", color = if (tuning) Color.White else Color(0xFFFF8A8A), fontSize = 13.sp, fontWeight = FontWeight.SemiBold) }
            }
        }
    }
}

// ---------------------------------------------------------------- ☰ → TX (M6) and ☰ → PA (M7)

@Composable
internal fun TxSheet() {
    val v by Tx.v.collectAsState()
    val enabled by Tx.enabled.collectAsState()
    SheetTitle("TX")
    Text("deskHPSDR's TX menu", color = Dim, fontSize = 11.sp)
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Label("TRANSMIT")
            Toggle("Transmit enabled", enabled, Modifier.fillMaxWidth(), sub = "safety") { Tx.setEnabled(it) }
            Toggle("HL2 5 W PA", v[Tx.PA] != 0.0, Modifier.fillMaxWidth()) { Tx.set(Tx.PA, if (it) 1.0 else 0.0) }
            Label("TX TIMEOUT (minutes)")
            val sel = Tx.TIMEOUTS_MIN.indexOfFirst { it * 60.0 == v[Tx.TIMEOUT] }.let { if (it < 0) 1 else it }
            Seg(Tx.TIMEOUTS_MIN.map { if (it == 0) "Off" else "$it" }, sel, h = 30) { Tx.set(Tx.TIMEOUT, Tx.TIMEOUTS_MIN[it] * 60.0) }
            Text("VOX is always off when the app starts.", color = Dim, fontSize = 10.5.sp)
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Label("PROTECTION")
            Toggle("SWR protection", v[Tx.SWR_PROT] != 0.0, Modifier.fillMaxWidth(), sub = "drive → 0") { Tx.set(Tx.SWR_PROT, if (it) 1.0 else 0.0) }
            Setting("SWR ALARM AT", v[Tx.SWR_ALARM], 1.5f..5f, 0.1, { "%.1f".format(it) }) { Tx.set(Tx.SWR_ALARM, it) }
            Toggle("Transmit out of band", v[Tx.OUT_OF_BAND] != 0.0, Modifier.fillMaxWidth()) { Tx.set(Tx.OUT_OF_BAND, if (it) 1.0 else 0.0) }
            val remote = inRemote()
            Toggle("Mute RX when TX", v[Tx.MUTE_RX] != 0.0, Modifier.fillMaxWidth(), enabled = !remote) { Tx.set(Tx.MUTE_RX, if (it) 1.0 else 0.0) }
            if (remote) NotInRemote("Not in Remote: the phone is always silent while its mic is open")
            // radio_menu.c "Enable external TxInhibit Input": the HL2's IO1 input, active low (grounded = no TX)
            Toggle("External TX inhibit input", v[Tx.INHIBIT_EN] != 0.0, Modifier.fillMaxWidth(), sub = "IO1, grounded = no TX") {
                Tx.set(Tx.INHIBIT_EN, if (it) 1.0 else 0.0)
            }
            if (v[Tx.INHIBIT_EN] != 0.0 && v[Tx.INHIBITED] != 0.0)
                Text("TX inhibit input is active: transmit is blocked", color = Red, fontSize = 10.5.sp)
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Label("TX FILTER")
            Setting("LOW", v[Tx.FILTER_LOW], 0f..1000f, 10.0, { "%.0f Hz".format(it) }) { Tx.set(Tx.FILTER_LOW, it) }
            Setting("HIGH", v[Tx.FILTER_HIGH], 1000f..5000f, 50.0, { "%.0f Hz".format(it) }) { Tx.set(Tx.FILTER_HIGH, it) }
            Toggle("TX uses RX filter", v[Tx.USE_RX_FILTER] != 0.0, Modifier.fillMaxWidth()) { Tx.set(Tx.USE_RX_FILTER, if (it) 1.0 else 0.0) }
            Label("TUNE")
            Setting("TUNE DRIVE", v[Tx.TUNE_DRIVE], 0f..100f, 1.0, { "%.0f %%".format(it) }) { Tx.set(Tx.TUNE_DRIVE, it) }
            Toggle("Tune uses TX drive", v[Tx.TUNE_USE_DRIVE] != 0.0, Modifier.fillMaxWidth()) { Tx.set(Tx.TUNE_USE_DRIVE, if (it) 1.0 else 0.0) }
        }
    }
}

@Composable
internal fun PaSheet() {
    val v by Tx.v.collectAsState()
    SheetTitle("PA")
    Text("deskHPSDR's PA menu", color = Dim, fontSize = 11.sp)
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1.4f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Label("PA CALIBRATION PER BAND (dB · 38.8 = full power)")
            Tx.PA_BANDS.chunked(2).forEach { pair ->
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    pair.forEach { (name, b) ->
                        Box(Modifier.weight(1f)) {
                            Setting(name, v[Tx.PA_CAL0 + b], 38.8f..70f, 0.1, { "%.1f".format(it) }) { Tx.set(Tx.PA_CAL0 + b, it) }
                        }
                    }
                    if (pair.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("The TX meter shows what the HL2 measures at its own output (about 5-7 W at full drive). An amplifier shows its own power and SWR.",
                color = Dim, fontSize = 10.5.sp)
            SmallButton("Reset to 38.8", Modifier.fillMaxWidth()) { Tx.PA_BANDS.forEach { (_, b) -> Tx.set(Tx.PA_CAL0 + b, 38.8) } }
            // pa_menu.c Save / Import with band.c's own file (pa_calibration_<radio>.props, in the app's folder)
            val live = Radio.running && !Radio.playback.value
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                SmallButton("Save", Modifier.weight(1f)) {
                    if (live) Tx.set(Tx.PA_FILE, 1.0) else Tx.note.value = "Start the radio to save or load" to System.currentTimeMillis()
                }
                SmallButton("Load saved", Modifier.weight(1f)) {
                    if (live) Tx.set(Tx.PA_FILE, 2.0) else Tx.note.value = "Start the radio to save or load" to System.currentTimeMillis()
                }
            }
            when (v[Tx.PA_FILE_OK].toInt()) {
                1 -> Text("Saved", color = Grn, fontSize = 10.5.sp)
                -1 -> Text("Could not save the file", color = Red, fontSize = 10.5.sp)
                2 -> Text("Loaded", color = Grn, fontSize = 10.5.sp)
                -2 -> Text("No saved calibration for this radio", color = Amb, fontSize = 10.5.sp)
            }
        }
    }
}
