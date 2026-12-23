/*
 * wspr_app.c — see wspr_app.h.
 *
 * The way in: the receiver's sound at 12 kHz from app_tap.c, each block with its wall-clock time. A thread turns it into
 * the decoder's 375 Hz baseband as it comes, every sample at its own place in the two-minute slot: a gap (the app was
 * opened, the sound stopped) is filled with silence, so what's heard after it still fits. Up to 12 s may be missing.
 * At 114.5 s, when the latest signal the decoder looks for (2.4 s late) has ended, the slot is decoded.
 * Another frequency starts the slot again; a slot we sent in isn't decoded.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include "wspr_app.h"

#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "app_tap.h"
#include "app_tx.h"
#include "audio_wf.h"
#include "droid_app.h"
#include "wspr_demod.h"
#include "wspr_encode.h"

#define RATE WSPR_DEMOD_RATE        /* 12000, as app_tap.c gives it */
#define CENTRE 1500.0               /* the 200 Hz of WSPR are 1400 .. 1600 Hz above the dial */
#define SEARCH 110.0
#define COLLECT 114.5               /* s of a slot that are listened to */
#define EARLY 1.0                   /* s: the decoder's own zero is the slot's start, a signal's is 1 s after it */
#define MISSING 12.0                /* s of it that may be missing */
#define TRIES 100                   /* signals looked at in a slot (the X6100 has time for 20) */
#define BB (WSPR_SLOT * WSPR_WORK_RATE)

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

/* ---- the events ---- */
static pthread_mutex_t out_lock = PTHREAD_MUTEX_INITIALIZER;
static char *out;
static size_t out_n, out_cap;
static char last_t[160], last_r[32];

static void put(const char *line) {
  pthread_mutex_lock(&out_lock);
  size_t n = strlen(line);
  if (out_n + n + 2 > out_cap && out_cap < 1000000) {
    char *b = realloc(out, out_cap + 8192);
    if (b) { out = b; out_cap += 8192; }
  }
  if (out_n + n + 2 <= out_cap) {
    memcpy(out + out_n, line, n);
    out[out_n + n] = '\n';
    out[out_n += n + 1] = 0;
  }
  pthread_mutex_unlock(&out_lock);
}

/* ---- the sound, from the receiver's thread to ours ---- */
#define WAIT (10 * RATE)
static pthread_mutex_t in_lock = PTHREAD_MUTEX_INITIALIZER;
static float in[WAIT];
static int in_n;
static double in_t0;
static atomic_int on, opened;       /* opened goes up each time it's switched on: what was collected before is dropped */

static void sound(const float *x, int n, double t0, int fresh) {
  pthread_mutex_lock(&in_lock);
  if (fresh || in_n + n > WAIT) in_n = 0;
  if (!in_n) in_t0 = t0;
  if (n <= WAIT) { memcpy(in + in_n, x, (size_t)n * sizeof *x); in_n += n; }
  pthread_mutex_unlock(&in_lock);
}

/* ---- the slot being collected: our thread only ---- */
static wspr_bb_t bb;
static float bb_re[BB], bb_im[BB];
static long bb_n;
static int64_t slot = -1;           /* when it began, UTC seconds */
static long fed;                    /* samples of it so far, silence too */
static long gap;                    /* ...the silence in the place of what wasn't heard */
static int done;                    /* it's decoded, or it can't be */
static long long dial;              /* the frequency it's heard on; 0 = nothing heard yet */

static void begin(int64_t s) {
  slot = s;
  fed = gap = bb_n = 0;
  done = 0;
  dial = 0;
  wspr_bb_init(&bb, CENTRE);
}

static void add(const float *x, long n) {
  long end = (long)(COLLECT * RATE);
  if (fed + n > end) n = end - fed;
  if (n <= 0) return;
  bb_n += wspr_bb_process(&bb, x, n, bb_re + bb_n, bb_im + bb_n, BB - bb_n);
  fed += n;
}

