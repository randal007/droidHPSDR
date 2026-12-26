// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import java.util.Locale

/*
 * The keyboard modes' (PSK31, RTTY, Olivia, Hell) contact, macros and Next button, by OpenX6100's rules (digi_qso.c, digi_next.c,
 * Kris SP2KMO, LGPL-2.1-or-later). Nothing of Android in here: tested on the PC (./gradlew textTest).
 */

/** What a macro says: <CALL> and the like are filled in when it's sent. */
data class TextMacro(val name: String, val text: String)

/** The contact on the screen: who, their name and QTH, the reports and contest numbers; picked out of the received text while
 *  [pickUp] is on. One for the three modes, so changing mode in the middle keeps it. now: seconds. */
internal class TextQso(private val now: () -> Long = { System.currentTimeMillis() / 1000 }) {
    var me = ""                                    // your callsign, never taken for the other one
    var dx = ""; private set
    var name = ""; private set
    var qth = ""; private set
    var sent = 9; private set                      // the strength digit of 5x9
    var rcvd = 9; private set
    var began = 0L; private set
    var logged = false; private set
    var pickUp = true
    /** Contest numbers: the one to send next, the one this contact was given (0: none yet), the one they sent. */
    var serialNext = 1; private set
    var serialSent = 0; private set
    var serialRcvd = ""; private set
    /** Words lately received that could be a name or a place, the newest first: to pick from. */
    val words = ArrayList<String>()
    /** Something was picked up: for a line on the screen. */
    var onNews: (String) -> Unit = {}

    private var loggedAt = 0L
    private var nameByOp = false                   // after "OP": a NAME later replaces it
    private var qthTyped = false
    private var rcvdTyped = false
    private var rstTyped = false
    private var rcvdSure = false                   // sent twice: a single one doesn't replace it
    private var heard = ""                         // their exchange, before we sent ours
    private var heardSure = false
    private var nextByHand = false
    private var gen = 0                            // counts contacts: a number held over from one isn't the next one's

    val rstSent get() = "5${sent}9"
    val rstRcvd get() = "5${rcvd}9"

    private fun fresh() {
        name = ""; nameByOp = false; qth = ""
        serialSent = 0; serialRcvd = ""; rcvdTyped = false; rstTyped = false; rstOnce = ' '; rcvdSure = false; heard = ""; heardSure = false; nextByHand = false
        gen++
        logged = false
        began = now()
        sent = 9; rcvd = 9
    }

    /** typed: you set it, so the same call again after logging is a new contact at once; out of the text only 10 minutes later. */
    fun setDx(call: String, typed: Boolean = true) {
        val c = call.uppercase(Locale.US).filter { it != ' ' }.take(15)
        if (c != dx) { dx = c; fresh() }
        else if (logged && c.isNotEmpty() && (typed || now() - loggedAt >= 600)) fresh()
    }
    fun clear() { dx = ""; fresh() }
    fun setName(t: String) { name = oneLine(t); nameByOp = false }
    fun setQth(t: String) { qth = oneLine(t) }
    fun setSent(v: Int) { sent = v.coerceIn(1, 9) }
    fun setRcvd(v: Int) { rcvd = v.coerceIn(1, 9); rstTyped = true }
    fun setLogged() { logged = true; loggedAt = now() }
    private fun oneLine(t: String) = t.map { if (it == '\n' || it == '\r' || it == '\t') ' ' else it }.joinToString("").trim().take(31)

