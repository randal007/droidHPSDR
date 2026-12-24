// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.media.MediaMuxer
import android.media.MediaPlayer
import android.util.Log
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.ByteBuffer
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs
import kotlin.math.log10

/**
 * The Recorder: what you hear (recorder.c: 24 kHz mono, not the AF volume), as an .m4a on the phone, 48 kbit/s: 22 MB an hour. It goes on
 * under other apps and with the screen off, until you stop it. While it records it's a raw .aac that is whole at any moment: after a
 * crash or an empty battery the next start makes an .m4a of what there is. Main thread; writing and encoding on its own.
 */
internal object Recorder {
    class Rec(val file: File) {
        val name: String get() = file.nameWithoutExtension
        val at = file.lastModified()
        val bytes = file.length()
    }
    /** When it began (ms, 0: not recording), and how loud it is now, 0..1. */
    val since = MutableStateFlow(0L)
    val level = MutableStateFlow(0f)
    /** The Recorder's own screen is open. */
    val open = MutableStateFlow(false)
    val list = MutableStateFlow<List<Rec>>(emptyList())
    val note = MutableStateFlow("" to 0L)
    private lateinit var dir: File
    @Volatile private var going: Thread? = null
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    fun init(ctx: Context) {
        if (::dir.isInitialized) return
        dir = File(ctx.filesDir, "rec").apply { mkdirs() }
        Thread({ left(); main.post { look() } }, "rec-left").apply { isDaemon = true }.start()
    }
    fun say(t: String) { note.value = t to System.currentTimeMillis() }
    fun look() { list.value = dir.listFiles { f -> f.name.endsWith(".m4a") }?.map { Rec(it) }?.sortedByDescending { it.at } ?: emptyList() }

    fun start() {
        if (going != null) return
        if (!Radio.running) { say("The radio isn't running"); return }
        if (engine !== Native && !Radio.phoneAudio.value) { say("In Remote it records what this phone plays: switch PHONE on first"); return }
        if (dir.usableSpace < 200_000_000) { say("The phone is nearly full: nothing recorded"); return }
        val name = "${DateTimeFormatter.ofPattern("yyyy-MM-dd HH.mm.ss", Locale.US).format(LocalDateTime.now())}  ${"%.3f".format(Locale.US, Radio.freq.value / 1e6)} ${Modes.name(Radio.status.value.shown)}"
        since.value = System.currentTimeMillis()
        Native.recOn(true)
        val part = File(dir, "$name.aac")
        going = Thread({
            val bad = try { write(part); "" } catch (e: Exception) { Log.e("droidHPSDR", "recorder: $e"); "The recording stopped: ${e.message}" }      // the codec's own, and the disk's
            Native.recOn(false)
            val ok = whole(part)
            main.post {
                going = null
                since.value = 0
                level.value = 0f
                look()
                say(bad.ifEmpty { if (ok) "Kept: ${part.nameWithoutExtension}" else "Nothing was heard, so nothing was kept" })
            }
        }, "recorder").apply { start() }
    }
    fun stop() { asked = true }
    @Volatile private var asked = false

