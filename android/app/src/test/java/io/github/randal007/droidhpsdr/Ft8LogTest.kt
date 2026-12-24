// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

/** The log's ADIF and the free spot (Ft8LogText.kt), on the PC: ./gradlew ft8LogTest. */
fun main() {
    var bad = 0
    var n = 0
    fun ck(name: String, ok: Boolean, info: Any? = "") { n++; if (!ok) bad++; println("${if (ok) "PASS" else "FAIL"} $name   [$info]") }
    val q = Adif.fromCore("K1ABC|FN42|-07|+12|1797902116|1797902158|14075500", "VE7XYZ", "CN89")
    ck("a QSO from the core", q == Qso("K1ABC", "FN42", "-07", "+12", 1797902116, 1797902158, 14_075_500, 20, "FT8", "VE7XYZ", "CN89"), q)
    val f4 = Adif.fromCore("K1ABC|FN42|-07|+12|1797902116|1797902158|14081500|FT4", "VE7XYZ", "CN89")!!
    ck("one in FT4, and back from the file", f4.mode == "FT4" && "<MODE:4>MFSK <SUBMODE:3>FT4 " in Adif.line(f4) && Adif.read(Adif.line(f4)) == listOf(f4), Adif.line(f4))
    val l = Adif.line(q!!)
    ck("as ADIF", l.startsWith("<CALL:5>K1ABC <GRIDSQUARE:4>FN42 <MODE:3>FT8 <RST_SENT:3>-07 <RST_RCVD:3>+12 <QSO_DATE:8>20261222 <TIME_ON:6>011516 ") && "<BAND:3>20m <FREQ:9>14.075500 " in l && l.endsWith("<EOR>\n"), l)
    val b = q.copy(call = "PJ4/K1ABC", grid = "", rcvd = "", hz = 7_075_000, band = 40)
    ck("written and read again", Adif.read(Adif.head() + l + Adif.line(b)) == listOf(q, b))
    ck("another program's: lower case, no seconds, a field with < in it, one without a call", Adif.read("x<eoh><call:5>W9XYZ<comment:5>a<b>c<qso_date:8>20260102<time_on:4>0304<band:3>40M<mode:3>FT8<eor><band:3>40m<eor>")
        .let { it.size == 1 && it[0].call == "W9XYZ" && it[0].band == 40 && it[0].began == 1767323040L && it[0].ended == it[0].began }, Adif.read("<call:5>W9XYZ<qso_date:8>20260102<time_on:4>0304<eor>"))
    val de = "<NAME:%d>J\u00fcrgen M\u00fcller<COMMENT:%d>\u20ac 5 <CALL:5>K1ABC <QSO_DATE:8>20260102 <TIME_ON:4>0304 <EOR>"
    val (letters, bytes) = listOf(de.format(13, 3), de.format(15, 5)).map { Adif.read(it) }
    ck("accents, counted in letters or in bytes: the same contact", letters.size == 1 && letters == bytes && letters[0].name == "J\u00fcrgen M\u00fcller" && letters[0].comment == "\u20ac 5", bytes)
    val ru = "<CALL:5>W9XYZ <QSO_DATE:8>20260102 <TIME_ON:4>0304 <NAME:12>\u0421\u0435\u0440\u0433\u0435\u0439 <EOR>\n<CALL:5>K1ABC <QSO_DATE:8>20260102 <TIME_ON:4>0305 <NAME:12>\u0421\u0435\u0440\u0433\u0435\u0439 <EOR>"
    ck("...bytes that would end behind the record: both contacts", Adif.read(ru).let { it.size == 2 && it.all { q -> q.name == "\u0421\u0435\u0440\u0433\u0435\u0439" } }, Adif.read(ru).map { it.name })
    ck("...go out without the dots", "<NAME:13>Jurgen Muller " in Adif.line(letters[0]))
    val uhf = "<CALL:5>K1ABC <QSO_DATE:8>20260102 <TIME_ON:4>0304 <BAND:4>70cm <EOR>"
    ck("a band in centimetres stays", "<BAND:4>70cm " in Adif.line(Adif.read(uhf)[0]) && Adif.line(Adif.read(uhf)[0].copy(hz = 7_075_000, band = 40)).let { "70cm" !in it && "<BAND:3>40m " in it }, Adif.line(Adif.read(uhf)[0]))
    ck("cut short, empty, nonsense: nothing, no crash", Adif.read("").isEmpty() && Adif.read("<CALL:50>K1").isEmpty() && Adif.read("<<<>>><EOR>").isEmpty() && Adif.fromCore("|||", "", "") == null)
    ck("bands", listOf(1_840_000L to 160, 14_074_000L to 20, 50_313_000L to 6, 13_000_000L to 0).all { Adif.band(it.first) == it.second })
    ck("a free spot: nobody there: stay", ft8Clear(emptyList(), 1500) == 1500)
    ck("...someone there: beside them", ft8Clear(listOf(1500), 1500).let { it in 1575..1600 || it in 1400..1425 }, ft8Clear(listOf(1500), 1500))
    ck("...FT2 needs more room", ft8Clear(listOf(1000, 1300), 1150, 167).let { it <= 833 || it >= 1467 }, ft8Clear(listOf(1000, 1300), 1150, 167))
    ck("...one low in the band, wide enough to reach it", ft8Clear(listOf(210), 300, 167) >= 377, ft8Clear(listOf(210), 300, 167))
    val full = (250..2700 step 50).toList()
    ck("...full: stay; one gap left: there", ft8Clear(full, 1500) == 1500 && ft8Clear(full - listOf(900, 950, 1000), 1500) in 900..1000, ft8Clear(full - listOf(900, 950, 1000), 1500))
    println("FT8 log: ${n - bad}/$n")
    if (bad > 0) kotlin.system.exitProcess(1)
}