    // ---- contest numbers
    fun loadSerial(n: Int) { serialNext = n.coerceIn(1, 9999) }
    fun setSerialNext(n: Int) { serialNext = n.coerceIn(1, 9999); nextByHand = serialSent > 0 }
    fun setSerialRcvd(t: String) { serialRcvd = t.filter { it.isDigit() }.take(7); rcvdTyped = serialRcvd.isNotEmpty() }
    private fun exchange(nr: String, sure: Boolean) {
        if (rcvdTyped) return
        if (serialSent == 0) { if (heard.isEmpty() || (sure && !heardSure)) { heard = nr; heardSure = sure }; return }
        if (serialRcvd.isNotEmpty() && (rcvdSure || !sure)) return
        serialRcvd = nr; rcvdSure = sure
        onNews("Number received: $nr")
    }
    /** A macro is being sent: <CNTR> gives this contact its number. */
    fun sending(macro: String) {
        if ("<CNTR>" !in macro || serialSent != 0) return
        serialSent = serialNext
        nextByHand = false
        if (serialRcvd.isEmpty() && heard.isNotEmpty()) { serialRcvd = heard; rcvdSure = heardSure; onNews("Number received: $heard") }
    }
    /** The contact is in the log: its number is used up. */
    fun serialUsed(n: Int) {
        if (nextByHand) { nextByHand = false; return }
        if (n > 0 && serialNext <= n) serialNext = (n + 1).coerceAtMost(9999)
    }

    // ---- out of the text
    private enum class Want { NONE, NAME, OP, QTH }
    private val word = StringBuilder()
    private var afterDe = false
    private var want = Want.NONE
    private val place = ArrayList<String>()
    private var afterRst = false
    private var rstGen = 0
    private var rstOnce = ' '                      // the strength in a report to us, until it's said again
    private var toUs = 0                           // words left in which a report is ours: "VE7XYZ de K1ABC tnx for the call ur rst 579 579"
    private var mineLeft = 0                       // words since our call, counting down
    private var num = ""                           // the number after a report, until the next word says if it was sent twice
    private var numMine = false
    private var numGen = 0

    private fun settle(next: String?) {
        if (num.isEmpty()) return
        if (pickUp && numGen == gen) {
            if (next != null && serial(next) && next.toInt() == num.toInt()) exchange(num, true)
            else if (numMine) exchange(num, false)
        }
        num = ""
    }
    private fun placeDone() {
        if (place.isNotEmpty() && qth.isEmpty()) { qth = title(place.joinToString(" ")).take(31); onNews("QTH: $qth") }
        place.clear()
    }

    /** The received text, as it comes: the call after DE, the name after NAME or OP, the place after QTH, and "599 012 012". */
    fun feed(text: String) { for (c in text) feed(c.uppercaseChar()) }
    private fun feed(c: Char) {
        if (c in 'A'..'Z' || c in '0'..'9' || c == '/' || c == '-') { if (word.length < 15) word.append(c); return }
        val end = c == '\n' || c == '\r'
        if (word.isEmpty()) {
            if (end) settle(null)
            if (c != ' ' && want == Want.QTH && place.isNotEmpty()) { want = Want.NONE; placeDone() }
            return
        }
        val w = word.toString()
        word.clear()
        if (plainWord(w) && w !in TALK && !isCall(w)) { val t = title(w); words.remove(t); words.add(0, t); while (words.size > 12) words.removeAt(words.size - 1) }
        if (mineLeft > 0) mineLeft--
        if (toUs > 0) toUs--
        if (mine(w)) { mineLeft = 4; toUs = 16 }   // "VE7XYZ TU 5NN 012"
        settle(w)
        if (rst(w)) {
            val d = if (w[1] == 'N') '9' else w[1]
            if (pickUp && toUs > 0 && dx.isNotEmpty() && !logged && !rstTyped && d in '1'..'9') { if (d == rstOnce && rcvd != d - '0') { rcvd = d - '0'; onNews("Report received: $rstRcvd") }; rstOnce = d }
            if (!afterRst) numMine = mineLeft > 0
            afterRst = true
            rstGen = gen
            afterDe = false
            val q = want == Want.QTH
            want = Want.NONE
            if (q) placeDone()
            return
        }
        if (afterRst) {
            afterRst = false
            if (rstGen == gen && serial(w)) { num = w; numGen = gen; if (end) settle(null); return }
        }
        if (w == "DE") { afterDe = true; return }
        if (afterDe) {
            afterDe = false
            // only while nobody is being worked: two others on the frequency would take the contact over
            if (pickUp && (dx.isEmpty() || logged) && isCall(w) && !mine(w)) {
                val was = logged
                setDx(w, false)
                if (!logged || !was) onNews("Working $dx")
            }
        }
        if (!pickUp) { want = Want.NONE; return }
        if (w == "NAME" || w == "OP" || w == "OPERATOR") {
            val q = want == Want.QTH
            want = if (c == '?') Want.NONE else if (w[0] == 'N') Want.NAME else Want.OP
            if (q) placeDone()
            return
        }
        if (w == "QTH") { want = if (c == '?') Want.NONE else Want.QTH; place.clear(); return }
        when (want) {
            Want.NAME, Want.OP -> {
                val op = want == Want.OP
                if (w in TALK) { if (op && w != "IS" && w != "HR" && w != "HERE") want = Want.NONE; return }
                want = Want.NONE
                if (plainWord(w) && c != '?' && (name.isEmpty() || (nameByOp && !op))) { name = title(w); nameByOp = op; onNews("Name: $name") }
            }
            Want.QTH -> {
                if (place.isEmpty() && w in TALK) return               // "QTH IS"
                if (plainWord(w) && w !in TALK && c != '?' && w != place.lastOrNull()) {
                    place.add(w)
                    if (place.size < 3 && c == ' ') return
                }
                want = Want.NONE
                placeDone()
            }
            Want.NONE -> {}
        }
    }

