// droidHPSDR - GPL v3 or later. DSC's parts without Android: ./gradlew dscTest
package io.github.randal007.droidhpsdr

import java.io.File
import kotlin.math.abs
import kotlin.system.exitProcess

private var fails = 0
private var tests = 0
private fun ck(what: String, ok: Boolean, info: Any? = "") { tests++; if (!ok) fails++; println("${if (ok) "PASS" else "FAIL"}  $what  $info") }

internal object DscTextTest {
    private var clock = 1_800_000_000_000L
    /** A call from its characters: the check is added. */
    private fun call(vararg s: Int, ms: Long = clock, hz: Long = 8_414_500, ok: Boolean = true) = DscText.read(DscText.heard("$ms\t$hz\t3\t-2\t${if (ok) 1 else 0}\t100\t${(s.toList() + s.reduce { a, b -> if (b < 0) a else a xor b }).joinToString(",") { if (it < 0) "-" else "$it" }}".split('\t'))!!)
    private val names = mapOf("002241022" to "COAST A", "211000010" to "SHIP B")

    @JvmStatic fun main(a: Array<String>) {
        fun ex(c: DscCall) = DscText.explain(c, names::get)
        // a test call from the German ship 211000010 to the Spanish coast station 002241022, and its answer
        val test = call(120, 0, 22, 41, 2, 20, 108, 21, 10, 0, 1, 0, 118, 126, 126, 126, 126, 126, 126, 126, 117)
        ck("who called whom", test.from == DscId("211000010", DscId.Kind.SHIP, "Germany", "de") && test.to == DscId("002241022", DscId.Kind.COAST, "Spain", "es") && test.test && !test.selfTest, test.from)
        ck("what a test call means", ex(test) == "Ship SHIP B (Germany) sends a test call to coast station COAST A (Spain). Nothing follows but an automatic answer.", ex(test))
        val ans = call(120, 21, 10, 0, 1, 0, 108, 0, 22, 41, 2, 20, 118, 126, 126, 126, 126, 126, 126, 126, 122, ms = clock + 60_000)
        val items = DscText.group(listOf(test, ans))
        ck("an answer finds its call, and the call its answer", items.size == 2 && DscText.links(items).let { l -> l.asked.size == 1 && l.asked[items[0]] === items[1] && l.answer[items[1]] === items[0] && l.answer.size == 1 })
        ck("too late is no answer", DscText.links(DscText.group(listOf(test, call(120, 21, 10, 0, 1, 0, 108, 0, 22, 41, 2, 20, 118, 126, 126, 126, 126, 126, 126, 126, 122, ms = clock + 2_000_000)))).asked.isEmpty())

        val alert = call(112, 21, 10, 0, 1, 0, 101, 3, 64, 20, 12, 30, 14, 5, 109, 127)      // quadrant 0: 36 42 N, 012 30 E
        ck("a distress alert", alert.cat == DscCall.Cat.DISTRESS && alert.alert && DscText.pos(alert.pos!!) == "36°42′N 012°30′E" && alert.posTime == "14:05" && DscText.nature(alert.nature) == "flooding", ex(alert))
        ck("its voice channel", DscText.follow(alert) == listOf(8_291_000L) && ex(alert).contains("8291 kHz"))
        val west = call(112, 21, 10, 0, 1, 0, 107, 34, 85, 90, 64, 35, 88, 88, 109, 127)       // quadrant 3: south, west
        ck("south and west, no time", DscText.pos(west.pos!!) == "48°59′S 064°35′W" && west.posTime == "" && ex(west).contains("is in distress at 48"), ex(west))
        ck("no position", call(112, 21, 10, 0, 1, 0, 107, 99, 99, 99, 99, 99, 88, 88, 109, 127).let { it.pos == null && ex(it).startsWith("Distress alert: ship SHIP B (Germany) is in distress.") })
        val ack = call(116, 112, 0, 22, 41, 2, 20, 110, 21, 10, 0, 1, 0, 101, 3, 64, 20, 12, 30, 14, 5, 109, 127, ms = clock + 90_000)
        ck("a distress acknowledgement", ack.tc1 == 110 && ack.ship?.mmsi == "211000010" && DscText.links(DscText.group(listOf(alert, ack))).asked.values.singleOrNull()?.call === alert, ex(ack))
        ck("a false alert taken back", call(116, 112, 21, 10, 0, 1, 0, 110, 21, 10, 0, 1, 0, 107, 99, 99, 99, 99, 99, 88, 88, 109, 127).let { it.cancel && DscText.what(it) == "Distress alert cancelled" })
        ck("a relay for a ship nobody knows", call(120, 0, 22, 41, 2, 20, 112, 21, 10, 0, 1, 0, 112, 126, 126, 126, 126, 126, 107, 3, 64, 20, 12, 30, 88, 88, 109, 117).let { it.ship == null && it.tc1 == 112 && it.pos != null && ex(it).contains("a ship that isn't identified") })

        // to go on by voice: the called station listens on 8195.0 and sends on 8719.0
        val voice = call(120, 0, 22, 41, 2, 20, 100, 21, 10, 0, 1, 0, 109, 126, 8, 19, 50, 8, 71, 90, 117)
        ck("whose frequencies they are", voice.rx?.hz == 8_195_000L && voice.tx?.hz == 8_719_000L && ex(voice).endsWith("to go on by voice (SSB): the called station listens on 8195 kHz and sends on 8719 kHz.") && DscText.where(voice) == "8195 / 8719 kHz", ex(voice))
        ck("one frequency", call(116, 108, 0, 22, 41, 2, 20, 109, 126, 2, 18, 20, 126, 126, 126, 127).let { it.tx == null && DscText.follow(it) == listOf(2_182_000L) && ex(it).endsWith("with a safety message. It follows by voice (SSB) on 2182 kHz.") })
        ck("none named: the channel's voice frequency", call(116, 110, 0, 22, 41, 2, 20, 109, 126, 126, 126, 126, 126, 126, 126, 127, hz = 2_187_500).let { DscText.follow(it) == listOf(2_182_000L) && ex(it).endsWith("on 2182 kHz.") })
        ck("a working channel", call(120, 0, 22, 41, 2, 20, 100, 21, 10, 0, 1, 0, 109, 126, 30, 8, 5, 30, 8, 5, 117).let { DscText.where(it) == "channel 805 (coast 8731, ships 8207 kHz)" }, "")
        ck("10 Hz steps", call(120, 0, 22, 41, 2, 20, 100, 21, 10, 0, 1, 0, 109, 126, 40, 82, 91, 25, 126, 126, 126, 117).let { it.rx?.hz == 8_291_250L && it.tx == null }, "")
        ck("a telephone number", call(123, 0, 22, 41, 2, 20, 100, 21, 10, 0, 1, 0, 109, 126, 8, 19, 50, 8, 71, 90, 105, 1, 23, 45, 117).phone == "12345")
        ck("...beside a position", call(123, 0, 22, 41, 2, 20, 100, 21, 10, 0, 1, 0, 109, 126, 55, 14, 25, 0, 65, 33, 106, 12, 34, 56, 117).let { it.phone == "123456" && it.posTime.isEmpty() && abs(it.pos!!.lat - 42.83) < 0.01 })
        ck("a position asked for and told", call(120, 21, 10, 0, 1, 0, 108, 0, 22, 41, 2, 20, 121, 126, 126, 126, 126, 126, 126, 126, 117).let { DscText.what(it) == "Asks for the position" } &&
            call(120, 0, 22, 41, 2, 20, 108, 21, 10, 0, 1, 0, 121, 126, 55, 3, 64, 20, 12, 30, 14, 5, 122).let { it.posTime == "14:05" && ex(it).contains("its position: 36°42′N 012°30′E, as of 14:05 UTC.") } &&
            call(120, 0, 22, 41, 2, 20, 108, 21, 10, 0, 1, 0, 121, 126, 3, 64, 20, 12, 30, 126, 14, 5, 122).let { it.posTime == "14:05" && it.pos != null })
        ck("an area", call(102, 3, 60, 5, 10, 8, 108, 0, 22, 41, 2, 20, 109, 126, 2, 18, 20, 126, 126, 126, 127).toText == "the area 10° south and 8° east of 36°N 5°E".replace(" 5°E", " 005°E"), call(102, 3, 60, 5, 10, 8, 108, 0, 22, 41, 2, 20, 109, 126, 2, 18, 20, 126, 126, 126, 127).toText)
        ck("its own number", call(120, 21, 10, 0, 1, 0, 108, 21, 10, 0, 1, 0, 118, 126, 126, 126, 126, 126, 126, 126, 117).selfTest)
        ck("the automatic connection system", call(120, 0, 22, 41, 2, 20, 106, 21, 10, 0, 1, 0, 109, 123, 8, 19, 50, 8, 71, 90, 117).let { it.cat == DscCall.Cat.AUTO && ex(it).contains("3 more tries") }, "")
        val part = call(120, 0, 22, 41, 2, 20, 108, 21, -1, 0, 1, 0, 118, 126, 126, 126, 126, 126, 126, 126, 117, ok = false)
        ck("what couldn't be read", part.from?.mmsi == "21??00010" && part.from?.known == false && part.from?.country == "" && ex(part).contains("whose number wasn't all read") && ex(part).endsWith("isn't sure."), ex(part))
        for (n in 10..40) for (f in listOf(102, 112, 114, 116, 120, 123, -1)) for (k in 0..40) {          // whatever comes: no crash
            val r = kotlin.random.Random(n * 1000 + f * 41 + k)
            val c = DscText.read(DscHeard(clock, 8_414_500, 0, 0, false, 50, IntArray(n) { if (it == 0) f else if (k % 2 == 0) r.nextInt(-1, 128) else listOf(-1, 126, 100, 110, 112, 55, 3, 99, 109, 121, 105, 117)[r.nextInt(12)] }))
            DscText.explain(c, names::get); DscText.fields(c); DscText.what(c); DscText.csv(c, names::get); DscText.card(c, names::get); DscText.follow(c)
        }
        ck("rubbish isn't a call", DscText.heard("1\t2\t3".split('\t')) == null && DscText.heard("1\t2\t3\t4\t1\t100\t120,x,5".split('\t')) == null && DscText.heard("1\t2\t3\t4\t1\t100\t120,500,5,1,2,3,4,5,6,7,8".split('\t')) == null)
        ck("the log's line comes back", DscText.line(DscText.heard(DscText.line(part.heard).split('\t'))!!) == DscText.line(part.heard))

        // the list
        val five = (0..4).map { call(112, 21, 10, 0, 1, 0, 101, 3, 64, 20, 12, 30, 14, 5, 109, 127, ms = clock + it * 6500) }
        val g = DscText.group(five + call(112, 21, 10, 0, 1, 0, 101, 3, 64, 20, 12, 30, 14, 5, 109, 127, ms = clock + 1_000_000) + part)
        ck("five times running is one line", g.size == 3 && g.any { it.times.size == 5 } && g.zipWithNext().all { it.first.last.ms >= it.second.last.ms })
        val f = DscText.Filter()
        ck("the filter", DscText.shows(test, f, names::get) && !DscText.shows(test, f.copy(tests = false), names::get) && !DscText.shows(part, f.copy(sure = true), names::get) && !DscText.shows(voice, f.copy(urgent = true), names::get) && DscText.shows(alert, f.copy(urgent = true, sure = true, tests = false), names::get))
        ck("the search", DscText.shows(test, f.copy(find = "coast a"), names::get) && DscText.shows(test, f.copy(find = "ship b  spain"), names::get) && DscText.shows(test, f.copy(find = "21100"), names::get) && !DscText.shows(alert, f.copy(find = "norway"), names::get))
        ck("distress is kept", DscText.keep(listOf(alert) + List(50) { test }, 20).let { it.size == 21 && it[0] === alert })
        ck("a line for a spreadsheet", DscText.csv(voice, names::get).trim().split(',').size == DscText.CSV.trim().split(',').size && DscText.csv(voice) { "=1+1, \"x\"" }.contains("\"'=1+1, \"\"x\"\"\""), DscText.csv(voice, names::get))
        ck("your own names", DscText.names("# mine\n211000010;MY SHIP;x\n12;no\n002241022, Coast\r\n\n").let { it == mapOf("211000010" to "MY SHIP", "002241022" to "Coast") })
        ck("the flag", DscText.flag("ca") == "🇨🇦" && DscText.flag("") == "")
        ck("countries", listOf("316001234" to "Canada", "003669999" to "USA", "111232500" to "United Kingdom", "033800001" to "USA", "970000000" to "").all { (m, c) -> DscText.id(m).country.let { it == c || (c == "USA" && it.startsWith("U")) } }, listOf("316001234", "003669999", "111232500", "033800001").map { DscText.id(it) })

        // the channels
        val ch = DscText.CHANNELS
        ck("the channels", ch.map { it.hz }.distinct().size == ch.size && ch.all { it.hz % 500 == 0L } && ch.count { it.group == DscGroup.DISTRESS } == 6 && DscText.khz(8_414_500) == "8414.5" && DscText.khz(6_312_000) == "6312" && DscText.khz(8_291_250) == "8291.25", ch.size)

        // the scan
        val l = listOf(1L, 2L, 3L)
        val s = DscScan()
        ck("off, it goes nowhere", s.step(0, false, l, 3000) == 0L)
        s.start(0, 1)
        ck("the next one after a while", s.step(2900, false, l, 3000) == 0L && s.step(3000, false, l, 3000) == 2L && s.step(3300, false, l, 3000) == 0L)
        ck("it stays with a call", (4000L..12_000L step 300).all { s.step(it, true, l, 3000) == 0L } && s.step(13_000, false, l, 3000) == 0L && s.step(14_600, false, l, 3000) == 3L)
        ck("not for ever", (15_000L..200_000L step 300).firstOrNull { s.step(it, true, l, 3000) != 0L }?.let { it in 104_000L..107_000L } == true)
        s.start(0, 9)
        ck("from a channel that isn't in it", s.step(3000, false, l, 3000) == 1L)
        s.start(0, 1)
        ck("one channel only", s.step(9000, false, listOf(1L), 3000) == 0L)

        // the sound of a distress call
        fun sos(ship: Int, ms: Long, ok: Boolean = true) = call(112, 21, 10, 0, ship, 10, 105, 14, 81, 51, 23, 40, 12, 34, 109, 127, ms = ms, ok = ok)
        fun about(tc: Int, ship: Int, ms: Long, from: Int = 41) = call(116, 112, 0, 22, from, 2, 20, tc, 21, 10, 0, ship, 10, 105, 14, 81, 51, 23, 40, 12, 34, 109, 127, ms = ms)
        val m = 60_000L
        DscAlert().let { d ->
            ck("a distress alert sounds once, not its repeats", d.sounds(sos(1, clock), clock + 7000, false) && (1..4).none { d.sounds(sos(1, clock + it * 7000), clock + it * 7000 + 7000, false) } && !d.sounds(sos(1, clock + 50 * m), clock + 50 * m, false))
            ck("...nor its answer or relay", about(110, 1, clock).ship?.mmsi == sos(1, clock).ship?.mmsi && !d.sounds(about(110, 1, clock + 51 * m), clock + 51 * m, false) && !d.sounds(about(112, 1, clock + 52 * m), clock + 52 * m, false))
            ck("another ship does, a relay about one too", d.sounds(sos(2, clock + m), clock + m, false) && d.sounds(about(112, 3, clock + m), clock + m, false) && !d.sounds(sos(3, clock + 2 * m), clock + 2 * m, false))
            ck("the same ship again after more than an hour", d.sounds(sos(1, clock + 113 * m), clock + 113 * m, false))
        }
        DscAlert().let { d ->
            ck("read in part: no sound, and the whole one after it does", !d.sounds(sos(1, clock, ok = false), clock, false) && d.sounds(sos(1, clock + 7000), clock + 7000, false))
            ck("safety, urgency, tests: none", !d.sounds(test, clock, false) && !d.sounds(call(116, 110, 0, 22, 41, 2, 20, 109, 126, 126, 126, 126, 126, 126, 126, 127), clock, false))
            ck("not while transmitting; its repeat after that", !d.sounds(sos(5, clock), clock, true) && d.sounds(sos(5, clock + 7000), clock + 7000, false))
            ck("not an old one that comes late", !d.sounds(sos(6, clock), clock + 10 * m, false))
            d.sounds(sos(8, clock), clock, false); val called = call(116, 112, 21, 10, 0, 8, 10, 110, 21, 10, 0, 8, 10, 105, 14, 81, 51, 23, 40, 12, 34, 109, 127, ms = clock + m)
            ck("called off by the ship: late answers and relays silent, a new alert isn't", called.cancel && !d.sounds(called, clock + m, false) && !d.sounds(about(110, 8, clock + 2 * m), clock + 2 * m, false) &&
                !d.sounds(about(112, 8, clock + 3 * m), clock + 3 * m, false) && d.sounds(sos(8, clock + 5 * m), clock + 5 * m, false))
            d.old(sos(7, clock)); ck("not one out of the log", !d.sounds(sos(7, clock + m), clock + m, false))
        }
        DscAlert.tone(48000).let { x -> ck("the sound: under a second, soft, no clicks", x.size < 48000 && x.maxOf { abs(it.toInt()) } in 7000..8200 && x.toList().zipWithNext().maxOf { abs(it.first - it.second) } < 1000 && x[0].toInt() == 0, x.size) }

        // the files in the app
        fun asset(n: String) = listOf("src/main/assets/dsc/$n", "app/src/main/assets/dsc/$n").map(::File).first { it.exists() }
        val ships = DscShips.open(asset("ships.bin").readBytes())!!
        ck("the ship database", ships.count > 270_000 && ships.find("002241022")?.name?.isNotEmpty() == true && ships.find("000000001") == null && ships.find("999999999") == null, "${ships.count} ${ships.find("002241022")?.name} ${ships.find("003669990")?.name}")
        ck("a broken one", DscShips.open(ByteArray(8)) == null && DscShips.open("DSCSxxxxxxxxxxxxxxxxx".toByteArray()) == null)
        val co = DscText.coasts(asset("coast.txt").readText())
        ck("where coast stations are", co.size > 600 && co.values.all { abs(it.lat) <= 90 && abs(it.lon) <= 180 } && co["002241022"]!!.let { abs(it.lat - 40.4) < 0.2 }, co.size)

        println("$tests tests, $fails failed")
        if (fails > 0) exitProcess(1)
    }
}
