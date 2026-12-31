# Changelog

## Not released yet

The app and the server have to be updated together (connection version 23).

- **Winlink**, a new app: e-mail over the radio, with VARA-compatible sound and no computer. Folders, attachments, the gateways nearest to you (their list also by radio, without internet), mail straight to another station, and a page that shows the whole link: both speeds, signal to noise, every signal on the waterfall *(not on the air yet)*
- **APRS**, a new app: the radio and the modem for the **APRSdroid** app, over VARA HF's packets (10.1482 and 7.0835 MHz). TX is off until you enable it, and only packets with your own callsign go out. In Direct and in Remote
- **CW with a MIDI keyer on the phone, in Remote:** the phone sends each press with its time and the server plays them evenly, so the dits keep their length on WiFi and mobile data. The sidetone comes from the phone, at once. If the connection drops, the key goes up. In Direct the timing is better too: before, each dit could be 3 to 4 ms off (issue 1, only tried with a simulated radio so far)
- MIDI controllers in Remote: **MIDI may transmit** and **Ignore controller pairs** now reach the server, and a controller works again after the connection comes back
- CW with the HL2 on WiFi: the radio now keeps 40 ms of transmit signal in store instead of 12, against "TX buffer ran dry" and chattering relays (issue 1, not tried on a radio yet). On a cable nothing changes. For transmitting a cable, or the server, is still the way to go
- Winlink: the modem no longer takes the channel for busy without end after a strong station
- Winlink on a noisy band: it calls again and again as it should; before, it could stop after the first call. **Ignore BUSY** for a band whose noise looks like a station. A gateway you tap is tuned to at once
- **Hell (Hellschreiber)**, a new app: Feld-Hell, FM 105 / 245, PSK 105 / 245, Slow, MSK 31 / 63, Press, Hell 80, X5, X9, Duplo, S/MT, C/MT. The letters are drawn on paper as they come; the phone reads along and finds callsigns. Fifteen fonts, contest buttons, the paper as a picture to share. The mode finder opens it *(not on the air yet)*
- FT8, FT4, FT2: a settings page, and **full auto**, after WSJT-Z: calls CQ, hunts stations that call CQ, or both, for the time you give it. New countries, the strongest or the farthest first; skips who's in your log; limits for signal, continent and calls; a list of stations never to call. **Auto** selects it, **Enable TX** starts it *(not on the air yet)*
- **Olivia at full power:** at the same drive it gave about a quarter of FT8's power (10 W where FT8 gives 40). Its peaks are now limited and filtered, so it's about three quarters (31 W), with the same peak power and nothing extra beside the signal *(not on the air yet)*
- **Power by hand for each digital mode:** the new **Drive** button at the top of every app that sends. Automatic uses the radio's drive; By hand gives the mode a drive of its own. All of them are on one page too: ☰, then **Digital drive**. **TUNE** there sends a carrier for 10 seconds at most *(not on the air yet)*
- **Exit** in the menu stops the radio and closes the app. The notification comes back if it's swiped away while the radio runs; before, there was no way left to close the app
- **ALC in every app that sends**, beside the power and SWR: green is full power, amber means the app sends too quietly
- FT8: **Settings**, **List**, **Map** and **Split** are no longer cut off on narrower phones. The decode count is gone, **CQ only** is over the list, and the blue frequency on top opens the band list
- FT8: **Hold TX** and **Even / Odd** in the bottom row, as in WSJT-X; without Hold TX your frequency follows the station you call, also in full auto. Full auto can stay in one half of the minute, and can call stations that have just finished a contact
- **The bars on the apps' waterfalls can be dragged** (FT8, JS8, WSPR, JTTY, PSK31, RTTY, Olivia, Hell), with the frequency beside them. In the keyboard modes the bar no longer jumps back for a moment
- "Wait for it": calls a busy station as soon as it's free. CQ in the quieter half of the minute, a clear spot by itself
- The FT8 list shows each station's country and distance; amber is a country that isn't in your log
- FT8, FT4: a station you tap is called at once, also when the time slot has already begun (FT8 up to 11 s into it, FT4 5 s). A tap on another station while you send changes over at once. CQ and automatic answers still wait for a whole slot *(not on the air yet)*

## 1.0-alpha1

The first public release, for testers. Built on deskHPSDR (as of 18 December 2026) and WDSP 2.20.

Marked *(not on the air yet)*: built, tested on a PC or a simulated radio, still to be tried on a real one.

### Screen and tuning

- 3D or 2D spectrum over a waterfall, drawn by the phone's graphics chip. Six 3D looks, eight waterfall colours, pictures behind the 2D spectrum
- Tuning by touch: drag, flick, pinch to zoom, tap a signal, drag the filter's edges, type a frequency. Step arrows for small moves
- S-meter, peak labels, a band plan bar for the three IARU regions
- Two VFOs, band stacks, memories, RIT, XIT, split
- A bottom row of buttons you can arrange yourself

### Receive

- LSB, USB, CW, AM, SAM, FM, digital
- deskHPSDR's noise reduction (NR, NR2, NR3, NR4, NNR), noise blankers, automatic notch, notches you place on the spectrum, squelch, AGC, equalizer, audio peak filter for CW
- Sound on the HL2+ speaker, the phone or Bluetooth headphones, also with the screen off

### Transmit

- SSB voice from the phone's microphone or a Bluetooth headset, TUNE, TX meter, time limit
- Microphone jack of the HL2+ *(not on the air yet)*
- Speech processor, CFC, TX equalizer, VOX, noise gate, monitor *(not on the air yet)*
- PureSignal with AmpView and automatic attenuation
- CW with a paddle on the HL2+. It keys the radio; most of its settings are still to be checked
- Transmit is off until you switch it on, and out of band it refuses

### Digital voice

- RADE V1 and V2 (FreeDV) as modes. Received on the air; transmitting *(not on the air yet)*

### Apps

- FT8, FT4, FT2 with an automatic sequence, a list, and a world map. FT8 has made about half a dozen contacts; FT4 and FT2 *(not on the air yet)*
- JS8 with chat, inbox, heartbeats, APRS and the map *(not on the air yet)*
- PSK31, RTTY, Olivia, JTTY, WSPR, SSTV *(not on the air yet)*
- WeFax, NAVTEX, DSC and a CW reader, receive only
- Log with map, ADIF in and out, upload to QRZ.com
- Channels, a recorder, and a card for a web page of your own
- A mode finder that names digital signals on the waterfall

### Radio and station

- HL2+ companion board, HL2 IO board, N2ADR filter board
- DX cluster and Reverse Beacon Network calls on the spectrum
- CAT, TCI, open collector outputs *(tested on a simulated radio)*
- MIDI controllers and transverters *(never tried with a real one, testers wanted)*

### Remote

- A server for a Linux PC beside the radio: controls, waterfall, sound and voice transmit, over home WiFi or Tailscale
- Pairing by scanning a code
- A settings page on the PC, with receive only, highest drive and a time limit
- Goes back to receive within a second when the phone is gone
- PureSignal in Remote, when the radio is wired to the PC

### Not in it

- A second receiver, portrait screen, voice keyer, CW from the phone in Remote, Protocol 2 radios
