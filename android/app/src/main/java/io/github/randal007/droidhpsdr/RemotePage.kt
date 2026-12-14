// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.concurrent.thread

/**
 * Discovery's top switch (picture B1, Randal's pick 2026-12-13): Direct, the radio on this phone's cable or
 * WiFi as before, or Remote, through the shack PC. Changing it stops whatever runs now.
 */
@Composable
internal fun DirectRemoteSwitch(st: Status, onStop: () -> Unit) {
    val remote by Remote.selected.collectAsState()
    Seg(listOf("Direct: the radio on this phone's cable or WiFi", "Remote: through the shack PC"), if (remote) 1 else 0) {
        val want = it == 1
        if (want == remote) return@Seg
        if (st.phase == Phase.DEMO || Radio.playback.value) Radio.stopDemo()
        if (st.phase != Phase.IDLE && st.phase != Phase.DEMO) onStop()
        Remote.select(want)
        if (!want) thread(name = "remote-off") { Remote.disconnect() }   // hang up; the screens go back to the phone's own engine
    }
}

/** Discovery's Remote half (B1): the server's addresses and key on the left, the connection on the right. */
@Composable
internal fun RemotePage(st: Status, onStart: () -> Unit, onStop: () -> Unit) {
    val home by Remote.home.collectAsState()
    val away by Remote.away.collectAsState()
    val key by Remote.key.collectAsState()
    val port by Remote.port.collectAsState()
    val msg by Remote.msg.collectAsState()
    val ctx = LocalContext.current
    val busy = st.phase == Phase.RUNNING || st.phase == Phase.CONNECTING || st.phase == Phase.PREPARING
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Label("THE SERVER")
            TextRow("Home address", home, "192.168.1.20") { Remote.setHome(it) }
            TextRow("Away (Tailscale)", away, "100.x.y.z") { Remote.setAway(it) }
            KeyRow(key) { Remote.setKey(it) }
            Text(
                "The phone tries the home address first, then Tailscale." +
                    if (port != RemoteEngine.PORT) " Port $port." else "",
                color = Dim, fontSize = 11.sp,
            )
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Label("THE RADIO")
            MsgCard(if (busy || msg.tone != Remote.Tone.GREEN) msg else Remote.Msg(Remote.Tone.GREY, "Not connected"))
            Label("WATERFALL OVER THE LINK")
            QualitySeg()
            Text("Full is what you see on a cable. Light saves mobile data: a blurrier, slower waterfall.",
                color = Dim, fontSize = 11.sp, lineHeight = 13.sp)
            val spk by Remote.shackSpeaker.collectAsState()
            Toggle("Shack speaker", spk, Modifier.fillMaxWidth(), sub = "the HL2+ speaker at home plays too") { Remote.setShackSpeaker(it) }
            GridButtons(listOf(if (busy) "Disconnect" else "Connect", "Scan a new key"), if (busy) "Disconnect" else null, 2) {
                when (it) {
                    0 -> if (busy) onStop() else onStart()
                    else -> Scan.start(ctx)
                }
            }
            Text("Disconnecting lets go of the HL2, so deskHPSDR on the PC can use it.", color = Dim, fontSize = 11.sp)
        }
    }
}

/** J1: Light / Medium / Full, each with the data it uses an hour (at most: zoomed in). */
@Composable
private fun QualitySeg() {
    val q by Remote.quality.collectAsState()
    Row(
        Modifier.fillMaxWidth().height(46.dp).clip(RoundedCornerShape(10.dp)).background(Color(0x0FFFFFFF)).padding(2.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Remote.QUALITIES.forEachIndexed { i, it ->
            val on = i == q
            Column(
                Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(8.dp))
                    .background(if (on) Color(0x333FD0FF) else Color.Transparent).clickable { Remote.setQuality(i) },
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
            ) {
                Text(it.name, color = if (on) Acc else Dim, fontSize = 13.sp, fontWeight = if (on) FontWeight.SemiBold else FontWeight.Medium)
                Text("${it.mbHour} MB/h", color = (if (on) Acc else Dim).copy(alpha = 0.8f), fontSize = 10.sp)
            }
        }
    }
}

