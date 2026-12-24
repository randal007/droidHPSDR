// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.net.Uri
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import kotlinx.coroutines.flow.MutableStateFlow
import java.io.File
import java.io.IOException
import java.util.concurrent.Executors
import kotlin.math.abs

/**
 * DSC (docs/APPS-PLAN.md): ships' and coast stations' digital selective calls on MF and HF, after OpenX6100's app. The receiver is in the native core
 * (apps/dsc, its command and lines in dsc_app.h), on the phone in Direct, on the server in Remote; this side has what a call says (DscText.kt), the
 * names, the calls kept, the scan. It only listens. Main thread.
 */
internal object Dsc {
    enum class View(val label: String) { LIST("List"), SPLIT("Split"), MAP("Map") }
    /** scan: the groups it goes through; dwell: s on each; own: channels of your own. */
    data class Opts(val big: Boolean = true, val sure: Boolean = false, val tests: Boolean = true, val urgent: Boolean = false, val scan: Set<DscGroup> = setOf(DscGroup.DISTRESS), val dwell: Int = 5, val own: List<Long> = emptyList(), val miles: Boolean = false, val sound: Boolean = true)
    val DWELLS = listOf(3 to "3 s", 5 to "5 s", 15 to "15 s", 30 to "30 s", 60 to "1 min", 300 to "5 min")

    /** What the core says: a call coming in on (Hz, 0 = none), the AF at its bottom, the channels it reads, where it hears (RIT too). */
    data class State(val busy: Long = 0, val muted: Boolean = false, val on: List<Long> = emptyList(), val dial: Long = 0)
    var state by mutableStateOf(State())
        private set
    val opts = MutableStateFlow(Opts())
    val view = MutableStateFlow(View.LIST)
    val note = MutableStateFlow("" to 0L)
    /** All the calls there are, the oldest first. */
    val calls = ArrayList<DscCall>()
    val version = mutableIntStateOf(0)
    var find by mutableStateOf("")
    /** "Clear": what's older doesn't show, but is kept. */
    var cleared by mutableStateOf(0L)
        private set
    /** A distress call that has just come in: a red line until you've tapped it. */
    var alarm by mutableStateOf<DscCall?>(null)
        private set
    private var calmed: Pair<List<Int>, Long>? = null         // the one tapped away: its repeats don't come back at once (an alert is five calls running)
    fun calm() { alarm?.let { calmed = it.heard.sym.toList() to it.ms }; alarm = null }
    /** The channel to go back to from a call's voice frequency; 0 = on the channels. */
    var back by mutableStateOf(0L)
        private set
    /** The names are there (they're read when the app opens). */
    var named by mutableStateOf(false)
        private set
    val map = WorldMapState()
    val scan = DscScan()
    var scanning by mutableStateOf(false)
        private set
    var ownNames by mutableIntStateOf(0)
        private set
    var coasts: Map<String, DscPos> = emptyMap()
        private set
    private var ships: DscShips? = null
    private var mine: Map<String, String> = emptyMap()

    private const val KEEP = 5000
    private var prefs: SharedPreferences? = null
    private var app: Context? = null
    private var folder: File? = null
    private val file get() = folder?.let { File(it, "calls.txt") }
    private val nameFile get() = folder?.let { File(it, "names.txt") }
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private val disk = Executors.newSingleThreadExecutor { Thread(it, "dsc-file").apply { isDaemon = true } }
    private var isOpen = false
    private var loaded = false
    private var movedAt = 0L                       // since when the dial isn't where the scan put it; 0 = it is

