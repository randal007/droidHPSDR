// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.util.AtomicFile
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import java.io.IOException

/**
 * The log (one for all the apps; FT8 is the first): an ADIF file on the phone, in Remote too. A QSO is logged by itself
 * when both reports have been given and confirmed (ft8_qso.c). It goes nowhere by itself: Export writes a copy where
 * you say. Main thread.
 */
internal object Ft8Log {
    private var file: AtomicFile? = null
    private var prefs: android.content.SharedPreferences? = null
    private val all = ArrayList<Qso>()                    // oldest first
    private val worked = HashMap<String, HashSet<Int>>()  // call to the bands
    val version = mutableIntStateOf(0)
    var error by mutableStateOf("")
        private set

    fun init(ctx: Context) {
        if (file != null) return
        prefs = ctx.getSharedPreferences("ft8", Context.MODE_PRIVATE)
        val f = AtomicFile(File(ctx.filesDir, "log.adi"))
        file = f
        try {
            if (f.baseFile.exists()) Adif.read(f.readFully().toString(Charsets.UTF_8)).forEach { put(it) }
        } catch (e: IOException) { error = "The log can't be read: ${e.message}"; file = null }   // and isn't written over
    }

    private fun put(q: Qso) { all.add(q); worked.getOrPut(q.call) { HashSet() }.add(q.band) }

    /** false: it's there already (the server says the last hour's again to a phone that connects). */
    fun add(q: Qso): Boolean {
        if (key(q) in dropped() || all.any { it.call == q.call && it.band == q.band && it.began == q.began }) return false
        put(q)
        version.intValue++
        save()
        return true
    }

    /** Another program's log: what isn't here yet. How many that was. */
    fun import(l: List<Qso>): Int {
        // by the minute: many programs keep no seconds
        fun min(q: Qso) = "${q.call}|${q.band}|${q.began / 60}"
        val have = all.mapTo(HashSet()) { min(it) }
        val new = l.filter { min(it) !in have }.distinctBy { key(it) }
        if (new.isEmpty()) return 0
        all.addAll(new)
        sort()
        return new.size
    }
    /** old, edited; or old == null: one written by hand. done: when it's on the disk, "" or why it isn't. */
    fun set(old: Qso?, q: Qso, done: (String) -> Unit = {}) {
        val i = if (old == null) -1 else at(old)
        if (i >= 0) all[i] = Adif.edited(all[i], q) else all.add(q)
        if (old != null && key(old) != key(q)) drop(old)
        sort(done)
    }
    /** Where it is, also when it got QRZ's mark while its box was open. */
    private fun at(q: Qso) = all.indexOf(q).let { i -> if (i >= 0) i else all.indexOfFirst { key(it) == key(q) && Adif.forQrz(it) == Adif.forQrz(q) } }

    /** QRZ has [q] now. If it was changed here while it went there, that goes with the next lot. */
    fun onQrz(q: Qso, day: java.time.LocalDate) {
        val i = at(q).let { i -> if (i >= 0) i else all.indexOfFirst { key(it) == key(q) } }
        if (i < 0) return
        all[i] = Adif.withQrz(all[i], if (Adif.forQrz(all[i]) == Adif.forQrz(q)) 'Y' else 'M', day)
        version.intValue++
        if (++marked >= 25) flush()                      // not the whole file for every one of thousands
    }
    /** It went out and no answer came: if it's corrected before the next time, it has to replace. */
    fun unsureQrz(q: Qso) { val i = at(q); if (i >= 0 && Adif.qrz(all[i]) == ' ') { all[i] = Adif.withQrz(all[i], 'N'); version.intValue++; marked++ } }
    fun now(q: Qso): Qso? = at(q).let { i -> if (i >= 0) all[i] else all.firstOrNull { key(it) == key(q) } }
    /** For another logbook, or one that was emptied: what's marked as there waits again (what was corrected still replaces). */
    fun againQrz(l: List<Qso>) {
        val which = l.mapTo(HashSet()) { key(it) }
        for (i in all.indices) if (key(all[i]) in which && Adif.qrz(all[i]) == 'Y') all[i] = Adif.withQrz(all[i], 'N')
        version.intValue++
        save()
    }
    private var marked = 0
    fun flush() { if (marked > 0) { marked = 0; save() } }

    private fun sort(done: (String) -> Unit = {}) {
        all.sortBy { it.began }
        count()
        version.intValue++
        save(done)
    }
    private fun count() { worked.clear(); all.forEach { worked.getOrPut(it.call) { HashSet() }.add(it.band) } }

    /** A contact from an app with fields for it: a new one, or put right (true: new). Put right it stays where and when it was, with what you added in the log. */
    fun log(q: Qso): Boolean {
        val old = all.firstOrNull { it.call == q.call && it.began == q.began && it.mode == q.mode } ?: all.firstOrNull { it.call == q.call && it.began == q.began }
        if (old == null && add(q)) return true
        again(old?.copy(sent = q.sent, rcvd = q.rcvd, name = q.name.ifEmpty { old.name }, qth = q.qth.ifEmpty { old.qth }, stx = q.stx, srx = q.srx) ?: q)
        return false
    }

    /** The same contact again, corrected: in the old one's place, or back when you had deleted it. */
    fun again(q: Qso) {
        val i = all.indexOfFirst { key(it) == key(q) }
        if (i >= 0) all[i] = Adif.edited(all[i], q) else put(q)
        prefs?.edit()?.putStringSet("logDropped", dropped() - key(q))?.apply()
        version.intValue++
        save()
    }

    private fun key(q: Qso) = "${q.call}|${q.band}|${q.began}"
    /** Deleted by you, or corrected: the server says the last hour's again at every connect, and they'd be back (code review). */
    private fun dropped(): Set<String> = prefs?.getStringSet("logDropped", null) ?: emptySet()

    private fun drop(q: Qso) {
        val since = System.currentTimeMillis() / 1000 - 86400
        prefs?.edit()?.putStringSet("logDropped", (dropped().filter { (it.substringAfterLast('|').toLongOrNull() ?: 0) > since } + key(q)).toSet())?.apply()
    }

    fun remove(q: Qso) {
        val i = at(q)
        if (i < 0) return
        all.removeAt(i)
        drop(q)
        count()
        version.intValue++
        save()
    }

    fun list(): List<Qso> = all.asReversed().toList()
    fun isWorked(call: String, band: Int) = worked[call]?.contains(band) == true
    fun isWorked(call: String) = call in worked
    fun text(l: List<Qso> = all) = Adif.head() + l.joinToString("") { Adif.line(it) }

    private val disk = java.util.concurrent.Executors.newSingleThreadExecutor { Thread(it, "log-file").apply { isDaemon = true } }
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private fun save(done: (String) -> Unit = {}) {
        val f = file ?: run { if (error.isEmpty()) error = "The log isn't being saved"; done(error); return }
        val l = all.toList()                             // thousands of them take a while: not on the screen's time
        disk.execute { val e = write(f, text(l)); main.post { error = e; done(e) } }
    }
    /** Whole and safely: the old file stays until the new one is on the disk. "" or what went wrong. */
    private fun write(f: AtomicFile, t: String): String {
        var out: java.io.FileOutputStream? = null
        try {
            out = f.startWrite()
            out.write(t.toByteArray())
            f.finishWrite(out)
            return ""
        } catch (e: IOException) {
            if (out != null) f.failWrite(out)
            return "The log wasn't saved: ${e.message}"
        }
    }
}