/** One line of B5: a coloured dot, the words, the smaller words under them. */
@Composable
internal fun MsgCard(m: Remote.Msg) {
    val c = when (m.tone) {
        Remote.Tone.BLUE -> Acc
        Remote.Tone.GREEN -> Grn
        Remote.Tone.AMBER -> Amb
        Remote.Tone.RED -> Red
        Remote.Tone.GREY -> Dim
    }
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).clip(RoundedCornerShape(11.dp)).background(c.copy(alpha = 0.07f))
            .border(1.dp, c.copy(alpha = 0.3f), RoundedCornerShape(11.dp)).padding(horizontal = 12.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(Modifier.size(9.dp).clip(CircleShape).background(c))
        Column {
            Text(m.head, color = Txt, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
            if (m.body.isNotEmpty()) Text(m.body, color = Dim, fontSize = 10.5.sp, lineHeight = 13.sp)
        }
    }
}

/** A typed setting on one line: its name on the left, the value on the right (B1). Saved on each change. */
@Composable
private fun TextRow(label: String, value: String, hint: String, set: (String) -> Unit) {
    var text by remember(value) { mutableStateOf(value) }
    Row(
        Modifier.fillMaxWidth().height(40.dp).clip(RoundedCornerShape(10.dp)).background(Color(0x0DFFFFFF)).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = Dim, fontSize = 11.sp, modifier = Modifier.weight(1f))
        Box(Modifier.weight(1.3f), contentAlignment = Alignment.CenterEnd) {
            if (text.isEmpty()) Text(hint, color = Dim.copy(alpha = 0.5f), fontSize = 13.sp)
            BasicTextField(
                value = text,
                onValueChange = { t -> text = t.filter { !it.isWhitespace() }.take(80); set(text) },
                singleLine = true,
                textStyle = TextStyle(color = Txt, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, textAlign = androidx.compose.ui.text.style.TextAlign.End),
                cursorBrush = SolidColor(Acc),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

/** The pairing key: hidden but its last four letters; tap to type a new one (B1, B4). */
@Composable
private fun KeyRow(key: String, set: (String) -> Unit) {
    var editing by remember { mutableStateOf(false) }
    var seen by remember(editing) { mutableStateOf(false) }   // the field had focus once: leaving it ends editing
    var text by remember(editing) { mutableStateOf("") }   // a new key is typed whole; the old one stays until then
    Row(
        Modifier.fillMaxWidth().height(40.dp).clip(RoundedCornerShape(10.dp)).background(Color(0x0DFFFFFF))
            .clickable { editing = true }.padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Pairing key", color = Dim, fontSize = 11.sp, modifier = Modifier.weight(1f))
        if (!editing) {
            Text(
                if (key.length == 16) "•••• •••• •••• ${key.takeLast(4)}" else "tap to type it",
                color = if (key.length == 16) Txt else Dim, fontSize = 14.sp, fontWeight = FontWeight.SemiBold,
            )
        } else {
            val ok = RemoteEngine.cleanKey(text) != null
            val focus = remember { androidx.compose.ui.focus.FocusRequester() }
            androidx.compose.runtime.LaunchedEffect(Unit) { focus.requestFocus() }   // the keyboard comes up at once
            BasicTextField(
                value = text,
                onValueChange = { t ->
                    text = t.uppercase().filter { it in 'A'..'Z' || it in '2'..'7' || it == ' ' }.take(19)
                    RemoteEngine.cleanKey(text)?.let { set(it); editing = false }   // 16 letters: saved, shown hidden again
                },
                singleLine = true,
                textStyle = TextStyle(color = if (ok) Grn else Txt, fontSize = 14.sp, fontWeight = FontWeight.SemiBold,
                    textAlign = androidx.compose.ui.text.style.TextAlign.End),
                cursorBrush = SolidColor(Acc),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false),
                modifier = Modifier.weight(1.3f).focusRequester(focus).onFocusChanged { if (it.isFocused) seen = true else if (seen) editing = false },
            )
        }
    }
}
