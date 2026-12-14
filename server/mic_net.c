/*
 * mic_net.c — the phone's microphone on droidhpsdr-server, and the PTT that rides with it (REMOTE-PLAN
 * section 7b/7c).
 *
 * While the phone's PTT is held it sends 20 ms Opus packets of its microphone by UDP (link.c checks
 * their signature and that each number is newer than the last: no replays). Each packet says whether
 * PTT is still held. Here:
 *  - The first packet of an over keys the radio (droid_tx_set TX_PTT, the same way in as the screen PTT,
 *    so every check of transmit.c applies) and starts the jitter buffer afresh. The buffer is the
 *    phone's own one for the receive sound (android/native/app/remote_sound.c, rs_*: decode, FEC and
 *    concealment, a target that starts at 80 ms and grows after a gap, the clock drift): the server
 *    doesn't play the phone's sound, so it is free here. While the buffer fills, the radio sends
 *    silence: the amplifier settles, no word is cut.
 *  - Every packet tells transmit.c the PTT is still held (droid_tx_ptt_seen: the screen PTT's 1.5 s
 *    check stays behind this one).
 *  - The release: the phone's last packets say "let go". The radio stays keyed until what is in the
 *    buffer has gone out (its fill, plus 40 ms), so the last word isn't cut; upstream's graceful MOX off
 *    plays WDSP's own tail after that.
 *  - No packet for 0.5 s (Randal, 2026-12-14): the link is gone, back to receive now. Section 6's check
 *    (a second without any line from the phone) is behind that too.
 * audio_net.c's input side pulls 20 ms from the buffer every 20 ms into upstream's mic ring
 * (buffered_audio.c), as the phone's AAudio microphone does in Direct; silence when no over is going.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <stdatomic.h>
#include <stdint.h>
#include <time.h>

#include "droid_app.h"
#include "remote_sound.h"

#include "link.h"
#include "mic_net.h"

#define UNKEY_AFTER 0.5   /* s without a packet (Randal, 2026-12-14) */
#define REPEAT 0.25       /* the PTT asked again this often while held (a refused press is tried again, as the screen's) */

static atomic_int active;      /* an over is going (keyed, or draining): the input side pulls from the buffer */
static int keyed;              /* we asked for PTT (main thread) */
static double last_at, asked_at, release_at;
static unsigned overs, releases, dropouts;

static double mono(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec + t.tv_nsec / 1e9;
}

static void unkey(const char *why) {
  if (!keyed) return;
  keyed = 0;
  release_at = 0;
  atomic_store(&active, 0);
  droid_tx_set(TX_PTT, 0);
  rs_stat s;
  rs_stats(&s);
  server_say("mic: back to receive (%s); %u packets, %u rebuilt, %u concealed, %u gaps", why, s.packets, s.fec, s.plc,
             s.underruns);
}

void mic_net_packet(uint32_t seq, int ptt, const uint8_t *opus, int n) {
  double t = mono();
  if (!keyed) {
    if (!ptt) return;   /* the tail of an over that is already over */
    rs_reset();
    keyed = 1;
    release_at = 0;
    asked_at = t;
    overs++;
    atomic_store(&active, 1);
    droid_tx_set(TX_PTT, 1);
    server_say("mic: PTT from the phone");
  }
  last_at = t;
  if (n > 0) rs_packet(seq, opus, n);
  if (ptt && release_at) release_at = 0;   /* pressed again before the last over had gone out: one over */
  if (ptt) {
    droid_tx_ptt_seen();
    if (t - asked_at >= REPEAT) { droid_tx_set(TX_PTT, 1); asked_at = t; }
  } else if (!release_at) {
    rs_stat s;
    rs_stats(&s);
    release_at = t + s.fill_ms / 1000.0 + 0.04;   /* what's buffered goes out first */
    releases++;
  }
}

void mic_net_tick(void) {
  if (!keyed) return;
  double t = mono();
  if (release_at && t >= release_at) unkey("released");
  else if (t - last_at > UNKEY_AFTER) { dropouts++; unkey("no mic packets for 0.5 s"); }
}

void mic_net_reset(const char *why) { unkey(why); }

int mic_net_active(void) { return atomic_load(&active); }

void mic_net_counts(unsigned *o, unsigned *r, unsigned *d) { *o = overs; *r = releases; *d = dropouts; }
