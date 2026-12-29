// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import kotlin.math.abs
import kotlin.system.exitProcess

/** The KISS port's frames and what APRS packets say: ./gradlew aprsTest */
fun main() {
    var bad = 0
    var n = 0
    fun ck(what: String, ok: Boolean, info: Any? = "") { n++; if (!ok) bad++; println("${if (ok) "PASS" else "FAIL"} $what${if (ok) "" else "   [$info]"}") }
    fun b(vararg x: Int) = ByteArray(x.size) { x[it].toByte() }

    // KISS
    val odd = b(1, 0xC0, 2, 0xDB, 0xDC, 0xDD, 0, 10)
    ck("a frame", Kiss.frame(b(1, 0xC0, 0xDB)).contentEquals(b(0xC0, 0, 1, 0xDB, 0xDC, 0xDB, 0xDD, 0xC0)))
    ck("...comes back as it was", Kiss.Reader().feed(Kiss.frame(odd)).let { it.size == 1 && it[0].contentEquals(odd) })
    val r = Kiss.Reader()
    ck("...in single bytes too", Kiss.frame(odd).flatMap { r.feed(byteArrayOf(it)) }.let { it.size == 1 && it[0].contentEquals(odd) })
    ck("two at once, and one with a single C0 between", Kiss.Reader().feed(Kiss.frame(b(1, 2)) + Kiss.frame(b(3, 4))).size == 2 && Kiss.Reader().feed(b(0xC0, 0, 1, 2, 0xC0, 0, 3, 4, 0xC0)).size == 2)
    ck("empty ones, and a TNC's settings, aren't packets", Kiss.Reader().feed(Kiss.ALIVE + Kiss.ALIVE + b(0xC0, 1, 30, 0xC0) + b(0xC0, 6, 0xEA, 1, 2, 3, 4, 0xC0)).isEmpty())
    ck("the rest of what isn't one", Kiss.Reader().let { it.feed(ByteArray(5000)).isEmpty() && it.feed(b(0xC0) + Kiss.frame(b(7, 8))).let { l -> l.size == 1 && l[0].contentEquals(b(7, 8)) } })
    ck("hex", Kiss.hex(odd) == "01c002dbdcdd000a" && Kiss.unhex("01c002dbdcdd000a").contentEquals(odd) && Kiss.unhex("0") == null && Kiss.unhex("zz") == null)

    // frames
    fun addr(c: String, last: Boolean = false, had: Boolean = false): ByteArray { val (a, s) = c.split('-').let { it[0] to (it.getOrNull(1)?.toInt() ?: 0) }; return ByteArray(7) { i -> if (i < 6) (a.padEnd(6)[i].code shl 1).toByte() else (0x60 or (s shl 1) or (if (last) 1 else 0) or if (had) 128 else 0).toByte() } }
    fun ax(info: String, from: String = "VE7XYZ-7") = addr("APDR20") + addr(from) + addr("K1ABC-1", had = true) + addr("WIDE2-1", last = true) + b(3, 0xF0) + info.toByteArray()
    val a = Ax.of(ax(">Grüße 📡"))
    ck("a frame's calls and its text", a != null && a.from == "VE7XYZ-7" && a.to == "APDR20" && a.via == listOf("K1ABC-1*", "WIDE2-1") && a.info == ">Grüße 📡", a?.via)
    ck("cut short, or something else", Ax.of(ax("x").copyOf(20)) == null && Ax.of(ByteArray(40)) == null && Ax.of(ByteArray(0)) == null && Ax.of(ax("x").also { it[28] = 0x2F }) == null)
    ck("the person behind a call", Ax.base("ve7xyz-7 ") == "VE7XYZ" && Ax.base("VE7XYZ/P") == "VE7XYZ" && Ax.base("") == "")

    // what they say
    fun s(t: String) = AprsText.says(Ax("VE7XYZ", "APDR20", emptyList(), t))
    fun near(x: AprsSays, la: Double, lo: Double) = x.lat != null && x.lon != null && abs(x.lat - la) < .001 && abs(x.lon - lo) < .001
    s("!4916.45N/12307.12W\$Testing").let { ck("a position", it.kind == AprsKind.POSITION && it.text == "Testing" && near(it, 49.27417, -123.11867), listOf(it.kind, it.text, it.lat, it.lon)) }
    s("@092345z4237.14S\\07105.90E>To work").let { ck("...with a time, south and east", it.kind == AprsKind.POSITION && it.text == "To work" && near(it, -42.619, 71.09833), listOf(it.lat, it.lon)) }
    s("=49  .  N/123  .  W-").let { ck("...hidden on purpose", it.kind == AprsKind.POSITION && near(it, 49.0, -123.0), listOf(it.kind, it.lat)) }
    s("=/5L!!<*e7>7P[Hi").let { ck("...squeezed", it.kind == AprsKind.POSITION && it.text == "Hi" && near(it, 49.5, -72.75), listOf(it.kind, it.text, it.lat, it.lon)) }
    ck("...without the speed and height a program adds", s("=4916.45N/12307.12W$000/000/A=000000 https://aprsdroid.org/").text == "https://aprsdroid.org/" && s("!4916.45N/12307.12W>088/036/A=001234").text == "" && s("!4916.45N/12307.12W-12/24 V").text == "12/24 V", s("=4916.45N/12307.12W$000/000/A=000000 x").text)
    s("!4903.50N/07201.75W_220/004g005t077").let { ck("a weather station", it.kind == AprsKind.WEATHER) }
    s(":K1ABC-9  :Hello there{12").let { ck("a message, without its number", it.kind == AprsKind.MESSAGE && it.to == "K1ABC-9" && it.text == "Hello there", it.text) }
    s(":K1ABC-9  :Hi{A1}B2").let { ck("...with a reply's number", it.text == "Hi", it.text) }
    s(":K1ABC    :Say {not a number at all}").let { ck("...with a brace of its own", it.text == "Say {not a number at all}", it.text) }
    ck("got it, or refused", s(":K1ABC    :ack12").let { it.kind == AprsKind.ACK && it.text == "Got it" } && s(":K1ABC    :rej12").text == "Refused" && s(":K1ABC    :acknowledged, thanks").kind == AprsKind.MESSAGE)
    s(":BLN1     :Net at 19:00").let { ck("a bulletin", it.kind == AprsKind.BULLETIN && it.text == "Net at 19:00") }
    s(";LEADER   *092345z4903.50N/07201.75W>Head of the group").let { ck("an object", it.kind == AprsKind.OBJECT && it.text == "LEADER: Head of the group" && near(it, 49.05833, -72.02917), it.text) }
    ck("...that's gone", s(";LEADER   _092345z4903.50N/07201.75W>").text == "LEADER (gone)", s(";LEADER   _092345z4903.50N/07201.75W>").text)
    s(")AID #2!4903.50N/07201.75WA").let { ck("an item", it.kind == AprsKind.OBJECT && it.text == "AID #2", it.text) }
    ck("a status, with and without a time", s(">On the air").text == "On the air" && s(">092345zNet Control").text == "Net Control")
    s("}W1AW>APRS,TCPIP*:!4916.45N/12307.12W-Relayed").let { ck("passed on for another", it.kind == AprsKind.POSITION && it.text == "W1AW: Relayed" && it.lat != null && it.by == "W1AW", it.text) }
    s("}W1AW>APRS,TCPIP*:;LEADER   *092345z4903.50N/07201.75W>").let { ck("...an object passed on has its own name", it.name == "LEADER" && it.by == "W1AW", listOf(it.name, it.by)) }
    s("}note:!4916.45N/12307.12W-").let { ck("...not everything with a brace is passed on", it.by == "" && it.kind == AprsKind.OTHER, it.by) }
    ck("Mic-E is a position", s("`(_fn\"Oj/").kind == AprsKind.POSITION)
    for (t in listOf("", "!", ":", ":x", ";", ")", "@", "/", "}", "}:", "}a:}b:c", "!9999.99N/99999.99W-", "\u0000\u0007x", "T#005,199", "=/zzzzzzzz>   ")) ck("no harm from ${t.filter { it >= ' ' }}", s(t).let { it.text.none { c -> c < ' ' } })
    ck("a grid square", AprsText.grid("CN89")?.let { abs(it.first - 49.5) < .001 && abs(it.second + 123) < .001 } == true && AprsText.grid("jo62qm")?.let { abs(it.first - 52.5208) < .001 && abs(it.second - 13.375) < .001 } == true, AprsText.grid("jo62qm"))
    ck("...or not one", listOf("", "CN", "CN8", "ZZ99", "CN89ZZ").all { AprsText.grid(it) == null })
    AprsText.way(49.5 to -123.0, 42.6190 to -71.0983).let { ck("how far, and which way", it.first in 3985..4005 && it.second in 75..85, it) }
    ck("as programs write it", AprsText.plain(Ax("K1ABC-9", "APDR20", listOf("W1AW*", "WIDE2-1"), "!x\u0001y")) == "K1ABC-9>APDR20,W1AW*,WIDE2-1:!x·y")
    println("APRS TEXT: ${n - bad}/$n")
    if (bad > 0) exitProcess(1)
}
