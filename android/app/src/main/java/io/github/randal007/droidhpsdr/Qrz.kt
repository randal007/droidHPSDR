// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import java.io.IOException
import java.net.URLEncoder
import java.time.LocalDate
import java.time.ZoneOffset

/**
 * The log to one's logbook on QRZ.com, only at the press of a button (Randal, 2026-12-24). With the logbook's API key, never a password: QRZ
 * wants a paid subscription for it. One contact in a request, as QRZ takes them; each that's there is marked in the log
 * (ADIF's own QRZCOM_QSO_UPLOAD_STATUS: Y, or M when it was corrected since), so the next press sends only what's new.
 */
internal object QrzText {
    const val HOST = "logbook.qrz.com"

    /** "ABCD-1234-ABCD-1234", also pasted with spaces around or without the dashes; null: it isn't a key. */
    fun key(t: String): String? = t.uppercase().filter { it.isLetterOrDigit() }.takeIf { it.length == 16 }?.chunked(4)?.joinToString("-")

    private fun form(vararg f: Pair<String, String>) = f.joinToString("&") { (k, v) -> "$k=${URLEncoder.encode(v, "UTF-8")}" }
    fun status(key: String) = form("KEY" to key, "ACTION" to "STATUS")
    /** replace: it's there and was corrected here. Else one that's there stays as it is there. */
    fun insert(key: String, q: Qso, replace: Boolean) =
        if (replace) form("KEY" to key, "ACTION" to "INSERT", "OPTION" to "REPLACE", "ADIF" to Adif.forQrz(q)) else form("KEY" to key, "ACTION" to "INSERT", "ADIF" to Adif.forQrz(q))

    enum class Got { DONE, THERE, REFUSED, KEY, GONE, UNSURE }
    /** What came back: "RESULT=OK&LOGID=1&COUNT=1", "RESULT=FAIL&REASON=...". Null: nothing QRZ says. */
    fun got(body: String): Pair<Got, String>? {
        val f = body.trim().split('&').mapNotNull { p -> p.indexOf('=').takeIf { it > 0 }?.let { p.substring(0, it).trim().uppercase() to p.substring(it + 1).trim() } }.toMap()
        val why = plain(f["REASON"] ?: f["EXTENDED"] ?: "")
        return when (f["RESULT"]?.uppercase()) {
            "OK", "REPLACE" -> Got.DONE to ""
            "AUTH" -> Got.KEY to why.ifEmpty { "QRZ doesn't take this key" }
            "FAIL" -> when {
                "duplicate" in why.lowercase() -> Got.THERE to ""
                Regex("api ?key|access key|subscri|privilege", RegexOption.IGNORE_CASE).containsMatchIn(why) -> Got.KEY to why
                else -> Got.REFUSED to why.ifEmpty { "QRZ gives no reason" }
            }
            else -> null
        }
    }
    private fun plain(t: String) = (try { java.net.URLDecoder.decode(t, "UTF-8") } catch (_: IllegalArgumentException) { t }).replace(Regex("<[^>]*>"), "").replace("&quot;", "\"").take(200)

    /** STATUS's answer: whose book it is and how many are in it, if it says so. */
    fun book(body: String): String {
        fun v(n: String) = Regex("(?:^|[&;,=\\s])$n[=:]\\s*([^&;,]+)", RegexOption.IGNORE_CASE).find(body)?.groupValues?.get(1)?.trim() ?: ""
        return listOf(v("CALLSIGN"), v("COUNT").let { if (it.isEmpty()) "" else "$it contacts there" }).filter { it.isNotEmpty() }.joinToString(" · ")
    }

    /** What QRZ can take: it's on a ham band (70cm is in what the log only keeps). */
    fun fits(q: Qso) = q.band != 11 && (q.band > 0 || "<BAND:" in q.extra)
    /** Not there yet, or not as it is here. */
    fun waits(q: Qso) = fits(q) && Adif.qrz(q) != 'Y'
}

