package io.github.randal007.droidhpsdr

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * ☰ → "Report bug / idea" (Randal, 2026-12-19; pictures RP2 + RP3): a bug report or a feature request, sent on as
 * a GitHub issue. Way A: the app fills in GitHub's new-issue form (.github/ISSUE_TEMPLATE/, field ids = the URL's
 * query parameters) and the person taps Submit there (a free GitHub account); nothing to host, no key in the app.
 * A bug report saves the whole log in Downloads (to attach with the paperclip) and puts its end into the form.
 *
 * GitHub issues are public: [clean] takes addresses, MACs, Tailscale names and the pairing key out of every log.
 */
object Report {
    const val REPO = "https://github.com/randal007/droidHPSDR"
    private const val URL_MAX = 7500   // GitHub refuses much longer new-issue links

    class Logs(val app: String, val appLines: Int, val netcheck: String, val crash: String, val crashWhen: String,
               val server: String?)

    private val mac = Regex("""(?<![\w:])(?:[0-9A-Fa-f]{2}[-:]){5}[0-9A-Fa-f]{2}(?![\w:])""")
    private val ip6 = Regex("""(?<![\w:.])(?:[0-9A-Fa-f]{0,4}:){2,7}[0-9A-Fa-f]{0,4}(?![\w:])""")
    private val ip4 = Regex("""(?<![\w.])\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}(?![\w]|\.\d)""")
    private val tsName = Regex("""\b[\w-]+(?:\.[\w-]+)*\.ts\.net\b""")
    private val key = Regex("""\b[A-Z2-7]{4} ?[A-Z2-7]{4} ?[A-Z2-7]{4} ?[A-Z2-7]{4}\b""")

    private val qrz = Regex("""\b[0-9A-Za-z]{4}(?:-[0-9A-Za-z]{4}){3}\b""")       // QRZ's; it isn't in any log, but if it ever were

    /** What may not be public, out: addresses (not 127.x, 0.0.0.0, 255.x or the HL2's link-local 169.254.x),
     *  MACs, Tailscale names, the pairing key (16 letters A-Z, 2-7, the way the server shows it). */
    fun clean(s: String): String {
        var t = mac.replace(s, "[mac]")
        t = ip6.replace(t) { m -> if (m.value.contains("::") || m.value.count { it == ':' } >= 5) "[address]" else m.value }
        t = ip4.replace(t) { m ->
            val v = m.value
            if (v.startsWith("127.") || v == "0.0.0.0" || v.startsWith("255.") || v.startsWith("169.254.")) v else "[address]"
        }
        t = tsName.replace(t, "[host]")
        return qrz.replace(key.replace(t, "[key]"), "[key]")
    }

    /** Android keeps no stack trace of a Kotlin crash (ApplicationExitInfo only has a line): written here instead. */
    fun keepCrashes(ctx: Context) {
        val f = java.io.File(ctx.filesDir, "last-crash.txt")
        val was = Thread.getDefaultUncaughtExceptionHandler()
        if (was is CrashKeeper) return
        Thread.setDefaultUncaughtExceptionHandler(CrashKeeper(f, was))
    }

    private class CrashKeeper(val f: java.io.File, val next: Thread.UncaughtExceptionHandler?) : Thread.UncaughtExceptionHandler {
        override fun uncaughtException(t: Thread, e: Throwable) {
            runCatching { f.writeText("thread ${t.name}\n${e.stackTraceToString()}".take(40_000)) }
            next?.uncaughtException(t, e)
        }
    }