    fun init(ctx: Context) {
        val p = ctx.getSharedPreferences("dsc", Context.MODE_PRIVATE)
        prefs = p
        app = ctx.applicationContext
        folder = File(ctx.filesDir, "dsc")
        val d = Opts()
        opts.value = Opts(p.getBoolean("big", d.big), p.getBoolean("sure", d.sure), p.getBoolean("tests", d.tests), p.getBoolean("urgent", d.urgent),
            p.getString("scan", null)?.split(',')?.mapNotNull { n -> DscGroup.entries.firstOrNull { it.name == n } }?.toSet() ?: d.scan,
            p.getInt("dwell", d.dwell).takeIf { v -> DWELLS.any { it.first == v } } ?: d.dwell, p.getString("own", "")!!.split(',').mapNotNull { it.toLongOrNull() }, p.getBoolean("miles", d.miles), p.getBoolean("sound", d.sound))
        view.value = View.entries.firstOrNull { it.name == p.getString("view", null) } ?: View.LIST
        cleared = p.getLong("cleared", 0)
    }
    fun set(o: Opts) {
        val was = opts.value
        if (o == was) return
        opts.value = o
        prefs?.edit()?.putBoolean("big", o.big)?.putBoolean("sure", o.sure)?.putBoolean("tests", o.tests)?.putBoolean("urgent", o.urgent)?.putString("scan", o.scan.joinToString(",") { it.name })
            ?.putInt("dwell", o.dwell)?.putString("own", o.own.joinToString(","))?.putBoolean("miles", o.miles)?.putBoolean("sound", o.sound)?.apply()
        if (o.own != was.own && isOpen) tell()
        if (scanning && scanList().isEmpty()) stopScan()
    }
    fun setView(v: View) { view.value = v; prefs?.edit()?.putString("view", v.name)?.apply() }
    fun say(t: String) { note.value = t to System.currentTimeMillis() }

    // ---- open, closed
    fun open() {
        if (isOpen) return
        isOpen = true
        load()
        placed = false
        back = 0
        start()
        AppRadio.open(near = 1) { listOf(Radio.freq.value) }          // which channel: place()
    }
    fun close() {
        if (!isOpen) return
        isOpen = false
        here()?.let { prefs?.edit()?.putLong("last", it)?.apply() }
        stopScan()
        engine.appOn("dsc", false)
        state = State()
        back = 0
        AppRadio.close()
        disk.execute { main.post { if (!isOpen) { ships = null; named = false } } }        // 8 MB
    }
    /** On one of the channels already: it stays; else to where it was last time. Once the radio's own frequency is known. */
    private fun place() {
        if (placed || !AppRadio.live() || Tx.v.value[Tx.ON_AIR] != 0.0) return
        placed = true
        if (here() == null) go(prefs?.getLong("last", 0L)?.takeIf { it in channels() } ?: 8_414_500)
    }
    private var placed = false
    private fun start() { state = State(); engine.appOn("dsc", true); tell() }
    private fun tell() = engine.appCmd("dsc", "chan\t" + channels().joinToString(","))
    /** Remote connected or gone (any thread): the calls stay. */
    fun engineChanged() {
        if (engine !== Native) Native.appOn(null, false)
        main.post { if (isOpen) { if (back == 0L) placed = false; start() } }          // listening to a voice frequency: it stays there
    }

    // ---- the channels
    fun channels(): List<Long> = (DscText.CHANNELS.map { it.hz } + opts.value.own).distinct()
    fun group(hz: Long) = DscText.CHANNELS.firstOrNull { it.hz == hz }?.group ?: DscGroup.OWN
    /** The channel it's on: its tones nearest to 1000 Hz. */
    fun here(dial: Long = Radio.freq.value): Long? = DscText.nearest(dial, channels())?.takeIf { it - dial in 300..2700 }
    fun tune(hz: Long) {
        if (!free()) return
        stopScan(); back = 0; note.value = "" to 0L; go(hz)
    }
    private fun free(): Boolean {
        val why = when { Tx.v.value[Tx.ON_AIR] != 0.0 -> "Not while transmitting"; Radio.status.value.locked -> "The frequency is locked"; else -> return true }
        say(why)
        return false
    }
    private fun go(hz: Long) = Radio.tune(DscText.dial(hz).toDouble(), exact = true)
    /** The next channel of the same group, up or down. */
    fun step(dir: Int) {
        val at = here() ?: return tune(DscText.nearest(Radio.freq.value, channels()) ?: return)
        val l = (if (group(at) == DscGroup.OWN) opts.value.own else group(at).hz).sorted()
        tune(l[Math.floorMod(l.indexOf(at) + dir, l.size)])
    }
    /** To where the traffic goes on, by voice (USB as it is); back: the way back. */
    fun listen(hz: Long) {
        if (!free()) return
        val from = here() ?: back
        stopScan()
        Radio.tune(hz.toDouble(), exact = true)
        back = from
        say("Listening to ${DscText.khz(hz)} kHz. Calls aren't read there")
    }
    /** false: there are 40 already. */
    fun addOwn(hz: Long): Boolean {
        if (hz in channels()) return true
        if (opts.value.own.size >= 40) { say("40 channels of your own are the most: remove one first"); return false }
        set(opts.value.copy(own = (opts.value.own + hz).sorted()))
        return true
    }
    fun dropOwn(hz: Long) = set(opts.value.copy(own = opts.value.own - hz))

