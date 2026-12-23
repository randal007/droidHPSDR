/*
 * wspr_tx.c — the WSPR app's beacon (wspr_app.h): your call, grid and power in one slot of every N, which one of them by
 * chance, so two stations with the same N don't hide each other for good (OpenX6100's src/wspr_app.c).
 *
 * An over: MOX at 0.3 s, the tones from 1 s (WSPR's), 110.6 s of them, MOX off. The sound goes in where FT8's does
 * (ft8_tx.c), and like it is keyed through droid_mox_request(): Transmit enabled, the band edges, TX inhibit, the TX timeout
 * and the remote link's watch all hold. The power is the sound's level under the drive: the drive itself is never touched,
 * so nothing has to be put back. Whatever ends it, but a slot it had to leave out, switches the beacon off.
 *
 * Three threads: the UI's commands (under lock), radio_core.c's loop keys the radio (poll), the protocol's takes the
 * samples (droid_wspr_mic, no locks). GPL v3 or later.
 */
#include "wspr_app.h"

#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#ifndef __ANDROID__
#include <sys/timex.h>
#endif

#include "radio.h"
#include "receiver.h"
#include "transmitter.h"

#include "app_tx.h"
#include "droid_app.h"
#include "wspr_encode.h"

#define KEY_AT 0.3                  /* s into the slot */
#define TONES_AT 1.0
#define LATE 2.5                    /* s: up to here an over can start; its beginning is left out */
#define LEAD 0.15                   /* s: the sound's way through WDSP to the radio (as FT8: measured) */
#define FIFO 0.05
#define LEVEL 0.95
#define TONE (12000.0 / 8192.0)     /* Hz between the four tones */
#define SWR_MAX 3.0                 /* for this long, and the beacon is off: nobody may be watching */
#define SWR_FOR 0.5

static pthread_mutex_t lock = PTHREAD_RECURSIVE_MUTEX_INITIALIZER_NP;   /* transmit.c may call back (droid_wspr_tx_end) */
static char call[16], grid[8];                 /* under lock, with what follows */
static int tx_hz = 1500, want_mw = 200, report = -1;
static int period;                             /* one slot in this many; 0 = off */
static int64_t group, next_slot;               /* the slots' numbers (UTC seconds / 120): the N it's in, the one it sends in */
static double armed_at;
static int checked;
static long long dial;                         /* the frequency it was armed on; 0 = not taken yet */
static int stop_why, stops, over_dbm;
static char now_text[40];
static double swr_since;
static atomic_int halt_now;
static _Atomic int64_t over_slot = -1;

#ifdef WSPR_TEST                    /* the tests have a clock of their own */
double wspr_wall(void);
#define wall wspr_wall
#else
static double wall(void) {
  struct timespec t;
  clock_gettime(CLOCK_REALTIME, &t);
  return t.tv_sec + t.tv_nsec * 1e-9;
}
#endif

/* ---- the power ---- */

int wspr_dbm(double mw) {
  double x = 10 * log10(mw > 1 ? mw : 1), best = 1e9;
  int d = 0;
  for (int i = 0; i <= 60; i++)
    if ((i % 10 == 0 || i % 10 == 3 || i % 10 == 7) && fabs(i - x) < best) { best = fabs(i - x); d = i; }
  return d;
}

/* what the radio gives now with a full sound: deskHPSDR reads the HL2's drive as 0.05 W a step (sliders.c) */
static double full_mw(void) {
  double d = transmitter ? transmitter->drive : 0;
  int cap = atomic_load(&droid_drive_cap);
  return 50.0 * (d > cap ? cap : d);
}
static double sends_mw(void) { double f = full_mw(); return f < want_mw ? f : want_mw; }
static _Atomic double gain = 0;
static void set_gain(void) {
  double f = full_mw();
  atomic_store(&gain, f > 0 ? sqrt(sends_mw() / f) : 0);
}

