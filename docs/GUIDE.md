# droidHPSDR: getting started

*For version 1.0-alpha2*

This guide takes you from the download to your first contact. Everything else is in the [manual](MANUAL.md).

![The main screen](manual/main.jpg)
*The main screen: the spectrum above, the waterfall below, the buttons you use most along the bottom.*

## Please read this first

- **This is alpha software.** It has run on one radio and one phone, and it will have bugs.
- **It is made for the Hermes Lite 2 (HL2).** It was developed on an HL2+ with the IO board and a Samsung Galaxy S26 Ultra. Other combinations may work, but nobody has tried them yet.
- **You need Android 12 or newer on a 64-bit ARM phone.** Nearly every phone of the last few years is one.
- **You are responsible for what your station transmits.** Try it on a dummy load first, with low power, and stay near the radio.
- **DSC, NAVTEX and WeFax are for listening only.** They are no safety equipment. Never use them to navigate.

## 1. What you need

- A Hermes Lite 2 and its power supply.
- The phone.
- One of these three ways to reach the radio:

| Way | What it takes | Good to know |
|---|---|---|
| **USB Ethernet cable** | A USB-C to Ethernet adapter and a network cable from the phone to the HL2 | The best way. No WiFi hiccups, and PureSignal works |
| **Your WiFi** | The HL2 on your home network | You type the radio's address once. Not tested much yet |
| **Remote** | A Linux PC near the radio | You can operate from the couch or from far away |

Only one program can use the HL2 at a time. Close deskHPSDR, SparkSDR, Quisk and the like before you start.

**No radio at hand?** You can still look around: ☰ → **Discovery** → **Demo band** plays a made-up band.

## 2. Install the app