/** Sends them one after the other, on the thread that calls [run]. Nothing of Android in here (./gradlew ft8LogTest). */
internal class QrzUpload(private val post: (String) -> Pair<Int, String>, private val gapMs: Long = 250) {
    @Volatile var stop = false
    /** each: one is done (its reason if refused). now: the contact as it is in the log at this moment, null: deleted or
     *  changed so far that it's another one. Gives back why it ended early, or "". */
    fun run(key: String, l: List<Qso>, now: (Qso) -> Qso? = { it }, each: (Qso, QrzText.Got, String) -> Unit): String {
        var last = ""
        var same = 0
        var taken = false
        for ((i, was) in l.withIndex()) {
            if (i > 0) Thread.sleep(gapMs)
            if (stop) return "stopped"
            val q = now(was) ?: run { each(was, QrzText.Got.GONE, ""); null } ?: continue
            val (st, body) = try { post(QrzText.insert(key, q, Adif.qrz(q) == 'M')) } catch (_: NoInternet) { return "no internet" } catch (e: Exception) { each(q, QrzText.Got.UNSURE, ""); return "QRZ can't be reached: ${e.message ?: "no answer"}" }     // whatever the network throws
            if (st == 429) return "QRZ wants a pause: try again later"
            val (g, why) = QrzText.got(body) ?: run { each(q, QrzText.Got.UNSURE, ""); null } ?: return "QRZ gave no proper answer ($st): try again later"
            if (g == QrzText.Got.KEY) return "QRZ: $why"
            each(q, g, why)
            taken = taken || g != QrzText.Got.REFUSED
            // every one refused for the same reason (another callsign's logbook): the rest would be too. Some were taken: a few more tries
            same = if (g == QrzText.Got.REFUSED && why == last) same + 1 else 0
            last = if (g == QrzText.Got.REFUSED) why else ""
            if (same >= if (taken) 49 else 4) return "stopped: QRZ refuses one after the other"
        }
        return ""
    }
}

/** The key, and what goes on now. Main thread. The key is in a file of its own that Android's backup leaves out. */
internal object Qrz {
    var key by mutableStateOf(""); private set
    /** How it stands, for the screen. */
    var note by mutableStateOf(""); private set
    var bad by mutableStateOf(false); private set
    var total by mutableStateOf(0); private set        // 0: nothing is being sent
    var done by mutableStateOf(0); private set
    /** What QRZ refused the last time, and why. */
    var refused by mutableStateOf<List<Pair<Qso, String>>>(emptyList()); private set
    private var file: File? = null
    private var job: QrzUpload? = null
    private val no = HashSet<String>()                 // refused since the app started, as they were then: they go last, so they never keep the others back
    private var turn = 0                               // an answer for a key that was changed meanwhile isn't shown
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private val agent = "droidHPSDR/${BuildConfig.VERSION_NAME}"

    fun init(ctx: Context) {
        val f = File(ctx.noBackupFilesDir, "qrz-key")
        file = f
        key = try { if (f.exists()) QrzText.key(f.readText()) ?: "" else "" } catch (_: IOException) { "" }
    }
    fun use(t: String) {
        val k = if (t.isBlank()) "" else QrzText.key(t) ?: run { say("That isn't a key: 16 letters and digits, like ABCD-1234-ABCD-1234", true); return }
        if (total > 0) stop()
        if (k != key) { no.clear(); refused = emptyList() }
        key = k
        turn++
        try { file?.let { if (k.isEmpty()) it.delete() else it.writeText(k) } } catch (e: IOException) { say("The key wasn't kept: ${e.message}", true); return }
        if (k.isEmpty()) say("", false) else check()
    }
    private fun say(t: String, wrong: Boolean) { note = t; bad = wrong }