/* ---- the sound ---- */

double wspr_tx_sample(const uint8_t symbols[162], double hz, long n, double *ph) {
  if (n < 0 || n >= WSPR_TX_LEN) return 0;
  double s = sin(*ph);
  *ph += 2 * M_PI * (hz + TONE * (symbols[n / 32768] - 1.5)) / 48000.0;
  if (*ph > 2 * M_PI) *ph -= 2 * M_PI;
  const long ramp = 960, left = WSPR_TX_LEN - 1 - n;   /* 20 ms up and down */
  if (n < ramp) s *= 0.5 * (1 - cos(M_PI * n / ramp));
  if (left < ramp) s *= 0.5 * (1 - cos(M_PI * left / ramp));
  return s;
}

enum { K_OFF, K_ON, K_TAIL };                  /* TAIL: MOX is on its way off: silence, never the microphone */
static atomic_int keyed;
static struct { uint8_t symbols[162]; double hz; } gen;   /* written while nothing is keyed */
static atomic_int gen_fresh;
static _Atomic double gen_t0;                  /* when its first tone goes in, wall clock */

int droid_wspr_keyed(void) { return atomic_load(&keyed) != K_OFF; }

int droid_wspr_mic(double *sample) {
  static long n;                               /* this thread's: the sample of the over; -1 = not begun */
  static long since;
  static double ph;
  int k = atomic_load(&keyed);
  if (k == K_OFF) return 0;
  *sample = 0;
  if (k == K_TAIL || !radio_is_transmitting()) return 1;
  if (atomic_exchange(&gen_fresh, 0)) { n = -1; since = 0; ph = 0; }
  if (n < 0) {
    double t = wall() - atomic_load(&gen_t0);
    if (t < 0) return 1;
    n = (long)(t * 48000);
  }
  if (n >= WSPR_TX_LEN) return 1;
  double v = wspr_tx_sample(gen.symbols, gen.hz, n++, &ph) * LEVEL * atomic_load(&gain);
  if (since < 960) v *= 0.5 * (1 - cos(M_PI * since++ / 960));   /* a late start doesn't click */
  *sample = v;
  return 1;
}

/* ---- when, under lock ---- */

static uint32_t rnd(void) {                    /* xorshift32 */
  static uint32_t r;
  if (!r) {
    struct timespec t;
    clock_gettime(CLOCK_REALTIME, &t);
    r = (uint32_t)t.tv_sec ^ ((uint32_t)t.tv_nsec << 8);
    if (!r) r = 0x1234567u;
  }
  r ^= r << 13;
  r ^= r >> 17;
  r ^= r << 5;
  return r;
}
static void draw(int64_t from) { group = from; next_slot = from + rnd() % (unsigned)period; }
/* that slot is over, or left out: the next N's */
static void go_on(int64_t slot) {
  int64_t g = group + period;
  while (g + period <= slot) g += period;      /* the PC slept */
  do { draw(g); g += period; } while (next_slot <= slot);
}

static void stopped(int why) {
  period = 0;
  stop_why = why;
  stops++;
  droid_log("WSPR TX: stopped (%d)", why);
}

static int encode(uint8_t symbols[162], int dbm) { return wspr_encode(call, grid, dbm, symbols) == 0; }

/* Words: set call grid hz mw report   hz: 1405 .. 1595; mw: the radio's power; report: the dBm the message says, -1 = the radio's own
 *        tx period                    one slot in `period`; 0: off, and what's being sent stops */
