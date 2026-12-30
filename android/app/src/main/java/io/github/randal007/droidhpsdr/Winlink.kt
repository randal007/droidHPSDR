// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.OpenableColumns
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.flow.MutableStateFlow
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.SecureRandom
import java.util.concurrent.Executors
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.math.abs

/**
 * Winlink (docs/APPS-PLAN.md): e-mail over the radio. The modem (VerityRF) and the mail part (Pat) are in the native core (apps/winlink; its commands
 * and lines in wl_app.c and mail/main.go), on the phone in Direct, on the server in Remote. The mail itself lives here, a file for each message; the core only
 * has what waits to go. Opening it sends nothing: only a call you start, or listening when you switched that on. Main thread.
 */
internal object Winlink {
    private const val ID = "wl"
    const val BUSY = "busy-channel"                // what the mail part asks before a call (Pat)

    /** What's kept. station: who to call; listen isn't: it's off each time the app opens. */
    data class Opts(val station: WlStation? = null, val aux: String = "")
    val opts = MutableStateFlow(Opts())
    /** Something changed: the screen follows. */
    val version = mutableIntStateOf(0)
    val note = MutableStateFlow("" to 0L)

    // ---- the mail
    var mails: List<WlMail> = emptyList()
        private set
    fun box(b: WlBox) = mails.filter { it.box == b }.sortedByDescending { it.date }
    val unread get() = mails.count { it.box == WlBox.IN && it.unread }
    val waiting get() = mails.count { it.box == WlBox.OUT }

    /** The message being written; it's still there when the app was closed in between. */
    data class Draft(val to: String = "", val cc: String = "", val subject: String = "", val body: String = "", val files: List<WlFile> = emptyList(), val p2p: Boolean = false) {
        val empty get() = this == Draft()
    }
    val draft = mutableStateOf(Draft())            // not a flow: a letter typed must be in the box at once

    // ---- the link
    /** The modem and the mail part are there; why not. */
    var ready by mutableStateOf(false)
        private set
    var trouble by mutableStateOf("")
        private set
    var pat by mutableStateOf("")
        private set
    var now by mutableStateOf(WlNow())
        private set
    val talk = WlTalk()
    var points by mutableStateOf<WlPoints?>(null)
        private set
    var progress by mutableStateOf<WlProgress?>(null)
        private set
    private var progressAt = 0L
    private var progressFrom = 0L
    /** S/N, one a second, of this link. */
    val snr = ArrayList<Double>()
    /** What a person wants to know of this link, the newest last; and everything. */
    class Event(val at: Long, val sign: Char, val text: String)
    val events = ArrayList<Event>()
    val log = ArrayList<Event>()
    /** Whom we called, or who called; stays on the page after the link. */
    var with by mutableStateOf("")
        private set
    var weCalled by mutableStateOf(true)
        private set
    /** This link is from station to station, not with Winlink. */
    private var direct = false
    /** From "Send / receive" until it's over. */
    var calling by mutableStateOf(false)
        private set
    /** Asked to say goodbye: the modem does that when it's our turn to send, not in the middle of their message. */
    var ending by mutableStateOf(false)
        private set
    /** Pat has a link (also one that came in). */
    private var linked = false
    var listening by mutableStateOf(false)
        private set
    /** Something to look at on the link's page. */
    val busy get() = calling || linked || now.state != "idle"
    /** The link's page wants to be seen: a call or a link began. */
    var show by mutableStateOf(false)
    /** How the last one ended; "" while it goes. */
    var ended by mutableStateOf("")
        private set
    /** What the last link's readings were, after it. */
    var last by mutableStateOf(WlNow())
        private set

    /** Our transmitter, as it was last on the air. */
    var watts by mutableStateOf(0.0)
        private set
    var swr by mutableStateOf(0.0)
        private set
    var alc by mutableStateOf(-100.0)
        private set
    var ptt by mutableStateOf(false)               // for the lamp: the modem's word for it comes later than the radio's, and it must not light after TX
        private set
    private var airOff = 0L
    var onAir by mutableStateOf(false)
        private set
    private var airSince = 0L

    /** A question of the mail part's. */
    class Ask(val id: String, val kind: String, val text: String, val options: List<Triple<String, String, Boolean>>)
    var ask by mutableStateOf<Ask?>(null)
        private set
    var stations by mutableStateOf<List<WlStation>>(emptyList())
        private set
    var listed by mutableStateOf(0L)               // how old that list is, s since 1970; 0: unknown
        private set
    var fetching by mutableStateOf(false)
        private set