static void silence(long upto) {
  static const float zero[1200];
  long end = (long)(COLLECT * RATE);
  if (upto > end) upto = end;
  while (fed < upto) {
    long n = upto - fed < 1200 ? upto - fed : 1200;
    add(zero, n);
    gap += n;
  }
}

/* sound from t0 on, to its slot (or both of them) */
static void feed(const float *x, long n, double t0) {
  while (n > 0) {
    int64_t s = (int64_t)floor(t0 / WSPR_SLOT) * WSPR_SLOT;
    long at = lround((t0 - (double)s) * RATE), here = (long)WSPR_SLOT * RATE - at;
    if (here > n) here = n;
    if (here < 1) here = 1;
    if (s > slot) begin(s);
    if (s == slot) {
      long skip = 0;
      if (at > fed + RATE / 20) silence(at);
      else if (at < fed - RATE / 20) skip = fed - at;          /* the clock went back: that much is there already */
      if (skip < here) add(x + skip, here - skip);
    }
    x += here;
    n -= here;
    t0 += (double)here / RATE;
  }
}

/* The noise in the slot, as the strength one of a signal's tones would have by it: the 200 Hz in 1.46 Hz steps with a Hann
 * window (a strong station stays where it is), and of those the 30th from the bottom in a hundred, as WSJT-X does: the
 * middle one already has stations in it on a busy band. */
static double noise;
static int up(const void *a, const void *b) { double x = *(const double *)a - *(const double *)b; return x < 0 ? -1 : x > 0; }
static void measure_noise(void) {
  enum { HALF = 68, M = 2 * HALF + 1, L = WSPR_WORK_SYMBOL };
  double p[M] = { 0 }, win[L], w2 = 0;
  for (int i = 0; i < L; i++) { win[i] = 0.5 - 0.5 * cos(2 * M_PI * i / L); w2 += win[i] * win[i]; }
  long blocks = 0;
  for (long at = 0; at + L <= bb_n; at += L) {
    double re[M] = { 0 }, im[M] = { 0 }, all = 0;
    for (int i = 0; i < L; i++) all += bb_re[at + i] * bb_re[at + i] + bb_im[at + i] * bb_im[at + i];
    if (all <= 0) continue;                    /* silence put in for what wasn't heard */
    blocks++;
    for (int b = 0; b < M; b++) {
      double w = -2 * M_PI * (b - HALF) / L, cr = 1, ci = 0, dr = cos(w), di = sin(w);
      for (int i = 0; i < L; i++) {
        double x = bb_re[at + i] * win[i], y = bb_im[at + i] * win[i], t = cr * dr - ci * di;
        re[b] += x * cr - y * ci; im[b] += x * ci + y * cr;
        ci = cr * di + ci * dr;
        cr = t;
      }
      p[b] += re[b] * re[b] + im[b] * im[b];
    }
  }
  qsort(p, M, sizeof p[0], up);
  noise = blocks ? p[M * 3 / 10] / blocks * L / w2 : 0;
}

/* The decoder looks at every quarter of a tone's length and width; a signal in between reads weaker than it is and a little
 * late. Its tones are known once it's decoded: find where they're strongest, and compare that with the noise.
 * Only for the plain message (type 1), which is what we can code again. */
