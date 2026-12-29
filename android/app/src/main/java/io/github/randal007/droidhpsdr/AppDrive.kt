package io.github.randal007.droidhpsdr

import android.content.Context
import android.content.SharedPreferences
import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import java.util.Locale
import kotlin.math.roundToInt

/** The apps that send, by app_tx.h's numbers (1 = FT8...). WSPR isn't here: it has a power of its own, in watts. */
internal enum class DriveApp(val n: Int, val title: String) {
    FT8(1, "FT8"), JS8(2, "JS8"), PSK(4, "PSK31"), RTTY(5, "RTTY"), OLIVIA(6, "Olivia"), HELL(7, "Hell"), JTTY(8, "JTTY"), SSTV(9, "SSTV"), WINLINK(10, "Winlink"), APRS(11, "APRS")
}

/**
 * Each digital mode's power (Randal, 2026-12-26, picture PL6: "choose to use the ALC code, but we can also choose to use the drive level
 * instead"). Automatic: the radio's drive, and the mode fills it by itself. By hand: a drive of its own, kept here and used by the core
 * only while that mode's over or TUNE goes out (transmit.c TX_APP_DRIVE); the radio's own stays as it is.
 */
internal object AppDrive {
    private const val NUMBERS = 12                    // app_tx.h APP_NUMBERS
    const val TUNE_S = 10                             // transmit.c ends it by itself
    private lateinit var prefs: SharedPreferences
    /** by number: the drive by hand, 1..100 (0: never set), and whether it's used */
    private val drive = IntArray(NUMBERS)
    private val byHand = BooleanArray(NUMBERS)
    val version = mutableIntStateOf(0)
    /** the box, for the app it was opened in */
    var box by mutableStateOf<DriveApp?>(null)
    /** the app that's on the screen */
    var open by mutableStateOf<DriveApp?>(null)
    @Volatile private var sentAt = 0L

    fun init(ctx: Context) {
        if (::prefs.isInitialized) return
        prefs = ctx.getSharedPreferences("appdrive", Context.MODE_PRIVATE)
        DriveApp.entries.forEach { drive[it.n] = prefs.getInt("d${it.n}", 0).coerceIn(0, 100); byHand[it.n] = prefs.getBoolean("h${it.n}", false) && drive[it.n] > 0 }
    }

    fun hand(a: DriveApp) = byHand[a.n]
    /** What this mode goes out with; 0 on the radio's drive is nothing, whatever is set here. */
    fun now(a: DriveApp, radio: Double): Double = if (byHand[a.n] && radio > 0) drive[a.n].toDouble() else radio

    /** The first time it starts from the radio's drive: that must be the real one (the radio runs), and not the 0 of the SWR protection. */
    fun canHand(a: DriveApp) = drive[a.n] > 0 || AppRadio.live() && Tx.v.value[Tx.DRIVE] > 0
    fun setHand(a: DriveApp, on: Boolean) {
        if (on && !canHand(a)) return
        if (on && drive[a.n] == 0) drive[a.n] = Tx.v.value[Tx.DRIVE].roundToInt().coerceIn(1, 100)      // from where it is
        byHand[a.n] = on
        keep(a)
    }
    fun set(a: DriveApp, d: Int) {
        if (byHand[a.n]) { drive[a.n] = d.coerceIn(1, 100); keep(a) } else Tx.set(Tx.DRIVE, d.coerceIn(0, 100).toDouble())
    }
    private fun keep(a: DriveApp) {
        prefs.edit().putInt("d${a.n}", drive[a.n]).putBoolean("h${a.n}", byHand[a.n]).apply()
        version.intValue++
        if (Radio.running) send(a.n)
    }
    private fun value(n: Int) = if (byHand[n]) drive[n] else 0
    private fun send(n: Int) { sentAt = System.currentTimeMillis(); engine.txSet(Tx.APP_DRIVE, n * 1000.0 + value(n)) }