    private fun write(to: File) {
        asked = false
        val f = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, RATE, 1)
        f.setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
        f.setInteger(MediaFormat.KEY_BIT_RATE, 48_000)
        val c = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC)
        try {
            c.configure(f, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            c.start()
            FileOutputStream(to).use { out ->
                val x = ShortArray(2048)
                val info = MediaCodec.BufferInfo()
                var given = 0L
                var end = false
                var checked = 0L
                val gains = ArrayDeque<Pair<Long, Float>>()        // from when, the one wanted
                while (true) {
                    if (!end) {
                        // in Remote the server's AF volume is in the sound: out again
                        val g = if (engine === Native) 1f else Math.pow(10.0, -Radio.volumeDb.value / 20).toFloat()
                        // the slider pulled down: what's still on its way was made louder, so the gain goes up half a second later
                        val t = System.currentTimeMillis()
                        if (gains.lastOrNull()?.second != g) gains.addLast(t to g)
                        while (gains.size > 1 && t - gains[1].first > 500) gains.removeFirst()
                        Native.recGain(gains.minOf { it.second })
                        val n = Native.recTake(x)
                        if (n > 0) {
                            level.value = (1 + log10(maxOf(1e-3f, (0 until n).maxOf { abs(x[it].toInt()) } / 32768f)) / 3)
                            var at = 0
                            while (at < n) {
                                val i = c.dequeueInputBuffer(20_000)
                                if (i < 0) { drain(c, info, out); continue }
                                val b = c.getInputBuffer(i)!!.order(java.nio.ByteOrder.nativeOrder()).asShortBuffer()
                                val k = minOf(n - at, b.remaining())
                                b.put(x, at, k)
                                c.queueInputBuffer(i, 0, 2 * k, given * 1_000_000 / RATE, 0)
                                given += k
                                at += k
                            }
                        } else if (asked) {
                            val i = c.dequeueInputBuffer(20_000)
                            if (i >= 0) { c.queueInputBuffer(i, 0, 0, given * 1_000_000 / RATE, MediaCodec.BUFFER_FLAG_END_OF_STREAM); end = true }
                        } else Thread.sleep(60)
                    }
                    if (drain(c, info, out)) break
                    if (System.currentTimeMillis() - checked > 10_000) { checked = System.currentTimeMillis(); if (dir.usableSpace < 100_000_000) throw IOException("the phone is full") }
                }
            }
            c.stop()
        } finally { c.release() }
    }
    /** What's encoded, each piece with an ADTS header in front; true: that was the last. */
    private fun drain(c: MediaCodec, info: MediaCodec.BufferInfo, out: FileOutputStream): Boolean {
        while (true) {
            val i = c.dequeueOutputBuffer(info, 0)
            if (i == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) continue
            if (i < 0) return false
            if (info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
                val b = c.getOutputBuffer(i)!!
                val n = info.size + 7
                val a = ByteArray(n)
                // MPEG-4 AAC-LC, 24 kHz (index 6), one channel
                a[0] = 0xFF.toByte(); a[1] = 0xF1.toByte(); a[2] = ((1 shl 6) or (6 shl 2)).toByte(); a[3] = ((1 shl 6) or (n shr 11)).toByte()
                a[4] = (n shr 3).toByte(); a[5] = (((n and 7) shl 5) or 0x1F).toByte(); a[6] = 0xFC.toByte()
                b.position(info.offset)
                b.get(a, 7, info.size)
                out.write(a)
            }
            c.releaseOutputBuffer(i, false)
            if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) return true
        }
    }
    /** The .aac as an .m4a (which players can jump about in), and the .aac gone. false: there was nothing in it. */
    private fun whole(part: File): Boolean {
        val to = File(dir, part.nameWithoutExtension + ".m4a")
        val tmp = File(dir, part.nameWithoutExtension + ".tmp")
        val ex = MediaExtractor()
        try {
            if (part.length() < 1000) { part.delete(); return false }
            ex.setDataSource(part.path)
            ex.selectTrack(0)
            val m = MediaMuxer(tmp.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            try {
                val t = m.addTrack(ex.getTrackFormat(0))
                m.start()
                val b = ByteBuffer.allocate(1 shl 16)
                val info = MediaCodec.BufferInfo()
                var k = 0L
                while (true) {
                    val n = ex.readSampleData(b, 0)
                    if (n < 0) break
                    info.set(0, n, k++ * 1024 * 1_000_000 / RATE, MediaCodec.BUFFER_FLAG_KEY_FRAME)
                    m.writeSampleData(t, b, info)
                    ex.advance()
                }
                m.stop()
            } finally { m.release() }
            if (!tmp.renameTo(to)) throw IOException("rename")
            to.setLastModified(part.lastModified())
            part.delete()
            return true
        } catch (e: Exception) { Log.e("droidHPSDR", "recorder: ${part.name}: $e"); tmp.delete(); return false }       // the .aac stays: tried again at the next start
        finally { ex.release() }
    }
    private fun left() { dir.listFiles { f -> f.name.endsWith(".tmp") }?.forEach { it.delete() }; dir.listFiles { f -> f.name.endsWith(".aac") }?.filter { it.length() > 0 }?.forEach { whole(it) } }

    fun rename(r: Rec, name: String): Boolean {
        val n = name.map { if (it in "/\\:*?\"<>|" || it < ' ') '-' else it }.joinToString("").trim().take(80)
        val to = File(dir, "$n.m4a")
        if (n.isEmpty() || to.exists() || !r.file.renameTo(to)) return false
        look()
        return true
    }
    fun delete(r: Rec) { r.file.delete(); look() }

    private val lengths = HashMap<String, Int>()
    /** Seconds; read from the file once. Not on the main thread. */
    fun seconds(r: Rec): Int = synchronized(lengths) { lengths["${r.file.name}|${r.bytes}"] } ?: run {
        val m = MediaMetadataRetriever()
        val s = try { m.setDataSource(r.file.path); (m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0L) / 1000 } catch (_: RuntimeException) { 0L } finally { m.release() }
        synchronized(lengths) { lengths["${r.file.name}|${r.bytes}"] = s.toInt() }
        s.toInt()
    }
    private const val RATE = 24000
}

