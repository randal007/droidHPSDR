// SPDX-License-Identifier: LGPL-2.1-or-later (what a call says and the country list, after OpenX6100's src/dsc/dsc_format.c and dsc_mid.c,
// Copyright (C) 2026 Hany El Imam 1KO125); as part of droidHPSDR GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs

/** A call as the receiver gave it (apps/dsc/dsc_app.h). ok: every character as it was sent; read: how much is clear, %; sym: the format once ... the
 *  end, the error check; -1 = unreadable. */
internal class DscHeard(val ms: Long, val hz: Long, val off: Int, val db: Int, val ok: Boolean, val read: Int, val sym: IntArray) {
    val key: String = "$hz $ms ${sym.contentHashCode()}"
}

/** A station's number. mmsi: 9 digits, "?" for what couldn't be read. */
internal data class DscId(val mmsi: String, val kind: Kind, val country: String, val iso: String) {
    enum class Kind(val word: String) { SHIP("ship"), COAST("coast station"), GROUP("group of ships"), AIRCRAFT("rescue aircraft"), HANDHELD("handheld VHF"), CRAFT("a ship's boat"), AID("aid to navigation"), BEACON("distress beacon"), UNKNOWN("station") }
    val known get() = '?' !in mmsi
}
internal class DscPos(val lat: Double, val lon: Double)

/** What a call says. */
internal class DscCall(val heard: DscHeard) {
    enum class Cat(val label: String) { DISTRESS("Distress"), URGENCY("Urgency"), SAFETY("Safety"), ROUTINE("Routine"), AUTO("Automatic"), UNKNOWN("Unknown") }
    enum class End { ASKS, ANSWERS, NONE, UNKNOWN }
    var cat = Cat.UNKNOWN; internal set
    var from: DscId? = null; internal set
    var to: DscId? = null; internal set
    /** For "all ships", an area: what it's called to. */
    var toText = ""; internal set
    var tc1 = -1; internal set
    var tc2 = -1; internal set
    /** The ship in distress, and what happened. */
    var ship: DscId? = null; internal set
    var nature = -1; internal set
    var next = -1; internal set
    var pos: DscPos? = null; internal set
    var posTime = ""; internal set
    /** The called station's receive and transmit frequencies; in an answer, the answering station's own (M.493-16, 8.3.2). */
    var rx: DscFreq? = null; internal set
    var tx: DscFreq? = null; internal set
    var phone = ""; internal set
    var end = End.UNKNOWN; internal set
    val fmt get() = heard.sym.firstOrNull() ?: -1
    val ms get() = heard.ms
    /** Its own number called, or its own distress alert taken back. */
    val selfTest get() = (fmt == 120 || fmt == 123) && cat != Cat.DISTRESS && cat != Cat.URGENCY && from?.known == true && from?.mmsi == to?.mmsi
    val cancel get() = cat == Cat.DISTRESS && tc1 == 110 && ship?.known == true && ship?.mmsi == from?.mmsi
    val test get() = selfTest || tc1 == 118
    val alert get() = fmt == 112
}

/** A frequency in a call: khz > 0; or a channel. */
internal class DscFreq(val hz: Long, val text: String)

/** A DSC channel. */
internal class DscChannel(val hz: Long, val group: DscGroup) { val khz get() = DscText.khz(hz) }
internal enum class DscGroup(val label: String, val sub: String, val hz: List<Long>) {
    DISTRESS("Distress and safety", "watched by ships and coast stations day and night", listOf(2_187_500, 4_207_500, 6_312_000, 8_414_500, 12_577_000, 16_804_500)),
    SHIPS("Ship to ship", "", listOf(2_177_000)),
    AUTO("Automatic connection", "in use since 2024: radios looking for a channel by themselves", listOf(2_174_500, 4_177_500, 6_268_000, 8_376_500, 12_520_000, 16_695_000)),
    CALL_SHIP("Ships calling, worldwide", "to coast stations", listOf(2_189_500, 4_208_000, 6_312_500, 8_415_000, 12_577_500, 16_805_000, 18_898_500, 22_374_500, 25_208_500)),
    CALL_COAST("Coast stations calling, worldwide", "", listOf(4_219_500, 6_331_000, 8_436_500, 12_657_000, 16_903_000, 19_703_500, 22_444_000, 26_121_000)),
    ATL_SHIP("Ships calling, Atlantic and Caribbean", "", listOf(4_208_500, 6_313_000, 8_415_500, 12_578_000, 16_805_500, 18_899_000, 22_375_000, 25_209_000)),
    ATL_COAST("Coast stations calling, Atlantic and Caribbean", "", listOf(4_220_000, 6_331_500, 8_437_000, 12_657_500, 16_903_500, 19_704_000, 22_444_500, 26_121_500)),
    MED_SHIP("Ships calling, Mediterranean and other seas", "", listOf(4_209_000, 6_313_500, 8_416_000, 12_578_500, 16_806_000, 18_899_500, 22_375_500, 25_209_500)),
    MED_COAST("Coast stations calling, Mediterranean and other seas", "", listOf(4_220_500, 6_332_000, 8_437_500, 12_658_000, 16_904_000, 19_704_500, 22_445_000, 26_122_000)),
    OWN("Your own", "", emptyList())
}

/** The words and rules, without Android: tested by ./gradlew dscTest. */
internal object DscText {
    fun khz(hz: Long) = if (hz % 1000 == 0L) "${hz / 1000}" else "%.2f".format(Locale.US, hz / 1000.0).trimEnd('0').trimEnd('.')

    /** The receiver's line: call <ms> <Hz> <off> <dB> <ok> <read> <characters>; and the log's, the same. null: not one. */
    fun heard(f: List<String>): DscHeard? {
        if (f.size < 7) return null
        val sym = f[6].split(',').map { if (it == "-") -1 else (it.toIntOrNull() ?: return null).also { v -> if (v !in 0..127) return null } }
        if (sym.size !in 10..40) return null
        return DscHeard(f[0].toLongOrNull() ?: return null, f[1].toLongOrNull() ?: return null, f[2].toIntOrNull() ?: 0, f[3].toIntOrNull() ?: 0, f[4] == "1", (f[5].toIntOrNull() ?: 0).coerceIn(0, 100), sym.toIntArray())
    }
    fun line(h: DscHeard) = "${h.ms}\t${h.hz}\t${h.off}\t${h.db}\t${if (h.ok) 1 else 0}\t${h.read}\t${h.sym.joinToString(",") { if (it < 0) "-" else "$it" }}"