void droid_wspr_cmd(const char *cmd) {
  char b[128], *f[7] = { 0 };
  int n = 0;
  snprintf(b, sizeof b, "%s", cmd);
  for (char *p = b; n < 7;) {
    f[n++] = p;
    p = strchr(p, '\t');
    if (!p) break;
    *p++ = 0;
  }
  pthread_mutex_lock(&lock);
  if (!strcmp(f[0], "set") && n >= 6) {
    int hz = atoi(f[3]), mw = atoi(f[4]), r = atoi(f[5]);
    snprintf(call, sizeof call, "%.12s", f[1]);
    snprintf(grid, sizeof grid, "%.4s", f[2]);
    tx_hz = hz < 1405 ? 1405 : hz > 1595 ? 1595 : hz;
    want_mw = mw < 10 ? 10 : mw > 5000 ? 5000 : mw;
    report = r < 0 ? -1 : r > 60 ? 60 : r;
    if (period && !call[0]) stopped(FTS_NO_CALL);
  } else if (!strcmp(f[0], "tx") && n >= 2) {
    int p = atoi(f[1]);
    uint8_t s[162];
    stop_why = 0;
    if (p <= 0) {
      period = 0;
      atomic_store(&halt_now, 1);
    } else {
      double t = wall();
      int64_t slot = (int64_t)floor(t / WSPR_SLOT);
      int first = atomic_load(&keyed) == K_OFF && t - (double)slot * WSPR_SLOT < TONES_AT;
      period = p > 60 ? 60 : p;
      draw(first ? slot : slot + 1);
      armed_at = t;
      dial = 0;
      checked = 0;
      if (!call[0]) stopped(FTS_NO_CALL);
      else if (!encode(s, 30)) stopped(FTS_MESSAGE);
    }
  }
  pthread_mutex_unlock(&lock);
}

void wspr_tx_state(char *buf, int size) {
  pthread_mutex_lock(&lock);
  int sending = atomic_load(&keyed) == K_ON;
  double mw = sends_mw();
  int64_t slot = sending ? atomic_load(&over_slot) : period ? next_slot : 0;
  snprintf(buf, (size_t)size, "%d\t%d\t%lld\t%.0f\t%d\t%d\t%d\t%s", period, sending, (long long)slot * WSPR_SLOT, mw,
           sending ? over_dbm : report >= 0 ? wspr_dbm(pow(10, report / 10.0)) : wspr_dbm(mw), stop_why, stops, sending ? now_text : "");
  pthread_mutex_unlock(&lock);
}

int wspr_tx_sent_in(int64_t slot) { return atomic_load(&over_slot) == slot / WSPR_SLOT; }

/* ---- keying: radio_core.c's loop thread ---- */

/* a slot is two minutes by the world's clock: one that isn't set by it would send over others. (A phone's is: Wspr.kt.) */
static int clock_set(void) {
#ifdef __ANDROID__
  return 1;
#else
  struct timex t = { 0 };
  return adjtimex(&t) != TIME_ERROR;
#endif
}

static int why_not(void) {
  int limit = droid_tx_time_limit();
  if (limit > 0 && limit < 113) return FTS_TIME;
  if (!clock_set()) return FTS_CLOCK;
  int why = app_tx_why_not(tx_hz - 3, tx_hz + 3);
  return why || full_mw() > 0 ? why : FTS_DRIVE;   /* keyed for two minutes with nothing to send */
}
static int passes(int why) { return why == FTS_BUSY || why == TXR_LINK || why == TXR_KEY; }

static void unkey(void) {                      /* the over has ended, or is cut short */
  if (atomic_load(&keyed) != K_ON) return;
  if (droid_tx_operator_ptt() || tune) { atomic_store(&keyed, K_OFF); return; }   /* the operator has it now */
  droid_mox_request(GINT_TO_POINTER(0));       /* first: from here transmitter.c takes no new sample */
  atomic_store(&keyed, K_TAIL);
}

void droid_wspr_tx_end(int why) {
  pthread_mutex_lock(&lock);
  if (period || atomic_load(&keyed) == K_ON) stopped(why);
  pthread_mutex_unlock(&lock);
  if (atomic_load(&keyed) == K_ON) atomic_store(&keyed, K_TAIL);
}