    /** The core forgets them when it stops (another server, a restart): its sum over them says so. The poll's thread. */
    fun poll(sum: Double) {
        if (!::prefs.isInitialized || System.currentTimeMillis() - sentAt < 1000) return
        var h = 0L
        for (n in 1 until NUMBERS) h = (h * 131 + value(n)) % 2147483647L
        if (h != sum.toLong()) for (n in 1 until NUMBERS) send(n)
    }

    /** hz 0: on the dial */
    fun tune(a: DriveApp, hz: Int, on: Boolean) = Tx.set(Tx.APP_TUNE, if (on) a.n * 10000.0 + hz.coerceIn(0, 4000) else 0.0)
}

/** In a mode's top bar: the drive it goes out with, blue when it's its own; a tap opens the box, sending or not. */
@Composable
internal fun DriveTag(a: DriveApp) {
    AppDrive.version.intValue
    val radio = Tx.v.collectAsState().value[Tx.DRIVE]
    val d = AppDrive.now(a, radio)
    Tag("Drive %.0f %%".format(Locale.US, d), if (d <= 0) Amb else if (AppDrive.hand(a)) Acc else Txt, Modifier.clickable { AppDrive.box = a })
}

/** What [a] goes out with now, and the highest since it went on the air: Olivia and Hell go up and down, the amplifier must take the top. */
@Composable
private fun Level(a: DriveApp, big: Boolean, hz: Int, where: String) {
    val v = Tx.v.collectAsState().value
    AppDrive.version.intValue
    val hand = AppDrive.hand(a)
    val radio = v[Tx.DRIVE]
    val d = AppDrive.now(a, radio)
    val onAir = v[Tx.ON_AIR] != 0.0
    val tuning = v[Tx.APP_TUNE] != 0.0
    val top = remember(a) { doubleArrayOf(0.0, 0.0) }
    if (onAir && top[1] == 0.0) top[0] = 0.0
    top[1] = if (onAir) 1.0 else 0.0
    if (onAir) top[0] = maxOf(top[0], v[Tx.FWD])
    var said by remember(a) { mutableStateOf("") }
    var asked by remember { mutableIntStateOf(0) }
    LaunchedEffect(asked) {
        if (asked == 0) return@LaunchedEffect
        delay(1200)
        if (Tx.v.value[Tx.APP_TUNE] == 0.0 && said.isEmpty()) said = Tx.refusal().ifEmpty { "No TUNE now: something else is transmitting" }
    }
    // it ended by itself: high SWR
    val was = remember(a) { booleanArrayOf(false) }
    LaunchedEffect(tuning) { if (was[0] && !tuning) { asked = 0; if (v[Tx.REFUSED] == 9.0) said = Tx.refusal() }; was[0] = tuning }
    // left, another mode picked, or the app closed: no carrier left behind, also when the radio hasn't said yet that it's on (Remote)
    val mine = remember(a) { booleanArrayOf(false) }
    DisposableEffect(a) { onDispose { if (mine[0] || Tx.v.value[Tx.APP_TUNE] != 0.0) AppDrive.tune(a, hz, false) } }
    val moves = !hand || radio > 0          // By hand with the radio's drive at 0: the 0 shown isn't its own
    PowerBar(if (onAir) v[Tx.FWD] else 0.0, top[0], onAir, v[Tx.MAX_W].coerceAtLeast(1.0), big)
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        SmallButton("−", Modifier.width(44.dp), enabled = moves) { AppDrive.set(a, d.roundToInt() - 1) }
        Slider(value = d.toFloat().coerceIn(0f, 100f), valueRange = 0f..100f, onValueChange = { AppDrive.set(a, it.roundToInt()) }, modifier = Modifier.weight(1f).height(34.dp),
            enabled = moves, colors = SliderDefaults.colors(thumbColor = Acc, activeTrackColor = Acc))
        SmallButton("+", Modifier.width(44.dp), enabled = moves) { AppDrive.set(a, d.roundToInt() + 1) }
        Text("%.0f %%".format(Locale.US, d), color = Txt, fontSize = if (big) 20.sp else 17.sp, fontWeight = FontWeight.Bold, textAlign = TextAlign.End, maxLines = 1, modifier = Modifier.width(if (big) 64.dp else 56.dp))
    }
    val line: @Composable () -> Unit = {
        when {
            onAir -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) { AirLine() }
            radio <= 0 -> Text("The radio's drive is at 0, so nothing goes out. Choose Automatic and turn it up.", color = Amb, fontSize = 11.5.sp)
            said.isNotEmpty() -> Text(said, color = Amb, fontSize = 11.5.sp)
            else -> Text("TUNE: a steady carrier $where with this drive, ${AppDrive.TUNE_S} s at most. ${a.title}'s peaks are that strong.", color = Dim, fontSize = 11.sp)
        }
    }
    // while the mode itself sends there's nothing to tune: move the drive and watch the bar
    val button: @Composable (Modifier) -> Unit = { m ->
        if (tuning || !onAir) Btn(if (tuning) "Stop" else "TUNE", Red, tuning || big, m) {
            said = ""
            if (tuning) { asked = 0; AppDrive.tune(a, hz, false) } else AppTx.ready({ said = it }) { mine[0] = true; AppDrive.tune(a, hz, true); asked++ }
        }
    }
    if (big) { line(); button(Modifier.fillMaxWidth()) }
    else Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) { Box(Modifier.weight(1f)) { line() }; button(Modifier.width(96.dp)) }
}