    /** Asks QRZ whether it takes the key; sends no contact. */
    fun check() {
        val k = key
        val t = ++turn
        say("Asking QRZ…", false)
        thread {
            val (text, wrong) = try {
                val (st, body) = post(QrzText.status(k))
                when (val g = QrzText.got(body)) {
                    null -> "QRZ gave no proper answer ($st)" to true
                    else -> if (g.first == QrzText.Got.DONE) listOf("The key works", QrzText.book(body)).filter { it.isNotEmpty() }.joinToString(" · ") to false else "QRZ: ${g.second}" to true
                }
            } catch (_: NoInternet) { "No internet" to true } catch (e: Exception) { "QRZ can't be reached: ${e.message ?: "no answer"}" to true }
            main.post { if (t == turn) say(text, wrong) }
        }
    }

    fun send(l: List<Qso>) {
        if (total > 0 || key.isEmpty() || l.isEmpty()) return
        val k = key
        val day = LocalDate.now(ZoneOffset.UTC)
        val u = QrzUpload(::post)
        job = u
        total = l.size; done = 0; refused = emptyList()
        val t = ++turn
        say("", false)
        var new = 0; var there = 0
        val last = HashSet(no)
        thread {
            // today's first
            val why = u.run(k, l.sortedWith(compareBy<Qso> { Adif.forQrz(it) in last }.thenByDescending { it.began }), ::now) { q, g, r -> main.post {
                done++
                when (g) {
                    QrzText.Got.DONE -> { new++; Ft8Log.onQrz(q, day) }
                    QrzText.Got.THERE -> { there++; Ft8Log.onQrz(q, day) }
                    QrzText.Got.GONE -> {}
                    QrzText.Got.UNSURE -> Ft8Log.unsureQrz(q)
                    else -> if (k == key) { refused = refused + (q to r); no.add(Adif.forQrz(q)) }
                }
            } }
            main.post {
                Ft8Log.flush()
                total = 0
                job = null
                val n = listOf("$new sent", if (there > 0) "$there were there already" else "", if (refused.isNotEmpty()) "${refused.size} refused" else "").filter { it.isNotEmpty() }.joinToString(", ")
                if (t == turn) say(if (why.isEmpty()) n else "$why · $n", why.isNotEmpty() && why != "stopped" || refused.isNotEmpty())
            }
        }
    }
    fun stop() { job?.stop = true }

    /** The log may have changed since the button was pressed. */
    private fun now(q: Qso): Qso? {
        val f = java.util.concurrent.FutureTask { Ft8Log.now(q)?.takeIf(QrzText::waits) }
        main.post(f)
        return f.get()
    }

    private fun thread(f: () -> Unit) = Thread(f, "qrz").apply { isDaemon = true }.start()

    /** HTTPS over a network that has the internet: the app's own may be the radio's. */
    private fun post(form: String): Pair<Int, String> {
        val plain = Spots.connector(QrzText.HOST, 443)()
        return try {
            val s = (javax.net.ssl.SSLSocketFactory.getDefault() as javax.net.ssl.SSLSocketFactory).createSocket(plain, QrzText.HOST, 443, true) as javax.net.ssl.SSLSocket
            s.use {
                s.soTimeout = 20_000
                s.sslParameters = s.sslParameters.apply { endpointIdentificationAlgorithm = "HTTPS" }     // the certificate has to be QRZ's
                s.startHandshake()
                s.outputStream.apply { write("POST /api HTTP/1.1\r\nHost: ${QrzText.HOST}\r\nUser-Agent: $agent\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: ${form.length}\r\nConnection: close\r\n\r\n$form".toByteArray()); flush() }
                val o = java.io.ByteArrayOutputStream()
                val b = ByteArray(4096)
                while (o.size() < 64_000) { val n = s.inputStream.read(b); if (n < 0) break; o.write(b, 0, n) }
                WsprNet.read(o.toString("UTF-8"))
            }
        } finally { plain.close() }
    }
}