    /** The app's recent log (logcat shows an app only its own lines: this run and, if still kept, the one before, so a
     *  crash's last lines are there), the link check, the last crash, the server's (Remote). */
    fun collect(ctx: Context): Logs {
        val app = runCatching {
            val p = ProcessBuilder("logcat", "-d", "-v", "time", "-t", "4000")
                .redirectErrorStream(true).start()
            p.inputStream.bufferedReader().readText().also { p.waitFor() }
        }.getOrDefault("(the log couldn't be read)")
        val net = runCatching { java.io.File(ctx.filesDir, "netcheck.log").readText().takeLast(30_000) }.getOrDefault("")
        var crash = ""
        var crashWhen = ""
        runCatching {
            val am = ctx.getSystemService(ActivityManager::class.java)
            am.getHistoricalProcessExitReasons(ctx.packageName, 0, 10).firstOrNull {
                it.reason == ApplicationExitInfo.REASON_CRASH || it.reason == ApplicationExitInfo.REASON_CRASH_NATIVE ||
                    it.reason == ApplicationExitInfo.REASON_ANR
            }?.let { e ->
                crashWhen = SimpleDateFormat("MM-dd HH:mm", Locale.US).format(Date(e.timestamp))
                val kind = when (e.reason) {
                    ApplicationExitInfo.REASON_CRASH -> "crash"
                    ApplicationExitInfo.REASON_CRASH_NATIVE -> "native crash"
                    else -> "not responding (ANR)"
                }
                val trace = when (e.reason) {
                    // Kotlin: our own file, if written within a minute of it
                    ApplicationExitInfo.REASON_CRASH -> java.io.File(ctx.filesDir, "last-crash.txt").takeIf {
                        it.exists() && kotlin.math.abs(it.lastModified() - e.timestamp) < 60_000 }?.readText() ?: ""
                    // native: Android 12+ gives a tombstone in protobuf, not text; its last log lines are in the app log
                    ApplicationExitInfo.REASON_CRASH_NATIVE -> "(the backtrace: the app's log above has the crash's last lines)"
                    else -> runCatching { e.traceInputStream?.bufferedReader()?.readText()?.take(40_000) }.getOrNull() ?: ""
                }
                crash = "$crashWhen $kind: ${e.description ?: ""}\n$trace"
            }
        }
        val server = (Engines.current as? RemoteEngine)?.serverLog()
        return Logs(clean(app), app.count { it == '\n' }, clean(net), clean(crash), crashWhen, server?.let { clean(it) })
    }

    fun setup(ctx: Context, st: Status): String {
        val v = runCatching { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName }.getOrNull() ?: "?"
        val link = if (Remote.selected.value) "Remote" else "Direct, ${st.network.ifEmpty { "-" }}"
        val radio = if (st.phase == Phase.RUNNING) "${st.sampleRate / 1000} kHz" else st.phase.name.lowercase()
        return "DroidHPSDR $v (${BuildConfig.GIT}) · ${Build.MANUFACTURER} ${Build.MODEL} · Android ${Build.VERSION.RELEASE} · $link · $radio"
    }

    /** The whole report for the file in Downloads. */
    fun file(setup: String, l: Logs, app: Boolean, net: Boolean, crash: Boolean, server: Boolean): String = buildString {
        append("DroidHPSDR bug report log, ${SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US).format(Date())}\n$setup\n")
        append("Addresses, MACs and keys were taken out by the app.\n")
        if (app) append("\n== This app's log (recent) ==\n${l.app}\n")
        if (net && l.netcheck.isNotEmpty()) append("\n== Link check log ==\n${l.netcheck}\n")
        if (crash && l.crash.isNotEmpty()) append("\n== Last crash ==\n${l.crash}\n")
        if (server && l.server != null) append("\n== The server's log ==\n${l.server}\n")
    }