1. On the phone, open the [releases page](https://github.com/randal007/droidHPSDR/releases) and download `droidHPSDR-1.0-alpha2.apk`.
2. Open the downloaded file. Android says your browser isn't allowed to install apps. Tap **Settings**, switch on **Allow from this source** (some phones call it "Install unknown apps"), and go back.
3. Tap **Install**. If Google Play Protect asks about an unknown app, that is because the app isn't in the Play Store.
4. Open the app. It always runs sideways (landscape).

At the first start:

- **Local network:** on Android 17 and newer, Android asks if the app may use devices on your local network. Say **Allow**. Without it the app can't reach the radio. If you said no by mistake, change it in Android's settings under Apps → droidHPSDR → Permissions.
- **Notifications:** say yes. While the radio runs there is a notification with a **Stop** button. In the app, ☰ then **Exit** does the same and closes it.
- **Microphone:** Android asks when you first use the phone's microphone.
- The app says **Preparing FFT plans (first start only)**. This takes about ten seconds, once.

## 3. Connect to the radio

### With a USB Ethernet cable

The cable goes straight from the phone to the radio, so there is no router to hand out addresses. You give the phone's adapter a fixed address, once.

1. Plug the adapter into the phone, connect the cable to the HL2, and switch the HL2 on.
2. Open Android's Ethernet settings. On a Samsung: **Settings → Connections → More connection settings → Ethernet**. On other phones, search the settings for "Ethernet".
3. **On that page, switch Ethernet off first.** While it's on, the Save button stays grey.
4. Tap **Configure Ethernet device**, choose **Static IP**, and fill in:

| Field | Value |
|---|---|
| IP address | `169.254.1.1` |
| Netmask | `255.255.0.0` |
| Gateway, DNS | Not needed. If Save stays grey without them, try `169.254.1.1` |

5. Tap **Save**, and switch Ethernet on again.

The phone remembers this for the adapter. You don't have to do it again.

Now open the app. It starts the radio by itself. After you switch on the HL2 or plug in the cable, it can take about 20 seconds: the HL2 first looks for a router. The app says **Waiting for the HL2…** in the meantime.

The app already knows the HL2's usual address on a direct cable, 169.254.19.221. If yours has another one, change it in ☰ → **Discovery**.

### Over WiFi

1. Connect the HL2 to your router with a network cable, and the phone to the same network by WiFi.
2. Find the HL2's address. Your router's list of devices shows it, and so does deskHPSDR's Discovery window.
3. In the app, open ☰ → **Discovery**, tap the right-hand address field (**radio's IP on your WiFi**), and type it.
4. Tap **Start radio**.

Give the HL2 a fixed address in your router, so it doesn't change. If the sound breaks up, move closer to the access point or use the cable. PureSignal doesn't work over WiFi. **For transmitting use the cable, or the server on a PC that is wired to the radio:** WiFi pauses for a moment now and then, and the transmitted signal breaks off with it.

### Through a PC (Remote)

See [section 7](#7-remote-the-radio-in-the-shack-you-on-the-couch).

## 4. First tuning

![Typing a frequency](manual/keypad.jpg)
*Tap the frequency to type one.*

You tune with a finger, right on the spectrum:

| Do this | And this happens |
|---|---|
| Drag left or right | Tunes. Flick, and it coasts on |
| Tap a signal | Puts it in your passband |
| Pinch | Zooms in and out |
| Drag an edge of the passband | Makes the filter wider or narrower |
| Tap the small ‹ and › arrows | One step down or up. Hold to repeat |
| Tap the big frequency | A keypad: type, then **MHz** or **kHz** |

For the band, tap **BAND** at the bottom. For the mode, tap the mode in the frequency box (for example **USB**).

If you see signals but they look weak, or the info line at the top says **ADC OVERLOAD**, open **LNA** at the bottom. Less gain cures an overload. More gain helps on quiet bands.

## 5. Sound

The HL2+ has its own speaker output, and by default the sound comes from there. To hear it on the phone, tap **PHONE** at the bottom until it says **On**. Bluetooth headphones work too, with a little delay.

- **AF** sets the volume.
- **NR** opens the noise reduction.
- On a **plain HL2 without the HL2+**, always use PHONE. In ☰ → **SDR Device**, set **HL2+ audio codec** to **None**.

The sound goes on when the screen is off or you use another app. If Android stops it after a while, open ☰ → **Discovery** and tap **Let it run in the background (battery setting)**.

## 6. Your first transmission

![TUNE with the transmit meter](manual/tune.jpg)
*TUNE at 20 % drive. The meter at the left shows power, SWR, ALC and microphone level.*

**Transmitting is off until you switch it on.** The button at the bottom right says **🔒 TX off**.

1. **Connect a dummy load.**
2. Check that the filter board setting in ☰ → **SDR Device** fits your radio. The usual board is the N2ADR one: **RX + TX + HPF**.
3. Open ☰ → **TX** and switch on **Transmit enabled**. The button now says **HOLD PTT**.
4. Scroll the bottom row to the right and tap **TX**. The transmit panel opens.
5. Choose the microphone: **HL2+ jack**, **Phone** or **Bluetooth**.
6. Set **DRIVE** low, for example 20 %.
7. Scroll down in the panel and tap **TUNE**. It sends a carrier with its own, very low drive. Look at the power and the SWR. Tap again to stop.
8. Now hold **PTT** and talk. Let go to receive.
9. Watch **ALC** and **MIC** in the meter. Raise **MIC GAIN** until ALC reaches the green part marked **OK**. When it says **Mic low**, almost no power goes out.

The meter shows the power the HL2 itself puts out, a few watts at most. It doesn't know about an amplifier behind it.

Built-in safety:

- The app goes back to receive after 2 minutes. You can change this in ☰ → **TX**.
- It lets go of PTT when you leave the app. **TUNE, and an app that is sending, go on**, so stop them before you switch to something else.
- It doesn't transmit outside the ham bands.
- If the phone or the cable goes away, the HL2 stops by itself.

Happy with the dummy load? Connect the antenna, listen first, and call.

## 7. Remote: the radio in the shack, you on the couch

A small program on a Linux PC talks to the radio. The phone talks to the PC.

### What the PC needs

- A 64-bit Intel or AMD PC with Linux: Ubuntu 22.04, Linux Mint 21, Debian 12, Fedora 36, Arch, or anything newer.
- The HL2 on a network cable, to the router or straight to the PC.
- The small program `qrencode`, which draws the pairing code. Install it with your package manager, for example `sudo apt install qrencode`.

### Install the server

1. Download `droidhpsdr-server-1.0-alpha2-linux-x86_64.tar.gz` from the same [releases page](https://github.com/randal007/droidHPSDR/releases).
2. Unpack it, open a terminal in the folder, and run:

```
./install.sh
```

It installs for you only and doesn't need `sudo`.

3. Open **DroidHPSDR server** from your applications menu. Its page opens in the browser. The very first start can take a few minutes.

![The server's page](manual/server.jpg)
*The server's page. The key, the code and the addresses here are examples.*

4. If the PC has a firewall, let port **50100** in, TCP and UDP, from your home network. With `ufw` it looks like this (put in your own network):

```
sudo ufw allow from 192.168.1.0/24 to any port 50100
```

### Pair the phone

1. In the app, open ☰ → **Discovery** and tap **Remote: through the shack PC**.
2. Tap **Scan a new key** and point the camera at the code on the server's page. The first time, Google may have to fetch its scanner. You can also type the address and the key by hand.
3. Tap **Connect**.
4. Switch on **PHONE** at the bottom to hear the radio on the phone.

![Discovery, set to Remote](manual/discovery.jpg)
*Discovery on the phone, connected through the PC.*

The app and the server must be the same version. Update both together.

### Transmit in Remote

There are two locks, on purpose:

1. On the server's page, **Receive only** is on at first. Switch it off.
2. On the phone, switch on **Transmit enabled** in ☰ → **TX**. In Remote it's off again after every new connection.

If the link breaks, the radio goes back to receive within a second.

### From away

Use a private network (VPN), such as **Tailscale** or **WireGuard**, on both the PC and the phone.

> **Never open or forward the port on your router.** The link checks the key, but it isn't encrypted. A VPN encrypts it and keeps everybody else out.

- **Tailscale:** install it on the PC and the phone, log in on both, then scan the code again. The server puts its Tailscale address in it.
- **WireGuard or another VPN:** type the PC's address inside the VPN into the field **Away (Tailscale)**.
- If the PC has a firewall, let port 50100 in from the VPN too. With Tailscale and `ufw`: `sudo ufw allow in on tailscale0 to any port 50100`.

On mobile data, choose the **Light** waterfall in Discovery. It uses about 70 MB an hour, against 260 MB for **Full**.

## 8. Where to go next

- **☰ → Apps → Change** (My station): put in your callsign and grid. All the apps use them.
- **☰ → Apps:** FT8, JS8, PSK31, Hell, SSTV, Winlink, APRS with the APRSdroid app, a log and more. FT8 has made contacts on the air. The first APRS packets have gone out, not answered yet. Sending with the others hasn't been tested on the air yet. Start with low power.
- **3D** at the top right switches between the 3D and the 2D spectrum. Hold it for the colours.
- The [manual](MANUAL.md) explains every page.

## 9. If something doesn't work

| What you see | What to try |
|---|---|
| **Waiting for the HL2…** and nothing more | Wait 30 seconds. Check the lights on the HL2's network jack. Check the fixed address of the adapter |
| The Save button for the static address stays grey | Switch Ethernet off on that page first |
| **DroidHPSDR needs the Local network permission** | Allow it in Android's settings under Apps → droidHPSDR → Permissions |
| Signals on the screen, but no sound | Tap **PHONE**. Check **AF** and the phone's own volume |
| **The key doesn't match** | Scan the code on the server's page again |
| **Server not answering** | Is the PC awake? Is port 50100 open in its firewall? Away from home: is the VPN on, on both? |
| **deskHPSDR has the radio** | Close deskHPSDR on the PC |

The manual has a [longer list](MANUAL.md#25-troubleshooting).

## 10. Found a bug? Got an idea?

Open **☰ → Report bug / idea** in the app. It fills in the version, the phone and the log for you. You need a free GitHub account.

You can also open an issue on [github.com/randal007/droidHPSDR/issues](https://github.com/randal007/droidHPSDR/issues). Please say which phone and which HL2 you have, and whether it was Direct or Remote.

Reports are public. The app takes network addresses and the pairing key out of the log, but please have a look before you send it.

73, and have fun!
