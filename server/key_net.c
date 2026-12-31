/*
 * key_net.c — a MIDI keyer plugged into the phone keys the radio through the network, with its own timing (REMOTE-PLAN
 * section 9 B).
 *
 * The phone (CwKey.kt) puts its clock's time on every press and release of the keyer's two notes, PTT and key, and sends
 * them by UDP at once, in a signed 'K' packet (key_net.h); every packet repeats the last 12, so a lost one costs nothing.
 * While keying one goes out every 20 ms, one more 8 ms after a press, 5 a second otherwise while a keyer is there. Here:
 *  - The clocks: the packet that came quickest in the last 10 s says what the phone's clock is here; how much later the
 *    slowest one came is the link's unevenness.
 *  - The delay: that unevenness and 15 ms, 60 ms at least and 400 at most. Every press is played that long after it was
 *    made (android/native/app/cw_play.c), so what the network does isn't in the dits. It changes only in a pause of
 *    a quarter of a second, never inside a letter; and gets shorter by a quarter of that pause at most, or words would
 *    run together.
 *  - A press that comes too late all the same moves itself and all after it, a release too: a pause gets longer, no dit gets lost.
 *    Up to those 400 ms: what is older than that by the time it comes isn't sent any more, or the rest would stay late.
 *  - PTT is in every packet's flags as well: held up at the start of an over for longer than the 12 last presses, it still
 *    counts. The flags count the PTT's presses too: an over ended here doesn't start again, a new one does.
 *  - The key can't stay down: each packet says how far the key is known. A key down 40 ms past that goes up; no packet for
 *    0.5 s, and the radio goes back to receive. Section 6's second without any line is behind that.
 * The sidetone is made on the phone (cw_side.c), at once; upstream's own, which would get there late, isn't sent.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <string.h>

#include "droid_app.h"

#include "key_net.h"
#include "link.h"
#include "web.h"

#define WINDOW 10000000LL     /* us the link's unevenness is looked at */
#define MARGIN 15000
#define DELAY_MIN 60000
#define DELAY_NEW 100000      /* until a second of packets has come */
#define DELAY_MAX 400000
#define PAUSE 250000          /* the delay changes only after a pause this long */
#define GONE 500000

static struct { long long at, off; } win[1024];   /* packets, and presses: when, and our clock minus the phone's */
static unsigned win_n;        /* put in; the last 1024 are there */
static long long base;        /* our clock minus the phone's, and the delay: when a press is played */
static int have_base;
static uint32_t ev_last;      /* the last event taken */
static int have_ev;
static long long ev_at;       /* the phone's time of it */
static int ptt;               /* the phone holds PTT */
static int press = -1, ended_press = -1;   /* the phone's PTT, counted (flags): the newest, and the one stop() ended */
static int tell;              /* an over is ended but not yet played out: then say how it went */
static long long heard_at;
static struct { long long delay, uneven; unsigned pressed, cut, missed, moved; } over;

static void seen(long long at, long long off) {
  win[win_n % 1024].at = at;
  win[win_n % 1024].off = off;
  if (++win_n == 2048) win_n = 1024;
}

static uint32_t u32(const uint8_t *b) { return (uint32_t)b[0] | (uint32_t)b[1] << 8 | (uint32_t)b[2] << 16 | (uint32_t)b[3] << 24; }

/* where a press should be played from now on; *delay after it was made; *uneven: slowest packet minus quickest */
static long long best(long long now, long long *delay, long long *uneven) {
  long long lo = 0, hi = 0, first = now;
  int any = 0;
  for (unsigned i = 0; i < win_n && i < 1024; i++) {
    if (now - win[i].at > WINDOW) continue;
    if (!any || win[i].off < lo) lo = win[i].off;
    if (!any || win[i].off > hi) hi = win[i].off;
    if (win[i].at < first) first = win[i].at;
    any = 1;
  }
  long long d = hi - lo + MARGIN, least = now - first < 1000000 ? DELAY_NEW : DELAY_MIN;
  *uneven = hi - lo;
  *delay = d < least ? least : d > DELAY_MAX ? DELAY_MAX : d;
  return lo + *delay;
}

static void ended(const char *why) {
  unsigned p, c, m;
  droid_cwp_counts(&p, &c, &m);
  server_say("cw key: %s; %u presses, played %lld ms after they were made (the link's unevenness %lld ms); %u moved, %u cut short, %u lost", why,
             p - over.pressed, over.delay / 1000, over.uneven / 1000, over.moved, c - over.cut, m - over.missed);
}