    fun save(ctx: Context, name: String, text: String): Boolean = runCatching {
        val v = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, "text/plain")
            put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
        }
        val uri = ctx.contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v) ?: return false
        ctx.contentResolver.openOutputStream(uri)?.use { it.write(text.toByteArray()) } ?: return false
        true
    }.getOrDefault(false)

    /** GitHub's new-issue form, filled in; the log's end as much as fits. If the person's own text is too long for
     *  a link (review 2026-12-19), it's cut and the second value is true: the whole text is then on the clipboard. */
    /** The link that opens a new issue with everything filled in. One body= text under the form's headings, not the
     *  form's per-box parameters: GitHub dropped "what" and "steps" from those on Randal's phone (2026-12-19) while it
     *  kept the others, and body= on a plain issue has worked for years. hasLog: the log's end fitted. */
    class Link(val url: String, val cut: Boolean, val hasLog: Boolean)

    fun url(bug: Boolean, title: String, what: String, steps: String, setup: String, logTail: String): Link {
        fun body(w: String, s: String, tail: String) = buildString {
            append(if (bug) "### What happened\n\n" else "### What it should do, and what you'd use it for\n\n").append(w.trim()).append("\n\n")
            if (bug) append("### How to make it happen\n\n").append(s.trim().ifEmpty { "_No response_" }).append("\n\n")
            append("### Setup\n\n").append(setup).append("\n\n")
            if (bug) {
                append("### Log (the end of it)\n\n")
                if (tail.isNotEmpty()) append("```text\n").append(tail).append("\n```\n\n")
                else append(if (logTail.isBlank()) "_None in the link_\n\n" else "_No room in the link_\n\n")
                append("_The whole log, if attached: DroidHPSDR-log-....txt (saved in the phone's Downloads)._\n")
            }
        }
        fun build(t: String, w: String, s: String, tail: String): String = Uri.parse("$REPO/issues/new").buildUpon().apply {
            appendQueryParameter("title", t)
            appendQueryParameter("labels", if (bug) "bug" else "enhancement")   // GitHub keeps it only for people who can triage
            appendQueryParameter("body", body(w, s, tail))
        }.build().toString()
        var lines = logTail.lines().takeLast(60)
        var u = build(title, what, steps, lines.joinToString("\n"))
        while (u.length > URL_MAX && lines.isNotEmpty()) { lines = lines.drop(maxOf(1, lines.size / 4)); u = build(title, what, steps, lines.joinToString("\n")) }
        if (u.length <= URL_MAX) return Link(u, false, bug && lines.joinToString("\n").isNotBlank())
        // the person's own text is too long: cut it (the title too, past 200), then give the log's end back what room is left
        val cut = " … (cut: too long for the link, the whole text is pasted below)"
        val t = title.take(200); var w = what; var s = steps
        fun at(tail: String) = build(t, if (w.length < what.length) w + cut else w,
            if (s.isEmpty()) "" else if (s.length < steps.length) s + cut else s, tail)
        u = at("")
        while (u.length > URL_MAX && (w.length > 40 || s.isNotEmpty())) {
            if (s.length > w.length || w.length <= 40) s = if (s.length > 40) s.take(s.length * 3 / 4) else "" else w = w.take(w.length * 3 / 4)
            u = at("")
        }
        var back = if (logTail.isBlank()) emptyList() else logTail.lines().takeLast(60)
        var fit = false
        while (back.isNotEmpty()) {
            val v = at(back.joinToString("\n"))
            if (v.length <= URL_MAX) { u = v; fit = true; break }
            back = back.drop(maxOf(1, back.size / 4))
        }
        return Link(u, true, bug && fit)
    }
}