static double tones_at(const uint8_t y[162], double hz, long at) {
  double sum = 0;
  for (int k = 0; k < WSPR_SYMBOLS; k++) {
    double w = -2 * M_PI * (hz - CENTRE + WSPR_WORK_RATE / (double)WSPR_WORK_SYMBOL * (y[k] - 1.5)) / WSPR_WORK_RATE;
    double cr = 1, ci = 0, dr = cos(w), di = sin(w), re = 0, im = 0;
    long i0 = at + (long)k * WSPR_WORK_SYMBOL;
    for (long i = i0; i < i0 + WSPR_WORK_SYMBOL; i++) {
      if (i >= 0 && i < bb_n) { re += bb_re[i] * cr - bb_im[i] * ci; im += bb_re[i] * ci + bb_im[i] * cr; }
      double t = cr * dr - ci * di;
      ci = cr * di + ci * dr;
      cr = t;
    }
    sum += re * re + im * im;
  }
  return sum;
}
static void sharpen(wspr_candidate_t *c, const char *call, const char *grid, int dbm) {
  uint8_t y[162];
  if (wspr_encode(call, grid, dbm, y)) return;
  double hz = c->freq_hz, best;
  long at = lround(c->time_offset_s * WSPR_WORK_RATE), at0 = at;
  best = tones_at(y, hz, at);
  for (int round = 0; round < 2; round++) {
    long a0 = at;
    double h0 = hz;
    for (int i = -6; i <= 6; i++) { double p = tones_at(y, hz, a0 + (round ? 2 : 8) * i); if (p > best) { best = p; at = a0 + (round ? 2 : 8) * i; } }
    for (int i = -6; i <= 6; i++) { double p = tones_at(y, h0 + (round ? 0.02 : 0.06) * i, at); if (p > best) { best = p; hz = h0 + (round ? 0.02 : 0.06) * i; } }
  }
  best /= WSPR_SYMBOLS;
  c->freq_hz = hz;
  c->time_offset_s += (double)(at - at0) / WSPR_WORK_RATE;
  if (noise > 0) c->snr_db = (float)(10 * log10((best > 1.01 * noise ? best - noise : 0.01 * noise) / noise) - 32.3);   /* in 2500 Hz */
}

static int count;
static char calls[TRIES][16];
static void spot(const wspr_candidate_t *got, const char *call, const char *grid, int dbm, int errors, void *ctx) {
  (void)errors; (void)ctx;
  for (int i = 0; i < count; i++) if (!strcmp(calls[i], call) && strcmp(call, "<...>")) return;   /* a strong one's edge: the first was the better */
  if (count < TRIES) snprintf(calls[count++], sizeof calls[0], "%s", call);
  wspr_candidate_t fine = *got, *c = &fine;
  sharpen(c, call, grid, dbm);
  char l[128];
  snprintf(l, sizeof l, "s\t%lld\t%lld\t%d\t%.1f\t%.1f\t%s\t%s\t%d", (long long)slot, dial, (int)lroundf(c->snr_db),
           c->time_offset_s - EARLY, c->freq_hz, call, grid, dbm);
  put(l);
  droid_log("WSPR %s %s %d dBm, %d dB, %.1f Hz", call, grid, dbm, (int)lroundf(c->snr_db), c->freq_hz);
}

static int now_opened;
static bool stop_decoding(void *ctx) { (void)ctx; return !atomic_load(&on) || atomic_load(&opened) != now_opened; }

/* the clock says the slot is over: decode it */
static void finish(void) {
  char l[96];
  silence((long)(COLLECT * RATE));             /* the end may be missing too */
  int sent = wspr_tx_sent_in(slot), heard = !sent && dial && gap <= (long)(MISSING * RATE);
  struct timespec a, b;
  clock_gettime(CLOCK_MONOTONIC, &a);
  count = 0;
  if (heard) measure_noise();
  if (heard) wspr_demod_decode_all(bb_re, bb_im, bb_n, CENTRE, SEARCH, TRIES, spot, stop_decoding, NULL);
  clock_gettime(CLOCK_MONOTONIC, &b);
  done = 1;
  if (stop_decoding(NULL)) return;
  int ms = (int)((b.tv_sec - a.tv_sec) * 1000 + (b.tv_nsec - a.tv_nsec) / 1000000);
  snprintf(l, sizeof l, "e\t%lld\t%lld\t%d\t%d\t%d\t%d", (long long)slot, dial ? dial : app_heard_on(), count, ms, heard, sent);
  put(l);
  droid_log("WSPR slot %lld: %s, %d decoded in %d ms", (long long)slot % 86400, sent ? "sent" : heard ? "heard" : "not heard whole", count, ms);
}