    // ---- the numbers
    private fun digits(s: List<Int>) = s.joinToString("") { if (it in 0..99) "%02d".format(it) else "??" }

    fun id(mmsi: String): DscId {
        fun mid(at: Int) = mmsi.substring(at, at + 3).toIntOrNull() ?: -1
        val (k, m) = when {
            mmsi.length != 9 || mmsi[0] == '?' -> DscId.Kind.UNKNOWN to -1
            mmsi.startsWith("00") -> DscId.Kind.COAST to mid(2)
            mmsi[0] == '0' -> DscId.Kind.GROUP to mid(1)
            mmsi.startsWith("111") && COUNTRY.containsKey(mid(3)) -> DscId.Kind.AIRCRAFT to mid(3)
            mmsi.startsWith("97") -> DscId.Kind.BEACON to -1
            mmsi.startsWith("98") -> DscId.Kind.CRAFT to mid(2)
            mmsi.startsWith("99") -> DscId.Kind.AID to mid(2)
            mmsi[0] == '8' -> DscId.Kind.HANDHELD to mid(1)
            else -> DscId.Kind.SHIP to mid(0)
        }
        val c = COUNTRY[m]
        return DscId(mmsi, k, c?.second ?: "", c?.first ?: "")
    }
    private fun id5(s: List<Int>) = id(digits(s).take(9))

    /** The flag, as the phone's letters have it. */
    fun flag(iso: String) = if (iso.length != 2 || iso.any { it !in 'a'..'z' }) "" else iso.map { String(Character.toChars(0x1F1E6 + (it - 'a'))) }.joinToString("")

    private fun pos(s: List<Int>): DscPos? {
        if (s.any { it !in 0..99 }) return null
        val d = digits(s)
        val q = d[0] - '0'
        val la = d.substring(1, 3).toInt(); val lam = d.substring(3, 5).toInt(); val lo = d.substring(5, 8).toInt(); val lom = d.substring(8, 10).toInt()
        val lat = la + lam / 60.0; val lon = lo + lom / 60.0
        if (q > 3 || lat > 90 || lam > 59 || lon > 180 || lom > 59) return null          // 99 99 99 99 99: it has none
        return DscPos(if (q < 2) lat else -lat, if (q == 0 || q == 2) lon else -lon)
    }
    fun pos(p: DscPos): String {
        fun one(v: Double, w: Int, a: Char, b: Char): String { val m = Math.round(abs(v) * 60); return "%0${w}d°%02d′%c".format(m / 60, m % 60, if (v < 0) b else a) }
        return one(p.lat, 2, 'N', 'S') + " " + one(p.lon, 3, 'E', 'W')
    }
    private fun time(a: Int, b: Int) = if (a in 0..23 && b in 0..59) "%02d:%02d".format(a, b) else ""

    /** RR Appendix 17's voice channels: the first of a band, how many, and its coast's and ships' frequencies; 3 kHz apart. */
    private val VOICE = listOf(listOf(401, 27, 4357, 4065), listOf(601, 8, 6501, 6200), listOf(801, 32, 8719, 8195), listOf(1201, 41, 13077, 12230), listOf(1601, 56, 17242, 16360), listOf(1801, 15, 19755, 18780),
        listOf(2201, 53, 22696, 22000), listOf(2501, 10, 26145, 25070))
    private fun freq(s: List<Int>): Pair<DscFreq?, Int> {
        if (s.isEmpty()) return null to 0
        val n = if (s[0] in 40..49 && s.size >= 4) 4 else minOf(3, s.size)
        val part = s.take(n)
        if (part.any { it !in 0..99 }) return null to n
        val d = digits(part)
        val v = d.toLong()
        return when {
            n == 4 -> { val hz = d.drop(1).toLong() * 10; DscFreq(hz, "${khz(hz)} kHz") to 4 }
            n < 3 -> null to n
            d[0] in '0'..'2' -> (if (v < 1000) null else DscFreq(v * 100, "${khz(v * 100)} kHz")) to 3
            d[0] == '3' -> {
                val c = (v % 100_000).toInt()
                val b = VOICE.firstOrNull { c in it[0] until it[0] + it[1] }
                DscFreq(0, if (b == null) "channel $c" else "channel $c (coast ${b[2] + 3 * (c - b[0])}, ships ${b[3] + 3 * (c - b[0])} kHz)") to 3
            }
            d[0] == '9' -> DscFreq(0, "VHF channel ${d.substring(3).toInt()}") to 3
            else -> null to 3
        }
    }

