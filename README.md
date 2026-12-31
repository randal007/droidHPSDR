# droidHPSDR

Run a **Hermes Lite 2** from your Android phone, with the radio on the phone's own cable or through a Linux PC in the shack.

It is [deskHPSDR](https://git.bzsax.de/dl1bz/deskhpsdr) with a screen made for fingers: deskHPSDR's radio code and Warren Pratt's WDSP run on the phone, unchanged, under a new touch screen.

![The main screen: 3D spectrum over the waterfall](docs/images/main.jpg)

**[Download](https://github.com/randal007/droidHPSDR/releases)** · **[Getting started](docs/GUIDE.md)** · **[Manual](docs/MANUAL.md)** · **[What's new](CHANGELOG.md)** · **[Report a bug](https://github.com/randal007/droidHPSDR/issues)**

> **This is an alpha, 1.0-alpha2.** I only have one radio and one phone to test it on. A good part of it has only been tried on a simulated radio so far, and it will have bugs. Start with a dummy load or low power, and stay near the radio the first times you transmit. [What isn't tested yet](#not-tested-on-the-air-yet) is listed below.

## What it does

**Receive**
- A 3D or 2D spectrum over a waterfall, drawn by the phone's graphics chip, in several colours
- Tune with a finger: drag, flick, pinch to zoom, tap a signal, drag the filter's edges, or type a frequency
- LSB, USB, CW, AM, SAM, FM and digital, plus RADE V1 and V2, FreeDV's digital voice
- deskHPSDR's noise reduction (NR, NR2, NR3, NR4, NNR), noise blankers, notches, squelch, AGC and equalizer
- Two VFOs, band stacks, memories, RIT, a band plan bar
- Sound on the HL2+ speaker, on the phone, or on Bluetooth headphones. It keeps playing with the screen off

**Transmit**
- SSB with the phone's microphone, a Bluetooth headset, or the microphone jack of the HL2+
- TUNE, speech processor, CFC, TX equalizer, VOX, noise gate, monitor, and a time limit
- PureSignal, with AmpView
- CW with a paddle on the HL2+, using its own keyer, or with a MIDI keyer on the phone
- Transmit is off until you switch it on

**Apps, built in**
- FT8, FT4, FT2, JS8, PSK31, RTTY, Olivia, Hell, JTTY, WSPR and SSTV, to send and receive. FT8 has a full auto
- Winlink: e-mail over the radio, without a computer
- APRS: the radio and the modem for the APRSdroid app
- WeFax, NAVTEX, DSC and a CW reader, to receive
- A log with a map (ADIF in and out, upload to QRZ.com), saved channels, and a recorder
- A mode finder that puts names on the digital signals in the waterfall. A tap opens the right app

**Around the radio**
- DX cluster and Reverse Beacon Network calls on the spectrum
- CAT and TCI for other programs, MIDI controllers
- The N2ADR filter board, the HL2 IO board, the open collector outputs, transverter bands

**Remote**
- A small server for a Linux PC beside the radio. The phone gets the controls, the waterfall and the sound, at home or away over Tailscale, and can transmit voice, the digital modes, and CW from a MIDI keyer

| | |
|---|---|
| ![2D spectrum with a NASA picture behind it](docs/images/look-2d.jpg) | ![Names of digital modes on the waterfall](docs/images/finder.jpg) |
| ![The Apps box](docs/images/apps.jpg) | ![An FT8 contact](docs/images/ft8.jpg) |
| ![The FT8 map](docs/images/ft8-map.jpg) | ![JS8](docs/images/js8.jpg) |
| ![An SSTV picture coming in](docs/images/sstv.jpg) | ![The log on the map](docs/images/log-map.jpg) |

*The pictures come from a simulated radio. The stations and callsigns are made up. The SSTV picture is by NASA, ESA, CSA and STScI.*

## What you need

- **A Hermes Lite 2.** It is made for the HL2 with the HL2+ companion board (which needs the HL2+ gateware) and the N2ADR IO board. An HL2 without them should work with sound on the phone, but nobody has tried it yet
- **An Android phone:** Android 12 or newer, 64-bit ARM. It is made for a big phone held sideways. I use a Samsung Galaxy S26 Ultra; one tester has it running on a Samsung tablet
- **A way to the radio:**
  - *Direct, by cable:* a USB-C Ethernet adapter between phone and radio. This is the best way, and the only one that allows PureSignal in Direct
  - *Direct, over WiFi:* the radio on your home network. You type its address in the app
  - *Remote:* a Linux PC (x86_64) beside the radio, running the server. Ubuntu 22.04, Debian 12, Fedora 36 or anything newer

Protocol 2 radios (ANAN and others) are not supported.

## Install

1. Get `droidHPSDR-1.0-alpha2.apk` from the [releases page](https://github.com/randal007/droidHPSDR/releases), open it on the phone, and allow the install when Android asks.
2. If Android asks for *Local network* access at the first start (Android 17 and newer do), allow it. The app can't reach the radio without it. It also takes a while to prepare the DSP the first time.
3. With the radio on a USB Ethernet adapter, give the phone's Ethernet the fixed address **169.254.1.1**, netmask **255.255.0.0**, once, in Android's settings. On Samsung, switch Ethernet off on that page first, or Save stays grey.

Every step, with pictures, is in [docs/GUIDE.md](docs/GUIDE.md). Everything else is in [docs/MANUAL.md](docs/MANUAL.md). Both are on the releases page as PDF too.

**No radio?** ☰ → Discovery → Demo band shows you the screen with a made-up band.

### The Linux server

Get `droidhpsdr-server-1.0-alpha2-linux-x86_64.tar.gz` from the same page, unpack it, and run `./install.sh` in it. It needs no root and runs as your own user. Then open "DroidHPSDR server" from the launcher: its settings page opens only on that PC. You pair the phone by scanning the code there (install the program `qrencode` to see the code).

- The phone reaches it on **port 50100, TCP and UDP**. Open that port in the PC's firewall for your home network and for Tailscale
- **Don't forward that port from the internet.** The link checks a key but isn't encrypted. Use Tailscale when you are away: it encrypts everything
- It starts as *receive only*. You switch that off on the settings page when you want to transmit
- App and server go together: update both at the same time

## Not tested on the air yet

These are built, and most of them pass their tests on a simulated radio. They still need a real one:

- Sending with the other apps (FT4, FT2, JS8, Hell, WSPR, SSTV and the rest). FT8 has made contacts, in full auto too
- Winlink: it has called real gateways, but no mail has gone through one yet. APRS: a few packets sent, nobody known to have heard them
- Transmitting in RADE, and the mode finder on a live band
- WeFax, NAVTEX, DSC and the CW reader in daily use
- CAT and TCI with other programs
- The TX speech processor, CFC, VOX, and most of the CW settings
- The microphone jack of the HL2+
- An HL2 without the HL2+, and Direct over WiFi
- **Transverters: no real one has ever been connected.** A MIDI CW keyer: one tester has connected one, but its new timing has only run on a simulated radio. If you have either, please tell me how it goes

What has been on the air: receive, SSB voice with the phone's and a Bluetooth microphone, TUNE, PureSignal, FT8 contacts, RADE receive, and remote voice over home WiFi and over Tailscale.

## Known limits

- One receiver. RX2 comes later
- Landscape only
- PureSignal needs the radio on a cable: to the phone, or to the PC in Remote. WiFi is too uneven for it
- In Remote these don't work yet: a paddle at the phone (a MIDI keyer does), VOX, CAT and TCI. What can't work there is greyed, with the reason
- No voice keyer yet, and transmitting in AM and FM isn't finished (no CTCSS, for example)
- Scanning the pairing code uses Google Play services. On a phone without them, type the key
- Other apps on the phone can't share the sound: Android has no virtual audio cable

## Reporting bugs

The easy way is in the app: **☰ → Report bug / idea**. It writes the report with the version, the phone and the log. It takes network addresses and the pairing key out of the log, but reports are public, so have a look before you send.

You can also [open an issue here](https://github.com/randal007/droidHPSDR/issues). Say which version, which phone, and Direct or Remote.

Please don't send droidHPSDR bugs to the authors of deskHPSDR, piHPSDR or WDSP.

## Building it yourself

On Linux, with JDK 21, the Android SDK (platform 37.2, build-tools 37.0.0, CMake 4.1.2), NDK 27.3.13750724 and Ninja:

```
rustup target add aarch64-linux-android   # once: Rust, for Winlink's modem (rustup.rs); Go 1.26 for its mail (go.dev)
android/deps/build-deps.sh        # once: FFTW, rnnoise, libspecbleach, libwebsockets, Opus, RADE, WDSP
android/build-app.sh              # the app: android/app/build/outputs/apk/debug/app-debug.apk
android/build-app.sh install      # the same, and onto the phone (ADB_SERIAL picks one of several)
server/build.sh                   # the Linux server (tools/host-test/build.sh says what it needs)
```

- [docs/PORTING-NOTES.md](docs/PORTING-NOTES.md): how deskHPSDR's files compile unchanged for Android
- [docs/ROADMAP.md](docs/ROADMAP.md): the working notes, what's done and what's next
- [docs/HARDWARE.md](docs/HARDWARE.md): how the HL2, the HL2+ and the IO board are driven
- [docs/BUILDING-AN-APP.md](docs/BUILDING-AN-APP.md): adding an app to the Apps box

## Thanks

droidHPSDR stands on other people's work:

- **[deskHPSDR](https://git.bzsax.de/dl1bz/deskhpsdr)** by Heiko Amft DL1BZ: the radio itself, its protocol, settings and HL2 support
- **[piHPSDR](https://github.com/dl1ycf/pihpsdr)** by John Melton G0ORX/N6LYT and Christoph van Wüllen DL1YCF, which deskHPSDR comes from
- **[Pat](https://getpat.io)** by Martin Hebnes Pedersen LA5NTA, with its [VARA part](https://github.com/n8jja/Pat-Vara) by Jeremy Bush (N8JJA's copy), and **[VerityRF](https://verityrf.com)**: Winlink
- **WDSP** by Warren Pratt NR0V: all the signal processing
- **[OpenX6100](https://github.com/OpenX6100/x6100_gui)**, where most of the apps come from: Hany El Imam 1KO125 (SSTV, WeFax, NAVTEX, DSC), Kris SP2KMO (PSK31, RTTY, Olivia, JTTY, WSPR), Oleg Belousov R1CBU, and Randal Warren VE7NHW (JS8, the map)
- **FT8 and FT4:** the decoders of WSJT-X by Joe Taylor K1JT, Steven Franke K9AN, Bill Somerville G4WJS, Uwe Risse DG2YCB and the WSJT team; the FT8 one in C from [qmx-panadapter](https://github.com/SteffenLav/qmx-panadapter) by Steffen Lav OZ1LAV; [ft8_lib](https://github.com/kgoba/ft8_lib) by Kārlis Goba YL3JG. FT2 is a mode by Martino Merola IU8LMC
- **JS8:** its core, the modem and the messages, is the [JS8Call-improved](https://github.com/JS8Call-improved/JS8Call-improved) team's, taken from their [Android port](https://github.com/JS8Call-improved/Android-port) by punk-kaos. The team: Chris Olson AC9KH, Allan Bazinet W6BAZ, Wyatt KJ4CTD, Joe Counsil K0OG, Andreas DJ3EI, Rob K4RWR and Jordan Sherer KN4CRD, who made JS8 and JS8Call
- **Olivia** by Pawel Jalocha SP9VRC, **PSK31** by Peter Martinez G3PLX, **WSPR** after Andy Talbot G4JNT's description, **SSTV**'s line finding after QSSTV by Johan Maes ON4QZ
- **Hell:** after Murray Greenman ZL1BPU's descriptions of the modes, by him, Nino Porcino IZ8BLY and Con Wassilieff ZL2AFP; fonts and RSID from **[fldigi](https://www.w1hkj.org/)** by Dave Freese W1HKJ; frequencies from the **[Feld Hell Club](https://sites.google.com/site/feldhellclub/)**; invented by Rudolf Hell
- **RADE:** David Rowe VK5DGR and Jean-Marc Valin; the C version and the callsign from [FreeDV](https://github.com/freedv) by Peter B Marks and Mooneer Salem
- **CW reader:** the networks of [DeepCW](https://github.com/e04/deepcw-engine) by e04 and [Modern CW Decoder](https://github.com/SP9EPS/modern-cw-decoder) by SP9EPS
- **RSID's list of modes** from fldigi by Dave Freese W1HKJ and others
- **Maps and data:** NASA, Natural Earth, AD1C's country file, the ship names of [dsc_db](https://github.com/TheMurusTeam/dsc_db), GeoNames, PSK Reporter, WSPRnet and wspr.live
- **SDR++** and **SDR++ Brown**, for showing how it can be done on Android

Each folder in [third_party/](third_party/) says where its code came from and under which licence.

## Licence

GPL v3 or later: see [COPYING](COPYING). Parts by others keep their own licences, all of which allow this use. droidHPSDR is an unofficial fork, not a product of any of the projects above. There is no warranty. You are responsible for what your station sends.
