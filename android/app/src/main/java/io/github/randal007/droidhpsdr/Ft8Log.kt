// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.util.AtomicFile
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import java.io.IOException
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale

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

    /** The same contact again, corrected: in the old one's place, or back when you had deleted it. */
    fun again(q: Qso) {
        val i = all.indexOfFirst { key(it) == key(q) }
        if (i >= 0) all[i] = q else put(q)
        prefs?.edit()?.putStringSet("logDropped", dropped() - key(q))?.apply()
        version.intValue++
        save()
    }

    private fun key(q: Qso) = "${q.call}|${q.band}|${q.began}"
    /** Deleted by you: the server says the last hour's again at every connect, and they'd be back (code review). */
    private fun dropped(): Set<String> = prefs?.getStringSet("logDropped", null) ?: emptySet()

    fun remove(q: Qso) {
        if (!all.remove(q)) return
        val since = System.currentTimeMillis() / 1000 - 86400
        prefs?.edit()?.putStringSet("logDropped", (dropped().filter { (it.substringAfterLast('|').toLongOrNull() ?: 0) > since } + key(q)).toSet())?.apply()
        worked.clear()
        all.forEach { worked.getOrPut(it.call) { HashSet() }.add(it.band) }
        version.intValue++
        save()
    }

    fun list(): List<Qso> = all.asReversed().toList()
    fun isWorked(call: String, band: Int) = worked[call]?.contains(band) == true
    fun isWorked(call: String) = call in worked
    fun text() = Adif.head() + all.joinToString("") { Adif.line(it) }

    /** Whole and safely: the old file stays until the new one is on the disk. */
    private fun save() {
        val f = file ?: run { if (error.isEmpty()) error = "The log isn't being saved"; return }
        var out: java.io.FileOutputStream? = null
        try {
            out = f.startWrite()
            out.write(text().toByteArray())
            f.finishWrite(out)
            error = ""
        } catch (e: IOException) {
            if (out != null) f.failWrite(out)
            error = "The log wasn't saved: ${e.message}"
        }
    }
}

private val WHEN = DateTimeFormatter.ofPattern("yyyy-MM-dd  HH:mm", Locale.US)

/** The log's screen: the newest on top; Export; a tap on ✕ asks before it deletes. */
@Composable
internal fun LogBox(close: () -> Unit) {
    val ctx = LocalContext.current
    val v by Ft8Log.version
    val list = remember(v) { Ft8Log.list() }
    var note by remember { mutableStateOf("") }
    var drop by remember { mutableStateOf<Qso?>(null) }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        if (uri != null) note = try {
            (ctx.contentResolver.openOutputStream(uri, "wt") ?: throw IOException("no file")).use { it.write(Ft8Log.text().toByteArray()) }
            "exported ${list.size}"
        } catch (e: Exception) { "not exported: ${e.message}" }      // whatever the place it was sent to throws
    }
    BackHandler { if (drop != null) drop = null else close() }
    Box(Modifier.fillMaxSize().background(Color(0x99000000)).clickable(onClick = close), contentAlignment = Alignment.Center) {
        Column(Modifier.width(720.dp).fillMaxHeight(0.94f).glass(16).background(Color(0xF50A0E1A)).clickable(enabled = false) {}.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Log", color = Txt, fontSize = 16.sp, fontWeight = FontWeight.Medium)
                Text(list.distinctBy { it.call }.size.let { n -> "${list.size} QSO${if (list.size == 1) "" else "s"} · $n station${if (n == 1) "" else "s"}" }, color = Dim, fontSize = 11.5.sp)
                Text(Ft8Log.error.ifEmpty { note }, color = if (Ft8Log.error.isEmpty()) Grn else Amb, fontSize = 11.5.sp, maxLines = 1, modifier = Modifier.weight(1f))
                SmallButton("Export ADIF", enabled = list.isNotEmpty()) {
                    export.launch("droidhpsdr-${DateTimeFormatter.ofPattern("yyyyMMdd", Locale.US).format(java.time.LocalDate.now())}.adi")
                }
                SmallButton("Close", onClick = close)
            }
            val w = listOf(138, 100, 58, 44, 50, 46, 46, 72)
            Row(Modifier.padding(horizontal = 10.dp)) {
                listOf("UTC", "CALL", "GRID", "MODE", "BAND", "SENT", "GOT", "MHz").forEachIndexed { i, t -> Text(t, color = Dim, fontSize = 9.5.sp, letterSpacing = 0.8.sp, modifier = Modifier.width(w[i].dp)) }
            }
            if (list.isEmpty()) Text("No QSOs yet. An FT8 QSO is logged by itself once both reports are confirmed; JS8 asks you when it ends.", color = Dim, fontSize = 12.5.sp, modifier = Modifier.padding(10.dp))
            LazyColumn(Modifier.weight(1f).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                items(list) { q ->
                    Row(Modifier.fillMaxWidth().height(32.dp).clip(RoundedCornerShape(8.dp)).background(Color(0x0DFFFFFF)).padding(start = 10.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        listOf(WHEN.format(Instant.ofEpochSecond(q.began).atZone(ZoneOffset.UTC)), q.call, q.grid, q.mode, if (q.band > 0) "${q.band} m" else "",
                            q.sent.replace('-', '−'), q.rcvd.replace('-', '−'), "%.4f".format(Locale.US, q.hz / 1e6)).forEachIndexed { i, t ->
                            Text(t, color = if (i == 1) Acc else Txt, fontSize = 12.5.sp, fontWeight = if (i == 1) FontWeight.SemiBold else FontWeight.Normal,
                                maxLines = 1, modifier = Modifier.width(w[i].dp))
                        }
                        Spacer(Modifier.weight(1f))
                        if (drop === q) {
                            Text("Delete", color = Red, fontSize = 12.sp, modifier = Modifier.clickable { Ft8Log.remove(q); drop = null }.padding(horizontal = 10.dp, vertical = 7.dp))
                            Text("Keep", color = Txt, fontSize = 12.sp, modifier = Modifier.clickable { drop = null }.padding(horizontal = 10.dp, vertical = 7.dp))
                        } else Text("✕", color = Dim, fontSize = 13.sp, modifier = Modifier.clickable { drop = q }.padding(horizontal = 14.dp, vertical = 6.dp))
                    }
                }
            }
        }
    }
}