    // ---- the scan
    fun scanList(): List<Long> = opts.value.let { o -> DscGroup.entries.filter { it in o.scan }.flatMap { if (it == DscGroup.OWN) o.own else it.hz } }.distinct()
    fun startScan() {
        val l = scanList()
        if (l.isEmpty()) { say("Pick what to scan"); return }
        if (!Radio.running) { say("The radio isn't running"); return }
        if (!free()) return
        back = 0
        val at = here()?.takeIf { it in l } ?: l[0]
        go(at)
        scan.start(System.currentTimeMillis(), at)
        scanning = true
        movedAt = 0
    }
    fun stopScan() { scan.stop(); scanning = false }
    private fun scanOn(now: Long) {
        if (!scanning) return
        if (!AppRadio.live() || Tx.v.value[Tx.ON_AIR] != 0.0) { scan.put(now); movedAt = 0; return }
        // somebody else tuned (a knob, CAT, the lock): that's a wish to stay
        if (abs(Radio.freq.value - DscText.dial(scan.at)) > 20) {
            if (movedAt == 0L) movedAt = now else if (now - movedAt > 1500) { stopScan(); say("The scan has stopped: the frequency was changed") }
            return
        }
        movedAt = 0
        val busy = state.busy != 0L && scan.at in state.on
        val next = scan.step(now, busy, scanList(), opts.value.dwell * 1000L)
        if (next != 0L) { if (Radio.status.value.locked) { stopScan(); say("The scan has stopped: the frequency is locked") } else go(next) }
    }

    /** Five times a second while open. */
    fun poll() {
        AppRadio.setUp()
        place()
        var new = false
        for (line in engine.appTake("dsc").split('\n')) if (line.isNotEmpty()) {
            val f = line.split('\t')
            when (f[0]) {
                "s" -> state = State(f.getOrNull(1)?.toLongOrNull() ?: 0, f.getOrNull(2) == "1", f.getOrElse(4) { "" }.split(',').mapNotNull { it.toLongOrNull() }, f.getOrNull(3)?.toLongOrNull() ?: 0)
                "call" -> DscText.heard(f.drop(1))?.let { heard(DscText.read(it)); new = true }
            }
        }
        if (new) version.intValue++
        if (back != 0L && here() != null) back = 0
        scanOn(System.currentTimeMillis())
    }
    private val demo = HashSet<String>()
    private fun heard(c: DscCall) {
        calls.add(c)
        val again = calmed?.let { it.first == c.heard.sym.toList() && c.ms - it.second in 0..120_000 } == true
        if (c.cat == DscCall.Cat.DISTRESS && c.heard.ok) { if (!again) alarm = c }
        if (!Radio.playback.value && alert.sounds(c, System.currentTimeMillis(), hushed()) && opts.value.sound) ring("call about ${(c.ship ?: c.from)?.mmsi}")
        if (c.cat == DscCall.Cat.DISTRESS && !c.heard.ok) say("A distress call, read in part")
        else if (c.cat == DscCall.Cat.URGENCY) say("An urgency call" + if (c.heard.ok) "" else ", read in part")
        if (Radio.playback.value) { demo.add(c.heard.key); return }           // the demo's recording: not the band now
        val f = file ?: return
        val t = DscText.line(c.heard) + "\n"
        disk.execute { try { f.parentFile?.mkdirs(); f.appendText(t) } catch (e: IOException) { Log.e("droidHPSDR", "dsc: $e") } }
    }

