// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.abs

/**
 * The radio while one of the apps that work with its sound is open (FT8, JS8, WSPR): USB-D (DIGU, deskHPSDR's 0-3000 Hz
 * filter; for WSPR 1000-2000), no noise blanker, on one of the app's frequencies; deskHPSDR itself keeps NR, SNB and ANF out of the
 * digital modes. RIT goes off for an app that asks. Closing the app puts back the frequency, mode, filter and noise blanker it found. That's done on the
 * radio that's running: again when the radio starts, and on the new engine when Remote connects or goes (code review),
 * each time only once the radio's own status has come (Radio.liveStatus); what was found on one engine is only ever put
 * back on that one. Main thread, but radioLive.
 */
internal object AppRadio {
    private class Saved(val freq: Long, val mode: Int, val filter: Int, val lo: Int, val hi: Int, val nb: Double, var rit: Boolean)
    private var saved: Saved? = null               // what the app found, to put back
    private var savedOn = ""                       // on which engine: "direct" or "remote"
    private var freqs: (() -> List<Long>)? = null  // the open app's
    private var filter = WIDE
    private var near = 3000
    private var also: () -> List<Long> = { emptyList() }
    private var mode: (Long) -> Int = { Modes.DIGU }
    /** The dial for the app about to open (the mode finder), in place of the nearest of its own; once. */
    var goTo: Long? = null
    private var first: ((Long) -> Long?)? = null  // where it begins, from where the live radio is; once, goTo comes before it
    /** Where the radio was when the app opened. */
    val found get() = saved?.freq
    private var ritOff = false                     // the app wants the dial to say where it listens
    private var done = false                       // the running radio is set for it
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private fun engineKey() = if (engine === Native) "direct" else "remote"

    /** The radio is running and its own status has come (Radio.liveStatus): only then are its values real. */
    fun live() = Radio.running && Radio.liveStatus >= 10

    /** deskHPSDR's DIGU filters: "3.0k" 0..3000 Hz, "1.0k" 1000..2000. */
    const val WIDE = 2
    const val NARROW = 6

    /** Goes to the nearest of f. near: Hz off one of them that's left as it is; also: more that are left, if it's on one.
     *  mode: which for a frequency: USB-D, but SSTV's is LSB-D below 10 MHz (their filters have the same numbers). */
    fun open(filter: Int = WIDE, near: Int = 3000, also: () -> List<Long> = { emptyList() }, mode: (Long) -> Int = { Modes.DIGU }, ritOff: Boolean = false, own: String = "", first: ((Long) -> Long?)? = null, f: () -> List<Long>) {
        this.first = first
        // the ones typed (OwnFreqs): left alone too, and gone to where the app has none of its own
        fun mine() = if (own.isEmpty()) emptyList() else OwnFreqs.of(own).value
        freqs = { f().let { l -> l + mine().filter { o -> l.none { abs(it - o) < 1_500_000 } } } }; this.also = { also() + mine() }; this.mode = mode; this.filter = filter; this.near = near; this.ritOff = ritOff; done = false; setUp()
    }

    /** What was there is kept for close(), once (a restore still waiting from the last close is kept: that's the
     *  user's own). Only on a live radio: the app's poll and radioLive() call it again. */
    fun setUp() {
        if (!Radio.running) done = false           // stopped: set it up again when it's live
        val list = freqs?.invoke() ?: return
        if (done || !live()) return
        done = true
        val st = Radio.status.value
        if (saved == null || savedOn != engineKey()) {
            saved = Saved(Radio.freq.value, st.shown, st.filter, st.filterLow, st.filterHigh, Radio.dsp.value[Dsp.NB], ritOff && st.ritOn)
            savedOn = engineKey()
        }
        val f = Radio.freq.value
        val sent = goTo ?: first?.invoke(f); goTo = null; first = null
        val to = sent ?: if (list.none { abs(f - it) < near } && also().none { abs(f - it) < 300 }) list.minByOrNull { abs(f - it) }?.takeIf { abs(f - it) < 1_500_000 } else null
        val m = mode(to ?: f)
        if (st.shown != m) Radio.setMode(m)
        Radio.filterPreset(filter)
        if (Radio.dsp.value[Dsp.NB] != 0.0) Radio.setDsp(Dsp.NB, 0.0)
        if (ritOff && st.ritOn) { saved?.rit = true; Radio.rit(false) }     // also when what's to be put back is from an app before
        if (to != null) Radio.tune(to.toDouble(), exact = true)
    }