    private fun mine(w: String) = me.isNotEmpty() && w.split('/').any { it == me.uppercase(Locale.US) } || (me.isNotEmpty() && w == me.uppercase(Locale.US))

    companion object {
        // the talk around a name or a place, never one itself
        private val TALK = ("IS HR HERE MY THE OP NAME QTH NR IN AT OF ES AND UR YR YOUR DE K KN BK SK TU TNX FB HI RST LOC LOCATOR GRID RIG ANT PWR WX HW BTU OM YL " +
            "QSL CQ PSE DR OK R SO NEAR CITY TOWN OPERATOR FER FOR GUD GD GOOD GM GA GE GN VY NICE AGN CPY CU CUL SRI NW ALL HPE WID WITH FROM TO BE QSO").split(' ').toSet()
        /** Has a digit and a letter after it, and nothing but letters, digits and strokes. */
        fun isCall(w: String): Boolean {
            if (w.length !in 3..12 || w.any { it !in 'A'..'Z' && it !in '0'..'9' && it != '/' }) return false
            val d = w.indexOfFirst { it.isDigit() }
            return d >= 0 && w.drop(d).any { it in 'A'..'Z' }
        }
        private val CALL = Regex("(?:[A-Z0-9]{1,4}/)?(?:[A-Z]{1,2}|[0-9][A-Z]{1,2}|[A-Z][0-9])[0-9]{1,4}[A-Z]{1,4}(?:/[A-Z0-9]{1,4})?")
        /** Shaped like a callsign, prefix and all: garbled text has few of these. */
        fun looksCall(w: String) = CALL.matches(w)
        private fun plainWord(w: String) = w.length >= 2 && w.all { it in 'A'..'Z' || it == '-' }
        private fun rst(w: String) = w.length == 3 && w[0] == '5' && (w[1].isDigit() || w[1] == 'N') && (w[2].isDigit() || w[2] == 'N')
        private fun serial(w: String) = w.length in 1..4 && w.all { it.isDigit() }
        fun title(t: String) = buildString { var up = true; for (c in t) { append(if (up) c.uppercaseChar() else c.lowercaseChar()); up = c == ' ' || c == '-' } }

        /** What can stand in a macro, and what it is. */
        val TOKENS = listOf("<MYCALL>" to "your callsign", "<CALL>" to "their call", "<RST>" to "the report you give", "<RSTR>" to "the one you got", "<NAME>" to "their name", "<QTH>" to "their place",
            "<MYNAME>" to "your name", "<MYQTH>" to "your place", "<MYLOC>" to "your grid", "<CNTR>" to "contest number", "<FHC>" to "Feld Hell Club number")
    }