    private var prefs: SharedPreferences? = null
    private lateinit var app: Context
    private var dir: File? = null
    private var isOpen = false
    private var started = ""                       // what the mail part was started with
    private var openedAt = 0L
    private var may = false
    private var restSince = 0L
    private var synced = false
    private val main = Handler(Looper.getMainLooper())
    private val disk = Executors.newSingleThreadExecutor { Thread(it, "winlink-file").apply { isDaemon = true } }
    private fun changed() { version.intValue++ }
    fun say(t: String) { note.value = t to System.currentTimeMillis() }

    fun init(ctx: Context) {
        app = ctx.applicationContext
        val p = ctx.getSharedPreferences("winlink", Context.MODE_PRIVATE)
        prefs = p
        opts.value = Opts(p.getString("station", null)?.let { t -> try { WlStation.of(WlJson.read(t)) } catch (_: WlJson.Bad) { null } }, p.getString("aux", "") ?: "")
        askedAt = p.getLong("asked", 0)
        unreadable = p.getBoolean("unread", false)
        val d = File(ctx.filesDir, "winlink")
        dir = d
        disk.execute {
            d.mkdirs()
            val l = d.listFiles().orEmpty().filter { it.name.endsWith(".msg") }.mapNotNull { f -> try { WlMail.read(f.readText()) } catch (e: IOException) { Log.e("droidHPSDR", "${f.name}: $e"); null } }
            val near = try { File(d, "stations.json").takeIf { it.exists() }?.readText()?.let { (WlJson.read(it) as? List<*>)?.mapNotNull(WlStation::of) } } catch (_: Exception) { null }
            val open = try { File(d, "draft.json").takeIf { it.exists() }?.readText()?.let(WlJson::obj) } catch (_: IOException) { null }
            main.post {
                mails = (mails + l).distinctBy { it.mid }
                if (stations.isEmpty() && near != null) { stations = near; listed = p.getLong("listed", 0) }
                if (open != null && draft.value.empty) draft.value = Draft(open.s("to"), open.s("cc"), open.s("subject"), open.s("body"), open.l("files").mapNotNull { f -> (f as? Map<*, *>)?.let { WlFile("${it["name"]}", "${it["data"]}") } }, open.b("p2p"))
                loaded = true
                changed()
            }
        }
    }
    private var loaded = false                     // before that the outbox isn't the whole one

    /** then: only once it's there. */
    private fun write(name: String, t: String, then: () -> Unit = {}) {
        val d = dir ?: return
        disk.execute {
            try { File(d, "$name.new").let { it.writeText(t); if (!it.renameTo(File(d, name))) throw IOException("can't be renamed") }; main.post(then) }
            catch (e: IOException) { Log.e("droidHPSDR", "$name: $e"); main.post { say("The message couldn't be kept: ${e.message}") } }
        }
    }
    /** then: once it's safely in the phone's memory. */
    private fun keep(m: WlMail, then: () -> Unit = {}) {
        mails = mails.filter { it.mid != m.mid } + m
        unsaved.add(m.mid)
        write("${m.mid}.msg", m.text()) { unsaved.remove(m.mid); then() }
        changed()
    }
    private val unsaved = HashSet<String>()        // shown, but not kept yet (or it couldn't be): the mail part still has them
    private fun gone(m: WlMail) {
        mails = mails.filter { it.mid != m.mid }
        dir?.let { d -> disk.execute { File(d, "${m.mid}.msg").delete() } }
        changed()
    }

    fun set(o: Opts) {
        opts.value = o
        prefs?.edit()?.putString("station", o.station?.let { WlJson.write(listOf(it.call, it.grid, it.km, it.deg, it.dial, "${it.width}")) })?.putString("aux", o.aux)?.apply()
        if (isOpen) start()
    }