    // ---- a call
    fun read(h: DscHeard): DscCall {
        val c = DscCall(h)
        val s = h.sym
        fun at(i: Int) = s.getOrElse(i) { -1 }
        fun five(i: Int) = List(5) { at(i + it) }
        val last = s.size - 2                                 // the end
        c.end = when (at(last)) { 117 -> DscCall.End.ASKS; 122 -> DscCall.End.ANSWERS; 127 -> DscCall.End.NONE; else -> DscCall.End.UNKNOWN }
        /** the ship in distress, what happened, where, when, how it goes on */
        fun distress(i: Int) {
            c.nature = at(i)
            c.pos = pos(five(i + 1)); c.posTime = time(at(i + 6), at(i + 7))
            c.next = at(i + 8)
        }
        if (h.sym[0] == 112) {
            c.cat = DscCall.Cat.DISTRESS
            c.from = id5(five(1)); c.ship = c.from
            c.toText = "all stations"
            distress(6)
            return c
        }
        var j = 1
        when (h.sym[0]) {
            116 -> c.toText = "all ships"
            102 -> { c.toText = area(five(1)); j = 6 }
            else -> { c.to = id5(five(1)).let { if (h.sym[0] == 114 && it.kind != DscId.Kind.UNKNOWN) it.copy(kind = DscId.Kind.GROUP) else it }; j = 6 }
        }
        c.cat = when (at(j)) { 100 -> DscCall.Cat.ROUTINE; 106 -> DscCall.Cat.AUTO; 108 -> DscCall.Cat.SAFETY; 110 -> DscCall.Cat.URGENCY; 112 -> DscCall.Cat.DISTRESS; else -> DscCall.Cat.UNKNOWN }
        c.from = id5(five(j + 1))
        c.tc1 = at(j + 6)
        j += 7
        if ((c.tc1 == 110 || c.tc1 == 112) && (c.cat == DscCall.Cat.DISTRESS || c.cat == DscCall.Cat.UNKNOWN)) {
            c.cat = DscCall.Cat.DISTRESS
            c.ship = if (five(j).all { it == 126 }) null else id5(five(j))
            distress(j + 5)
            return c
        }
        c.tc2 = at(j++)
        val rest = s.slice(j until maxOf(j, last))
        if (rest.isEmpty()) return c
        fun phone(t: List<Int>) { if (t.size > 1 && (t[0] == 105 || t[0] == 106)) c.phone = digits(t.drop(1)).drop(if (t[0] == 105) 1 else 0) }
        val bare = rest.size >= 6 && rest.size != 7 && rest[5] == 126 && rest.take(5).all { it in 0..99 } && c.tc1 == 121       // a position without its 55 (M.493-16, Pos4)
        if (rest[0] == 55 || bare) {
            val p = if (bare) rest else rest.drop(1)
            c.pos = if (p.size >= 5) pos(p.take(5)) else null
            val t = p.drop(if (bare) 6 else 5)
            if (t.firstOrNull() == 105 || t.firstOrNull() == 106) phone(t)
            else if (t.size >= 2) { c.posTime = time(t[0], t[1]); phone(t.drop(2)) }
            return c
        }
        val (a, n) = freq(rest)
        c.rx = a
        val (b, m) = freq(rest.drop(n))
        c.tx = b
        phone(rest.drop(n + m))
        return c
    }

    /** The north-west corner, and how far south and east. */
    private fun area(s: List<Int>): String {
        val d = digits(s)
        if ('?' in d || d[0] !in '0'..'3') return "an area"
        val q = d[0] - '0'
        return "the area ${d.substring(6, 8).toInt()}° south and ${d.substring(8, 10).toInt()}° east of ${d.substring(1, 3)}°${if (q < 2) 'N' else 'S'} ${d.substring(3, 6)}°${if (q == 0 || q == 2) 'E' else 'W'}"
    }

    fun nature(v: Int) = when (v) {
        100 -> "fire, explosion"; 101 -> "flooding"; 102 -> "collision"; 103 -> "grounding"; 104 -> "listing, in danger of capsizing"; 105 -> "sinking"; 106 -> "disabled and adrift"
        107 -> "distress, nothing more said"; 108 -> "abandoning ship"; 109 -> "piracy, armed robbery"; 110 -> "man overboard"; 112 -> "an emergency beacon is sending"; else -> ""
    }
    /** Why it can't comply (telecommand 2 after 104). */
    private fun reason(v: Int) = when (v) {
        101 -> "congestion"; 102 -> "busy"; 103 -> "you're in the queue"; 104 -> "station barred"; 105 -> "no operator"; 106 -> "the operator is away for now"; 107 -> "equipment switched off"
        108 -> "can't use that channel"; 109 -> "can't use that mode"; else -> ""
    }
    private fun mode(v: Int) = when (v) { 100 -> "by voice (FM)"; 101 -> "by voice (FM, duplex)"; 106 -> "with data"; 109 -> "by voice (SSB)"; 113, 115 -> "by teleprinter"; else -> "" }

    /** What it's about, in a word or two. */
    fun what(c: DscCall): String = when {
        c.alert -> "Distress alert: ${nature(c.nature).ifEmpty { "?" }}"
        c.cancel -> "Distress alert cancelled"
        c.cat == DscCall.Cat.DISTRESS && c.tc1 == 110 -> "Distress acknowledged${nature(c.nature).let { if (it.isEmpty()) "" else ": $it" }}"
        c.cat == DscCall.Cat.DISTRESS && c.tc1 == 112 -> (if (c.end == DscCall.End.ANSWERS) "Relay acknowledged" else "Distress relayed") + nature(c.nature).let { if (it.isEmpty()) "" else ": $it" }
        c.test -> if (c.end == DscCall.End.ANSWERS) "Test answered" else if (c.selfTest) "Tests its own equipment" else "Test call"
        c.tc1 == 104 -> "Can't answer" + reason(c.tc2).let { if (it.isEmpty()) "" else ": $it" }
        c.tc1 == 105 -> "End of the call"
        c.tc1 == 103 -> if (c.end == DscCall.End.ANSWERS) "In range" else "Asks whether it's in range"
        c.tc1 == 121 -> if (c.end == DscCall.End.ANSWERS || c.pos != null) "Its position" else "Asks for the position"
        c.cat == DscCall.Cat.AUTO -> if (c.end == DscCall.End.ANSWERS) "Automatic connection answered" else "Automatic connection"
        mode(c.tc1).isNotEmpty() -> if (c.end == DscCall.End.ANSWERS) "Accepts: goes on ${mode(c.tc1)}" else "Calls ${mode(c.tc1)}"
        c.tc1 == 126 || c.tc1 < 0 -> "Call"
        else -> "Call, telecommand ${c.tc1}"
    }

    /** The same with its category, where the words don't say it. */
    fun headline(c: DscCall): String = what(c).let { if (c.test || c.cat == DscCall.Cat.DISTRESS || c.cat == DscCall.Cat.AUTO || c.cat == DscCall.Cat.UNKNOWN) it else "${c.cat.label} · $it" }

    /** The frequencies it goes on, short: "8291 kHz", "8291 / 8779 kHz". */
    fun where(c: DscCall): String {
        val a = c.rx?.text ?: ""
        val b = c.tx?.text ?: ""
        return when { a.isEmpty() -> b; b.isEmpty() || a == b -> a; a.endsWith(" kHz") && b.endsWith(" kHz") && c.rx!!.hz > 0 && c.tx!!.hz > 0 -> "${a.removeSuffix(" kHz")} / $b"; else -> "$a / $b" }
    }