private val RecC = Color(0xFFFF4D4D)
internal fun clock(s: Int) = if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)

/** While it records: how long, on the radio's screen, a tap stops it; over a sheet or an app only a dot, in nobody's way. */
@Composable
internal fun BoxScope.RecMark(over: Boolean) {
    val since by Recorder.since.collectAsState()
    if (since == 0L || Recorder.open.collectAsState().value) return
    if (over) { Box(Modifier.align(Alignment.TopCenter).padding(top = 3.dp).size(8.dp).clip(CircleShape).background(RecC)); return }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { now = System.currentTimeMillis(); delay(500) } }
    Row(Modifier.align(Alignment.TopEnd).padding(top = 84.dp, end = 12.dp).clip(RoundedCornerShape(9.dp)).background(Color(0xD90A0E1A)).border(1.dp, RecC.copy(alpha = 0.6f), RoundedCornerShape(9.dp)).clickable { Recorder.stop() }.padding(horizontal = 12.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        Box(Modifier.size(9.dp).clip(CircleShape).background(RecC.copy(alpha = if (now / 500 % 2 == 0L) 1f else 0.35f)))
        Text("${clock(((now - since) / 1000).toInt().coerceAtLeast(0))} · stop", color = Txt, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
internal fun RecorderScreen(close: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val since by Recorder.since.collectAsState()
    val level by Recorder.level.collectAsState()
    val list by Recorder.list.collectAsState()
    val note by Recorder.note.collectAsState()
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var edit by remember { mutableStateOf<Recorder.Rec?>(null) }
    // one at a time
    var on by remember { mutableStateOf<Recorder.Rec?>(null) }
    val player = remember { arrayOfNulls<MediaPlayer>(1) }
    var at by remember { mutableFloatStateOf(0f) }
    var paused by remember { mutableStateOf(false) }
    fun stop() { player[0]?.release(); player[0] = null; on = null; Native.recPlay(false) }
    fun play(r: Recorder.Rec) {
        stop()
        val p = MediaPlayer()
        try {
            p.setDataSource(r.file.path)
            p.prepare()
            p.setOnCompletionListener { stop() }
            p.start()
            player[0] = p; on = r; paused = false; at = 0f
            Native.recPlay(true)
        } catch (_: IOException) { p.release(); Recorder.say("It can't be played") }
    }
    DisposableEffect(Unit) { Recorder.look(); Recorder.open.value = true; onDispose { Recorder.open.value = false; Native.recPlay(false); player[0]?.release(); player[0] = null } }
    LaunchedEffect(Unit) { while (true) { now = System.currentTimeMillis(); player[0]?.let { at = it.currentPosition.toFloat() / maxOf(1, it.duration) }; delay(100) } }
    var out by remember { mutableStateOf<Recorder.Rec?>(null) }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("audio/mp4")) { uri ->
        val r = out
        if (uri != null && r != null) scope.launch {
            Recorder.say(try { withContext(Dispatchers.IO) { (ctx.contentResolver.openOutputStream(uri, "wt") ?: throw IOException("no file")).use { o -> r.file.inputStream().use { it.copyTo(o) } } }; "Saved" } catch (e: Exception) { "Not saved: ${e.message}" })
        }
    }
    BackHandler(onBack = close)
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
                Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
                AppIcon("rec")
                Text("Recorder", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                Spacer(Modifier.weight(1f))
                if (now - note.second < 8000) Text(note.first, color = Amb, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Row(Modifier.fillMaxWidth().height(84.dp).background(Color(0xFF0B101C)).padding(horizontal = 18.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(18.dp)) {
                Box(Modifier.size(58.dp).clip(CircleShape).background(Color(0xFF1B202B)).border(2.dp, Color(0x59FFFFFF), CircleShape).clickable { if (since == 0L) { stop(); Recorder.start() } else Recorder.stop() }, contentAlignment = Alignment.Center) {
                    Box(Modifier.size(if (since == 0L) 40.dp else 24.dp).clip(if (since == 0L) CircleShape else RoundedCornerShape(5.dp)).background(RecC))
                }
                val silent = Radio.volumeDb.collectAsState().value <= -39.5
                if (silent && since == 0L) Text("The AF slider is at its bottom: the receiver is silent, and so is a recording. A little up is enough.", color = Amb, fontSize = 12.5.sp)
                else if (since == 0L) Text("Records what you hear, also under other apps and with the screen off. How far up the AF slider is doesn't matter.", color = Dim, fontSize = 12.5.sp)
                else {
                    Text(clock(((now - since) / 1000).toInt().coerceAtLeast(0)), color = Txt, fontSize = 26.sp, fontWeight = FontWeight.SemiBold)
                    if (silent) Text("The AF slider is at its bottom: silence is recorded", color = Amb, fontSize = 12.5.sp, modifier = Modifier.weight(1f))
                    else Box(Modifier.weight(1f).height(10.dp).clip(RoundedCornerShape(5.dp)).background(Color(0x1AFFFFFF))) { Box(Modifier.fillMaxHeight().fillMaxWidth(level.coerceIn(0f, 1f)).background(if (level > 0.97f) RecC else Grn)) }
                    Text("${"%.3f".format(Locale.US, Radio.freq.collectAsState().value / 1e6)} MHz", color = Dim, fontSize = 13.sp)
                }
            }
            if (list.isEmpty()) Text("No recordings yet.", color = Dim, fontSize = 12.5.sp, modifier = Modifier.padding(18.dp))
            LazyColumn(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                items(list, key = { it.file.name }) { r ->
                    val mine = on?.file == r.file
                    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(if (mine) Color(0xFF14202F) else Color(0xFF0D1320))) {
                        Row(Modifier.fillMaxWidth().height(44.dp).clickable { if (!mine) play(r) else player[0]?.let { if (paused) it.start() else it.pause(); paused = !paused; Native.recPlay(!paused) } }.padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text(if (mine && !paused) "❚❚" else "▶", color = if (mine) Acc else Grn, fontSize = 13.sp, modifier = Modifier.width(34.dp))
                            Text(r.name, color = Txt, fontSize = 13.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                            var len by remember { mutableStateOf(-1) }
                            LaunchedEffect(r) { len = withContext(Dispatchers.IO) { Recorder.seconds(r) } }
                            Text(if (len >= 0) clock(len) else "", color = Dim, fontSize = 12.5.sp, modifier = Modifier.width(64.dp))
                            Text("%.1f MB".format(Locale.US, r.bytes / 1e6), color = Dim, fontSize = 12.sp, modifier = Modifier.width(70.dp))
                            Text("more", color = Dim, fontSize = 12.sp, modifier = Modifier.clickable { edit = r }.padding(horizontal = 16.dp, vertical = 13.dp))
                        }
                        if (mine) Slider(at.coerceIn(0f, 1f), { v -> at = v; player[0]?.let { it.seekTo((v * it.duration).toLong(), MediaPlayer.SEEK_CLOSEST) } }, modifier = Modifier.fillMaxWidth().height(34.dp).padding(horizontal = 16.dp))
                    }
                }
            }
        }
        edit?.let { r ->
            var name by remember(r) { mutableStateOf(r.name) }
            var sure by remember(r) { mutableStateOf(false) }
            Page("Recording", { edit = null }, 640) {
                SpotField("Name", name, clean = { it.take(80) }, live = true) { name = it }
                if (name.trim() != r.name) Btn("Rename", RecC, true, Modifier.fillMaxWidth()) { stop(); if (Recorder.rename(r, name)) edit = null else Recorder.say("Not renamed: is there one with that name already?") }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Btn("Share", RecC, false, Modifier.weight(1f)) { if (!shareFile(ctx, r.file, "audio/mp4")) Recorder.say("It can't be shared") }
                    Btn("Save a copy", RecC, false, Modifier.weight(1f)) { out = r; export.launch(r.file.name) }
                    if (sure) Btn("Really delete", Red, true, Modifier.weight(1f)) { if (on?.file == r.file) stop(); Recorder.delete(r); edit = null } else Btn("Delete", RecC, false, Modifier.weight(1f)) { sure = true }
                }
            }
        }
    } }
}
