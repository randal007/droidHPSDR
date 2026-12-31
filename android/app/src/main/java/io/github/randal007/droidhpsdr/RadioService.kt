// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiManager
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import kotlin.concurrent.thread

/**
 * Owns the radio. A foreground service, so the stream (and the HL2+ speaker
 * audio) keeps going with the screen off or the app in the background
 * (CLAUDE.md decision 4). The UI only reads Radio's state.
 *
 * Network: the whole process is bound to the Ethernet network when there is
 * one (USB-C adapter straight to the HL2, 169.254.x.x), else to WiFi.
 * Without that, Android sends unicast to the radio out over WiFi and it is
 * lost (CLAUDE.md "Network setup").
 */
class RadioService : Service() {
    private var wifiLock: WifiManager.WifiLock? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private val startingFlag = java.util.concurrent.atomic.AtomicBoolean(false)
    private val starting get() = startingFlag.get()
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    @Volatile private var wanted = false          // the user wants the radio on
    @Volatile private var boundNet: Network? = null
    private var watchdog: Thread? = null

    /**
     * The USB Ethernet adapter can be unplugged and plugged in again: Android
     * then makes a new network. Stop cleanly when ours goes, start again when
     * an Ethernet network comes back (radio_core.c moves the protocol socket).
     */
    private val ethernet = object : ConnectivityManager.NetworkCallback() {
        override fun onLost(network: Network) {
            if (network != boundNet) return
            Log.i("droidHPSDR", "Ethernet lost")
            Native.netCheckLinkLost()   // the link check counts it as a dropout until data comes again
            Radio.waitingForHl2.value = false
            stopStream()
            boundNet = null
            Radio.setPhase(Phase.ERROR, "Ethernet unplugged: plug the adapter back in")
        }

        override fun onAvailable(network: Network) {
            if (!wanted || Radio.running || starting || Remote.selected.value) return   // remote: no adapter in play
            Log.i("droidHPSDR", "Ethernet back")
            replugAt = System.currentTimeMillis()
            Radio.waitingForHl2.value = true   // the screen says why it waits (Screen.kt)
            // let the static address settle; a Stop meanwhile cancels this (shutdown)
            main.removeCallbacks(replugStart)
            main.postDelayed(replugStart, 1500)
        }
    }

    /** The notification's text now (the microphone type change posts it again). */
    @Volatile private var lastNote = "Receiving"

    /** When the adapter last came back: for a minute after, the watchdog retries sooner (the HL2 is
     *  usually looking for a DHCP server first, ~15-20 s, as after power-on). */
    @Volatile private var replugAt = 0L

    /** The start after the adapter comes back: only if still wanted and nobody started meanwhile. */
    private val replugStart = Runnable { if (wanted && !Radio.running && !starting) startRadio() }