    /** The voice channel that goes with a distress channel. */
    private val VOICES = mapOf(2_187_500L to 2_182_000L, 4_207_500L to 4_125_000L, 6_312_000L to 6_215_000L, 8_414_500L to 8_291_000L, 12_577_000L to 12_290_000L, 16_804_500L to 16_420_000L)
    fun voice(hz: Long) = VOICES[hz] ?: 0L

    /** Where to listen for what follows, Hz; empty: nowhere, or not on HF. The one it's sent on first. */
    fun follow(c: DscCall): List<Long> {
        if (c.cat == DscCall.Cat.DISTRESS) return if (c.next == 113 || c.next == 115) emptyList() else listOf(voice(c.heard.hz)).filter { it > 0 }
        if (c.test || c.tc1 !in listOf(100, 101, 106, 109, 113, 115)) return emptyList()
        val l = listOf(c.rx, c.tx).mapNotNull { it?.hz }.filter { it in 1_600_000L..29_000_000L }.distinct()
        // a safety or urgency call to all that names none: on the channel's voice frequency
        return l.ifEmpty { if (c.to == null && c.tc1 == 109) listOf(voice(c.heard.hz)).filter { it > 0 } else emptyList() }
    }

    /** "ship Corona (Bahamas)" */
    private fun who(i: DscId?, name: (String) -> String?): String {
        if (i == null) return "a ship that isn't identified"
        val n = if (i.known) name(i.mmsi) else null
        val land = if (i.country.isEmpty()) "" else " (${i.country})"
        return if (!i.known) "a ${i.kind.word}$land whose number wasn't all read" else if (i.kind == DscId.Kind.CRAFT) "a ship's boat ${n ?: i.mmsi}$land" else "${i.kind.word} ${n ?: i.mmsi}$land"
    }

    /** What it means, in a sentence or two. name: a station's name by its number. */
    fun explain(c: DscCall, name: (String) -> String?): String {
        val from = who(c.from, name)
        val to = c.to?.let { who(it, name) } ?: c.toText.ifEmpty { "someone" }
        val at = c.pos?.let { " at ${pos(it)}" + if (c.posTime.isEmpty()) "" else ", as of ${c.posTime} UTC" } ?: ""
        val nat = nature(c.nature)
        val voice = voice(c.heard.hz).let { if (it > 0) khz(it) + " kHz" else "" }
        val answers = c.end == DscCall.End.ANSWERS
        // whose frequencies they are: the called station's; in an answer, its sender's
        val f = where(c)
        val a = c.rx?.text; val b = c.tx?.text
        val on = when { f.isEmpty() -> ""; a == null || b == null || a == b -> " on $f"; c.to == null -> " on $a"; answers -> ": it listens on $a and sends on $b"; else -> ": the called station listens on $a and sends on $b" }
        val b0 = StringBuilder()
        when {
            c.alert -> {
                b0.append("Distress alert: $from${if (c.nature == 107 || nat.isEmpty()) " is in distress" else " reports: $nat"}$at.")
                b0.append(if (c.next == 113 || c.next == 115) " It goes on by teleprinter." else if (voice.isEmpty()) " It goes on by voice." else " It goes on by voice on $voice.")
                b0.append(" A coast station normally acknowledges it.")
            }
            c.cancel -> b0.append("$from takes back its own distress alert: it was a false one.${if (voice.isEmpty()) "" else " It normally says so by voice on $voice too."}")
            c.cat == DscCall.Cat.DISTRESS && c.tc1 == 110 -> b0.append("$from has heard the distress alert of ${who(c.ship, name)}${if (nat.isEmpty()) "" else " ($nat)"}$at and acknowledges it.${if (voice.isEmpty()) "" else " What follows is on $voice."}")
            c.cat == DscCall.Cat.DISTRESS && c.tc1 == 112 && answers -> b0.append("$from acknowledges a relayed distress alert${if (c.to == null) "" else " to $to"}, about ${who(c.ship, name)}${if (nat.isEmpty()) "" else " ($nat)"}$at.")
            c.cat == DscCall.Cat.DISTRESS && c.tc1 == 112 -> b0.append("$from passes on the distress alert of ${who(c.ship, name)}${if (nat.isEmpty()) "" else " ($nat)"}$at to $to.${if (voice.isEmpty()) "" else " What follows is on $voice."}")
            c.selfTest -> b0.append(if (answers) "$from answers its own call: its equipment hears itself." else "$from calls its own number to test its equipment. Nobody else answers.")
            c.tc1 == 118 -> b0.append(if (answers) "$from answers the test call of $to: that station's equipment works." else "$from sends a test call to $to. Nothing follows${if (c.end == DscCall.End.ASKS) " but an automatic answer" else ""}.")
            c.tc1 == 104 -> b0.append("$from can't take the call of $to${reason(c.tc2).let { if (it.isEmpty()) "" else ": $it" }}.${if (f.isEmpty()) "" else " It names $f."}")
            c.tc1 == 105 -> b0.append("$from ends the call with $to.")
            c.tc1 == 103 -> b0.append(if (answers) "$from tells $to that it's in range and listening." else "$from asks whether $to is in range.")
            c.tc1 == 121 -> b0.append(if (answers || c.pos != null) "$from tells $to its position${if (c.pos == null) "" else ":$at".replace(": at", ":")}." else "$from asks $to for its position.")
            c.cat == DscCall.Cat.AUTO -> {
                b0.append(if (answers) "$from answers the automatic call of $to$on." else "$from calls $to$on. The two radios look for a channel that works by themselves.")
                if (c.tc2 in 120..125) b0.append(" ${if (c.tc2 == 120) "No more tries" else if (c.tc2 == 121) "One more try" else "${c.tc2 - 120} more tries"} after this one.")
            }
            mode(c.tc1).isNotEmpty() && answers -> b0.append("$from takes the call of $to. They go on ${mode(c.tc1)}$on.")
            mode(c.tc1).isNotEmpty() -> {
                val kind = when (c.cat) { DscCall.Cat.SAFETY -> " with a safety message"; DscCall.Cat.URGENCY -> " with an urgent message"; else -> "" }
                val broad = c.to == null || c.fmt == 114
                b0.append("$from calls $to$kind")
                b0.append(if (broad) ". It follows ${mode(c.tc1)}${on.ifEmpty { if (voice.isNotEmpty() && c.tc1 == 109) " on $voice" else "" }}." else ", to go on ${mode(c.tc1)}$on.")
            }
            else -> b0.append("$from calls $to${if (on.isEmpty()) "" else on}.${if (answers) " This is an answer." else ""}")
        }
        if (c.pos != null && c.cat != DscCall.Cat.DISTRESS && c.tc1 != 121) b0.append(" It gives its position:$at.".replace(": at", ": "))
        if (c.tc1 != 104) when (c.tc2) { 110 -> b0.append(" The caller isn't a party to the armed conflict."); 111 -> b0.append(" It's about medical transport.") }
        if (c.phone.isNotEmpty()) b0.append(" Telephone number: ${c.phone}.")
        if (!c.heard.ok) b0.append(" Not all of it could be read, so it isn't sure.")
        return b0.toString().replaceFirstChar { it.uppercase() }
    }

