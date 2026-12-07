# Remote operation: the plan (M10)

**Saved, not started.** Randal, 2026-12-06: "I like this plan"; most of
droidHPSDR's features get finished first. Don't start until Randal says so.

## The idea

Don't send IQ over the internet. Run the radio engine (deskHPSDR's protocol
code + WDSP) on a computer beside the radio, and send the phone only audio,
spectrum rows and control.

    HL2 --wire-- PC: droidhpsdr-server --internet-- phone: droidHPSDR
                 radio engine + WDSP                screen, touch, audio

The computer is **Randal's PC for now** (no Pi yet); later the same program
compiled for a Pi.

| | Internet traffic | Per hour |
|---|---|---|
| Plain P1 over a VPN, 1 receiver, 192k | ~16 Mbit/s | 7 GB |
| Plain P1 over a VPN, 1 receiver, 48k | ~6.4 Mbit/s | 2.9 GB |
| P1 with PureSignal (4 receivers), 192k | ~46 Mbit/s | 21 GB |
| **Engine beside the radio** | **~0.15 Mbit/s** | **70 MB** |

P1 rows: calculated, both directions added (to the radio it is always 3.2).
Last row: an estimate, the "Light" spectrum below + Opus at 32 kbit/s +
packet overhead. DL1BZ: lossless IQ compression saves only about 20 %.

PureSignal works remotely this way: its feedback never leaves the server.

## Packaging

- **The phone app stays one app.** Discovery gets **Direct** (as today) and
  **Remote** (the server's address + a key, typed once). Same radio screens.
  Pictures of the Remote page before building it.
- **droidhpsdr-server:** one program running in the background, with a small
  settings page (below); mostly the app's native code compiled for Linux.
  Same repo.
- **Tailscale (or WireGuard)** on the PC and the phone for encryption and
  away-from-home access; not needed on the home WiFi. No crypto of our own.
- **Opus** for the audio. Randal, 2026-12-06: the library may be added if
  needed (an agreed exception to "no audio libraries"). Uncompressed is
  about 0.8 Mbit/s.
- Radio settings (props file) live on the server, display settings on the
  phone. App and server versions must match: checked when connecting.
- Only one program can use the HL2: deskHPSDR closed while the server runs.

## The server's settings page

Randal's idea, 2026-12-06 ("maybe"): a little GUI on the server with a few
settings, such as receive only and the Tailscale address or key. Randal loved
this outline (same day); still pictures first.
First picture (2026-12-07, not picked yet): `~/Pictures/droidhpsdr-mockups/remote-round1/V1`,
source `tools/mockups/server.html`.

- **A page in the browser**, opened from an icon, not a desktop window: the
  same page then works on a Pi without a screen. The server already needs
  libwebsockets (TCI), which can serve it. It answers **only on the server
  itself**, so a lost phone can't change what's allowed. (Reaching it on a
  Pi without a screen: to be decided.)
- **Safety:** Receive only (on at first; enforced by the server, whatever
  the phone asks), highest drive, TX time limit, a STOP TRANSMIT button.
  The "phone still there?" check is not a setting: always on.
- **Connect a phone:** the home and Tailscale addresses, the port, our own
  pairing key with "New key" (locks out the old phone), a QR code. Tailscale's
  own login stays in Tailscale; we never store it.
- **Radio:** the HL2 found or its IP, start / stop, mute the shack speaker.
- **Computer:** start by itself, stay awake while a phone is connected.
- **Status:** phone connected, delay, data rate, buffer level, on the air.

Everything else (bands, filters, power, waterfall quality) stays on the phone.

## The waterfall stays

2D and 3D, all themes: the server sends rows of numbers, the phone's GPU
draws them as now. A quality setting. Spectrum data alone:

| Quality | Points, rows/s | Rate |
|---|---|---|
| Light | 1024, 15 | 0.07 Mbit/s |
| Medium | 2048, 25 | 0.24 Mbit/s |
| Full phone width | 3120, 30 | 0.44 Mbit/s |

Measured 2026-12-06 on the 20 m test recording (192k, 16384-point FFT, 1 dB
steps in one byte, each point minus its left neighbour, one running zlib
stream flushed per row). Packets can get lost, so the real thing must
compress each row on its own or restart the stream now and then: per-row
zlib measured 0.09 / 0.29 / 0.53.

- Tuning: the picture moves under the finger at once (rows carry their
  frequency); new spectrum and sound follow.
- Zoom: stretch at once, sharpen when the finer rows arrive.
- Bad link: drop spectrum rows first, keep the audio.

## Where it plugs into our code

- `tools/host-test/run.sh` already builds the native core on Linux without
  a phone and runs it against `src/hpsdrsim.c`: the server's starting point.
- Spectrum: every receive row goes through `droid_rows_push()`
  (display_bridge.c). Remote rows call it on the phone; the renderer stays.
- Audio: upstream's `audio_backend.h`. The server gets a network backend
  where the app has `audio_aaudio.c`.
- Control: about 70 `external fun` calls in Kotlin's `Native`. They become
  one interface with two versions, local (JNI) and network.
- No edits to `src/` (CLAUDE.md decision 0).

## What needs care

1. **Transmit safety, before any remote transmit.** Today the HL2 unkeys
   when the phone vanishes (tested 2026-11-25). With the server in between
   it won't: the server keeps feeding it. Everything that transmits (PTT,
   TUNE, Two Tone, Noise, VOX, CW, CAT, TCI, MIDI) needs a "phone still
   there?" check of about 1 s on the server. Today only the screen PTT has
   one (1.5 s, transmit.c); the rest only has the TX timeout.
2. **Buffers.** The HL2's TX FIFO holds about 75 ms (a measurement in
   old_protocol.c's comments) and deskHPSDR asks for 40 ms, so the server
   feeds the HL2 over a wire. The internet ring buffers hold the audio, on
   the phone (receive) and the server (mic): start at 60-100 ms and adjust
   by fill level; not too big (DL1BZ's advice too). The two ends' 48 kHz
   clocks drift apart: buffered_audio.c already corrects for that. Expected
   delay, estimated: 150-200 ms.
3. **Sequence numbers on audio packets**, so a lost one can be concealed.
4. **Android networks:** the app binds its sockets to Ethernet; the remote
   connection must not (default network / VPN).
5. **At the radio:** the HL2+ paddle and mic jack stay there. Phone mic for
   voice; CW needs timed key events, its own step. The HL2+ speaker needs a
   mute: the `old_protocol_audio_samples` linker wrap can probably do it.

## Steps

1. Receive only (sound, waterfall, tuning), home WiFi, server on this PC,
   with the simulator and the test recording.
2. The real HL2, then the phone on mobile data.
3. Voice transmit, after the safety check is tested.
4. CW.
5. A Pi, when there is one.

## Looked at and not used (2026-12-06)

- **A P1/P2 tunnel:** still carries the IQ. DL1BZ's own p2tunnel isn't
  public and is for P2; the HL2 is P1.
- **piHPSDR's client/server** (dl1ycf/pihpsdr, 90fa61d): the same idea as
  ours and worth reading: TCP control, UDP media, Opus, zlib spectrum rows.
  But its remote checks run all through the program (over 200
  `radio_is_remote`), DL1BZ took it out of deskHPSDR, and it would mean
  editing `src/`. No encryption (password check only). From reading the
  code, not tested: its audio packets have no sequence numbers, and a
  client that vanishes silently is only noticed after a 30 s timeout.
- **hl2_relay** (hotpaw2): buffers P1, same bandwidth.
- **Rigflow** (dbourgoyne, Rust, MIT): DSP on the server; no Android client.