    /** The macro as it goes out, and which token had nothing in it (null: all had). */
    fun fill(text: String, myName: String, myQth: String, myGrid: String, club: String = ""): Pair<String, String?> {
        val v = mapOf("<MYCALL>" to me, "<CALL>" to dx, "<RST>" to rstSent, "<RSTR>" to rstRcvd, "<NAME>" to name, "<QTH>" to qth, "<MYNAME>" to myName, "<MYQTH>" to myQth, "<MYLOC>" to myGrid,
            "<FHC>" to club.ifEmpty { "NONUM" }, "<CNTR>" to String.format(Locale.US, "%03d", if (serialSent > 0) serialSent else serialNext))
        var empty: String? = null
        val out = Regex("<[A-Z]+>").replace(text) { m -> val x = v[m.value] ?: return@replace m.value; if (x.isEmpty() && empty == null) empty = m.value; x }
        return out to empty
    }
}

/** The Next button: which macro comes now in a contact: CQ, then Answer or Report, TNX, 73. */
internal class TextNext {
    private var last = ""
    private var with = ""
    private fun cq(t: String) = t.trim().uppercase(Locale.US).let { it == "CQ" || it.startsWith("CQ ") }
    fun isCq(m: TextMacro) = cq(m.name) || cq(m.text)

    fun pick(dx: String, macros: List<TextMacro>): TextMacro? {
        val want = if (dx.isEmpty()) listOf("CQ") else {
            val l = if (!with.equals(dx, true) && !cq(last)) "" else last           // somebody new starts over, unless they answered the CQ
            when (l.uppercase(Locale.US)) {
                "" -> listOf("Answer", "Report")
                "CQ" -> listOf("Report", "Answer")
                "ANSWER" -> listOf("TNX", "Report", "73")
                "73" -> listOf("CQ")
                else -> listOf("73")
            }
        }
        return want.firstNotNullOfOrNull { w -> macros.firstOrNull { it.name.equals(w, true) } }
    }
    fun sent(name: String, dx: String) {
        if (STEPS.none { it.equals(name, true) }) return
        last = name
        with = if (cq(name)) "" else dx
    }
    private companion object { val STEPS = listOf("CQ", "Answer", "Report", "TNX", "73") }
}

/** A keyboard mode: its name, where its core is, its macros and frequencies. */
internal enum class TextKind(val id: String, val title: String, val mode: String, val macros: List<TextMacro>) {
    PSK("psk", "PSK31", "PSK31", CHAT),
    RTTY("rtty", "RTTY", "RTTY", listOf(TextMacro("CQ", "CQ CQ CQ DE <MYCALL> <MYCALL> <MYCALL> K"), TextMacro("Answer", "<CALL> DE <MYCALL> <MYCALL> K"),
        TextMacro("Report", "<CALL> DE <MYCALL> UR RST <RST> <RST> NAME <MYNAME> <MYNAME> K"), TextMacro("73", "<CALL> TNX FER QSO 73 73 DE <MYCALL> SK"), TextMacro("RY", "RYRYRYRYRYRYRYRY"),
        TextMacro("Info", "NAME <MYNAME> QTH <MYQTH> LOC <MYLOC>"), TextMacro("CQ TEST", "CQ TEST <MYCALL> <MYCALL> CQ"), TextMacro("Exch", "<CALL> 599 <CNTR> <CNTR> <CALL>"))),
    OLIVIA("oli", "Olivia", "OLIVIA", CHAT),
    HELL("hell", "Hell", "HELL", listOf(TextMacro("CQ", "CQ CQ CQ de <MYCALL> <MYCALL> <MYCALL> pse k"), TextMacro("Answer", "<CALL> <CALL> de <MYCALL> <MYCALL> kn"),
        TextMacro("Report", "<CALL> de <MYCALL> ur rst <RST> <RST> name <MYNAME> <MYNAME> qth <MYQTH> hw cpy? kn"), TextMacro("73", "<CALL> de <MYCALL> tnx fer nice qso 73 73 sk"),
        TextMacro("Info", "loc <MYLOC> FHC <FHC>"), TextMacro("CQ TEST", "CQ TEST FHC de <MYCALL> <MYCALL> k"), TextMacro("Contest", "<CALL> 599 599 <FHC> <FHC> <MYQTH> k")));