    /** All its fields, for the box: name, value. */
    fun fields(c: DscCall): List<Pair<String, String>> {
        val l = ArrayList<Pair<String, String>>()
        fun code(v: Int, t: String) = if (v < 0) "not read" else if (t.isEmpty()) "$v" else "$v · $t"
        l += "Format" to code(c.fmt, when (c.fmt) { 102 -> "ships in an area"; 112 -> "distress alert"; 114 -> "a group of ships"; 116 -> "all ships"; 120 -> "one station"; 123 -> "one station, automatic service"; else -> "" })
        if (!c.alert) l += "Category" to c.cat.label.lowercase()
        if (c.cat == DscCall.Cat.DISTRESS) {
            if (!c.alert) l += "Telecommand" to code(c.tc1, if (c.tc1 == 110) "distress acknowledged" else "distress relayed")
            if (!c.alert) l += "Ship in distress" to (c.ship?.let { "${it.mmsi}${if (it.country.isEmpty()) "" else " · ${it.country}"}" } ?: "not identified")
            l += "What happened" to code(c.nature, nature(c.nature))
            l += "Position" to (c.pos?.let { pos(it) } ?: "none given")
            if (c.posTime.isNotEmpty()) l += "Position's time" to "${c.posTime} UTC"
            l += "Goes on" to code(c.next, mode(c.next))
        } else {
            l += "Telecommand" to code(c.tc1, when (c.tc1) { 103 -> "polling"; 104 -> "unable to comply"; 105 -> "end of call"; 118 -> "test"; 121 -> "position"; 126 -> "nothing said"; else -> mode(c.tc1) })
            if (c.tc2 != 126) l += "Second telecommand" to code(c.tc2, when { c.tc1 == 104 -> reason(c.tc2); c.tc2 == 110 -> "not party to the conflict"; c.tc2 == 111 -> "medical transport"; c.tc2 in 120..125 -> "tries left: ${c.tc2 - 120}"; else -> "" })
            c.rx?.let { l += (if (c.end == DscCall.End.ANSWERS) "It listens on" else "Called station listens on") to it.text }
            c.tx?.let { l += (if (c.end == DscCall.End.ANSWERS) "It sends on" else "Called station sends on") to it.text }
            c.pos?.let { l += "Position" to pos(it) + if (c.posTime.isEmpty()) "" else " at ${c.posTime} UTC" }
            if (c.phone.isNotEmpty()) l += "Telephone" to c.phone
        }
        l += "End" to when (c.end) { DscCall.End.ASKS -> "117 · asks for an answer"; DscCall.End.ANSWERS -> "122 · an answer"; DscCall.End.NONE -> "127 · no answer expected"; DscCall.End.UNKNOWN -> "not read" }
        l += "Error check" to check(c.heard)
        return l
    }
    /** What the error check says, plainly. */
    fun check(h: DscHeard) = if (h.ok) (if (h.read >= 100) "right" else "right, with ${100 - h.read} % of it worked out from the check and the repeat") else "not all of it could be read (${h.read} % could)"

    // ---- the list
    /** One line of the list: the same call again within ten minutes (a distress alert goes out five times running) is one, times: the oldest first. */
    class Item(val call: DscCall, val times: List<DscHeard>) { val last get() = times.last() }

    /** calls: the oldest first; back: the newest first. */
    fun group(calls: List<DscCall>): List<Item> {
        val out = ArrayList<Pair<DscCall, ArrayList<DscHeard>>>()
        val open = HashMap<String, Pair<DscCall, ArrayList<DscHeard>>>()
        for (c in calls.distinctBy { it.heard.key }) {
            val k = if (c.heard.ok) c.heard.sym.joinToString(",") else ""
            val same = if (k.isEmpty()) null else open[k]
            if (same != null && c.ms - same.second.last().ms in 0..600_000) { same.second.add(c.heard); continue }
            val e = c to arrayListOf(c.heard)
            if (k.isNotEmpty()) open[k] = e
            out.add(e)
        }
        return out.map { Item(it.first, it.second) }.sortedByDescending { it.last.ms }
    }

    /** Which call an answer answers: the call the other way round (or the alert it's about) in the half hour before; and which answer a call got. */
    class Links(val asked: Map<Item, Item>, val answer: Map<Item, Item>)
    fun links(all: List<Item>): Links {
        val asks = all.filter { it.call.from?.known == true && (it.call.alert || it.call.end == DscCall.End.ASKS) }.groupBy { it.call.from!!.mmsi }
        val asked = LinkedHashMap<Item, Item>()
        val answer = HashMap<Item, Item>()
        for (i in all) {
            val c = i.call
            val ack = c.cat == DscCall.Cat.DISTRESS && c.tc1 == 110
            if (!ack && c.end != DscCall.End.ANSWERS) continue
            val who = (if (ack) c.ship else c.to)?.takeIf { it.known } ?: continue
            if (c.from?.known != true && !ack) continue
            val o = asks[who.mmsi]?.firstOrNull { o ->
                o !== i && o.times.any { t -> i.times.any { it.ms - t.ms in 0..1_800_000 } } &&
                    (if (ack) o.call.alert else !o.call.alert && (o.call.to == null || o.call.to?.mmsi == c.from?.mmsi) && (o.call.tc1 == c.tc1 || c.tc1 == 104))
            } ?: continue
            asked[i] = o
            answer[o] = i                                   // all: the newest first, so the first answer stays
        }
        return Links(asked, answer)
    }