private fun explain(a: DriveApp, hand: Boolean) = if (!hand && !AppDrive.canHand(a)) "By hand starts from the radio's drive: " + if (AppRadio.live()) "turn that up first, it's at 0." else "the radio must run first."
    else if (hand) "A drive of its own, kept for ${a.title}. The other modes stay as they are."
    else "The radio's drive, the same for every mode on Automatic. ${a.title} fills it by itself."

/** The box over the app: Automatic or By hand, the power as it goes out, the drive, TUNE. [hz]: where the mode sends, TUNE's carrier goes there. */
@Composable
internal fun DriveBox(a: DriveApp, hz: Int) {
    DisposableEffect(a) { AppDrive.open = a; onDispose { if (AppDrive.box == a) AppDrive.box = null; if (AppDrive.open == a) AppDrive.open = null } }      // the app closed with it
    if (AppDrive.box != a) return
    val close = { AppDrive.box = null }
    BackHandler(onBack = close)
    HideKeyboard()
    AppDrive.version.intValue
    val hand = AppDrive.hand(a)
    Box(Modifier.fillMaxSize().background(Color(0x66000000)).clickable(interactionSource = null, indication = null, onClick = close), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.padding(top = 48.dp).width(560.dp).glass(16).background(Color(0xF50A0E1A)).clickable(interactionSource = null, indication = null) {}.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("${a.title}'s power", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
                SmallButton("Automatic", on = !hand) { AppDrive.setHand(a, false) }
                SmallButton("By hand", on = hand, enabled = hand || AppDrive.canHand(a)) { AppDrive.setHand(a, true) }
                SmallButton("Close", onClick = close)
            }
            Text(explain(a, hand), color = Dim, fontSize = 11.sp)
            Level(a, false, hz, "at $hz Hz")
        }
    }
}

