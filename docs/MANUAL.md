# droidHPSDR manual

*For version 1.0-alpha2*

New here? Start with the short [getting started guide](GUIDE.md). It takes you from the download to your first contact. This manual explains everything else, page by page.

## Contents

1. [Before you start](#1-before-you-start)
2. [Connecting to the radio](#2-connecting-to-the-radio)
3. [The main screen](#3-the-main-screen)
4. [The bottom row](#4-the-bottom-row)
5. [Tuning, VFOs, bands and memories](#5-tuning-vfos-bands-and-memories)
6. [Modes](#6-modes)
7. [Filters, notches and squelch](#7-filters-notches-and-squelch)
8. [Noise reduction](#8-noise-reduction)
9. [Gain and AGC](#9-gain-and-agc)
10. [Sound](#10-sound)
11. [How it looks](#11-how-it-looks)
12. [Spots and the mode finder](#12-spots-and-the-mode-finder)
13. [Transmitting](#13-transmitting)
14. [TX audio](#14-tx-audio)
15. [CW](#15-cw)
16. [PureSignal](#16-puresignal)
17. [RADE digital voice](#17-rade-digital-voice)
18. [The radio's boards and setup](#18-the-radios-boards-and-setup)
19. [Transverters](#19-transverters)
20. [CAT, TCI and MIDI](#20-cat-tci-and-midi)
21. [Apps for talking](#21-apps-for-talking)
22. [Apps for listening](#22-apps-for-listening)
23. [Log, Channels, Recorder and Web page](#23-log-channels-recorder-and-web-page)
24. [Remote](#24-remote)
25. [Troubleshooting](#25-troubleshooting)
26. [Not tested yet, and known limits](#26-not-tested-yet-and-known-limits)
27. [The menu, button by button](#27-the-menu-button-by-button)
28. [Thanks and licences](#28-thanks-and-licences)

## 1. Before you start

**What it is.** The app runs a Hermes Lite 2 from an Android phone. The radio part is deskHPSDR's, the signal processing is WDSP, and both run on the phone. The screen is made for fingers.

**Please read this:**

- **It is alpha software.** It has run on one radio and one phone, and it will have bugs.
- **It is made for the Hermes Lite 2 (HL2).** It was developed on an HL2+ with the IO board and a Samsung Galaxy S26 Ultra. A plain HL2 should work with the sound on the phone, but nobody has tried it.
- **You need Android 12 or newer on a 64-bit ARM phone.**
- **You are responsible for what your station transmits.** Try it on a dummy load first, with low power, and stay near the radio.
- **DSC, NAVTEX and WeFax are for listening only.** They are no safety equipment and not for navigation.

**A word used in this manual:** *Direct* means the phone talks to the radio itself, by cable or WiFi. *Remote* means it goes through a PC in the shack.

**About the pictures.** They come from a simulated radio. The stations, callsigns, ship numbers and addresses are made up.

**The menu** is the **☰** button at the top right. Something like "☰ → **Display**" means: open the menu, then tap Display.

**Press and hold.** Many buttons do one thing when you tap them and open their settings when you hold them. If you're looking for a setting, hold the button.

**Grey controls.** What can't work right now is grey, and a line of text says why. Noise reduction, for example, is grey in the digital modes.

## 2. Connecting to the radio

Everything about the connection is in ☰ → **Discovery**. At the top you choose **Direct** or **Remote**.

### Direct

There are two address fields: one for the USB Ethernet cable, one for WiFi.

- **USB Ethernet.** The app expects the HL2 at 169.254.19.221. That is the address it takes by itself when there's no router on the cable. The phone's adapter needs the fixed address 169.254.1.1 with netmask 255.255.0.0. The [guide](GUIDE.md#3-connect-to-the-radio) shows how to set it.
- **WiFi.** The app can't search for the radio on WiFi. Type the HL2's address in the right-hand field. Fine for listening; for transmitting use the cable, or the server on a PC wired to the radio.

The app starts the radio by itself when you open it. **Start radio** and **Stop radio** do it by hand.

After you switch the HL2 on, or plug the cable in again, allow about 20 seconds. The HL2 first looks for a router to give it an address.

**Only one program can use the HL2 at a time.** Close other SDR programs first.

### Remote

The phone connects to a small server on a Linux PC. See [section 24](#24-remote).

### Demo band

**Demo band** plays a made-up 20 m band without a radio. **Stop demo** ends it.

### Running in the background

The radio keeps playing when the screen is off or you use another app. A notification shows that it runs, with a **Stop** button. If you swipe it away, it comes back while the radio runs. To close the app from inside: ☰, then **Exit**. If Android ends it after a while, tap **Let it run in the background (battery setting)** in Discovery.

When you leave the app while you hold PTT, it goes back to receive. **TUNE, and an app that is sending (FT8 for example), don't stop by themselves.** Stop them before you leave. The TX timeout is the last safety net.

## 3. The main screen

![The main screen](manual/main.jpg)
*The main screen in the 3D look.*

From top to bottom:

- **Meter** (top left). The S-meter, in S-units and dBm. While you transmit it becomes the transmit meter.
- **Clock.** The time in UTC.
- **Frequency box** (top middle). VFO A and B, the mode, and the filter width. Little signs show RIT, XIT, SPLIT, CTUN, LOCK, XVTR, CAT, TCI and MIDI when they are on.
- **Status** (top right). **ADC OK**, or **ADC OVERLOAD** when signals are too strong for the receiver. Below it is the state of the link. Tap it for details.
- **3D / 2D.** A tap switches the look. Hold it for the display settings.
- **☰.** The menu.
- **Spectrum**, with S-values on the strongest signals.
- **Band bar**, the thin coloured line between the spectrum and the waterfall.
- **Waterfall.**
- **Bottom row**, the buttons you use most.

### Everything your fingers can do

| Where | Do this | And this happens |
|---|---|---|
| Spectrum or waterfall | Drag sideways | Tunes |
| | Flick | Tunes and coasts on. Touch to stop |
| | Tap a signal | Puts it in the middle of your passband |
| | Pinch | Zooms |
| | Double-tap | Puts a notch there |
| Passband (the light strip) | Drag an edge | Changes the filter |
| Notch (red) | Drag it | Moves it |
| | Drag a handle | Makes it wider or narrower |
| | Push it off the top | Removes it |
| Green line in the passband | Drag up or down | Sets the squelch |
| Amber lines, handle at the left | Drag up or down | Sets the AGC |
| A callsign or mode name | Tap | Goes there |
| Frequency | Tap | Opens the keypad |
| | Hold and slide | Tunes in steps |
| Mode, filter width | Tap | Opens the Mode or Filter page |
| Rest of the frequency box | Tap | Opens the VFO panel |
| ‹ and › arrows | Tap, or hold | One step, or many |
| Meter | Hold | Meter settings |

With **RIT** on, dragging the middle of the passband moves the RIT and leaves your transmit frequency alone.

### The band bar

The bar shows the band plan. Blue is CW, green is digital, and amber is voice or all modes. Red means you are outside the band. The name of the part you are in shows for two seconds when it changes. Choose your IARU region in ☰ → **SDR Device** (Region 2 at first).

The bar is there to help. Your licence and your country's band plan are what counts.

## 4. The bottom row

Swipe the row sideways to see all the buttons. **PTT** at the right always stays.

| Button | Tap | Hold |
|---|---|---|
| **NR** | Noise page | |
| **BAND** | Band page | |
| **SPOTS** | List of spots (only there when spots are on) | Spots page |
| **LOG** | Write down a new contact | The whole log |
| **AF** | Volume | |
| **LNA** | Receiver gain | |
| **PHONE** | Sound on the phone, on or off | |
| **FILTER** | Filter page | |
| **AGC** | AGC page | |
| **STEP** | Next step size. The arrows tune | |
| **SPAN** | Next width: 6 to 364 kHz | |
| **LEVELS** | Brightness of the spectrum and waterfall | |
| **PROC** | TX audio page | |
| **VOX** | VOX on or off | VOX and noise gate |
| **MON** | Hear your own signal, on or off | Its settings |
| **CW** | Keyer page (only in CW) | |
| **PS** | PureSignal page | |
| **TX** | Transmit panel | TX page |

### Make it yours

Open ☰ → **Toolbar**. Now you can change the row:

- Tap a button in the box to add it. There are **NB, ANF, SNB, NOTCH, SQL, EQ, BINAURAL, CW PEAK, MODE, RIT, CTUN, LOCK** and **A⇄B** to choose from.
- Tap the red **×** on a button to take it out.
- Hold a button and drag it to another place.
- **Reset** brings the original row back. **Done** closes the box.

## 5. Tuning, VFOs, bands and memories

### The keypad

![The keypad](manual/keypad.jpg)
*Type a frequency, then tap MHz or kHz.*

Tap the frequency, type, and finish with **MHz** or **kHz**. For 14.218 MHz you can type `14.218` and **MHz**, or `14218` and **kHz**.

### The VFO panel

![The VFO panel](manual/vfo.jpg)
*The VFO panel.*

Tap the frequency box beside the digits, or open ☰ → **VFO**.

| Button | What it does |
|---|---|
| **A›B**, **B›A** | Copies one VFO to the other |
| **A⇄B** | Swaps them |
| **SPLIT** | Receive on A, transmit on B |
| **XIT**, **XIT −**, **XIT +**, **XIT 0** | Moves only your transmit frequency |
| **RIT**, **RIT 0** | Moves only your receive frequency |
| **CTUN** | The spectrum stays still and the passband moves over it |
| **LOCK** | Locks the frequency |
| **STEP** | The tuning step: 1, 10, 50, 100, 500 Hz or 1 kHz |
| **RIT / XIT step** | 1, 10 or 100 Hz |
| **Split off on band change** | Ends split when you go to another band |

Tap the small line of VFO B to make B the active one.

### Bands

![The Band page](manual/band.jpg)
*Bands, the band stack and the ten quick memories.*

Tap **BAND**. Each band remembers a few places where you've been, the *band stack*. Tap the same band again for the next one, or tap an entry below.

### Memories and channels

There are two kinds:

- **M0 to M9** on the Band page. **Tap** to go there, **hold** to store the present frequency. Quick, and only ten of them.
- **Channels** in ☰ → **Apps**. As many as you like, with names. See [section 23](#23-log-channels-recorder-and-web-page).

## 6. Modes

Tap the mode in the frequency box, or open ☰ → **Mode**.

| Mode | For |
|---|---|
| **USB, LSB** | Voice |
| **CWU, CWL** | Morse, on the upper or lower side |
| **USB-D, LSB-D** | Digital modes. No noise reduction or speech processing gets in the way |
| **AM, SAM** | Broadcast and AM. SAM locks onto the carrier and copes better with fading |
| **FM** | FM |
| **RADE V2, RADE V1** | FreeDV's digital voice, see [section 17](#17-rade-digital-voice) |

Each mode keeps its own filter, noise reduction, AGC and TX audio settings.

**AM and FM transmit aren't finished.** There is no CTCSS tone, for example. Use them for receiving.

## 7. Filters, notches and squelch

### Filter

Tap **FILTER** and pick a width. **Var1** and **Var2** are your own. When you drag an edge of the passband, you set Var1.

### Notches

![A manual notch](manual/notch.jpg)
*A manual notch. Drag it by the red handles.*

- **By hand:** double-tap the whistle on the spectrum. Drag the notch to move it, drag its handles to change the width (10 Hz to 15 kHz), or push it off the top to remove it. **MNF** on the Noise page switches it on and off.
- **By itself:** **ANF** on the Noise page finds steady tones and removes them. Don't use it for CW, since it would remove the Morse as well.

### Squelch

Switch on **SQL** on the Noise page. A green line appears in the passband. Drag it up until the noise goes quiet.

## 8. Noise reduction

![The Noise page](manual/noise.jpg)
*The Noise page. Tap NR to open it.*

Everything here is kept for each mode separately.

| Setting | What it's for |
|---|---|
| **NR** | The classic noise reduction. Light |
| **NR2** | Stronger. Good for weak SSB |
| **NR3** | A neural network trained on speech |
| **NR4** | Another method, with its own settings |
| **NNR** | WDSP's newer neural network |
| **NB, NB2** | Noise blankers, for clicks and ignition noise |
| **SNB** | Removes crackle from speech |
| **ANF** | Removes whistles by itself |
| **MNF** | Your manual notch |
| **Pre AGC / Post AGC** | Where noise reduction works. Pre AGC is the usual one |

There's no best one. Try them on the signal you want to hear. **NR2**, **NR4** and **NNR** have a settings button, and so do the blankers. **Defaults** puts the settings back.

In the digital modes, noise reduction is off and grey. It would harm the signals.

**RX equalizer:** ☰ → **WDSP EQ**. Drag a point up or down for the level, or sideways for the frequency. **Flat** resets it.

**DSP page:** ☰ → **DSP** has the filter type (**Linear Phase** or **Low Latency**), the filter size, **Binaural** (needs stereo headphones), a peak filter for CW, and the I/Q correction. You can leave all of it as it is.

## 9. Gain and AGC

### LNA

**LNA** is the gain at the receiver's input, from −12 to +48 dB. It starts at +20 dB.

- The status says **ADC OVERLOAD**: turn it down.
- The band is quiet and the noise doesn't rise when you connect the antenna: turn it up.

☰ → **RX** has **Auto gain RxPGA**, which lets the radio turn its gain down when it overloads. With **Time-regulated** it checks again every 30 seconds.

### AGC

Tap **AGC** for its page.

- **Off, Long, Slow, Med, Fast:** how quickly the volume recovers after a strong signal. Slow or Med suits SSB. Fast suits CW.
- **AGC Automatic:** sets the AGC gain from the noise floor every five seconds.
- **AGC gain:** the same as dragging the amber **AGC-G** line on the spectrum. Put it a little above the noise.
- **Hang threshold:** for Long and Slow only.

The AGC lines fade a few seconds after you let go.

## 10. Sound

- **HL2+ speaker.** This is the main output. It always plays in Direct.
- **PHONE** also plays on the phone, or on Bluetooth headphones if they're connected.
- **AF** is the volume.

On a plain HL2 there is no speaker output. Use PHONE, and set **HL2+ audio codec** to **None** in ☰ → **SDR Device**.

☰ → **RX** has more:

- **Stereo, Left, Right:** which ear gets the receiver.
- **Mute audio** and **Test audio**.
- The **sample rate**: 96, 192 or 384 kHz. It decides how much of the band you can see. A lower rate saves battery and network.
- **Offsets** for the digital modes and RTTY.
- **Reserve** (Remote only): how much sound the phone keeps in hand. More of it survives a bad network, but adds delay.

## 11. How it looks

Hold the **3D** button, or open ☰ → **Display**.

![The Display page](manual/display.jpg)
*Display → Look.*

### Look

- **3D look:** Midnight Gold, Sunset, Night Signal, AetherSDR, Lit terrain, Neon wire.
- **Waterfall colours:** the same names, and also deskHPSDR, Ember, Ice and Grey. The apps' waterfalls use them too.
- **2D spectrum:** the classic line. It can have a NASA picture behind it, and **Picture strength** sets how bright that is.
- Below that: how much history the 3D view shows, and how the screen is shared between the spectrum and the waterfall.

![Four looks](manual/looks.jpg)
*Four of the 3D looks: Sunset, Night Signal, AetherSDR and Neon wire.*

![2D with a picture](manual/look-2d.jpg)
*The 2D spectrum over a NASA picture.*

### The other tabs

- **Levels.** **Automatic** follows the noise floor. Switch it off to set **HIGH** and **LOW** yourself. If the waterfall looks too dark or too bright, change **NOISE MARGIN**.
- **Peaks.** The little S-values on the signals: how many (or none), S-units or dBm, and whether to hide the ones below the noise.
- **Averaging.** How calm the spectrum looks, and how long peaks stay.
- **Info bar.** What shows at the top.
- **Speed.** 15, 20, 30 or 60 pictures a second. 30 is a good choice. 60 uses more battery.

### Screen and Meter

☰ → **Screen** has the resolution of the spectrum (**FFT size**), and switches to show or hide parts of the screen.

☰ → **Meter** (or hold the meter) switches between **Digital** and **Analog**, and between peak and average.

## 12. Spots and the mode finder

Both are in ☰ → **Spots**. They are off at first.

### DX cluster and Reverse Beacon

![Spots on the spectrum](manual/spots.jpg)
*Spots on the spectrum. The one you tapped shows its details.*

- **DX cluster:** stations that other hams report.
- **Reverse Beacon:** automatic receivers around the world. You can choose **CW**, **RTTY**, and **Only CQ**. There's a lot of it on a busy band.

They need internet and your callsign, because that is how you log in. Enter it under **Callsign and addresses ›**. There you can also choose another cluster, and switch on **A tap also sets the mode**.

Tap a call on the spectrum, or in the list, to go there. **Calls stay for** decides how long they remain. **Cluster window ›** shows what the cluster sends, and lets you type commands such as `sh/dx 20`.

### The mode finder

![Names on the waterfall](manual/finder.jpg)
*The mode finder has put names on the digital signals.*

Switch on **Find digital modes**. The app listens to everything on the screen and writes the names of the digital modes it recognises on the waterfall.

- **Tap a coloured name** and the right app opens on that signal.
- **Grey names** are modes the app can recognise but not decode yet.
- It only names what it's sure of. A weak signal may have no name.

It hasn't been used much on a live band yet.

## 13. Transmitting

### Switching it on

**Transmitting is off until you switch it on.** While it's off, the PTT button says **🔒 TX off**. Open ☰ → **TX** and switch on **Transmit enabled**. The button now says **HOLD PTT**.

In Direct, the app remembers this. In Remote, it's off again after every connection.

![The TX page](manual/tx.jpg)
*☰ → TX, with transmit enabled.*

### The TX page

| Setting | What it does | At first |
|---|---|---|
| **Transmit enabled** | The main safety switch | Off |
| **HL2 5 W PA** | The HL2's own amplifier | On |
| **TX timeout** | Back to receive after this many minutes | 2 |
| **SWR protection** | Turns the drive to 0 when the SWR is too high | Off |
| **SWR alarm at** | From this SWR on, the app warns you | 3.0 |
| **Transmit out of band** | Allows transmitting outside the ham bands | Off |
| **Mute RX when TX** | No receiver sound while you talk | On |
| **External TX inhibit input** | A contact on IO1 can block transmitting | Off |
| **TX filter** | How wide your signal is | 100 to 2900 Hz |
| **TX uses RX filter** | Takes the width from the receive filter | Off |
| **Tune drive** | The power for TUNE | 2 % |

Consider switching on **SWR protection**. Leave **Transmit out of band** off.

### The transmit panel

![TUNE](manual/tune.jpg)
*The transmit panel during TUNE, and the transmit meter at the left.*

Tap **TX** in the bottom row.

- **DRIVE:** your power. **Per band** remembers it for each band.
- **MICROPHONE:** **HL2+ jack**, **Phone** or **Bluetooth**. If no Bluetooth headset is connected, the phone's own microphone is used.
- **MIC GAIN:** see below.
- **Mic Boost:** 20 dB more for a quiet microphone in the HL2+ jack.
- **TUNE:** a steady carrier with its own low power, for a tuner or an SWR check. Tap again to stop.

### Talking

Hold **PTT** while you talk, and let go to receive. It turns red and counts down the time that is left.

You can also use the PTT of a microphone in the HL2+ jack.

### The transmit meter

- **Power:** what the HL2 itself puts out, up to about 5 to 7 W. The app can't see an amplifier behind it. Watch the amplifier's own meter for that.
- **SWR:** at the HL2's output.
- **ALC:** aim for the green part. **LOW** means too quiet, **FULL** means it's at the limit.
- **MIC:** your microphone. **HOT** means too loud.

Raise **MIC GAIN** until ALC shows **OK** when you talk normally. If **Mic low** appears, almost no power goes out.

During TUNE, ALC always shows **FULL**. That's normal.

### What stops a transmission

- You let go of PTT.
- The timeout.
- The band or frequency changes to one where you can't transmit.
- You leave the app while you hold PTT. (TUNE and the apps go on until you stop them, or until the timeout.)
- In Remote: no contact with the phone for one second, or no microphone sound for half a second.
- The HL2 itself stops when the phone or the cable goes away.

### PA page

☰ → **PA** has the calibration for each band. 38.8 means full power. A higher number means less power. Normally you leave it alone. If you change it, use **Save** to keep a copy.

## 14. TX audio

![TX audio](manual/tx-audio.jpg)
*The TX audio page.*

Tap **PROC**, or open ☰ → **TX audio**. Everything here is kept for each mode. What the digital apps send never goes through it.

Start with everything off, get a clean signal, and add things one at a time.

| Setting | What it does |
|---|---|
| **Speech processor** | More punch, for DX. A few dB are enough |
| **Leveler** | Evens out loud and quiet speech |
| **CESSB** | More average power without a wider signal. Works by itself with the processor |
| **Phase rot.** | Makes a lopsided voice more even, so there's more room for power |
| **CFC** | A compressor that works on each part of your voice. **CFC ›** opens its graph |
| **TX EQ** | Equalizer. **EQ ›** opens its graph |
| **Noise gate** | Closes the microphone while you don't talk |
| **Monitor** | Lets you hear yourself. Use headphones, or it howls |

In the graphs, drag a point up or down for the level, and sideways for the frequency. **Flat** resets.

**VOX / Gate ›:** drag the amber marker to where your voice should start the transmitter, and the purple one for the noise gate. **HANG** is how long it waits after you stop. VOX is off every time the app starts, and it isn't available in Remote.

Most of this hasn't been tried on the air yet. Ask a friend for an honest report before you use it.

## 15. CW

The keyer is in the HL2+. Plug the paddle into its **KEY** jack. The sidetone comes from the HL2+ too, so there's no delay.

1. Choose **CWU** or **CWL**.
2. Switch on **Transmit enabled** in ☰ → **TX**.
3. Tap **CW** in the bottom row. It should say **Paddle ready**. If not, the page says why.

On this page are the **speed** (16 WPM at first), the **paddle** type (Straight, Iambic A, Iambic B), the **pitch**, the **sidetone level**, and the **hang time**. **Settings ›** has weight, letter spacing, reversed paddles and the PTT delay for an amplifier.

**Zero beat** listens for a tone near your pitch and tunes exactly onto it.

Good to know:

- In CW, the HL2 always puts out about 1 W or more, even at very low drive.
- If the TX timeout switches the keyer off, tap **Arm the keyer again**.
- There is no sending from a keyboard or from stored messages yet.
- In Remote, the paddle stays at the shack. The pitch, the sidetone level and Zero beat work, and so does a MIDI keyer on the phone (below).
- Most of the CW settings haven't been tested on the air yet.

### A MIDI keyer on the phone

Some keyers send MIDI over USB: one note for PTT, another for the key. Plug it into the phone or tablet. It works in Direct and in Remote.

1. In ☰ → **MIDI**, add both notes: **PTT (CW Keyer)** and **CW Key (Keyer)**. In Remote, do this while you're connected, because the server keeps its own list.
2. Switch on **MIDI may transmit** there, and **Transmit enabled** in ☰ → **TX**.
3. Choose **CWU** or **CWL**, and send.

In Remote, the phone sends each press with the time you made it. The server plays them a moment later (0.06 seconds at home, up to 0.4 on a poor connection), so your dits and dahs keep their length. The sidetone comes from the phone at once. Use the phone's speaker or headphones with a cable; Bluetooth headphones are too slow.

If the connection drops while the key is down, the key goes up after about 0.15 seconds, and the radio goes back to receive after about half a second. When the connection is back, let go of PTT and press it again.

This has been tested only with a simulated radio and keyer. Please tell us how it goes.

To *read* Morse, use the [CW reader](#cw-reader).

## 16. PureSignal

PureSignal measures your own signal and corrects the amplifier, so you splatter less.

**What it needs:**

- The radio on a **cable**: USB Ethernet to the phone, or, in Remote, a PC that is wired to the radio. It never works over WiFi. PureSignal needs a very steady stream.
- A **sample of your transmitted signal** fed back into the receiver, for example through the IO board's input. Use a coupler and enough attenuation. Too much power destroys the receiver.

**How to use it:**

1. Open the **PS** page and switch on **PureSignal**.
2. Switch on **Auto att.**
3. Tap **Two Tone**. This transmits. Watch **FEEDBACK LEVEL**: aim for 140 to 165.
4. When it says **Correcting**, tap Two Tone again to stop. From then on it works while you talk.

**AUTO ATT. ADJUSTS** decides when the attenuator is set: only while calibrating, or also while you talk.

**AmpView ›** shows what your amplifier does, before and after the correction. **MON** shows the feedback on the spectrum while you transmit. **OneShot** calibrates once and then keeps that.

**LINK CHECK** at the bottom tells you if your connection is steady enough. **Settings ›** has the finer points. The values there are deskHPSDR's.

PureSignal has been used on the air on 20 m, through Remote.

## 17. RADE digital voice

RADE is FreeDV's new digital voice. It sounds clear at signal levels where SSB is hard work. In the app it's simply a mode.

![RADE V2](manual/rade.jpg)
*A RADE V2 signal. The line above the buttons shows who is decoded and how strong.*

1. Tap the mode and choose **RADE V2**. FreeDV uses V2 now. V1 is the older version.
2. Tune to the signal. It's always upper sideband, on every band. If a station is a little off, the line tells you so. Tap the line to correct it.
3. The voice comes after a second or two.

Your callsign goes along with your voice in V2 if you've put it in ☰ → **Apps** → **My station**.

While nobody is decoded you hear the band. On the **Mode** page you can change that to a quieter band, or to nothing.

For transmitting, set the level with **MIC GAIN**. The line says when you are too loud or too quiet. VOX and the speech processor are off in RADE.

RADE has been received on the air. Transmitting in RADE hasn't been tested on the air yet.

## 18. The radio's boards and setup

![SDR Device](manual/sdr-device.jpg)
*☰ → SDR Device.*

☰ → **SDR Device** is where you tell the app what your radio has.

### Filter board

| Choice | For |
|---|---|
| **RX + TX + HPF** | The N2ADR filter board, for receive and transmit. The usual one |
| **TX only** | Filters only while transmitting |
| **None** | Only if there is no filter board |

> **Choose None only if your radio really has no filter board.** With one fitted, None can make it transmit through the wrong filter. The app asks before it does this.

### HL2+ and IO board

- **HL2+ audio codec:** **HL2+ (AK4951)** if you have the companion board, **None** if not.
- **IO board:** the app shows if it finds one. If you have one and it isn't found, try **Force IO board**.
- ☰ → **Ant** chooses for each band where the receiver listens: **ANT1**, or **RX in**, the separate receive input of the IO board.

### Calibration

- **FREQUENCY:** in ppm. Tune to a time signal and adjust until it's exact.
- **ADC GAIN:** corrects the S-meter and the spectrum.

### Band plan

Your **IARU region** (1, 2 or 3) and the **60 m channel markers** for your country. In Region 1 you can also mark the beacon parts and the contest-free parts.

### HL2 setup

A page to restart the HL2, and to change its network settings (**Prefer DHCP** and the alternate MAC address). It works only over USB Ethernet. Updating the gateware and setting a fixed address aren't in the app.

### OC outputs

☰ → **OC Output** shows the HL2's seven switch outputs for each band. The filter board uses all seven, so they are only shown. If you have no filter board, you can set them yourself, for receive, for transmit, and for TUNE.

## 19. Transverters

> **Nobody has tried this with a real transverter yet.** Too much power can destroy one. The app shows a warning first, and it means it.

☰ → **XVTR** adds bands above the HL2's range. Give a band a name, its local oscillator frequency (LO), and where it begins and ends. The page tells you what the HL2 will tune, so you can check it before you save.

**Disable PA** switches the HL2's own amplifier off for that band. Without it, up to 5 W go into the transverter.

A paddle in the HL2+ keys the radio by itself. Keep that in mind with a transverter connected.

## 20. CAT, TCI and MIDI

CAT and TCI are off at first, and work in Direct only: in Remote, a program can't reach the radio through the phone yet. MIDI controllers connect to the phone, in Direct and in Remote.

### CAT

☰ → **CAT** lets a logger or a digital program run the radio over the network.

- Switch on **CAT server**.
- **This phone only** is for apps on the same phone. **My network too** also lets a PC in.
- In the other program choose **Kenwood TS-2000**, network, and the address the page shows. The port is **19090**.
- A program can't transmit until you switch on **CAT may transmit**. Transmit enabled and the timeout still apply.

### TCI

☰ → **TCI** carries control and sound together, so you need no audio cables. The port is **40001**. **TCI may transmit** is its own switch. The two level sliders set the sound to and from the program.

With **My network too**, everybody on your network can connect. Don't use it on a network you don't trust.

### MIDI

☰ → **MIDI** is for controllers with knobs and buttons, by USB or Bluetooth.

1. Plug it in, or tap **Find Bluetooth controllers**.
2. Tap **+ Add a control**, and turn or press the control on the controller.
3. Choose what it does, and tap **Save**.

In Remote, the server keeps its own list of controls. Set them up there once more.

A CW keyer: see [CW](#15-cw).

What can transmit is marked red, and works only with **MIDI may transmit** switched on.

CAT and TCI have been tested only with a simulated radio. One tester has connected a real MIDI keyer. Please tell us how it goes with yours.

## 21. Apps for talking

![The Apps box](manual/apps.jpg)
*☰ → Apps.*

Open ☰ → **Apps**. The ‹ at the top left of each app brings you back.

### First: My station

![My station](manual/station.jpg)
*Your callsign and grid, used by every app.*

Tap **Change** beside **My station** and fill in your **callsign** and **grid**. PSK31, RTTY, Olivia and Hell also use your **name** and **place**.

### What all these apps have in common

- An app sets the mode and filter it needs, and puts your own back when you leave.
- **Opening an app never transmits.** You need **Transmit enabled**, and the time limit counts here too. If transmit is off, the app asks.
- **Drive.** Digital modes work the transmitter harder than speech. Start with 20 to 30 %.
- Tap the waterfall to choose a frequency, or drag the bar: hold it by its tab and move your finger. While you drag, the frequency stands beside it. The usual frequencies are under **Band**; in FT8 and in the keyboard modes, tap the blue frequency on top.
- **The Drive button** at the top of every app that sends (WSPR has its own power, in watts) shows the power the mode goes out with. Tap it, also when you aren't sending:
  - **Automatic**: the radio's drive, the same for all modes on Automatic.
  - **By hand**: a drive of its own for this mode only, remembered. The button is blue then.
  - **TUNE** sends a steady carrier where the mode sends, with that drive, for 10 seconds at most. A second tap stops it, and so does an SWR over 3. For an antenna tuner, use the radio's own TUNE. The bar shows the power and the highest reading.
  - **All modes on one page:** ☰, then **Digital drive**. Pick a mode at the left; set and test it at the right. TUNE is on the dial there.

![Digital drive](manual/drive.jpg)
*Digital drive: every mode's power on one page.*

- **While an app sends**, its red line shows the power, the SWR and the **ALC**. Green means the transmitter is full. Amber (under −3 dB) means the app sends too quietly and power is lost.
- Contacts go into one shared [log](#log).
- **•••** has the app's settings.
- **List, Map, Split:** where there is a map, one finger moves it, two fingers zoom it, and two fingers up or down tilt it. **Auto** follows the activity, and **World** shows all of it. **Layers** has more to see.
- **The phone's clock must be right** for FT8, FT4, FT2, JS8 and WSPR. Leave Android's automatic time on.

> **FT8 has made contacts on the air. Winlink and APRS have transmitted, but no mail and no answer has come back yet.** The others work on a simulated radio. Please start with low power, and check your signal.

### FT8, FT4 and FT2

![An FT8 contact](manual/ft8.jpg)
*FT8. Left: the whole band. Right: your frequency and your contact.*

Choose **FT8**, **FT4** or **FT2** at the top. Green lines are CQs. Red lines are for you.

**Calling late:** when you call a station, it goes out at once if the time slot is yours, even up to 11 seconds into it (FT4: 5 seconds). The part that is late is left out. Up to about 7 seconds the other station can usually still read you; later than that is a gamble. **CQ** waits for a whole slot.

**To answer a station:** tap its line, then **Call**. The app does the rest of the contact by itself, and logs it at the end.

**To call CQ:** tap **CQ**.

| Button | What it does |
|---|---|
| **Enable TX** | Allows the next message to go out, and starts full auto when **Auto** is on. A contact you stopped here less than three minutes ago goes on first. Red with **TX on** while it may send; the next tap takes it off |
| **CQ** | Calls CQ |
| **Halt** | Stops at once |
| **Auto: Hunt** (or **CQ**, **Both**) | Full auto: a tap selects it (amber), then **Enable TX** starts it (red). The next tap on **Auto** ends it. Hold it to change the kind |
| **Hold TX** | Your transmit frequency stays where it is. Off: it goes to the station you call |
| **Even** / **Odd** | The half of the minute your CQ goes out in: even starts at :00 and :30, odd at :15 and :45. During a contact it shows the half you send in, which the other station decides. **CQ: Even**: a contact is stopped, and this is only for your next CQ |
| **Log** | Logs the contact now |
| **CQ only** (over the list) | Shows only CQs |

**The two bars on the waterfall:** blue (**RX**) is where you listen, red (**TX**) is where you send. Drag either one by its tab. When they lie over each other, the upper half moves the blue one, the lower half the red one. A tap moves both, or only the blue one with **Hold TX**. A long press puts the red one there. During a contact the blue bar follows the other station.

**The transmit box:** tap the line above the buttons. There you choose the next message yourself, or type free text (13 characters). You also set your frequency here (**Clear spot** finds a free one), the kind of CQ (DX, POTA, a continent), and the **Drive**.

**Wait for it:** the station you tapped is busy with someone else? Tap **Wait for it**. The app calls it as soon as it calls CQ or has finished. After half an hour it stops waiting.

**Full auto** (the **Auto** button) makes contacts by itself. Hold the button to choose the kind, or choose it in **Settings** at the top right. The button shows which one it is:

| Choice | What it does |
|---|---|
| **Call CQ** | Calls CQ on a clear spot and works whoever answers |
| **Hunt** | Answers stations that call CQ |
| **Both** | Hunts, and calls CQ when there is nobody left to answer |

A tap on the button selects it, and the button turns amber. Nothing goes out yet: **Enable TX** starts it, and both buttons turn red. (If TX is on already, it starts at once.) Tap **TX on** to stop it: full auto stays selected, for the next **Enable TX**. Tap **Auto** to switch it off. You can change the kind while it runs. When you open FT8, full auto is always off. **It transmits by itself: stay at the radio while it runs.** In many countries you have to. It stops after an hour (you can choose 30 minutes to 4 hours, or a number of contacts), with **Halt**, **TX on** or the **Auto** button, when you use PTT or TUNE, when you change the frequency, and when you close FT8. It never changes the band.

**My TX frequency** has three choices. **Follows the contact:** you send where the station you call is. **Stays (Hold TX):** you always send on your own frequency. **Finds a clear spot:** the app looks for a free place. When full auto calls CQ, it always looks for a clear spot, except with Hold TX. Whoever answers your CQ finds you there, so your frequency doesn't move then.

**Full auto sends in:** normally in whichever half the station needs. With **Even** or **Odd** it stays in that half, and only answers stations heard in the other one. That's useful when a second radio nearby must not send while you listen.

Under **Who to call** you say who comes first (a new country, the strongest, the farthest), how weak a station may be, whether to skip stations in your log, which continents, how many calls before it gives up, and which stations it never calls. With **Also who has just finished** it also calls a station that has just sent RR73 or 73 to someone, without waiting for its CQ. It leaves alone CQs that aren't meant for you: CQ DX from your own continent, CQ EU when you aren't in Europe, and contests.

Under **My calls**: which half of the minute your CQ uses (**Quieter half** picks the one with fewer signals), and your TX frequency as above.

Under **List**: only CQs, hide stations you've worked on this band, and the country and distance on each line. Amber is a country that isn't in your log yet.

**It doesn't go on forever.** Without full auto, after six tries without an answer it stops. The **Watchdog** switches transmit off after 6 minutes without an answer. You can set it to 3, 6, 10 or 20.

![The FT8 map](manual/ft8-map.jpg)
*The map. The lines are contacts heard on the band.*

On the map, tap a station to see who it is. In **Layers**, **Who hears me** asks PSK Reporter on the internet who has received you.

Contest exchanges and DXpedition mode (Fox and Hound) aren't built.

### JS8

![JS8](manual/js8.jpg)
*JS8. Left: the stations. Right: the messages.*

JS8 is for typing to each other with very weak signals.

- **Tap a station** to talk to it. What you type goes to that station. With nobody chosen, it goes to everybody.
- **CQ** calls, and **HB** sends a heartbeat: "I'm here, who hears me?"
- **Buttons for a station:** **SNR?** asks how it hears you, **My SNR** tells it how you hear it, and **More** has the other questions.
- **Inbox:** messages that others left for you, or left with you for somebody else.
- **APRS:** through a station with an internet gateway you can send your position, a text message, an email, a POTA or SOTA spot, or a Winlink message.
- **Speed:** tap **Normal** at the top. Slower gets through weaker.

**Auto** opens a page with what JS8 may send by itself: answers, heartbeats and CQs. All of it is off whenever you open JS8, and it goes off when you leave.

If nothing decodes, look at the time at the top. In the settings, **Search: the clock is far off** corrects JS8's own clock.

### PSK31, RTTY and Olivia

![PSK31](manual/psk31.jpg)
*A PSK31 contact.*

These three work alike.

1. Tap a signal on the waterfall, or drag the blue bar onto it. Its text appears. After a tap, PSK31 and RTTY look for the exact middle of the signal; where you drag the bar, it stays.
2. Tap the other station's callsign in the text. The app also finds it by itself after "de".
3. The coloured **Next** button suggests what to send: CQ, Answer, Report, TNX, 73. Or type your own text and tap **Send**.
4. **Stop** ends it.

**QSO** holds the name, place and report. The app fills in what it finds in the text. After the 73, it logs the contact.

**Edit** changes the text buttons, or adds your own.

- **PSK31:** keep the drive low. A PSK31 signal that is too strong gets wide.
- **RTTY:** the usual 45.45 baud and 170 Hz shift are set. If only nonsense appears, try **Reverse** in •••.
- **Olivia:** very good in heavy noise, but slow. Both stations need the same setting. 8/250, 16/500 and 32/1000 are the usual ones. Its power goes up and down all the time, so a meter that shows the average reads about three quarters of FT8's. The peaks are the same: leave the drive where it is.

### Hell

![Hell](manual/hell.jpg)
*Hell. The letters are drawn as they come in. Your own are yellow.*

Hell (Feld-Hell, by Rudolf Hell, 1929) sends the letters as small pictures. You read them yourself, like handwriting in the noise. It works like PSK31, but the text is a strip of paper:

1. Tap the middle of a signal on the waterfall, or drag the blue bar onto it. Its letters are drawn on the paper.
2. The phone reads along. A callsign it can read is coloured: tap it to answer. If it can't read one, tap **QSO** and type it in.
3. **Next** suggests what to send, or type your own text and tap **Send**. You can type on while it's sending.

Two fingers on the paper make the letters larger or smaller. Scroll back to read what has gone by, and tap **▼ newest** to return.

**Feld-Hell ▾** at the top, or •••, opens the settings.

- **Mode:** nearly everybody uses **Feld-Hell**. **FM 105** is better in noise. Both stations need the same mode.
    - **Snap to the station** finds the exact middle of a signal.
    - **Swap black and white:** if the letters are dark on light, tap this. The app shows a question at the top when it thinks so.
- **Receive:** a narrower filter, how fast it follows fading, squelch. If the lines climb or fall, move **Their clock**.
- **Send:** fifteen kinds of letters, double and triple width for weak signals, softer edges for a narrower signal. **Say the mode first** sends a short code (RSID), so that other programs find the mode.
- **Paper:** white or dark, size, **Clean the paper**. **Printed twice** shows every line twice, as the old machines did. Use it if letters are cut in half. **Share the paper** makes a picture of it.

Feld-Hell is keyed on and off like Morse, so it's easy on the transmitter. The FM and PSK kinds send at full power all the time: keep the drive low.

Most Hell is on 20 m, from 14.063 MHz up. The Feld Hell Club has contests: put your number under **Send**, and **CQ TEST** and **Contest** do the rest.

### JTTY

![JTTY](manual/jtty.jpg)
*JTTY shows everybody in the 3 kHz at once.*

JTTY is WSJT-X's new mode for contests. Each line is one message. Tap one to answer it, and **Next** says what goes out. **F1** to **F8** are the usual contest messages. The number goes up by itself when a contact is logged.

### WSPR

![WSPR](manual/wspr.jpg)
*The WSPR map. Green: heard here. Blue lines: who heard you.*

WSPR shows how far a tiny signal goes. It listens for two minutes at a time, starting at every even minute.

- **Beacon** sends your call, grid and power now and then. You choose how often and with what power. It goes off when you leave WSPR, change the band, or use PTT.
- In •••, **Report to WSPRnet** uploads what you hear, and **Who hears me** shows who received you.

If you use an amplifier, set the power in the message to what really goes out.

### SSTV

![An SSTV picture coming in](manual/sstv.jpg)
*A picture coming in. The picture is by NASA, ESA, CSA and STScI.*

Pictures start by themselves and are kept. The busiest frequency is 14.230 MHz.

- If you tuned in late, tap **Start now** and then **Find it**.
- **Pictures** shows all of them. You can share them, save them to the phone, or reply.
- **Send a picture:** choose one from the phone or take a photo, put words on it, choose the mode, and send.
- A finished picture can be cleaned of noise. The original is always kept.

An SSTV picture is up to two minutes of full power. Turn the drive down, and make sure the TX timeout is long enough. The app tells you if it isn't.

### Winlink

![A Winlink link](manual/winlink.jpg)
*A link: you at the left in orange, the other station at the right in blue, and what each one sends between them.*

E-mail over the radio, without internet at your place. A gateway far away takes your mail and hands you what's waiting. It works with stations that use VARA HF. This hasn't been on the air yet.

1. Fill in your callsign and grid under **My station**, and your Winlink password under **Settings**. Without an account Winlink makes one at your first link and sends you its password.
2. **Gateways** lists the nearest first. Tap one: the radio goes to its frequency at once. If your amplifier or tuner has to be tuned, do it now: **Drive**, then **TUNE**.
3. **Write** a message, then **Into the outbox**.
4. **Send / receive** calls the gateway, sends your mail and brings yours.

- **Keep attachments small.** Pictures are made smaller by themselves (about 40 kB). On a good link 10 kB takes about a minute, on a poor one several.
- **Winlink opens on the frequency of the gateway you picked last.** When you close it, the radio goes back to where it was.
- **BUSY** means the modem hears something on the frequency before a call. The app then asks: wait until it's clear, call anyway, or don't call. A very noisy band can look like a station: **Ignore BUSY**, beside the lamp, stops the asking until you close Winlink. Listen first, so you don't call on top of somebody.
- **Disconnect** says goodbye when it's your turn to send. **Abort** stops at once.
- **The list of gateways** stays on the phone, with its date at the top of the page. **Update: internet** gets a new one at once. **Update: radio** needs no internet: it puts a question in your outbox, **Send / receive** takes it to a gateway, and
  another Send / receive a few minutes later brings the list, which goes in by itself. It's a long message, so use a strong gateway. If the app can't read what came, it says so and keeps the old list.
- **Another station** (under Gateways) sends mail straight to somebody else, without Winlink. It calls and listens on the frequency shown there: set the one you agreed on. Mark such a message **Station to station only**.
- **Listen for calls** answers a station that calls you: your radio transmits by itself. It's off again when Winlink closes.
- Winlink mail isn't secret: anybody can read it on the air. Many countries don't allow business mail on amateur radio.

A link sends at full power, half the time or more. Start with low drive.

### APRS, with APRSdroid

**☰ → Apps → APRS** (under Log) is the radio for **APRSdroid**, a separate Android app with the map, the messages, groups and objects. Packets go as VARA HF has them, so you reach stations that use VARA HF for APRS: 10.1482 and 7.0835 MHz. Stations with 300 or 1200 baud packet can't be read. The first packets went out through a real radio on 2026-12-29; none has been answered yet.

Set up APRSdroid 2.0 once:

1. **Settings** (at the bottom) → **Connection Preferences**.
2. **Connection Protocol: TNC (KISS)**. Not *VARA HF*: that one uses the phone's own sound.
3. **Connection Type: TCP/IP**, and **Server: 127.0.0.1:8001**.
4. The callsign must be the one under **My station** here. An SSID, like -7, is fine.
5. In its **Log**, tap the pin at the top → **Start Tracking**.

**APRS app settings** on the page has all of this too.

The top of the APRS page shows the way from the APRS app through the modem to the radio, and what is missing. A tap on the frequency changes it, a tap on a packet shows all of it.

- **Nothing is sent until you tap TX enable**, each time the page is opened. Only packets with your own callsign go out.
- Keep the page open. It goes on while the APRS app is in front, and stops when you leave the page.
- **Packets are slow.** As APRSdroid comes, a position takes about 20 seconds on the air. With **Compressed Beacon Settings → Normal** and an empty **Comment field** it takes 12, without the altitude (**Position privacy**) 6. The longest message takes 32.
- Send your position seldom: under **Location Settings** take periodic with a long time, or manual, instead of SmartBeaconing.
- A packet that can't go out within 3 minutes because the channel is busy isn't sent. APRSdroid sends messages again by itself.

## 22. Apps for listening

These never transmit.

### WeFax

![WeFax](manual/wefax.jpg)
*A weather chart coming in.*

Weather charts by shortwave. Tap **Stations**, pick one, and the app tunes there. With your grid filled in, the nearest come first, and the list shows what is on the air now. A chart takes about ten minutes.

- Charts start by themselves, also when you come in the middle of one.
- **Straighten** puts a shifted or slanted chart right.
- **Charts** has all you've received.
- Tap a later chart in a station's schedule, and the app tunes there in time.

Schedules change. Trust the time printed on the chart.

### NAVTEX

![NAVTEX](manual/navtex.jpg)
*A NAVTEX message.*

Warnings and weather for ships, on 518 and 490 kHz, and a few HF frequencies. Stations take turns, ten minutes each, every four hours. The **Timetable** says whose turn it is.

- **Search** goes through the frequencies.
- **What shows** hides the kinds you don't want.
- A message that comes twice is put together from both. **\*** means a letter was lost.
- The last 500 messages are kept.

You need an antenna that works on medium wave. **Not for navigation.**

### DSC

![DSC](manual/dsc.jpg)
*Calls between ships and coast stations. The numbers here are made up.*

Ships and coast stations call each other with short bursts of tones. The app shows who calls whom and why, and knows more than 270,000 names.

- 8414.5 and 12577 kHz are the busiest by day, and 4207.5 and 2187.5 kHz by night. **Scan** goes through them.
- Tap a call for everything about it.
- **Filter** finds a name, number or country.

**For listening only. This is no safety equipment.** A call that is missing here means nothing, and distress calls belong to the people whose job they are. Don't answer them on the air.

### CW reader

![The CW reader](manual/cw-reader.jpg)
*Up to eight Morse stations at once.*

Writes down the Morse it hears, a few seconds behind.

- **Hear 3 kHz** opens the filter and reads up to eight stations at once.
- **Auto** follows whoever is sending. Tap a station to stay with it.
- Pale letters are guesses.
- Tap a callsign to log it. Tap a word like QTH or 5NN to see what it means.
- In •••, **A line on the main screen** shows the text there too.

It's good with clean sending. Hand-sent Morse in noise is still hard for it.

These four have been tested with made-up signals and recordings, not much on a live band.

## 23. Log, Channels, Recorder and Web page

### Log

![The log on a map](manual/log-map.jpg)
*The log on the map.*

All apps write their contacts here. For voice and Morse, tap **LOG** in the bottom row.

![A new contact](manual/contact.jpg)
*A new contact. Time, frequency and mode are filled in.*

- **Search**, **Filter** and **Map** are at the top.
- **•••** exports the log as an ADIF file, or brings one in from another program. Contacts that are already there aren't added twice.
- **QRZ** sends your contacts to your logbook on QRZ.com. You need its API key, and QRZ asks for a paid subscription. Nothing is sent until you say so. This hasn't been tried with the real QRZ.com yet.

**The log is on this phone only.** Export it now and then as a backup.

### Channels

Your own list of frequencies, with names. **Add** keeps the present frequency, mode, filter and AGC. Tap a line to go there. Tap **edit** to change it, and drag ≡ to move it. You can export the list, and bring one in. The format is the same as OpenX6100's.

### Recorder

Records what you hear. Tap the red button to start and stop. It goes on under other apps and with the screen off. An hour takes about 22 MB. Tap a recording to play it. **more** has rename, share, save a copy and delete.

In Remote, switch **PHONE** on first. It records what the phone plays.

### Web page

One web page of your choice, inside the app, while the radio keeps running. Good for the page of an antenna tuner or a rotator. Set it up under **My station**.

## 24. Remote

### How it works

The radio stays in the shack, connected to a Linux PC. The server on the PC runs the radio and does the signal processing. The phone gets the picture and the sound, and sends your voice. Installing and pairing are in the [guide](GUIDE.md#7-remote-the-radio-in-the-shack-you-on-the-couch).

### Discovery on the phone

![Discovery in Remote](manual/discovery.jpg)
*☰ → Discovery → Remote.*

- **Home address, Away, Pairing key:** filled in when you scan the code. The phone tries the home address first.
- **Connect, Disconnect, Scan a new key.** Disconnect lets go of the radio, so another program on the PC can use it.
- **WATERFALL OVER THE LINK:** **Light** about 70 MB an hour, **Medium** 130, **Full** 260.
- **Shack speaker:** the speaker at the radio plays too. Off at first, so the shack is quiet.

To hear the radio on the phone, switch on **PHONE**.

### The server's page

![The server's page](manual/server.jpg)
*The server's page on the PC. The key, the code and the addresses are examples.*

Open **DroidHPSDR server** from the applications menu, or `http://127.0.0.1:50101` in a browser. Only that PC can open it.

| Setting | What it does | At first |
|---|---|---|
| **Receive only** | The phone can't transmit at all | **On** |
| **Highest drive** | A limit the phone can't go over | 100 % |
| **Longest transmission** | A limit the phone can't go over | 2 minutes |
| **STOP TRANSMIT** | Stops at once, and switches the phone's transmit off | |
| **New key** | Locks out the paired phone. Use it if you lose the phone | |
| **Start by itself** | The server starts when you log in | Off |
| **Stay awake** | The PC doesn't go to sleep while a phone is connected | On |

**What happened** lists the last events. There is also an icon in the tray, if your desktop has one.

### Staying safe

- The link checks a key but isn't encrypted. **Never forward port 50100 on your router.** Away from home, use a VPN such as Tailscale or WireGuard.
- If the phone disappears, the radio goes back to receive within a second.
- Think about what happens if something fails while you're far away. A way to switch off the station from outside is a good idea.
- Check what your licence says about remote operation.

### What works in Remote

Receiving, tuning, voice, TUNE, PureSignal (if the PC is wired to the radio), and the apps.

CW with a MIDI keyer on the phone works too (see [CW](#15-cw)).

Not yet: a paddle at the phone, VOX, CAT and TCI. The Monitor needs headphones. The radio's settings in Remote are the server's own. They're separate from those you use in Direct.

### For a PC without a screen

```
systemctl --user enable --now droidhpsdr-server
sudo loginctl enable-linger $USER
~/.local/bin/droidhpsdr-server --show-key
```

The last line shows the pairing code in the terminal.

To remove the server, run `./install.sh --remove`.

## 25. Troubleshooting

### Connecting

| What you see | What to try |
|---|---|
| **Waiting for the HL2…** | Give it 30 seconds after switching on. Check the cable, the lights on the network jack, and the adapter's address (169.254.1.1, netmask 255.255.0.0) |
| **Save** is grey in Android's Ethernet settings | Switch Ethernet off on that page first |
| **DroidHPSDR needs the Local network permission** | Android's settings → Apps → droidHPSDR → Permissions |
| **On WiFi: enter the radio's IP address** | ☰ → Discovery, right-hand field |
| It worked, and now nothing | Is another program using the HL2? Switch the HL2 off and on |
| Dropouts in the status line | A better cable or adapter. On WiFi, move closer to the access point |
| It stops when the screen is off | ☰ → Discovery → **Let it run in the background** |

### Sound

| What you see | What to try |
|---|---|
| Signals, but no sound | **PHONE** on, **AF** up, the phone's own volume up, squelch off |
| Plain HL2, no sound | ☰ → SDR Device → HL2+ audio codec → **None**, then use PHONE |
| Distorted, or **ADC OVERLOAD** | Turn **LNA** down |
| Short gaps in Remote | More **Reserve** in ☰ → RX, a lighter waterfall in Discovery |

### Transmitting

| What you see | What to try |
|---|---|
| **🔒 TX off** | ☰ → TX → **Transmit enabled** |
| It stays off in Remote | On the server's page, switch **Receive only** off |
| **Out of band: no transmit here** | Check the frequency, and your region in SDR Device |
| **Mic low** | Raise **MIC GAIN**. Is the right microphone chosen? |
| Keys, but no power | **DRIVE** above 0? **HL2 5 W PA** on? Did **SWR protection** set the drive to 0? |
| **TX timeout** | Let go of PTT, and press again. The time is in ☰ → TX |
| **HIGH SWR** | Stop, and check the antenna, the tuner and the filter board setting |

### Remote

| What it says | What to try |
|---|---|
| **Server not answering** | Is the PC on? Is port 50100 open, TCP and UDP? Is the VPN on, on both? |
| **The key doesn't match** | Scan the code again |
| **Versions don't match** | Update the app and the server to the same version |
| **Another phone is using it** | Only one phone at a time |
| **deskHPSDR has the radio** | Close it on the PC |
| **The server can't find the HL2** | Is the HL2 on, and on the same network as the PC? |
| No code on the server's page | Install `qrencode` on the PC, and open the page again |
| The scanner doesn't open | It needs Google Play services. Type the address and the key instead |

### The apps

| What you see | What to try |
|---|---|
| FT8, FT4, FT2, JS8 or WSPR decode nothing | Is the phone's time right? Is **AF** all the way down? Then nothing gets decoded |
| "The filter cuts the picture" | Tap that line |
| "Your callsign or grid is missing" | ☰ → Apps → **Change** |

### Report it

**☰ → Report bug / idea** fills in the version, the phone and the log for you.

![The report page](manual/report.jpg)
*Say what happened, and how to make it happen again.*

You need a free GitHub account. The whole log is also saved in the phone's Downloads, so you can attach it. Network addresses and the pairing key are taken out, but the report is public, so have a look before you send it.

You can also write on [github.com/randal007/droidHPSDR/issues](https://github.com/randal007/droidHPSDR/issues). Please don't send bugs of this app to the authors of deskHPSDR, piHPSDR or WDSP.

## 26. Not tested yet, and known limits

**Has been on the air:** receive, SSB with the phone's and a Bluetooth microphone, TUNE, PureSignal, FT8 contacts, RADE receive, and remote voice over home WiFi and Tailscale.

**Has not been on the air yet:**

- Transmitting with the apps other than FT8
- Transmitting in RADE
- Most of the TX audio page, and VOX
- The microphone jack of the HL2+, and most CW settings
- CAT and TCI with other programs, and the upload to QRZ.com
- Setting the OC outputs by hand
- The mode finder and the listening apps in daily use
- An HL2 without the HL2+, and Direct over WiFi
- **Transverters: no real one has ever been connected.** A MIDI CW keyer: one tester has connected one, but its new timing has only run on a simulated radio

**Known limits:**

- One receiver. There's no second one yet.
- Landscape only.
- Only the Hermes Lite 2. ANAN and other Protocol 2 radios don't work.
- PureSignal only by cable.
- AM and FM transmit aren't finished.
- No voice keyer, and no CW from a keyboard.
- Other apps on the phone can't get the receiver's sound directly. Android has no virtual audio cable. TCI is the way for programs that know it.
- The solar data in **Display → Info bar** isn't built yet.

## 27. The menu, button by button

![The menu](manual/menu.jpg)
*The menu.*

At the top: **Close menu**, starting or restarting the radio (Direct only), **Minimize** (puts the app in the background, and the radio plays on), **Exit** (stops the radio and closes the app), and **Apps**.

| Button | What's there | More in |
|---|---|---|
| **SDR Device** | Region, IO board, HL2+, filter board, calibration | [18](#18-the-radios-boards-and-setup) |
| **Screen** | Resolution, show or hide parts | [11](#11-how-it-looks) |
| **Display** | Looks, colours, levels, peaks, speed | [11](#11-how-it-looks) |
| **Meter** | Type of meter | [11](#11-how-it-looks) |
| **XVTR** | Transverter bands | [19](#19-transverters) |
| **Discovery** | Connection, Direct or Remote | [2](#2-connecting-to-the-radio), [24](#24-remote) |
| **VFO** | A and B, split, RIT, XIT, step | [5](#5-tuning-vfos-bands-and-memories) |
| **Band, BandStack, Memory** | Bands, last places, M0 to M9 | [5](#5-tuning-vfos-bands-and-memories) |
| **Mode** | Modes | [6](#6-modes) |
| **RX** | Sample rate, gain, sound, offsets | [9](#9-gain-and-agc), [10](#10-sound) |
| **RX Filter** | Filter widths | [7](#7-filters-notches-and-squelch) |
| **Noise** | Noise reduction, notches, squelch | [8](#8-noise-reduction) |
| **AGC** | AGC | [9](#9-gain-and-agc) |
| **Digital drive** | Each digital mode's power, and TUNE | [21](#21-apps-for-talking) |
| **TX** | Transmit enabled, timeout, protection | [13](#13-transmitting) |
| **PA** | Power calibration per band | [13](#13-transmitting) |
| **TX audio, VOX** | Processor, CFC, equalizer, VOX, gate | [14](#14-tx-audio) |
| **PureSignal** | PureSignal and AmpView | [16](#16-puresignal) |
| **CW** | Keyer | [15](#15-cw) |
| **DSP, WDSP EQ** | Filter type, binaural, RX equalizer | [8](#8-noise-reduction) |
| **Ant** | Receive input for each band | [18](#18-the-radios-boards-and-setup) |
| **OC Output** | The seven switch outputs | [18](#18-the-radios-boards-and-setup) |
| **Spots** | DX cluster, Reverse Beacon, mode finder | [12](#12-spots-and-the-mode-finder) |
| **Toolbar** | Change the bottom row | [4](#4-the-bottom-row) |
| **CAT, TCI, MIDI** | Other programs and controllers | [20](#20-cat-tci-and-midi) |
| **About** | Version, thanks, licences | [28](#28-thanks-and-licences) |
| **Report bug / idea** | Write a report | [25](#25-troubleshooting) |

## 28. Thanks and licences

This app stands on other people's work.

- **deskHPSDR** by Heiko Amft DL1BZ: the radio itself. It comes from **piHPSDR** by John Melton G0ORX/N6LYT and Christoph van Wüllen DL1YCF.
- **WDSP** by Warren Pratt NR0V: all the signal processing, and PureSignal.
- **OpenX6100**, where most of the apps come from: Hany El Imam, Kris SP2KMO, Oleg Belousov R1CBU and Randal Warren VE7NHW.
- **FT8 and FT4:** Joe Taylor K1JT and the WSJT-X team, Steffen Lav OZ1LAV (qmx-panadapter), and ft8_lib by Kārlis Goba YL3JG. **FT2** is a mode by Martino Merola IU8LMC. The idea of full auto comes from **WSJT-Z** by Tom Rudziński SQ9FVE and its contributors.
- **JS8:** its core is the JS8Call-improved team's, from their Android port by punk-kaos. The team: Chris Olson AC9KH, Allan Bazinet W6BAZ, Wyatt KJ4CTD, Joe Counsil K0OG, Andreas DJ3EI, Rob K4RWR and Jordan Sherer KN4CRD, who made JS8 and JS8Call.
- **RADE:** David Rowe VK5DGR, Jean-Marc Valin and the FreeDV project.
- **Olivia** by Pawel Jalocha SP9VRC, **PSK31** by Peter Martinez G3PLX, **WSPR** after Andy Talbot G4JNT's description, **SSTV**'s line finding after QSSTV by Johan Maes ON4QZ.
- **Hell:** after Murray Greenman ZL1BPU's descriptions of the modes, by him, Nino Porcino IZ8BLY and Con Wassilieff ZL2AFP; fonts and RSID from **[fldigi](https://www.w1hkj.org/)** by Dave Freese W1HKJ; frequencies from the **[Feld Hell Club](https://sites.google.com/site/feldhellclub/)**; invented by Rudolf Hell
- **Winlink:** the mail part is **[Pat](https://getpat.io)** by Martin Hebnes Pedersen LA5NTA, its VARA part by Jeremy Bush; the modem is **[VerityRF](https://verityrf.com)**.
- **CW reader:** the networks of DeepCW by e04 and of Modern CW Decoder by SP9EPS.
- **Maps, lists and data:** NASA, Natural Earth, AD1C's country file, the World NAVTEX Database, the ship lists named in the app, PSK Reporter, WSPRnet and wspr.live.

The full list is in the app under ☰ → **About**, with every licence text under **Licences**.

droidHPSDR is free software under the GNU General Public License, version 3 or later. It comes without any warranty. The source code is on [github.com/randal007/droidHPSDR](https://github.com/randal007/droidHPSDR). It isn't an official product of any of the projects above.