    /** What shows. Distress and urgency always do, but for a search. */
    data class Filter(val sure: Boolean = false, val tests: Boolean = true, val urgent: Boolean = false, val find: String = "")
    fun shows(c: DscCall, f: Filter, name: (String) -> String?): Boolean {
        val high = c.cat == DscCall.Cat.DISTRESS || c.cat == DscCall.Cat.URGENCY
        if (!high && (f.urgent || (f.sure && !c.heard.ok) || (!f.tests && c.test))) return false
        val q = f.find.trim()
        if (q.isEmpty()) return true
        val ids = listOfNotNull(c.from, c.to, c.ship)
        val text = (ids.flatMap { listOf(it.mmsi, it.country, it.kind.word, name(it.mmsi) ?: "") } + what(c) + c.cat.label + khz(c.heard.hz) + where(c) + c.toText).joinToString(" ")
        return q.split(' ').filter { it.isNotEmpty() }.all { text.contains(it, ignoreCase = true) }
    }

    /** What's kept: the newest, and every distress and urgency call. The oldest first. */
    fun keep(l: List<DscCall>, most: Int): List<DscCall> {
        if (l.size <= most) return l
        val from = l.size - most
        return l.filterIndexed { i, c -> i >= from || (c.heard.ok && (c.cat == DscCall.Cat.DISTRESS || c.cat == DscCall.Cat.URGENCY)) }
    }

