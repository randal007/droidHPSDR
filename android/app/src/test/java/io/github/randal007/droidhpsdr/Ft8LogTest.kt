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
    // QRZ.com
    val day = java.time.LocalDate.of(2026, 12, 24)
    val up = Adif.withQrz(q, 'Y', day)
    ck("QRZ's mark, and back from the file", Adif.qrz(q) == ' ' && Adif.qrz(up) == 'Y' && Adif.read(Adif.line(up)) == listOf(up) && "<QRZCOM_QSO_UPLOAD_DATE:8>20261224 " in Adif.line(up), up.extra)
    ck("...it doesn't go there", Adif.forQrz(up) == Adif.line(q).trim() && Adif.forQrz(q.copy(extra = "<APP_X_Y:1>1 <CONTEST_ID:2>AB ")).let { "APP_" !in it && "<CONTEST_ID:2>AB " in it })
    ck("...corrected: again; looked at only: not", Adif.qrz(Adif.edited(up, up.copy(name = "Bob"))) == 'M' && Adif.edited(up, q) == up && Adif.qrz(Adif.edited(q, q.copy(name = "Bob"))) == ' ')
    ck("...maybe there, then corrected: replaces", Adif.withQrz(q, 'N').let { m -> QrzText.waits(m) && Adif.qrz(Adif.edited(m, q.copy(name = "Bob"))) == 'M' && Adif.edited(m, q) == m })
    ck("...what waits", listOf(q, up, Adif.withQrz(q, 'M'), q.copy(hz = 27_265_000, band = 11), q.copy(band = 0, hz = 0), Adif.read(uhf)[0]).map(QrzText::waits) == listOf(true, false, true, false, false, true))
    ck("a key", listOf(" abcd-1234-ab12-cd34 ", "ABCD1234AB12CD34", "ABCD-1234", "").map(QrzText::key) == listOf("ABCD-1234-AB12-CD34", "ABCD-1234-AB12-CD34", null, null))
    ck("what QRZ says", listOf("RESULT=OK&LOGID=130877825&COUNT=1", "LOGID=1&COUNT=1&RESULT=REPLACE\n", "STATUS=FAIL&RESULT=FAIL&REASON=Unable to add QSO to database: duplicate&EXTENDED=", "RESULT=AUTH", "RESULT=FAIL&REASON=invalid api key ABCD", "RESULT=FAIL&REASON=wrong+station_callsign", "<html>").map { QrzText.got(it)?.first } ==
        listOf(QrzText.Got.DONE, QrzText.Got.DONE, QrzText.Got.THERE, QrzText.Got.KEY, QrzText.Got.KEY, QrzText.Got.REFUSED, null))
    val asked = ArrayList<String>()
    fun run(l: List<Qso>, vararg a: String, now: (Qso) -> Qso? = { it }): Pair<String, List<QrzText.Got>> { asked.clear(); val g = ArrayList<QrzText.Got>(); val i = a.iterator(); return QrzUpload({ asked.add(it); 200 to (if (i.hasNext()) i.next() else a.last()) }, 0).run("K", l, now) { _, x, _ -> g.add(x) } to g }
    ck("one after the other", run(listOf(q, Adif.withQrz(b, 'M')), "RESULT=OK", "RESULT=REPLACE") == ("" to listOf(QrzText.Got.DONE, QrzText.Got.DONE)) && "REPLACE" !in asked[0] && "OPTION=REPLACE" in asked[1] && "ADIF=%3CCALL%3A5%3EK1ABC+" in asked[0], asked)
    ck("a key it doesn't take: ends there", run(listOf(q, b), "RESULT=AUTH").let { it.first.startsWith("QRZ: ") && it.second.isEmpty() && asked.size == 1 })
    ck("all refused for the same reason: not all of them are tried", run(List(20) { q }, "RESULT=FAIL&REASON=wrong callsign").let { it.first.isNotEmpty() && it.second.size == 5 })
    ck("...some were taken: it goes on past a few", run(List(20) { q }, "RESULT=OK", *Array(8) { "RESULT=FAIL&REASON=no" }, "RESULT=OK").let { it.first.isEmpty() && it.second.size == 20 })
    ck("...deleted meanwhile: not sent; corrected meanwhile: as it is now", run(listOf(q, b), "RESULT=OK", now = { if (it == q) null else it.copy(name = "Bob") }).second == listOf(QrzText.Got.GONE, QrzText.Got.DONE) && asked.size == 1 && "Bob" in asked[0])
    ck("whatever the network throws: no crash", QrzUpload({ throw SecurityException("x") }, 0).run("K", listOf(q)) { _, _, _ -> }.isNotEmpty())
    ck("an answer that isn't QRZ's: nothing is marked", run(listOf(q, b), "<html>").let { it.first.isNotEmpty() && it.second == listOf(QrzText.Got.UNSURE) })
    // the box a contact is written in: heard of before?
    val t0 = Adif.typed("2026-03-12 18:05")!!; val t1 = Adif.typed("2026-12-24 02:48")!!
    val old = Qso("K1ABC", "", "59", "59", t0, t0, 14_250_000, 20, "SSB", name = "John"); val newer = old.copy(call = "K1ABC/P", began = t1, hz = 7_171_000, band = 40, name = "")
    ck("worked before", Adif.before(listOf(old), "K1ABC", t1) == "worked before: 20 m SSB, 12 Mar 2026 · John", Adif.before(listOf(old), "K1ABC", t1))
    ck("...the last time, portable too, today, the name from any", Adif.before(listOf(old, newer), "K1ABC", t1 + 60) == "worked 2 times, last: 40 m SSB, today 02:48 UTC · John", Adif.before(listOf(old, newer), "K1ABC", t1 + 60))
    ck("...never, or not a call yet", listOf("K1AB", "K1", "", "/", "K1ABCD").all { Adif.before(listOf(old, newer), it, t1).isEmpty() })
    fun had(log: String, typed: String) = Adif.before(listOf(old.copy(call = log)), typed, t1).isNotEmpty()
    ck("...a prefix isn't the call", !had("KH6/K2B", "KH6/W1A") && had("W1A", "KH6/W1A") && had("VP2E/K1AB", "K1AB") && !had("VP2E/K1AB", "VP2E/K2CD") && had("k1abc", "K1ABC") && had("K1ABC/VE7", "K1ABC/MM"))
    ck("...nor when it comes after", had("VE7XYZ/9A", "VE7XYZ") && !had("VE7XYZ/9A", "DL1ABC/9A") && had("K1ABC/VP2E", "K1ABC") && had("K1X/VP2E", "K1X") && !had("K1X/VP2E", "W1B/VP2E") && !had("K1ABC/4X", "4X/W1AW"))
    ck("...not on a band", Adif.before(listOf(old.copy(band = 0, hz = 0, name = "")), "W7/K1ABC", t1) == "worked before: SSB, 12 Mar 2026")
    println("FT8 log: ${n - bad}/$n")
    if (bad > 0) kotlin.system.exitProcess(1)
}
