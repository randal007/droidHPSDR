// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import androidx.compose.runtime.Composable

/**
 * What does nothing in a mode is greyed, and says why (Randal, 2026-12-24). Each answers "" (it works) or the reason.
 * [m] is the mode as it's shown (Status.shown, for the transmitter [txShown]): RADE V1 and V2 are modes of their own here.
 */
internal object ByMode {
    private const val CW = "Not in CW: nothing from the microphone goes out"
    private fun digi(m: Int) = m == Modes.DIGU || m == Modes.DIGL

    fun nr(m: Int) = if (digi(m) || Modes.isRade(m)) "Not in ${Modes.name(m)}: noise reduction would damage a digital signal" else ""
    fun anf(m: Int) = nr(m).ifEmpty { if (isCwMode(m)) "Not in CW: the auto notch would take the Morse out" else "" }
    fun rxEq(m: Int) = if (digi(m) || Modes.isRade(m)) "Not in ${Modes.name(m)}: the equalizer is for voice" else ""
    fun squelch(m: Int) = if (digi(m) || Modes.isRade(m)) "Not in ${Modes.name(m)}: deskHPSDR has no squelch in the digital modes" else ""
    fun binaural(m: Int) = if (Modes.isRade(m)) "Not in RADE: the decoded voice is mono" else ""
    fun cwPeak(m: Int) = if (isCwMode(m)) "" else "Only in CW"

    /** The speech processor, leveler, CESSB, phase rotator, CFC and TX equalizer (transmit.c speech_out_of_it()). */
    fun speech(m: Int) = if (isCwMode(m)) CW else if (Modes.isRade(m)) "Not in RADE: these would damage the digital signal, so your voice goes in without them" else ""
    fun gate(m: Int) = speech(m).ifEmpty { if (digi(m)) "Not in ${Modes.name(m)}: a noise gate would cut up a digital signal" else "" }
    fun micGain(m: Int) = if (isCwMode(m)) CW else if (digi(m)) "Not in ${Modes.name(m)}: deskHPSDR sends the sound there as it comes in" else ""
    fun vox(m: Int) = if (isCwMode(m)) CW else if (Modes.isRade(m)) "Not in RADE: hold PTT" else ""
    fun monitor(m: Int) = if (isCwMode(m)) "Not in CW: the sidetone is on the CW page" else ""

    // Hell's kinds
    fun hellSwap(k: HellKind) = if (k.keyed) "${k.name} is keyed on and off: black and white can't be swapped" else ""
    fun hellFading(k: HellKind) = if (k.keyed || k.tones || k.id.startsWith("duplo")) "" else "Not in ${k.name}: it goes by the tone or the phase, not by the strength"
    fun hellFont(k: HellKind) = if (k.id == "psk105") "PSK 105 has only six dots a column: it always sends the 7x7 letters" else ""
    fun hellEdges(k: HellKind) = if (k.edges) "" else "${k.name}'s edges are what the mode needs"
    fun hellRsid(k: HellKind) = if (k.id in setOf("feld", "fm105", "fm245", "psk105", "psk245", "hell80")) "" else "There's no RSID for ${k.name}"

    /** The mode the transmitter is in: with split not the receiver's. */
    fun txShown(v: DoubleArray, st: Status): Int {
        val m = if (Radio.running && !Radio.playback.value) v[Tx.TX_MODE].toInt() else return st.shown
        return if (m == Modes.DIGU && st.rade != 0) st.shown else m
    }
}

/** The amber line under what's greyed: the reason, or nothing. */
@Composable
internal fun WhyNot(why: String) { if (why.isNotEmpty()) NotInRemote(why) }