    // ---- out of the phone
    private val WHEN = DateTimeFormatter.ofPattern("d MMM yyyy HH:mm:ss", Locale.UK)
    fun day(ms: Long): String = WHEN.format(Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC))
    fun card(c: DscCall, name: (String) -> String?): String {
        val b = StringBuilder("DSC call, ${day(c.ms)} UTC, ${khz(c.heard.hz)} kHz\n")
        fun one(i: DscId) = "${name(i.mmsi)?.let { "$it, " } ?: ""}${i.mmsi}, ${i.kind.word}${if (i.country.isEmpty()) "" else ", ${i.country}"}"
        c.from?.let { b.append("From: ${one(it)}\n") }
        b.append("To: ${c.to?.let { one(it) } ?: c.toText}\n\n${explain(c, name)}\n\n")
        for ((k, v) in fields(c)) b.append("$k: $v\n")
        return b.append("\nHeard with droidHPSDR").toString()
    }
    private fun cell(t: String): String {
        val s = if (t.isNotEmpty() && t[0] in "=+-@") "'$t" else t              // a spreadsheet would take it for a sum
        return if (s.any { it == ',' || it == '"' || it == '\n' }) "\"${s.replace("\"", "\"\"")}\"" else s
    }
    const val CSV = "Date,Time UTC,kHz,Category,What,From,From name,From country,To,To name,To country,Ship in distress,Position,Frequencies,Checked,dB\n"
    fun csv(c: DscCall, name: (String) -> String?): String {
        val t = Instant.ofEpochMilli(c.ms).atZone(ZoneOffset.UTC)
        fun n(i: DscId?) = i?.let { name(it.mmsi) } ?: ""
        return listOf("%04d-%02d-%02d".format(t.year, t.monthValue, t.dayOfMonth), "%02d:%02d:%02d".format(t.hour, t.minute, t.second), khz(c.heard.hz), c.cat.label, what(c), c.from?.mmsi ?: "", n(c.from), c.from?.country ?: "",
            c.to?.mmsi ?: c.toText, n(c.to), c.to?.country ?: "", if (c.alert) "" else c.ship?.mmsi ?: "", c.pos?.let { "%.3f %.3f".format(Locale.US, it.lat, it.lon) } ?: "", where(c), if (c.heard.ok) "yes" else "no", "${c.heard.db}")
            .joinToString(",") { v -> if (v == "${c.heard.db}") v else cell(v) } + "\n"
    }

    /** Your own names: "number;name" a line, as OpenX6100's mmsi.txt (a comma or a tab will do). */
    fun names(text: String): Map<String, String> {
        val m = LinkedHashMap<String, String>()
        for (l in text.lineSequence()) {
            val t = l.trim().removePrefix("﻿")
            val i = t.indexOfFirst { it == ';' || it == ',' || it == '\t' }
            if (i != 9 || !t.substring(0, 9).all { it.isDigit() }) continue
            val n = t.substring(10).split(';', '\t').first().trim().trim('"').filter { it >= ' ' }.take(60)
            if (n.isNotEmpty()) m[t.substring(0, 9)] = n
            if (m.size >= 200_000) break
        }
        return m
    }
    /** "002241022;36.72;-4.42" a line */
    fun coasts(text: String): Map<String, DscPos> {
        val m = HashMap<String, DscPos>()
        for (l in text.lineSequence()) { val f = l.split(';'); if (f.size == 3) m[f[0]] = DscPos(f[1].toDoubleOrNull() ?: continue, f[2].toDoubleOrNull() ?: continue) }
        return m
    }

    // ---- the channels
    val CHANNELS: List<DscChannel> = DscGroup.entries.flatMap { g -> g.hz.map { DscChannel(it, g) } }
    /** The dial for a channel: its tones at 1000 Hz, as OpenX6100. */
    fun dial(hz: Long) = hz - 1000
    fun nearest(dial: Long, l: List<Long>) = l.minByOrNull { abs(dial(it) - dial) }

    private val COUNTRY: Map<Int, Pair<String, String>> by lazy {
        val m = HashMap<Int, Pair<String, String>>()
        for (e in MIDS.split('|')) {
            val f = e.split(' ', limit = 3)
            if (f.size == 3) for (r in f[1].split(',')) { val a = r.split('-'); for (i in a[0].toInt()..a.last().toInt()) m[i] = f[0] to f[2] }
        }
        m
    }
    private const val MIDS =
        "al 201 Albania|ad 202 Andorra|at 203 Austria|pt 204 Azores|be 205 Belgium|by 206 Belarus|bg 207 Bulgaria|va 208 Vatican City|cy 209-210,212 Cyprus|" +
        "de 211,218 Germany|ge 213 Georgia|md 214 Moldova|mt 215,229,248-249,256 Malta|am 216 Armenia|dk 219-220 Denmark|es 224-225 Spain|fr 226-228 France|" +
        "fi 230 Finland|fo 231 Faroe Islands|gb 232-235 United Kingdom|gi 236 Gibraltar|gr 237,239-241 Greece|hr 238 Croatia|ma 242 Morocco|hu 243 Hungary|" +
        "nl 244-246 Netherlands|it 247 Italy|ie 250 Ireland|is 251 Iceland|li 252 Liechtenstein|lu 253 Luxembourg|mc 254 Monaco|pt 255 Madeira|" +
        "no 257-259 Norway|pl 261 Poland|me 262 Montenegro|pt 263 Portugal|ro 264 Romania|se 265-266 Sweden|sk 267 Slovakia|sm 268 San Marino|" +
        "ch 269 Switzerland|cz 270 Czech Republic|tr 271 Turkey|ua 272 Ukraine|ru 273 Russia|mk 274 North Macedonia|lv 275 Latvia|ee 276 Estonia|" +
        "lt 277 Lithuania|si 278 Slovenia|rs 279 Serbia|ai 301 Anguilla|us 303 Alaska|ag 304-305 Antigua and Barbuda|bq 306 Caribbean Netherlands|aw 307 Aruba|" +
        "bs 308-309,311 Bahamas|bm 310 Bermuda|bz 312 Belize|bb 314 Barbados|ca 316 Canada|ky 319 Cayman Islands|cr 321 Costa Rica|cu 323 Cuba|dm 325 Dominica|" +
        "do 327 Dominican Republic|gp 329 Guadeloupe|gd 330 Grenada|gl 331 Greenland|gt 332 Guatemala|hn 334 Honduras|ht 336 Haiti|" +
        "us 338,366-369 United States|jm 339 Jamaica|kn 341 Saint Kitts and Nevis|lc 343 Saint Lucia|mx 345 Mexico|mq 347 Martinique|ms 348 Montserrat|" +
        "ni 350 Nicaragua|pa 351-357,370-374 Panama|pr 358 Puerto Rico|sv 359 El Salvador|pm 361 St Pierre and Miquelon|tt 362 Trinidad and Tobago|" +
        "tc 364 Turks and Caicos Is.|vc 375-377 St Vincent and Gren.|vg 378 British Virgin Islands|vi 379 US Virgin Islands|af 401 Afghanistan|" +
        "sa 403 Saudi Arabia|bd 405 Bangladesh|bh 408 Bahrain|bt 410 Bhutan|cn 412-414 China|tw 416 Taiwan|lk 417 Sri Lanka|in 419 India|ir 422 Iran|" +
        "az 423 Azerbaijan|iq 425 Iraq|il 428 Israel|jp 431-432 Japan|tm 434 Turkmenistan|kz 436 Kazakhstan|uz 437 Uzbekistan|jo 438 Jordan|" +
        "kr 440-441 South Korea|ps 443 Palestine|kp 445 North Korea|kw 447 Kuwait|lb 450 Lebanon|kg 451 Kyrgyzstan|mo 453 Macao|mv 455 Maldives|" +
        "mn 457 Mongolia|np 459 Nepal|om 461 Oman|pk 463 Pakistan|qa 466 Qatar|sy 468 Syria|ae 470-471 UAE|tj 472 Tajikistan|ye 473,475 Yemen|hk 477 Hong Kong|" +
        "ba 478 Bosnia and Herzegovina|tf 501 Adelie Land|au 503 Australia|mm 506 Myanmar|bn 508 Brunei|fm 510 Micronesia|pw 511 Palau|nz 512 New Zealand|" +
        "kh 514-515 Cambodia|cx 516 Christmas Island|ck 518 Cook Islands|fj 520 Fiji|cc 523 Cocos Islands|id 525 Indonesia|ki 529 Kiribati|la 531 Laos|" +
        "my 533 Malaysia|mp 536 Northern Mariana Is.|mh 538 Marshall Islands|nc 540 New Caledonia|nu 542 Niue|nr 544 Nauru|pf 546 French Polynesia|" +
        "ph 548 Philippines|tl 550 Timor-Leste|pg 553 Papua New Guinea|pn 555 Pitcairn Islands|sb 557 Solomon Islands|as 559 American Samoa|ws 561 Samoa|" +
        "sg 563-566 Singapore|th 567 Thailand|to 570 Tonga|tv 572 Tuvalu|vn 574 Vietnam|vu 576-577 Vanuatu|wf 578 Wallis and Futuna|za 601 South Africa|" +
        "ao 603 Angola|dz 605 Algeria|tf 607 St Paul and Amsterdam|sh 608 Ascension Island|bi 609 Burundi|bj 610 Benin|bw 611 Botswana|" +
        "cf 612 Central African Rep.|cm 613 Cameroon|cg 615 Congo|km 616,620 Comoros|cv 617 Cape Verde|tf 618 Crozet Archipelago|ci 619 Cote d'Ivoire|" +
        "dj 621 Djibouti|eg 622 Egypt|et 624 Ethiopia|er 625 Eritrea|ga 626 Gabon|gm 629 Gambia|gw 630 Guinea-Bissau|gq 631 Equatorial Guinea|gn 632 Guinea|" +
        "bf 633 Burkina Faso|ke 634 Kenya|tf 635 Kerguelen Islands|lr 636-637 Liberia|ss 638 South Sudan|ly 642 Libya|ls 644 Lesotho|mu 645 Mauritius|" +
        "mg 647 Madagascar|ml 649 Mali|mz 650 Mozambique|mr 654 Mauritania|mw 655 Malawi|ne 656 Niger|ng 657 Nigeria|na 659 Namibia|re 660 Reunion|" +
        "rw 661 Rwanda|sd 662 Sudan|sn 663 Senegal|sc 664 Seychelles|sh 665 Saint Helena|so 666 Somalia|sl 667 Sierra Leone|st 668 Sao Tome and Principe|" +
        "sz 669 Eswatini|td 670 Chad|tg 671 Togo|tn 672 Tunisia|tz 674,677 Tanzania|ug 675 Uganda|cd 676 DR Congo|zm 678 Zambia|zw 679 Zimbabwe|" +
        "ar 701 Argentina|br 710 Brazil|bo 720 Bolivia|cl 725 Chile|co 730 Colombia|ec 735 Ecuador|fk 740 Falkland Islands|gf 745 French Guiana|gy 750 Guyana|" +
        "py 755 Paraguay|pe 760 Peru|sr 765 Suriname|uy 770 Uruguay|ve 775 Venezuela|"
}