    // ---- the password: only here, locked with a key that never leaves this phone
    private fun key(): SecretKey {
        val s = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (s.getKey("winlink", null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(KeyGenParameterSpec.Builder("winlink", KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT).setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
        }.generateKey()
    }
    private var secret: String? = null
    fun password(): String = secret ?: try {
        val t = prefs?.getString("secret", null)
        if (t == null) "" else {
            val b = Base64.decode(t, Base64.NO_WRAP)
            val c = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, b, 0, 12)) }
            String(c.doFinal(b, 12, b.size - 12))
        }
    } catch (e: Exception) { Log.e("droidHPSDR", "winlink: the password can't be read: ${e.javaClass.simpleName}"); "" }.also { secret = it }     // from another phone's backup: typed again
    fun setPassword(t: String) {
        secret = t
        try {
            if (t.isEmpty()) prefs?.edit()?.remove("secret")?.apply() else {
                val c = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
                prefs?.edit()?.putString("secret", Base64.encodeToString(c.iv + c.doFinal(t.toByteArray()), Base64.NO_WRAP))?.apply()
            }
        } catch (e: GeneralSecurityException) { say("The password can't be kept on this phone: type it again next time") }
        if (isOpen) start()
    }

    // ---- open and close
    private fun gateway() = opts.value.station?.dial?.takeIf { it > 0 }
    private var here = 0L                          // where it stands: after a break in the stream it's left there, also between the gateway's and yours
    fun open() {
        if (isOpen) return
        isOpen = true
        here = 0L
        ignoreBusy = false
        // on the gateway's frequency from the start, whatever band the radio was on: TUNE comes before the call. Not when it's on one typed here
        AppRadio.open(near = 20, also = { listOfNotNull(here.takeIf { it > 0 }) }, own = ID, ritOff = true, first = { now -> gateway()?.takeIf { OwnFreqs.of(ID).value.none { abs(it - now) < 20 } } }) { listOfNotNull(gateway()) }
        begin()
    }
    private fun begin() {
        ready = false; synced = false; started = ""; trouble = ""; pat = ""; modem = false; stops = 0
        over("")
        now = WlNow(); talk.clear(); listening = false; may = false; fetching = false; ask = null
        openedAt = SystemClock.elapsedRealtime()
        engine.appOn(ID, true)
    }
    fun close() {
        if (!isOpen) return
        isOpen = false
        engine.appOn(ID, false)                    // ends a link at once, and the mail part with it
        over("closed")
        listening = false; may = false; ready = false
        AppTx.ask = null
        AppRadio.close()
        saveDraft()
    }
    /** Remote connected or gone (any thread): a link that was going has ended, the server ends it by itself. */
    fun engineChanged() {
        if (engine !== Native) Native.appOn(null, false)
        main.post { if (isOpen) { AppTx.ask = null; val was = busy; begin(); if (was) { ended = "Connection lost"; event('✕', "The connection to the radio was lost") } } }
    }

    private fun cmd(t: String) = engine.appCmd(ID, t)
    private fun tell(vararg p: Pair<String, Any?>) = WlText.pieces(WlJson.write(mapOf(*p))).forEach(::cmd)
    private fun allow(on: Boolean) { may = on; restSince = 0L; cmd("may\t${if (on) 1 else 0}") }

    val me get() = Spots.call.value.trim().uppercase()
    /** Tells the mail part who we are; again when that changed. */
    private fun start() {
        if (me.isEmpty()) return
        val m = mapOf("do" to "start", "call" to me, "grid" to Station.grid.value, "password" to password(), "aux" to WlText.addresses(opts.value.aux).first, "port" to 8410)
        val t = WlJson.write(m)
        if (t == started) return
        if (busy) return                           // it would end the link: when that's over (poll)
        started = t
        synced = false
        WlText.pieces(t).forEach(::cmd)
    }

    /** Several times a second while it's open. */
    fun poll() {
        AppRadio.setUp()
        if (AppRadio.live()) here = Radio.freq.value
        engine.awfTake().let { if (it.isNotEmpty()) AudioWaterfallState.push(it) }        // here, so the link's page has them also after you were elsewhere
        val lines = engine.appTake(ID)
        if (lines.isNotEmpty()) for (l in lines.split('\n')) if (l.isNotEmpty()) line(l)
        val t = SystemClock.elapsedRealtime()
        val v = Tx.v.value
        val air = v[Tx.ON_AIR] != 0.0
        if (air && !onAir) { airSince = t; if (now.ptt) { watts = 0.0; alc = -100.0 } }
        if (!air && onAir) airOff = t
        onAir = air
        ptt = air || now.ptt && t - airOff > 400
        if (air) {
            watts = maxOf(watts, v[Tx.FWD]); swr = v[Tx.SWR]
            if (v[Tx.ALC] > -90 && (v[Tx.ALC] > -3 || t - airSince > 1000)) alc = maxOf(alc, v[Tx.ALC])      // the over is only beginning
        }
        if (modem && !busy) start()
        if (!ready && trouble.isEmpty() && t - openedAt > 12_000) trouble = when { me.isEmpty() -> "Your callsign is missing: Apps → My station"; !Radio.running -> ""; engine !== Native -> "No answer from the server: does it have the newest version?"; else -> "The modem doesn't answer" }
        if (ready) trouble = "" else if (stops in 1..3 && !modem && t - openedAt > 4000) { modem = true; start() }
        // it may send only as long as somebody wants it to; the modem's own goodbye is let out first
        if (may && !calling && !linked && !listening) {
            if (now.state != "idle" || now.ptt) restSince = 0L else if (restSince == 0L) restSince = t else if (t - restSince > 1500) allow(false)
        }
    }
    private var modem = false
    private var stops = 0                          // of the mail part, since you last did something

    private fun line(l: String) {
        if (l.startsWith("p\t")) { WlJson.obj(l.substring(2))?.let(::mail); return }
        val f = l.split('\t')
        when (f[0]) {
            "m" -> { modem = f.getOrNull(1) == "1"; if (modem) start() else trouble = "The modem couldn't start: ${f.getOrElse(2) { "" }}" }
            "v" -> WlNow.of(f)?.let(::state)
            "l" -> { talk.add(f, now.linked); changed() }
            "g" -> points = WlPoints.of(f)
            "a" -> keepLog(Event(f.getOrNull(1)?.toLongOrNull() ?: 0L, '·', f.getOrElse(3) { "" }))
            "e" -> {
                val why = AppTx.why(f.getOrNull(1)?.toIntOrNull() ?: 0, 1500, "Winlink")
                may = false
                if (listening) { listening = false; tell("do" to "listen", "on" to false) }
                stopped = why
                if (why.isNotEmpty()) { say(why); event('✕', why) }
            }
        }
    }
    private var lost = ""                          // what Pat said about the end of one that called us
    private var stopped = ""                       // why the radio stopped sending, for the end of the link
    private var snrAt = 0L

    private fun state(x: WlNow) {
        val was = now
        // while we send it hears nothing: what it heard last stays, instead of coming and going
        val n = if (x.level <= -190) x.copy(level = was.level, peak = was.peak) else x
        now = n
        if (n.linked) {
            last = n
            val t = SystemClock.elapsedRealtime()
            if (!was.linked) { snr.clear(); if (n.peer.isNotEmpty()) with = n.peer; event('·', "Linked, ${n.width} Hz") }
            if (n.snr != null && t - snrAt >= 1000) { snrAt = t; snr.add(n.snr); if (snr.size > 1200) snr.removeAt(0) }
        }
    }

    private fun keepLog(e: Event) { log.add(e); while (log.size > 500) log.removeAt(0); changed() }
    private fun event(sign: Char, t: String) {
        val e = Event(System.currentTimeMillis() / 1000, sign, t)
        if (events.lastOrNull()?.text != t) events.add(e)
        while (events.size > 40) events.removeAt(0)
        keepLog(e)
    }

    /** The mail part's lines. */
    private fun mail(m: Map<String, Any?>) {
        when (m.s("k")) {
            "ready" -> { ready = true; pat = m.s("pat") }
            "state" -> {
                val on = m.b("linked")
                listening = m.b("listening")
                if (on && !linked && !calling) { fresh(m.s("with"), false, true); show = true }
                val was = linked
                linked = on
                if (was && !on && !calling) {      // one that called us: Pat says no "ended"
                    val why = stopped.ifEmpty { lost }
                    over(why)
                    ended = if (why.isEmpty()) "Done" else why.replaceFirstChar { it.uppercase() }
                    event(if (why.isEmpty()) '✓' else '✕', ended)
                }
            }
            "progress" -> {
                val t = SystemClock.elapsedRealtime()
                val p = WlProgress(m.s("title"), m.n("done"), m.n("of"), m.b("in"), m.b("over"))
                if (progress?.title != p.title || progress?.incoming != p.incoming || p.done < (progress?.done ?: 0)) { progressAt = t; progressFrom = p.done; event(if (p.incoming) '↓' else '↑', "${p.title.ifEmpty { "a message" }}, ${WlText.size(p.of)}") }
                progress = p
            }
            "mail" -> WlMail.of(m, WlBox.IN)?.let { x ->
                // had already, only the "got" was lost: as it is here
                if (mails.none { it.mid == x.mid } || x.mid in unsaved) { if (x.mid !in unsaved) event('✓', "Got ${x.subject.ifEmpty { "a message" }}"); val list = x.mid !in unsaved && answer(x); keep(if (list) x.copy(box = WlBox.ARCHIVE, unread = false) else x.copy(p2p = direct)) { tell("do" to "got", "mid" to x.mid) } } else tell("do" to "got", "mid" to x.mid)
            }
            "sent" -> {
                val x = mails.firstOrNull { it.mid == m.s("mid") }
                if (x != null && (x.box == WlBox.OUT || x.mid in unsaved)) { if (x.box == WlBox.OUT) { event('✓', "Sent ${x.subject.ifEmpty { "a message" }}"); if (WlList.asks(x)) asking(System.currentTimeMillis() / 1000) }; keep(x.copy(box = WlBox.SENT, trouble = "", date = System.currentTimeMillis() / 1000)) { tell("do" to "got", "mid" to x.mid) } }
                else tell("do" to "got", "mid" to m.s("mid"))
            }
            "out" -> if (loaded && !synced) {      // after a start: what it hasn't got, and what isn't to go any more
                synced = true
                val there = m.ls("mids").toSet()
                val mine = box(WlBox.OUT)
                mine.filter { it.mid !in there }.forEach(::post)
                there.filter { t -> mine.none { it.mid == t } }.forEach { tell("do" to "drop", "mid" to it) }
            } else if (!loaded) tell("do" to "state")
            "ended" -> {
                calling = false
                if (listening) cmd("width\t2300")      // the call may have been to a narrow one
                val ok = m.b("ok")
                val why = if (ok) "" else stopped.ifEmpty { WlText.why(m.s("why"), last.linked) }
                over(why)
                ended = if (ok) "Done" else why.replaceFirstChar { it.uppercase() }
                event(if (ok) '✓' else '✕', ended)
                if (ok && !direct && !unreadable && asked() == WlBox.SENT) event('·', "The gateway list isn't there yet: again in a few minutes")
                say(if (ok) "$with: done" else "$with: $why")
            }
            "ask" -> { ask = Ask(m.s("id"), m.s("kind"), m.s("text"), m.l("options").mapNotNull { o -> (o as? Map<*, *>)?.let { Triple("${it["value"]}", "${it["desc"] ?: it["value"]}", it["checked"] == true) } }); ask?.let { if (ignoreBusy && it.kind == BUSY) { event('·', "BUSY ignored"); answer(it, "continue") } } }
            "asked" -> if (ask?.id == m.s("id")) ask = null
            "stations" -> {
                fetching = false
                list(m.l("rows").mapNotNull(WlStation::of), m.n("at"))
                if (m.b("fresh")) {                // nobody needs the one by radio any more
                    asking(0)
                    if (!busy) mails.filter { it.box == WlBox.OUT && WlList.asks(it) && it.body.trim() == WlList.ITEM }.forEach(::delete)
                }
            }
            "log" -> {
                val t = m.s("text")
                if (t.startsWith("Exchange failed") && !weCalled && !calling) {     // it may come before or after "state"
                    lost = WlText.why(t, last.linked)
                    if (!linked && ended == "Done") { ended = lost.replaceFirstChar { it.uppercase() }; event('✕', ended) }
                }
                val n = WlText.news(t)
                if (n != null) event('·', n) else keepLog(Event(System.currentTimeMillis() / 1000, '·', t))
            }
            "error" -> {
                val x = mails.firstOrNull { it.mid == m.s("mid") }
                fetching = false
                if (x != null && x.box == WlBox.OUT) keep(x.copy(trouble = m.s("text")))
                say((if (x != null) "${x.subject}: " else "") + m.s("text"))
                keepLog(Event(System.currentTimeMillis() / 1000, '✕', m.s("text")))
            }
            "gone" -> {
                val was = busy
                ready = false; started = ""; linked = false; listening = false
                if (calling || was) { calling = false; cmd("abort"); over("the mail part stopped"); ended = "The mail part stopped" }
                trouble = m.s("text").replaceFirstChar { it.uppercase() }
                openedAt = SystemClock.elapsedRealtime()
                modem = false
                stops++                            // another try by itself (poll), but not again and again: then with the next thing you do
            }
        }
        changed()
    }

    private fun fresh(call: String, ours: Boolean, p2p: Boolean) {
        with = call; weCalled = ours; direct = p2p; ended = ""; stopped = ""; lost = ""; progress = null; points = null; last = WlNow()
        snr.clear(); events.clear(); watts = 0.0; swr = 0.0; alc = -100.0
    }
    private fun over(why: String) {
        calling = false; linked = false; ending = false; progress = null
        if (why.isEmpty() && ended.isEmpty() && with.isNotEmpty()) ended = "Done"
    }

    /** Seconds until the message is over, as it goes so far; null: not known yet. */
    fun left(): Double? {
        val p = progress ?: return null
        val t = (SystemClock.elapsedRealtime() - progressAt) / 1000.0
        val done = p.done - progressFrom
        return if (t < 4 || done <= 0 || p.of <= 0) null else (p.of - p.done) * t / done
    }

    // ---- what you do

    private fun there(s: WlStation) = s.dial <= 0 || abs(Radio.freq.value - s.dial) <= 5
    /** The radio onto its frequency; false: it can't, and that's been said. */
    private fun go(s: WlStation): Boolean {
        if (!there(s)) Radio.tune(s.dial.toDouble(), exact = true)
        return there(s).also { if (!it) say(if (Radio.status.value.locked) "The dial is locked: unlock it first" else "The radio can't go there") }
    }
    /** A frequency of your own; also while the radio is still starting. */
    fun dial(hz: Long) = when {
        busy || onAir -> say("Not while it's sending or linked")
        !AppRadio.live() -> { AppRadio.goTo = hz; say("The radio goes there when it runs") }      // what it's on now is what closing puts back
        else -> Radio.tune(hz.toDouble(), exact = true)
    }
    /** A gateway from the list: the radio goes there at once, so TUNE (and an amplifier's tuner) has the right frequency before the call. */
    fun pick(s: WlStation) {
        set(opts.value.copy(station = s))
        when {
            busy || onAir -> say("${s.call}: Send / receive goes there when this is over")      // a dial that moves now would end it
            listening -> say("${s.call}: Send / receive goes there. Until then you're listening here")
            !AppRadio.live() -> { AppRadio.goTo = s.dial; say("${s.call}: the radio goes there when it runs") }
            go(s) -> say("On ${s.call}'s frequency: tune if you need to, then Send / receive")
        }
    }

    /** Calls a station: our mail goes, theirs comes. p2p: a station like ours, not a gateway. */
    fun call(s: WlStation, p2p: Boolean) {
        when {
            busy -> { say("There's a link already"); return }
            !ready -> { wake(); say(trouble.ifEmpty { "Not ready yet" }); return }
        }
        AppTx.ready(::say) {
            if (!isOpen || busy) return@ready
            if (!go(s)) return@ready
            called = s to p2p
            fresh(s.call, true, p2p)
            calling = true
            begun = false
            show = true
            // the radio is there first: a dial that moves while it's on the air ends the link; and the modem learns the noise there: 1.5 s after the dial moved, whoever moved it
            waits?.let(main::removeCallbacks)      // one stopped before it began must not begin now
            val go = Runnable {
                waits = null
                if (!isOpen || !calling || begun) return@Runnable
                if (!there(s)) { calling = false; ended = "The dial moved"; say("Not called: the dial moved"); return@Runnable }
                begun = true
                cmd("width\t${s.width}")
                allow(true)
                tell("do" to "connect", "to" to s.call, "bw" to s.width, "p2p" to p2p)
            }
            waits = go
            main.postDelayed(go, (1800 - (System.currentTimeMillis() - Radio.lastTuneMs)).coerceIn(600, 1800))
        }
    }
    /** After trouble: another try, with what you do next. */
    private fun wake() { if (!ready && isOpen) { stops = 0; modem = true; started = ""; trouble = ""; openedAt = SystemClock.elapsedRealtime(); start() } }

    private var waits: Runnable? = null            // a call that waits for the radio
    private var begun = false                      // the mail part has been told to call
    private var called: Pair<WlStation, Boolean>? = null
    fun again() { called?.let { (s, p2p) -> call(s, p2p) } }

    /** now: without a goodbye. */
    fun stop(now: Boolean) {
        if (calling && !begun) { waits?.let(main::removeCallbacks); waits = null; calling = false; ended = "You ended it"; return }
        tell("do" to "stop", "now" to now)
        stopped = "you ended it"
        if (!this.now.linked && !listening) allow(false)      // whatever the mail part is still at: nothing goes out any more
        if (now) cmd("abort") else { ending = true; event('·', if (this.now.linked) "Goodbye when it's our turn" else "Stopping") }
    }
    fun listen(on: Boolean) {
        if (!on) { tell("do" to "listen", "on" to false); listening = false; return }
        if (!ready) { wake(); say(trouble.ifEmpty { "Not ready yet" }); return }
        AppTx.ready(::say) { if (isOpen) { cmd("width\t2300"); allow(true); tell("do" to "listen", "on" to true); listening = true } }
    }
    /** Calls although the modem hears something on the frequency: a noisy band can look like a station. Until Winlink closes. */
    var ignoreBusy by mutableStateOf(false)
        private set
    fun ignoreBusy(on: Boolean) {
        ignoreBusy = on
        ask?.let { if (on && it.kind == BUSY) answer(it, "continue") }
        say(if (on) "BUSY is ignored until Winlink closes: listen first" else "A call waits for a clear frequency again")
    }
    fun answer(a: Ask, value: String) { tell("do" to "answer", "id" to a.id, "value" to value); ask = null }
    private fun list(l: List<WlStation>, at: Long) {
        stations = l
        listed = at
        prefs?.edit()?.putLong("listed", at)?.apply()
        write("stations.json", WlJson.write(l.map { listOf(it.call, it.grid, it.km, it.deg, it.dial, "${it.width}") }))
    }

    /** The list asked for by radio: when the question went out (s; 0: none waits for its answer), and whether one came that couldn't be read. */
    private var askedAt = 0L
    var unreadable by mutableStateOf(false)
        private set
    private fun asking(at: Long, bad: Boolean = false) {
        askedAt = at
        unreadable = bad
        prefs?.edit()?.putLong("asked", at)?.putBoolean("unread", bad)?.apply()
        changed()
    }
    /** Still in the outbox (OUT), gone and not answered yet (SENT; a week), or neither. */
    fun asked(): WlBox? = if (mails.any { it.box == WlBox.OUT && WlList.asks(it) }) WlBox.OUT else if (System.currentTimeMillis() / 1000 - askedAt < 7 * 86_400) WlBox.SENT else null
    /** Without the internet: Send / receive takes the question along, and some minutes later the next one brings the list. */
    fun byRadio() {
        if (me.isEmpty()) { say("Your callsign is missing: Apps → My station"); return }
        if (asked() != WlBox.OUT) {
            val m = WlMail(WlText.mid(SecureRandom()), WlBox.OUT, me, listOf(WlList.TO), emptyList(), WlList.SUBJECT, WlList.ITEM + "\n", System.currentTimeMillis() / 1000)
            asking(askedAt)                        // the answer to an earlier one may still come
            keep(m)
            if (synced) post(m)
        }
        say("Asked for: Send / receive now, and again a few minutes later")
    }
    /** The answer: into the list by itself, and the message into the Archive. */
    private fun answer(x: WlMail): Boolean {
        if (direct || askedAt == 0L || !WlList.answers(x)) return false
        val l = WlList.read(x, stations, Station.grid.value)
        if (l == null) { asking(askedAt, bad = true);       // the real one may come after it
            event('✕', "That gateway list can't be read: the old one stays"); return false }
        list(l, System.currentTimeMillis() / 1000)
        asking(0)
        event('✓', "The gateway list is new: ${l.size} entries")
        say("The gateway list is new: ${l.size} entries")
        return true
    }

    fun fetch() { if (!ready) { wake(); say(trouble.ifEmpty { "Not ready yet" }) } else { fetching = true; tell("do" to "stations", "fresh" to true) } }
    fun near() { if (ready && (stations.isEmpty() || listed == 0L) && !fetching) { fetching = true; tell("do" to "stations", "fresh" to false) } }

    fun read(m: WlMail) { if (m.unread) keep(m.copy(unread = false)) }
    fun archive(m: WlMail) = keep(m.copy(box = WlBox.ARCHIVE, unread = false))
    fun restore(m: WlMail) = keep(m.copy(box = if (m.from == me) WlBox.SENT else WlBox.IN))
    /** For good. False: not now. */
    fun delete(m: WlMail): Boolean {
        if (m.box == WlBox.OUT) {
            if (busy) { say("Not while there's a link"); return false }
            tell("do" to "drop", "mid" to m.mid)
        }
        gone(m)
        return true
    }
    private fun post(m: WlMail) = tell(*m.post().toList().toTypedArray())

    /** The draft into the outbox; why not. */
    fun send(): String? {
        val d = draft.value
        val (to, bad) = WlText.addresses(d.to)
        val (cc, bad2) = WlText.addresses(d.cc)
        when {
            me.isEmpty() -> return "Your callsign is missing: Apps → My station"
            to.isEmpty() -> return "Who is it for?"
            bad != null || bad2 != null -> return "${bad ?: bad2}: not a callsign and not an e-mail address"
            d.subject.isBlank() -> return "It needs a subject"
            d.body.length + d.files.sumOf { it.size } > WlText.MOST -> return "Too big: Winlink takes ${WlText.size(WlText.MOST.toLong())} at most"
        }
        val m = WlMail(WlText.mid(SecureRandom()), WlBox.OUT, me, to, cc, d.subject.trim(), d.body.trimEnd() + "\n", System.currentTimeMillis() / 1000, d.files, p2p = d.p2p)
        keep(m)
        if (synced) post(m)
        draft.value = Draft()
        saveDraft()
        say(if (d.p2p) "In the outbox until you link with ${to[0]}" else "In the outbox: Send / receive takes it along")
        return null
    }
    fun saveDraft() {
        val d = draft.value
        if (d.empty) { dir?.let { x -> disk.execute { File(x, "draft.json").delete() } }; return }
        write("draft.json", WlJson.write(mapOf("to" to d.to, "cc" to d.cc, "subject" to d.subject, "body" to d.body, "files" to d.files.map { mapOf("name" to it.name, "data" to it.data) }, "p2p" to d.p2p)))
    }
    /** An unsent one, to be changed. */
    fun edit(m: WlMail): Boolean {
        if (!draft.value.empty) { say("Finish or throw away the message you're writing first"); return false }
        if (!delete(m)) return false
        draft.value = Draft(m.to.joinToString(", "), m.cc.joinToString(", "), m.subject, m.body.trimEnd(), m.files, m.p2p)
        saveDraft()
        return true
    }

    /** A file from the phone; a picture is made small, or it would take an hour. */
    fun attach(uri: Uri) = disk.execute {
        try {
            var name = app.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "file"
            val picture = app.contentResolver.getType(uri)?.startsWith("image/") == true
            var b = (app.contentResolver.openInputStream(uri) ?: throw IOException("can't be opened")).use { s -> if (picture) ByteArray(0) else ByteArrayOutputStream().also { o -> val x = ByteArray(16384); while (o.size() <= WlText.MOST) { val n = s.read(x); if (n < 0) break; o.write(x, 0, n) } }.toByteArray() }
            if (picture) {
                val p = ImageDecoder.decodeBitmap(ImageDecoder.createSource(app.contentResolver, uri)) { d, info, _ ->
                    d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                    val big = maxOf(info.size.width, info.size.height)
                    if (big > 800) d.setTargetSize(maxOf(1, info.size.width * 800 / big), maxOf(1, info.size.height * 800 / big))
                }
                var q = 60
                do { b = ByteArrayOutputStream().also { p.compress(Bitmap.CompressFormat.JPEG, q, it) }.toByteArray(); q -= 10 } while (b.size > 40_000 && q >= 20)
                name = name.substringBeforeLast('.') + ".jpg"
            }
            if (b.size > WlText.MOST) throw IOException("too big for Winlink (${WlText.size(WlText.MOST.toLong())} at most)")
            val f = WlFile(name.filter { it in ' '..'~' && it !in "/\\:*?\"<>|" }.takeLast(50).ifBlank { "file" }, Base64.encodeToString(b, Base64.NO_WRAP))
            main.post { draft.value = draft.value.let { d -> d.copy(files = d.files + f) } }
        } catch (e: Exception) { main.post { say("That file: ${e.message ?: "can't be read"}") } }      // whatever its owner throws
    }
}