void droid_wspr_tx_stop(void) {
  droid_wspr_tx_end(FTS_ENDED);
  atomic_store(&keyed, K_OFF);
}

void droid_wspr_operator(void) {
  droid_wspr_tx_end(FTS_OPERATOR);
  atomic_store(&keyed, K_OFF);                 /* the microphone is theirs */
}

void droid_wspr_tx_poll(void) {
  int k = atomic_load(&keyed);
  if (k == K_TAIL && !radio_is_transmitting()) { atomic_store(&keyed, K_OFF); k = K_OFF; }
  if (atomic_exchange(&halt_now, 0) && k == K_ON) { unkey(); return; }
  double t = wall();
  int64_t slot = (int64_t)floor(t / WSPR_SLOT);
  double in = t - (double)slot * WSPR_SLOT;
  pthread_mutex_lock(&lock);
  if (period && !dial && t - armed_at > 0.3) dial = app_heard_on();   /* what tuned it a moment before has come through by then */
  if (dial && (period || k == K_ON) && llabs(app_heard_on() - dial) > 2) {
    stopped(FTS_MOVED);
    if (k == K_ON) unkey();
  } else if (k == K_ON) {
    set_gain();                                /* the drive was moved: the same power still */
    double swr = transmitter->fwd > 0.5 ? transmitter->swr : 1.0;
    if (swr <= SWR_MAX) swr_since = 0;
    else if (swr_since == 0) swr_since = t;
    if (!radio_is_transmitting()) {            /* something else ended it */
      stopped(FTS_ENDED);
      atomic_store(&keyed, K_OFF);
    } else if ((high_swr_seen && transmitter->swr_protection) || (swr_since > 0 && t - swr_since > SWR_FOR)) {
      stopped(FTS_SWR);
      unkey();
    } else if (full_mw() <= 0) {               /* or the rest of it, keyed with nothing going out */
      stopped(FTS_DRIVE);
      unkey();
    } else if (t >= atomic_load(&gen_t0) + WSPR_TX_LEN / 48000.0 + LEAD + FIFO) {
      unkey();
    }
  } else if (k == K_OFF && period && dial) {
    if (!checked && t - armed_at > 1) {        /* once, soon: not after 20 minutes of waiting for its slot */
      checked = 1;
      int why = why_not();
      if (why && !passes(why)) stopped(why);
    }
    if (period && (slot > next_slot || (slot == next_slot && in >= LATE))) {
      go_on(slot);
    } else if (period && slot == next_slot && in >= KEY_AT) {
      int why = why_not();
      double mw = sends_mw();
      over_dbm = report >= 0 ? wspr_dbm(pow(10, report / 10.0)) : wspr_dbm(mw);
      if (passes(why)) {
        stop_why = why;                        /* something else is on the air, or the phone was quiet: until it's too late for this slot */
      } else if (why) {
        stopped(why);
      } else if (!encode(gen.symbols, over_dbm)) {
        stopped(FTS_MESSAGE);
      } else {
        stop_why = 0;
        swr_since = 0;
        gen.hz = tx_hz;
        set_gain();
        snprintf(now_text, sizeof now_text, "%s %s %d", call, grid, over_dbm);
        atomic_store(&over_slot, slot);
        atomic_store(&gen_t0, (double)slot * WSPR_SLOT + TONES_AT - LEAD);
        atomic_store(&gen_fresh, 1);
        go_on(slot);
        atomic_store(&keyed, K_ON);            /* before MOX: not one sample of the microphone */
        droid_mox_request(GINT_TO_POINTER(1));
        if (!radio_is_transmitting()) {
          atomic_store(&keyed, K_OFF);
          stopped(FTS_ENDED);
        } else {
          droid_log("WSPR TX %+.2f s: %s, %d Hz, %.0f mW", in, now_text, tx_hz, mw);
        }
      }
    }
  }
  pthread_mutex_unlock(&lock);
}