/** ☰ → Digital drive (Randal, 2026-12-26, picture DL4: "access all the drive levels in one page"): the modes at the left, the picked one's power at the right. */
@Composable
internal fun DrivePage(close: () -> Unit) {
    var a by remember { mutableStateOf(DriveApp.FT8) }
    BackHandler(onBack = close)
    DisposableEffect(a) { AppDrive.open = a; onDispose { if (AppDrive.open == a) AppDrive.open = null } }      // whose drive AppAsk shows
    AppDrive.version.intValue
    val radio = Tx.v.collectAsState().value[Tx.DRIVE]
    val hand = AppDrive.hand(a)
    ProvideTextStyle(TextStyle(lineHeight = 1.25.em)) { Box(Modifier.fillMaxSize()) {
        // behind the page, never round it (a finger's small move would be eaten, and the tap with it)
        Box(Modifier.fillMaxSize().background(Color(0xFF060A12)).pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))) {
            Row(Modifier.fillMaxWidth().height(44.dp).background(Color(0xF7080C16)).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
                Text("‹", color = Dim, fontSize = 26.sp, modifier = Modifier.clickable(onClick = close).padding(horizontal = 6.dp))
                Text("Digital drive", color = Txt, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                Text("WSPR's power is in its own settings, in watts", color = Dim, fontSize = 11.sp, maxLines = 1, modifier = Modifier.weight(1f))
                SmallButton("Close", onClick = close)
            }
            Row(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Column(Modifier.width(250.dp).fillMaxHeight().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    DriveApp.entries.forEach { m ->
                        val own = AppDrive.hand(m)
                        Row(Modifier.fillMaxWidth().height(37.dp).clip(RoundedCornerShape(9.dp)).background(if (m == a) Color(0x2E3FD0FF) else Color(0xFF0F1624)).clickable { a = m }.padding(horizontal = 12.dp),
                            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(if (m == DriveApp.FT8) "FT8 · FT4 · FT2" else m.title, color = if (m == a) Acc else Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.weight(1f))
                            Text(if (own) "by hand" else "automatic", color = Dim, fontSize = 11.sp, maxLines = 1)
                            Text("%.0f %%".format(Locale.US, AppDrive.now(m, radio)), color = if (own) Acc else Dim, fontSize = 14.sp, fontWeight = FontWeight.Bold, textAlign = TextAlign.End, maxLines = 1, modifier = Modifier.width(46.dp))
                        }
                    }
                }
                Column(Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(14.dp)).background(Color(0xFF0F1624)).verticalScroll(rememberScrollState()).padding(14.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(a.title, color = Txt, fontSize = 18.sp, fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
                        SmallButton("Automatic", on = !hand) { AppDrive.setHand(a, false) }
                        SmallButton("By hand", on = hand, enabled = hand || AppDrive.canHand(a)) { AppDrive.setHand(a, true) }
                    }
                    Text(explain(a, hand), color = Dim, fontSize = 11.sp)
                    // no app is open: on the dial, as the radio's own TUNE
                    Level(a, true, 0, "on the dial")
                }
            }
        }
        AppAsk()
    } }
}

@Composable
private fun PowerBar(w: Double, top: Double, onAir: Boolean, max: Double, big: Boolean) {
    Box(Modifier.fillMaxWidth().height(if (big) 48.dp else 36.dp).clip(RoundedCornerShape(8.dp)).background(Color(0x14FFFFFF))) {
        Box(Modifier.fillMaxHeight().fillMaxWidth((w / max).toFloat().coerceIn(0f, 1f)).background(Color(0xFF23894F)))
        if (top > 0.05) Row(Modifier.fillMaxHeight().fillMaxWidth((top / max).toFloat().coerceIn(0.01f, 1f))) { Spacer(Modifier.weight(1f)); Box(Modifier.width(3.dp).fillMaxHeight().background(Color.White)) }
        Row(Modifier.fillMaxSize().padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(if (onAir) "%.1f W".format(Locale.US, w) else "not sending", color = if (onAir) Color.White else Dim, fontSize = if (big) 20.sp else 15.sp, fontWeight = FontWeight.Bold, maxLines = 1, modifier = Modifier.weight(1f))
            if (top > 0.05) Text("${if (onAir) "highest" else "highest last time"} %.1f W".format(Locale.US, top), color = Txt, fontSize = 12.sp, maxLines = 1, modifier = Modifier.widthIn(max = 200.dp))
        }
    }
}