    // ---- the sound of a distress call: on the phone only, like any app's
    private val alert = DscAlert()
    private val ringer = Executors.newSingleThreadExecutor { Thread(it, "dsc-sound").apply { isDaemon = true } }
    /** On the air, or an open microphone could put it there. */
    fun hushed(now: DoubleArray = Tx.v.value): Boolean = now.let { v -> intArrayOf(Tx.ON_AIR, Tx.PTT, Tx.SCREEN_PTT, Tx.RADIO_PTT, Tx.TUNE, Tx.VOX).any { v[it] != 0.0 } }
    fun ring(why: String) {
        if (hushed()) return
        ringer.execute {
            try {
                val rate = 48000
                val x = DscAlert.tone(rate)
                val t = AudioTrack.Builder().setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build())
                    .setAudioFormat(AudioFormat.Builder().setSampleRate(rate).setEncoding(AudioFormat.ENCODING_PCM_16BIT).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
                    .setTransferMode(AudioTrack.MODE_STATIC).setBufferSizeInBytes(x.size * 2).build()
                try {
                    t.write(x, 0, x.size)
                    t.play()
                    val end = SystemClock.elapsedRealtime() + x.size * 1000L / rate + 150
                    while (SystemClock.elapsedRealtime() < end && !hushed()) Thread.sleep(20)
                    Log.i("droidHPSDR", "dsc: the distress sound: $why, ${t.playbackHeadPosition} of ${x.size} played")
                    t.pause()
                } finally { t.release() }
            } catch (e: Exception) { Log.e("droidHPSDR", "dsc sound: $e") }          // no sound is no reason to stop
        }
    }

    // ---- what's kept
    private fun load() {
        val ctx = app ?: return
        val first = !loaded
        loaded = true
        disk.execute {
            val old = if (!first) emptyList() else try { file?.takeIf { it.exists() }?.readLines()?.mapNotNull { DscText.heard(it.split('\t'))?.let(DscText::read) } ?: emptyList() } catch (e: IOException) { Log.e("droidHPSDR", "dsc: $e"); emptyList() }
            val keep = DscText.keep(old, KEEP)
            if (old.size > keep.size + 500) write(keep.map { it.heard })
            val db = try { DscShips.open(ctx.assets.open("dsc/ships.bin").use { it.readBytes() }) } catch (e: IOException) { Log.e("droidHPSDR", "dsc: $e"); null }
            val co = try { DscText.coasts(ctx.assets.open("dsc/coast.txt").use { it.readBytes() }.toString(Charsets.UTF_8)) } catch (_: IOException) { emptyMap() }
            val own = try { nameFile?.takeIf { it.exists() }?.readText()?.let(DscText::names) ?: emptyMap() } catch (_: IOException) { emptyMap() }
            main.post {
                calls.addAll(0, keep)
                val now = System.currentTimeMillis()
                keep.forEach { if (now - it.ms < 3_600_000) alert.old(it) }
                if (isOpen) { ships = db; named = true }
                coasts = co
                if (mine.isEmpty()) { mine = own; ownNames = own.size }
                version.intValue++
            }
        }
    }
    /** All of it anew, on the file's thread. */
    private fun write(l: List<DscHeard>) {
        val f = file ?: return
        try {
            f.parentFile?.mkdirs()
            val t = File(f.path + ".new")
            t.bufferedWriter().use { w -> l.forEach { w.write(DscText.line(it)); w.write("\n") } }
            if (!t.renameTo(f)) Log.e("droidHPSDR", "dsc: not renamed")
        } catch (e: IOException) { Log.e("droidHPSDR", "dsc: $e") }
    }
    /** A line of the list goes, with its repeats. */
    fun delete(i: DscText.Item) {
        val gone = i.times.map { it.key }.toSet()
        calls.removeAll { it.heard.key in gone }
        if (alarm?.heard?.key in gone) alarm = null
        version.intValue++
        val l = calls.map { it.heard }.filter { it.key !in demo }
        disk.execute { write(l) }
    }
    /** Up to the newest one there: one that is still coming in shows. */
    fun clear() { cleared = calls.maxOfOrNull { it.ms } ?: return; prefs?.edit()?.putLong("cleared", cleared)?.apply(); calm(); map.picked = null }
    fun showAll() { cleared = 0; prefs?.edit()?.putLong("cleared", 0)?.apply() }