    /** engine.stop from any thread; the native side also serialises start and stop. */
    /** The demo's recording counts as "running" too: stopping it goes through Radio, which puts the radio's state back. */
    private fun stopStream() = synchronized(this) {
        if (Radio.playback.value) Radio.stopDemo() else if (Radio.running) engine.stop()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        Radio.init(this)
        if (intent?.action == ACTION_MIC) {
            // the foreground types again, now with (or without) the microphone
            runCatching { startForeground(1, notification(lastNote), fgsType(this)) }
                .onFailure { Log.w("droidHPSDR", "microphone foreground type refused", it) }
            return START_STICKY
        }
        if (intent?.action == ACTION_NOTE) {
            // swiped or "Clear all" (Android 14 and later let that happen to a running service's too): the radio still
            // runs, and Stop was only there (Randal, 2026-12-26)
            if (wanted) runCatching { startForeground(1, notification(lastNote), fgsType(this)) }
                .onFailure { getSystemService(NotificationManager::class.java).notify(1, notification(lastNote)) }
            else stopSelf()
            return if (wanted) START_STICKY else START_NOT_STICKY
        }
        if (intent?.action == ACTION_STOP) {
            shutdown()
            stopSelf()
            return START_NOT_STICKY
        }
        // the radio wanted while the demo plays its recording: the demo gives way first
        if (Radio.playback.value) Radio.stopDemo()
        if (intent?.action == ACTION_RESTART && Remote.selected.value) return START_STICKY   // the server's rate; nothing to restart
        if (intent?.action == ACTION_RESTART && Radio.running && !starting) {
            // new sample rate: stop the stream and start it again, keeping the service
            stopStream()
            Radio.setPhase(Phase.CONNECTING, "Restarting at ${Radio.sampleRate.value / 1000} kHz")
            startRadio()
            return START_STICKY
        }
        // the microphone type is refused when started from the background (a sticky restart): connectedDevice then
        runCatching { startForeground(1, notification("Starting"), fgsType(this)) }
            .onFailure { startForeground(1, notification("Starting"), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE) }
        if (!wanted) {
            wanted = true
            getSystemService(ConnectivityManager::class.java).registerNetworkCallback(
                NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET).build(), ethernet,
            )
            startWatchdog()
        }
        if (!Radio.running && !starting) startRadio()
        return START_STICKY
    }

    /** No spectrum rows for 3 s while "running" (radio power-cycled, link gone quiet): start again. */
    private fun startWatchdog() {
        // a Stop then Start within its 1 s sleep: the old one sees wanted again and carries on
        if (watchdog?.isAlive == true) return
        watchdog = thread(name = "radio-watchdog", isDaemon = true) {
            var lastRows = -1L
            var quietSince = 0L
            while (wanted) {
                Thread.sleep(1000)
                val st = Radio.status.value
                // the demo's recording isn't the radio (Radio's poll watches it)
                if (!Radio.running || starting || Radio.playback.value) { lastRows = -1; continue }
                val now = System.currentTimeMillis()
                if (st.rows != lastRows) {
                    // data is flowing again (not just the first look after a start): the replug wait is over
                    if (lastRows != -1L) { replugAt = 0; Radio.waitingForHl2.value = false }
                    lastRows = st.rows; quietSince = now; continue
                }
                val afterReplug = now - replugAt < 60_000
                val quietMs = if (afterReplug) 1500 else 3000
                if (now - quietSince > quietMs) {
                    Log.i("droidHPSDR", "no data for ${quietMs / 1000.0} s: restarting the stream")
                    stopStream()
                    if (Remote.selected.value) {
                        Remote.relinking.value = true   // B7: the card says so, startRemote() keeps trying
                        Radio.setPhase(Phase.CONNECTING, "trying again every 2 s · the radio is in receive", "Remote")
                    } else Radio.setPhase(Phase.CONNECTING, "No data from the radio: trying again")
                    lastRows = -1
                    startRadio()
                }
            }
        }
    }

    private fun startRadio() {
        if (!startingFlag.compareAndSet(false, true)) return   // one start at a time
        Radio.stopDemo()
        // one wake lock for the service's life (restarts used to stack new ones)
        if (wakeLock?.isHeld != true) wakeLock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "droidHPSDR:radio").apply { acquire() }
        thread(name = "radio-start") {
            try {
                if (Remote.selected.value) {
                    while (startRemote()) { Thread.sleep(2000); if (!Remote.selected.value || !wanted) break }
                    if (!wanted) Remote.relinking.value = false      // set again as Stop was pressed
                    // Direct picked while it waited (code review): a Start pressed meanwhile found this thread still here
                    if (Remote.selected.value || !wanted) return@thread
                }
                val net = bindNetwork()
                if (net == "WiFi" && wifiLock?.isHeld != true) {
                    wifiLock = getSystemService(WifiManager::class.java)
                        .createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "droidHPSDR").apply { acquire() }
                }

                // WDSP's FFT plans: built once (about 11 s), then read from the app's files.
                Radio.setPhase(Phase.PREPARING, "Preparing FFT plans (first start only)", net)
                val w = thread(name = "wisdom") { Native.wisdom(filesDir.absolutePath) }
                while (w.isAlive) {
                    Radio.setPhase(Phase.PREPARING, Native.wisdomStatus().ifBlank { "Preparing FFT plans" }.trim())
                    Thread.sleep(250)
                }

                // Wired: the HL2 falls back to this APIPA address with no DHCP server
                // (CLAUDE.md "Network setup"). WiFi: broadcast (the radio's DHCP address).
                val ip = if (net == "Ethernet") Radio.wiredIp.value.ifBlank { WIRED_HL2 }
                    else Radio.wifiIp.value.ifBlank { null }
                if (ip == null) {
                    // An app cannot broadcast for the radio (Android hides the interfaces from it).
                    Radio.setPhase(Phase.ERROR, "On WiFi: enter the radio's IP address in the menu (☰)", net)
                    return@thread
                }
                Radio.setPhase(Phase.CONNECTING, "Looking for the HL2 on $net${ip?.let { " at $it" } ?: ""}")
                val s = Radio.status.value
                // PureSignal only when the phone runs the radio over the USB Ethernet link (netcheck.c)
                Native.setPsLink(net == "Ethernet" && engine === Native, filesDir.absolutePath)
                val err = engine.start(
                    Radio.freq.value, s.mode, Radio.lnaDb.value, Hl2.codec.value,
                    Radio.sampleRate.value, Radio.PIXELS, Radio.FPS, ip, filesDir.absolutePath,
                )
                if (err.isEmpty() && !wanted) {
                    // Stop was pressed while we were looking for the radio (phase isn't RUNNING:
                    // stopStream() would skip it; the native stop checks for itself)
                    synchronized(this@RadioService) { engine.stop() }
                    Radio.setPhase(Phase.IDLE)
                } else if (err.isEmpty()) {
                    Tx.sendPending()   // first: the drive, the PA...
                    engine.setVolumeDb(Radio.volumeDb.value)
                    engine.setLnaDb(Radio.lnaDb.value)   // it may have changed while connecting
                    engine.setRowDelayMs(Radio.rowDelayMs.value)
                    // no engine.step(): the props file brought back each mode's own step
                    Radio.setPhase(Phase.RUNNING, "", net)
                    Radio.setPhoneAudio(Radio.savedPhoneAudio())   // via Radio (needs RUNNING): the poll waits for it
                    Radio.fitSpan()   // re-clamped and zoomed for the (new) sample rate
                    Radio.setDisplay()
                    Hl2.apply()   // M6: the HL2 settings of the SDR Device sheet
                    Tx.apply()    // M7: the TX safety switch and the microphone
                    Cat.apply()   // M8: the CAT server
                    Tci.apply()   // M8: the TCI server
                    Midi.apply()  // M8: the MIDI controllers
                    getSystemService(NotificationManager::class.java).notify(1, notification("Receiving on $net"))
                } else {
                    Radio.setPhase(Phase.ERROR, err)
                    getSystemService(NotificationManager::class.java).notify(1, notification("Not connected: $err"))
                }
            } catch (t: Throwable) {
                Log.e("droidHPSDR", "start failed", t)
                Radio.setPhase(Phase.ERROR, t.message ?: t.toString())
            } finally {
                startingFlag.set(false)
                // not receiving: don't keep the phone awake (the next start takes them again)
                if (!Radio.running) releaseLocks()
            }
        }
    }

    /**
     * Remote (section 2): connect to droidhpsdr-server and start its radio. Connecting changes nothing on
     * the radio (step 2b5): none of the phone's own settings (frequency, volume, HL2, transmit, CAT,
     * TCI) are sent; the screens take the server's. Only the phone's display settings go (spectrum rows), and what its
     * MIDI controllers may do.
     * Not bound to Ethernet: the default network (WiFi, mobile data, Tailscale).
     * true: the link dropped again while the radio was starting: once more (mobile data does that).
     */
    private fun startRemote(): Boolean {
        val again = Remote.relinking.value
        Native.setPsLink(false, filesDir.absolutePath)   // no PureSignal in remote (Randal, 2026-12-13): the drawer says so
        getSystemService(ConnectivityManager::class.java).bindProcessToNetwork(null)
        boundNet = null
        if (wifiLock?.isHeld != true) {
            wifiLock = getSystemService(WifiManager::class.java)
                .createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "droidHPSDR").apply { acquire() }
        }
        if (!Remote.relinking.value) Radio.setPhase(Phase.CONNECTING, "Connecting to the shack PC", "Remote")
        var c = Remote.connect()
        // the link dropped (B7): keep trying every 2 s by ourselves while it doesn't answer; a refusal
        // (key, version, another phone) needs the user, so that ends it
        var tries = 0
        while (c.isNotEmpty() && Remote.relinking.value && Remote.retryable && wanted) {
            Radio.setPhase(Phase.CONNECTING, "trying again every 2 s (${++tries}) · the radio is in receive", "Remote")
            Thread.sleep(2000)
            if (!wanted) return false
            c = Remote.connect()
        }
        Remote.relinking.value = false
        if (!wanted) {   // Stop pressed while it was connecting: shutdown() has said so already; hang up
            Remote.engine?.stop()
            return false
        }
        if (c.isNotEmpty()) {
            Radio.setPhase(Phase.ERROR, c)
            getSystemService(NotificationManager::class.java).notify(1, notification("Not connected: $c"))
            return false
        }
        Radio.setPhase(Phase.CONNECTING, "Starting the radio on the shack PC")
        val s = Radio.status.value
        val err = engine.start(
            Radio.freq.value, s.mode, Radio.lnaDb.value, Hl2.codec.value,
            Radio.sampleRate.value, Radio.PIXELS, Radio.FPS, null, filesDir.absolutePath,
        )
        if (err.isEmpty() && !wanted) {
            synchronized(this) { engine.stop() }
            Radio.setPhase(Phase.IDLE)
        } else if (err.isEmpty()) {
            Radio.setPhase(Phase.RUNNING, "", "Remote")
            Radio.setPhoneAudio(Radio.savedPhoneAudio())   // the sound on the phone (remote section 4)
            Radio.fitSpan()
            Radio.setDisplay()
            engine.setRowDelayMs(Radio.rowDelayMs.value)   // the tuning delay trim: the phone's, as the display settings
            Midi.apply()   // the controllers are at this phone, a CW keyer too (section 9 B)
            getSystemService(NotificationManager::class.java).notify(1, notification("Receiving through the shack PC (${Remote.via.value})"))
        } else {
            synchronized(this) { engine.stop() }   // hang up: the server lets go of the HL2
            if (again && wanted && err.startsWith(RemoteEngine.DROPPED)) {
                Remote.relinking.value = true
                Radio.setPhase(Phase.CONNECTING, "trying again every 2 s · the radio is in receive", "Remote")
                return true
            }
            Remote.msg.value = Remote.Msg(Remote.Tone.AMBER, err.substringBefore(':'), err.substringAfter(':', "").trim())
            Radio.setPhase(Phase.ERROR, err)
            getSystemService(NotificationManager::class.java).notify(1, notification("Not connected: $err"))
        }
        return false
    }

    /** Binds the process to Ethernet if present, else WiFi. Returns which. */
    private fun bindNetwork(): String {
        val cm = getSystemService(ConnectivityManager::class.java)
        fun find(transport: Int): Network? = @Suppress("DEPRECATION") cm.allNetworks.firstOrNull {
            cm.getNetworkCapabilities(it)?.hasTransport(transport) == true
        }
        val eth = find(NetworkCapabilities.TRANSPORT_ETHERNET)
        val net = eth ?: find(NetworkCapabilities.TRANSPORT_WIFI)
        cm.bindProcessToNetwork(net)
        boundNet = net
        val name = if (eth != null) "Ethernet" else if (net != null) "WiFi" else "no network"
        Log.i("droidHPSDR", "bound to $name ($net)")
        return name
    }

    private fun releaseLocks() {
        wifiLock?.takeIf { it.isHeld }?.release()
        wakeLock?.takeIf { it.isHeld }?.release()
    }

    private fun shutdown() {
        if (wanted) {
            wanted = false
            Remote.relinking.value = false         // the card says so no more, and the next Start is a new one
            runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(ethernet) }
        }
        main.removeCallbacks(replugStart)
        Radio.waitingForHl2.value = false
        Native.netCheckForget()   // the user's Stop: the next start isn't the end of a dropout
        stopStream()   // also writes deskHPSDR's props file
        Midi.end()
        Tx.stopped()   // no Bluetooth call mode left behind
        Radio.setPhase(Phase.IDLE)
        releaseLocks()
        stopForeground(STOP_FOREGROUND_REMOVE)
    }

    override fun onDestroy() {
        shutdown()
        super.onDestroy()
    }

    private fun notification(text: String): Notification {
        lastNote = text   // what a swiped one comes back with
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "Radio", NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getService(
            this, 1, Intent(this, RadioService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        val gone = PendingIntent.getService(
            this, 2, Intent(this, RadioService::class.java).setAction(ACTION_NOTE), PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, CHANNEL)
            .setDeleteIntent(gone)
            .setSmallIcon(R.drawable.ic_launcher)
            .setContentTitle("DroidHPSDR")
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, "Stop", stop).build())
            .build()
    }

    companion object {
        const val CHANNEL = "radio"
        const val WIRED_HL2 = "169.254.19.221"
        const val ACTION_STOP = "io.github.randal007.droidhpsdr.STOP"
        const val ACTION_RESTART = "io.github.randal007.droidhpsdr.RESTART"

        fun start(ctx: Context) = ctx.startForegroundService(Intent(ctx, RadioService::class.java))

        /** The service's foreground types: the microphone too while the phone's mic is the TX mic
         *  (Android silences a background mic otherwise; it may only be added while the app is in front). */
        fun fgsType(ctx: Context): Int {
            val mic = Tx.micSource.value != 0 && Tx.hasMicPermission(ctx)
            return ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE or
                (if (mic) ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE else 0)
        }

        /** Tell Android the mic is in use now (the user just picked it, so the app is in front). */
        fun micInUse(ctx: Context) {
            if (Radio.running) runCatching { ctx.startForegroundService(Intent(ctx, RadioService::class.java).setAction(ACTION_MIC)) }
        }
        const val ACTION_NOTE = "io.github.randal007.droidhpsdr.NOTE"
        const val ACTION_MIC = "io.github.randal007.droidhpsdr.MIC"
        fun restart(ctx: Context) =
            ctx.startForegroundService(Intent(ctx, RadioService::class.java).setAction(ACTION_RESTART))
        fun stop(ctx: Context) = ctx.startService(Intent(ctx, RadioService::class.java).setAction(ACTION_STOP))
    }
}