static void ptt_down(void) {
  if (ptt) return;
  ptt = 1;
  if (tell) tell = 0;   /* before the last one had gone out: one over */
  else {
    over.moved = 0;
    droid_cwp_counts(&over.pressed, &over.cut, &over.missed);
    server_say("cw key: PTT from the phone");
  }
}

void key_net_packet(const uint8_t *b, size_t n) {
  int k = n >= KEY_HDR ? b[KEY_HDR - 1] : 99;
  if (k > KEY_EVENTS || n != KEY_HDR + (size_t)k * KEY_EVENT) return;
  long long now = droid_cwp_now(), phone = (long long)((uint64_t)u32(b + 7) | (uint64_t)u32(b + 11) << 32);
  uint32_t newest = u32(b + 15);
  seen(now, now - phone);
  heard_at = now;
  if (!have_ev) { have_ev = 1; ev_last = newest - (uint32_t)k; }   /* the first packet: what it carries is new */
  int gap = (int32_t)(newest - (uint32_t)k - ev_last) > 0, flag = b[2] & 1;   /* gap: presses we'll never hear of */
  press = b[2] >> 2;
  if (gap && flag && !ptt && press != ended_press) {
    ptt_down();
    droid_cwp_event(now, CWP_PTT, 1);
  }
  for (int i = k - 1; i >= 0; i--) {   /* oldest first */
    uint32_t no = newest - (uint32_t)i;
    if ((int32_t)(no - ev_last) <= 0) continue;
    ev_last = no;
    const uint8_t *e = b + KEY_HDR + i * KEY_EVENT;
    long long t = phone - u32(e);
    int down = e[4] & 1, kind = e[4] & 2 ? CWP_PTT : CWP_KEY;
    int idle = droid_cwp_idle();
    if (!have_base || t - ev_at >= PAUSE) {   /* what still waits is before that pause: the order holds */
      long long d, u, was = base - (t - ev_at) / 4, want = best(now, &d, &u);
      if (have_base && (ptt || !idle) && want < was) { d += was - want; want = was; }
      base = want;
      have_base = 1;
      if (!ptt || d > over.delay) { over.delay = d; over.uneven = u; }
    }
    ev_at = t;
    long long d, u, most = best(now, &d, &u) - d + DELAY_MAX, soonest = now + (down && idle ? 5000 : 0);
    if (t + most > now) seen(now, now - t);   /* a press whose packet got lost came with the next one: that counts too */
    if (kind == CWP_KEY && t + base < soonest) {
      if (t + most < soonest) {   /* too old; a release still lets go */
        if (!down) droid_cwp_event(now, kind, 0);
        continue;
      }
      base = soonest - t;
      over.moved++;
    }
    if (kind == CWP_PTT && down) ptt_down();
    if (kind == CWP_PTT && !down && ptt) { ptt = 0; tell = 1; }
    droid_cwp_event(t + base, kind, down);
  }
  if (gap && !flag && ptt) {   /* its release was among those */
    ptt = 0;
    tell = 1;
    droid_cwp_event(phone + base, CWP_PTT, 0);
  }
  if (have_base) droid_cwp_horizon(phone + base);
}

static void stop(const char *why) {
  if (!ptt) return;
  ptt = 0;
  ended_press = press;
  droid_cwp_drop(1);
  droid_midi_cw_ptt(0);
  ended(why);
  web_event("Back to receive: %s", why);
}

void key_net_tick(void) {
  if (tell && droid_cwp_idle()) { tell = 0; ended("back to receive"); }
  if (ptt && droid_cwp_now() - heard_at > GONE) stop("no word from the CW key for 0.5 s");
}

void key_net_reset(const char *why) {
  stop(why);
  win_n = 0;
  have_base = have_ev = 0;
  press = ended_press = -1;
}

/* upstream's sidetone (transmitter.c, only while the computer keys) would come back to the phone late, over the phone's own */
struct _receiver;
int __real_cw_audio_write(struct _receiver *rx, float sample);
int __wrap_cw_audio_write(struct _receiver *rx, float sample) { return __real_cw_audio_write(rx, droid_midi_cw_on() ? 0.0f : sample); }