    /** Band and dial; for the three IARU regions where they differ. */
    fun bands(region: Int): List<Pair<String, Long>> = BANDS.getValue(this).map { (n, f) -> n to (f.getOrNull(region - 1) ?: f[0]) }

    companion object {
        // PSK31: where it's found, OpenX6100's list (dialog_psk.c); Olivia: olivia digital modes' calling channels, with the signal at 1500 Hz
        // (dialog_olivia.c); RTTY: the usual parts of the bands, clear of FT8 and FT4
        private val BANDS = mapOf(
            PSK to listOf("160 m" to listOf(1_838_000L), "80 m" to listOf(3_580_000L), "40 m" to listOf(7_040_000L, 7_070_000L, 7_035_000L), "30 m" to listOf(10_140_000L), "20 m" to listOf(14_070_000L), "17 m" to listOf(18_097_000L),
                "15 m" to listOf(21_070_000L), "12 m" to listOf(24_920_000L), "10 m" to listOf(28_120_000L), "6 m" to listOf(50_290_000L)),
            RTTY to listOf("160 m" to listOf(1_838_000L, 1_805_000L), "80 m" to listOf(3_583_000L, 3_585_000L), "40 m" to listOf(7_043_000L, 7_082_000L, 7_033_000L), "30 m" to listOf(10_142_000L), "20 m" to listOf(14_084_000L), "17 m" to listOf(18_105_000L),
                "15 m" to listOf(21_084_000L), "12 m" to listOf(24_924_000L), "10 m" to listOf(28_084_000L)),
            OLIVIA to listOf("160 m" to listOf(1_837_500L, 1_825_500L), "80 m" to listOf(3_581_500L), "40 m" to listOf(7_071_000L, 7_038_500L), "30 m" to listOf(10_141_500L), "20 m" to listOf(14_071_000L), "20 m wide" to listOf(14_107_000L),
                "17 m" to listOf(18_097_500L), "15 m" to listOf(21_071_000L), "12 m" to listOf(24_921_000L), "10 m" to listOf(28_121_000L)),
            // Hell: the Feld Hell Club's places, with the signal at 1000 Hz; clear of FT8 (17 m), WSPR (30 m) and PSK31 (20 m)
            HELL to listOf("160 m" to listOf(1_842_500L), "80 m" to listOf(3_579_000L), "40 m" to listOf(7_034_000L, 7_079_000L, 7_034_000L), "30 m" to listOf(10_143_000L, 10_137_000L), "20 m" to listOf(14_062_000L), "17 m" to listOf(18_097_000L),
                "15 m" to listOf(21_062_000L), "12 m" to listOf(24_923_000L), "10 m" to listOf(28_062_000L), "6 m" to listOf(50_285_000L)),
        )
    }
}

private val CHAT = listOf(TextMacro("CQ", "CQ CQ CQ de <MYCALL> <MYCALL> <MYCALL> pse k"), TextMacro("Answer", "<CALL> <CALL> de <MYCALL> <MYCALL> <MYCALL> kn"),
    TextMacro("Report", "<CALL> de <MYCALL> - tnx for the call, ur rst <RST> <RST> - <CALL> de <MYCALL> kn"), TextMacro("TNX", "<CALL> de <MYCALL> - tnx for rst <RSTR> - btu <CALL> de <MYCALL> kn"),
    TextMacro("73", "<CALL> de <MYCALL> - tnx fer qso, 73 es gl - <CALL> de <MYCALL> sk"), TextMacro("Info", "<CALL> de <MYCALL> - name <MYNAME>, qth <MYQTH>, loc <MYLOC> - <CALL> de <MYCALL> kn"))