/** OpenX6100's ship database (assets/dsc/ships.bin; README in third_party/openx6100-dsc): "DSCS", 2, how many, 0; then for each, in
 *  order, its number and where its strings are; then the strings: name, call sign, type, each ended by a 0. */
internal class DscShips private constructor(private val b: ByteBuffer, val count: Int) {
    class Ship(val name: String, val call: String, val type: String)
    fun find(mmsi: String): Ship? {
        val want = mmsi.toLongOrNull() ?: return null
        var lo = 0
        var hi = count - 1
        while (lo <= hi) {
            val m = (lo + hi) ushr 1
            val v = b.getInt(16 + 8 * m).toLong() and 0xFFFFFFFFL
            if (v == want) return ship(b.getInt(20 + 8 * m))
            if (v < want) lo = m + 1 else hi = m - 1
        }
        return null
    }
    private fun ship(at: Int): Ship? {
        var p = at
        fun one(): String { val s = p; while (p < b.capacity() && b.get(p) != 0.toByte()) p++; val t = ByteArray(p - s) { b.get(s + it) }; p++; return String(t, Charsets.UTF_8) }
        if (at < 16 + 8 * count || at >= b.capacity()) return null
        return Ship(one(), one(), one())
    }
    companion object {
        fun open(bytes: ByteArray): DscShips? {
            if (bytes.size < 16 || String(bytes, 0, 4, Charsets.US_ASCII) != "DSCS") return null
            val b = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            val n = b.getInt(8)
            return if (b.getInt(4) != 2 || n < 0 || 16 + 8L * n > bytes.size) null else DscShips(b, n)
        }
    }
}

/** Going from channel to channel, each for a while; it stays where a call is coming in. No Android, no clock of its own. */
internal class DscScan {
    var on = false; private set
    var at = 0L; private set                       // the channel it's on
    private var since = 0L
    private var held = 0L                          // a call was coming in, last
    private var began = 0L                         // ... since
    fun start(now: Long, first: Long) { on = true; at = first; since = now; held = 0; began = 0 }
    fun stop() { on = false }
    /** Three times a second or so. busy: a call is coming in here. The channel to go to, or 0: stay. */
    fun step(now: Long, busy: Boolean, l: List<Long>, dwell: Long): Long {
        if (!on || l.isEmpty()) return 0
        if (busy) { if (now - held > 3000) began = now; held = now }
        // a distress alert is five calls running, 35 s; what's busy for longer isn't a call
        if (now - held < 2500 && now - began < 90_000 && held > 0) return 0
        if (now - since < dwell) return 0
        val i = l.indexOf(at)
        val next = l[(i + 1) % l.size]
        since = now
        if (next == at) return 0
        at = next
        held = 0
        return next
    }
    /** The radio couldn't go yet (transmitting): the wait starts again. */
    fun put(now: Long) { since = now }
}

/** Which distress calls sound: a checked one about a ship that hasn't been told of in the last hour; not its repeats, answers or relays. No Android, no clock of its own. */
internal class DscAlert {
    private val told = HashMap<String, Long>()              // the ship in distress; its last call
    private fun ship(c: DscCall) = (c.ship ?: c.from)?.mmsi ?: "?"
    private fun counts(c: DscCall) = c.cat == DscCall.Cat.DISTRESS && c.heard.ok && !c.test
    private val over = HashMap<String, Long>()              // called off by the ship itself: late answers and relays about it stay silent, a new alert of its own doesn't
    private fun off(c: DscCall) { told.remove(ship(c)); over[ship(c)] = c.ms }
    private fun late(c: DscCall) = !c.alert && over[ship(c)]?.let { c.ms - it < 3_600_000 } == true
    /** Out of the log: told already. */
    fun old(c: DscCall) { if (counts(c)) { if (c.cancel) off(c) else if (!late(c)) told[ship(c)] = c.ms } }
    /** hushed: transmitting. Then the next repeat sounds. */
    fun sounds(c: DscCall, now: Long, hushed: Boolean): Boolean {
        if (!counts(c)) return false
        if (c.cancel) { off(c); return false }
        if (late(c)) return false
        val new = told[ship(c)].let { it == null || c.ms - it > 3_600_000 }
        if (new && hushed) return false
        told[ship(c)] = maxOf(c.ms, told[ship(c)] ?: 0)
        return new && now - c.ms < 300_000
    }

    companion object {
        /** Two soft notes, twice: 0.9 s in all. */
        fun tone(rate: Int): ShortArray {
            val note = rate * 16 / 100
            val gap = rate * 26 / 100
            val out = ShortArray(4 * note + gap)
            for (k in 0..3) for (i in 0 until note) {
                val edge = (minOf(i, note - 1 - i) / (rate * 0.025)).coerceAtMost(1.0)
                out[k * note + (if (k > 1) gap else 0) + i] = (32767 * 0.25 * (0.5 - 0.5 * Math.cos(Math.PI * edge)) * Math.sin(2 * Math.PI * (if (k % 2 == 0) 659.3 else 880.0) * i / rate)).toInt().toShort()
            }
            return out
        }
    }
}