/* ten times a second: the sound that has come, and the clock */
static void step(void) {
  static float x[WAIT];
  double now = wall(), t0;
  pthread_mutex_lock(&in_lock);
  int n = in_n;
  t0 = in_t0;
  memcpy(x, in, (size_t)n * sizeof *x);
  in_n = 0;
  pthread_mutex_unlock(&in_lock);
  int64_t s = (int64_t)floor(now / WSPR_SLOT) * WSPR_SLOT;
  if (s < slot - WSPR_SLOT) slot = -1;         /* the clock was set back */
  long long d = app_heard_on();
  if (dial && llabs(d - dial) > 2 && !done) begin(slot);       /* moved: what came before is another band's */
  if (n > 0) feed(x, n, t0);
  if (n > 0 && !dial && !done) dial = d;
  if (slot >= 0 && !done && (now >= (double)slot + COLLECT + 0.3)) finish();
  if (s > slot) begin(s);
}

static pthread_cond_t wake = PTHREAD_COND_INITIALIZER;
static pthread_mutex_t wake_lock = PTHREAD_MUTEX_INITIALIZER;
static atomic_long missed;                     /* for the r line: samples of this slot that weren't heard */

static void *thread(void *arg) {
  (void)arg;
  for (;;) {
    pthread_mutex_lock(&wake_lock);
    while (!atomic_load(&on)) pthread_cond_wait(&wake, &wake_lock);
    pthread_mutex_unlock(&wake_lock);
    if (atomic_load(&opened) != now_opened) {
      now_opened = atomic_load(&opened);
      slot = -1;
    }
    step();
    atomic_store(&missed, dial ? gap : lround((wall() - (double)slot) * RATE));
    nanosleep(&(struct timespec){ .tv_nsec = 100000000 }, NULL);
  }
  return NULL;
}

void droid_wspr_on(int v) {
  static pthread_mutex_t one = PTHREAD_MUTEX_INITIALIZER;
  static int have_thread;
  pthread_mutex_lock(&one);
  droid_wspr_cmd("tx\t0");
  if (v) {
    pthread_mutex_lock(&out_lock);
    out_n = 0;
    last_t[0] = last_r[0] = 0;
    pthread_mutex_unlock(&out_lock);
    if (!atomic_load(&on)) {
      pthread_mutex_lock(&in_lock);
      in_n = 0;
      pthread_mutex_unlock(&in_lock);
      atomic_fetch_add(&opened, 1);
      if (!have_thread) {
        pthread_t t;
        have_thread = !pthread_create(&t, NULL, thread, NULL);
        if (have_thread) pthread_detach(t);
      }
      awf_zoom(1);
      pthread_mutex_lock(&wake_lock);
      atomic_store(&on, 1);
      pthread_cond_signal(&wake);
      pthread_mutex_unlock(&wake_lock);
      app_tap(TAP_WSPR, sound);
    }
  } else if (atomic_load(&on)) {
    app_tap(TAP_WSPR, NULL);
    atomic_store(&on, 0);
    awf_zoom(0);
  }
  pthread_mutex_unlock(&one);
}

char *droid_wspr_take(void) {
  if (!atomic_load(&on)) return NULL;
  char t[160] = "t\t", r[32];
  wspr_tx_state(t + 2, sizeof t - 2);
  snprintf(r, sizeof r, "r\t%d\t%ld", app_tap_muted(), atomic_load(&missed) / RATE);
  pthread_mutex_lock(&out_lock);
  int new_t = strcmp(t, last_t), new_r = strcmp(r, last_r);
  if (new_t) snprintf(last_t, sizeof last_t, "%s", t);
  if (new_r) snprintf(last_r, sizeof last_r, "%s", r);
  pthread_mutex_unlock(&out_lock);
  if (new_t) put(t);
  if (new_r) put(r);
  pthread_mutex_lock(&out_lock);
  char *b = out_n ? out : NULL;
  if (b) { out = NULL; out_n = out_cap = 0; }
  pthread_mutex_unlock(&out_lock);
  return b;
}