    /** Puts back what was found, on the engine it was found on, when its radio is live; else it waits for that
     *  (radioLive): a stopped radio's settings aren't all the phone's to write (code review 3). */
    fun close() { goTo = null; first = null; freqs = null; done = false; restore() }

    private fun restore() {
        val s = saved ?: return
        if (freqs != null || savedOn != engineKey() || !live()) return
        saved = null
        if (Radio.status.value.shown != s.mode) Radio.setMode(s.mode)
        // 0..9 presets, 10 Var1, 11 Var2 (setFilter would write Var1: code review 2); even in DIGU (code review)
        if (s.filter in 0..11) Radio.filterPreset(s.filter) else Radio.setFilter(s.lo, s.hi)
        Radio.tune(s.freq.toDouble(), exact = true)
        if (s.nb != 0.0) Radio.setDsp(Dsp.NB, s.nb)
        if (s.rit) Radio.rit(true)
    }

    /** The radio's own status has come (Radio's poll, any thread): set it up, or put back what waits. */
    fun radioLive() { main.post { if (freqs != null) setUp() else restore() } }

    /** Remote connected or gone: the new engine gets the setup itself; what to put back stays, for the engine it came from. */
    fun engineChanged() { Rade.engineChanged(); Finder.engineChanged(); done = false; setUp() }
}

/** What every app that transmits shares: Transmit must be on (you're asked), and why something wasn't sent. */
internal object AppTx {
    /** Transmit enabled is off: what you asked for waits for your yes. */
    var ask by mutableStateOf<(() -> Unit)?>(null)

    /** What it sends with, when that isn't the drive's power. */
    var power by mutableStateOf("")
        private set

    /** Does it, if it can be sent; asks first when Transmit is off. */
    fun ready(say: (String) -> Unit, power: String = "", go: () -> Unit) {
        this.power = power
        when {
            Spots.call.value.isBlank() -> say("Your callsign is missing: Apps → My station")
            !Radio.running -> say("The radio isn't running")
            Tx.enabled.value -> go()
            else -> ask = go
        }
    }
    fun yes() { val go = ask; ask = null; Tx.setEnabled(true); go?.invoke() }

    /** transmit.c's TXR_*, app_tx.h's FTS_*. "" = nothing to say. */
    fun why(w: Int, hz: Int, app: String): String = when (w) {
        1 -> "Transmit was switched off"
        23 -> "Not sent: the radio isn't in USB-D"
        24 -> "Not sent: TX and RX frequency differ (RIT, XIT or split)"
        25 -> "Not sent: $hz Hz is outside the TX filter (☰ → TX)"
        26 -> "Not sent: $app can't carry this message"
        27 -> "Stopped: the frequency changed"
        28 -> "Stopped: high SWR"
        29 -> "Stopped: PTT or TUNE was used"
        30 -> "Stopped"
        31 -> "Your callsign is missing: Apps → My station"
        32 -> "Something else is transmitting: waiting"
        33 -> "Not sent: the TX timeout is shorter than $app's transmission (☰ → TX)"
        34 -> "Not sent: the server computer's clock isn't set by the internet"
        35 -> "Not sent: the drive is at 0"
        else -> Tx.refusalOf(w)
    }
}

/** A box over a screen that was typed on: the keyboard would cover it. */
@Composable
internal fun HideKeyboard() {
    val focus = LocalFocusManager.current
    LaunchedEffect(Unit) { focus.clearFocus() }
}

/** "Transmit is off": only your yes switches it on (as ☰ → TX does). */
@Composable
internal fun AppAsk() {
    if (AppTx.ask == null) return
    BackHandler { AppTx.ask = null }
    HideKeyboard()
    Box(Modifier.fillMaxSize().background(Color(0x99000000)).clickable { AppTx.ask = null }, contentAlignment = Alignment.Center) {
        Column(Modifier.width(420.dp).glass(16).background(Color(0xF50A0E1A)).clickable(enabled = false) {}.padding(18.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("Transmit is switched off", color = Txt, fontSize = 16.sp, fontWeight = FontWeight.Medium)
            val d = Tx.v.collectAsState().value[Tx.DRIVE]
            Text("Switch it on and send? ${AppTx.power.ifEmpty { "Drive: ${Tx.driveLabel(AppDrive.open?.let { AppDrive.now(it, d) } ?: d, false)}" }}. It stays on afterwards, as in ☰ → TX.", color = Dim, fontSize = 12.5.sp, lineHeight = 17.sp)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SmallButton("Not now", Modifier.weight(1f)) { AppTx.ask = null }
                Btn("Switch on and send", Red, true, Modifier.weight(1f)) { AppTx.yes() }
            }
        }
    }
}