    // ---- names
    fun name(mmsi: String): String? = mine[mmsi] ?: ships?.find(mmsi)?.name?.takeIf { it.isNotEmpty() }
    fun ship(mmsi: String) = ships?.find(mmsi)
    fun isMine(mmsi: String) = mmsi in mine
    /** "" = the database's again. */
    fun setName(mmsi: String, name: String) {
        val n = DscText.names("$mmsi;$name")[mmsi]
        saveNames(if (n == null) mine - mmsi else mine + (mmsi to n))
    }
    private fun saveNames(m: Map<String, String>) {
        mine = m
        ownNames = m.size
        version.intValue++
        val f = nameFile ?: return
        disk.execute { try { f.parentFile?.mkdirs(); val t = File(f.path + ".new"); t.writeText(m.entries.joinToString("") { "${it.key};${it.value}\n" }); t.renameTo(f) } catch (e: IOException) { Log.e("droidHPSDR", "dsc: $e") } }
    }
    /** A file of names, as OpenX6100's mmsi.txt. */
    fun bring(uri: Uri) {
        val ctx = app ?: return
        disk.execute {
            val m = try { DscText.names((ctx.contentResolver.openInputStream(uri) ?: throw IOException("no file")).use { i -> i.readNBytes(12_000_000) }.let { b -> b.toString(Charsets.UTF_8).let { t -> if ('\uFFFD' in t) b.toString(Charsets.ISO_8859_1) else t } }) } catch (e: Exception) { Log.e("droidHPSDR", "dsc names: $e"); null }        // whatever the place it's in throws
            main.post { if (m.isNullOrEmpty()) say("No names in that file: a line is number;name") else { saveNames(mine + m); say("${m.size} names read") } }
        }
    }
    fun forgetNames() = saveNames(emptyMap())

    /** The log as a table, off the main thread; done: "" or what went wrong. */
    fun export(uri: Uri, done: (String) -> Unit) {
        val ctx = app ?: return
        val l = calls.toList()
        disk.execute {
            val why = try {
                (ctx.contentResolver.openOutputStream(uri, "wt") ?: throw IOException("no file")).use { o -> o.bufferedWriter().use { w -> w.write(DscText.CSV); l.forEach { w.write(DscText.csv(it, ::name)) } } }
                ""
            } catch (e: Exception) { "${e.message}" }                // whatever the place it was sent to throws
            main.post { done(why) }
        }
    }
    fun far(km: Double) = if (opts.value.miles) km(km * 0.621371).replace("km", "mi") else km(km)
}

internal val DscC = Color(0xFF7F93B5)
/** A category's colour: OpenX6100's. */
internal fun dscColor(c: DscCall): Color = when {
    c.selfTest -> Color(0xFFA98BE0)
    c.cat == DscCall.Cat.DISTRESS -> Color(0xFFFF4A45)
    c.cat == DscCall.Cat.URGENCY -> Color(0xFFF08A1E)
    c.cat == DscCall.Cat.SAFETY -> Color(0xFFE2B028)
    c.cat == DscCall.Cat.ROUTINE -> Color(0xFF7CC87A)
    c.cat == DscCall.Cat.AUTO -> Color(0xFF5CB8E0)
    else -> Color(0xFF7B8794)
}