@Composable
private fun Field(label: String, value: String, hint: String, minH: Int, onChange: (String) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Label(label)
        Box(
            Modifier.fillMaxWidth().heightIn(min = minH.dp).clip(RoundedCornerShape(10.dp)).background(Color(0xFF0B1120))
                .border(1.dp, Color(0x1FFFFFFF), RoundedCornerShape(10.dp)).padding(horizontal = 10.dp, vertical = 7.dp),
        ) {
            if (value.isEmpty()) Text(hint, color = Dim.copy(alpha = 0.55f), fontSize = 13.sp)
            BasicTextField(
                value = value, onValueChange = { onChange(it.take(4000)) },
                textStyle = TextStyle(color = Txt, fontSize = 13.sp, lineHeight = 18.sp),
                cursorBrush = SolidColor(Acc),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun Check(on: Boolean, label: String, sub: String, enabled: Boolean = true, set: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().height(28.dp).clickable(enabled = enabled) { set(!on) },
        horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(17.dp).clip(RoundedCornerShape(4.dp))
                .background(if (on && enabled) Acc else Color.Transparent)
                .border(1.5.dp, if (on && enabled) Acc else Dim, RoundedCornerShape(4.dp)),
            contentAlignment = Alignment.Center,
        ) { if (on && enabled) Text("✓", color = Color(0xFF04101A), fontSize = 11.sp, fontWeight = FontWeight.Bold) }
        Text(label, color = if (enabled) Txt else Dim, fontSize = 12.sp)
        Text(sub, color = Dim, fontSize = 10.sp)
    }
}

/** The page (RP3; RP6 after Continue on a bug report). */
@Composable
internal fun ReportSheet(close: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val st by Radio.status.collectAsState()
    val remote by Remote.selected.collectAsState()
    var bug by remember { mutableStateOf(true) }
    var title by remember { mutableStateOf("") }
    var what by remember { mutableStateOf("") }
    var steps by remember { mutableStateOf("") }
    var logs by remember { mutableStateOf<Report.Logs?>(null) }
    var useApp by remember { mutableStateOf(true) }
    var useNet by remember { mutableStateOf(true) }
    var useCrash by remember { mutableStateOf(true) }
    var useServer by remember { mutableStateOf(true) }
    var saved by remember { mutableStateOf<String?>(null) }   // RP6: the file's name ("" couldn't be saved, "-" none: a feature, or no log picked)
    var url by remember { mutableStateOf("") }
    var hasLog by remember { mutableStateOf(false) }
    var cut by remember { mutableStateOf(false) }   // the person's text was too long for the link: whole on the clipboard
    fun clip(text: String) {
        val cm = ctx.getSystemService(android.content.ClipboardManager::class.java)
        cm?.setPrimaryClip(android.content.ClipData.newPlainText("DroidHPSDR report", text))
    }
    LaunchedEffect(Unit) { logs = withContext(Dispatchers.IO) { Report.collect(ctx) } }
    val setup = Report.setup(ctx, st)
    val open = { runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }; close() }

    saved?.let { name ->   // RP6
        SheetTitle("Almost there")
        Text(if (name == "-") "GitHub opens with your ${if (bug) "report" else "request"} filled in."
             else if (hasLog) "GitHub opens with your report filled in, and the end of the log."
             else "GitHub opens with your report filled in (no room in the link for the log's end).", color = Txt, fontSize = 13.sp)
        if (cut) Text("Your text was too long for the link, so it's cut there. The whole text is copied: paste it into the box on GitHub.",
            color = Amb, fontSize = 12.sp)
        if (name == "-") Text("On GitHub, tap Submit.", color = Txt, fontSize = 13.sp)
        else if (name.isNotEmpty()) {
            Text("The whole log is saved in Downloads as", color = Txt, fontSize = 13.sp)
            Text(name, color = Acc, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
            Text((if (hasLog) "Attach the log file if you can: it has the whole log, and the end is already in the report. "
                  else "Please attach the log file: it's the only copy of the log this time. ") +
                "On GitHub, tap the paperclip (\"attach files\") under the text box and pick it, then Submit.", color = Txt, fontSize = 13.sp)
        } else {
            Text(if (hasLog) "The log file couldn't be saved: the end of it is in the report anyway."
                 else "The log file couldn't be saved, and there was no room for it in the link: no log goes with this one.",
                color = Amb, fontSize = 12.sp)
            Text("On GitHub, tap Submit.", color = Txt, fontSize = 13.sp)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SmallButton("Cancel", Modifier.weight(1f)) { close() }
            SmallButton("Open GitHub ›", Modifier.weight(2f), on = true) { open() }
        }
        return
    }

    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        SheetTitle("Report a bug or ask for a feature")
        Text("needs a free GitHub account", color = Dim, fontSize = 10.sp)
    }
    Seg(listOf("Bug report", "Feature request"), if (bug) 0 else 1, h = 32) { bug = it == 0 }
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Column(Modifier.weight(1.1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Field("TITLE", title, if (bug) "e.g. Waterfall leans while I drag" else "e.g. A button to swap VFO A and B", 30) { title = it.replace('\n', ' ').take(200) }
            Field(if (bug) "WHAT HAPPENED" else "WHAT IT SHOULD DO, AND WHAT YOU'D USE IT FOR",
                what, if (bug) "What you saw, and what you expected" else "", 60) { what = it }
            if (bug) Field("HOW TO MAKE IT HAPPEN (IF YOU KNOW)", steps, "The steps; \"it happened once\" is fine", 30) { steps = it }
        }
        if (bug) Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Label("SENT WITH IT")
            val l = logs
            if (l == null) Text("Reading the logs…", color = Dim, fontSize = 12.sp)
            else {
                Check(useApp, "This app's log", "%,d lines, recent".format(l.appLines)) { useApp = it }
                Check(useNet && l.netcheck.isNotEmpty(), "Link check log", if (l.netcheck.isEmpty()) "none yet" else "", l.netcheck.isNotEmpty()) { useNet = it }
                Check(useCrash && l.crash.isNotEmpty(), "Last crash", if (l.crash.isEmpty()) "none" else l.crashWhen, l.crash.isNotEmpty()) { useCrash = it }
                if (remote) Check(useServer && l.server != null, "The server's log",
                    if (l.server == null) "the server didn't send it" else "", l.server != null) { useServer = it }
                Label("LOG, END OF IT")
                Text(
                    l.app.lines().filter { it.isNotBlank() }.takeLast(6).joinToString("\n") { it.take(90) },
                    color = Color(0xFF9FB0C8), fontSize = 9.5.sp, lineHeight = 13.sp, fontFamily = FontFamily.Monospace, maxLines = 6,
                    modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Color(0xFF060A14))
                        .border(1.dp, Line, RoundedCornerShape(10.dp)).padding(horizontal = 8.dp, vertical = 5.dp),
                )
                Text("Addresses and keys are taken out ([address]): a GitHub issue is public.", color = Dim, fontSize = 10.sp)
            }
        }
    }
    val ready = title.isNotBlank() && what.isNotBlank() && (!bug || logs != null)
    SmallButton(if (ready) "Continue on GitHub ›" else "Continue on GitHub › (a title and what ${if (bug) "happened" else "it should do"} first)",
        Modifier.fillMaxWidth(), on = ready, enabled = ready) {
        val l = logs
        if (!bug || l == null) {
            val k = Report.url(false, title, what, "", setup, "")
            url = k.url; hasLog = false
            if (k.cut) { cut = true; clip(what); saved = "-" } else open()   // "-": a feature request has no file
        } else scope.launch {
            // "-": no log was picked, so the last screen says nothing about a log or a file (none is saved)
            val picked = useApp || (useNet && l.netcheck.isNotEmpty()) || (useCrash && l.crash.isNotEmpty()) ||
                (useServer && remote && l.server != null)
            val text = Report.file(setup, l, useApp, useNet, useCrash, useServer && remote)
            val name = "DroidHPSDR-log-${SimpleDateFormat("yyyy-MM-dd-HHmm", Locale.US).format(Date())}.txt"
            val ok = picked && withContext(Dispatchers.IO) { Report.save(ctx, name, text) }
            val tail = buildString {
                if (useCrash && l.crash.isNotEmpty()) append("Last crash: ${l.crash.lineSequence().first()}\n")
                if (useApp) append(l.app.lines().filter { it.isNotBlank() }.takeLast(60).joinToString("\n"))
            }
            val k = Report.url(true, title, what, steps, setup, tail)
            url = k.url; hasLog = k.hasLog
            if (k.cut) { cut = true; clip(what + if (steps.isNotBlank()) "\n\nHow to make it happen:\n$steps" else "") }
            saved = if (!picked) "-" else if (ok) name else ""
        }
    }
    Text("$setup · goes in too", color = Dim, fontSize = 10.sp)
}
