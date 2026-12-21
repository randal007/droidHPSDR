/*
 * ft8_app.c — see ft8_app.h.
 *
 * The way in: receiver.c hands each block of the receiver's sound (48 kHz, stereo, after WDSP: AGC, filter, NR,
 * and the AF volume) to TCI; CMakeLists.txt renames that hand-off in receiver.c to droid_rx_tap_on()/droid_rx_tap()
 * here, which feed the FT8 slots and then pass the block on to TCI unchanged. Nothing in src/ is edited.
 *  - The AF volume is taken back out (WDSP's panel gain), so the slider doesn't change what the decoder gets;
 *    at the slider's bottom (-39.5 dB and under: silence) there's nothing to decode, and the status says so.
 *  - 48 kHz to 12 kHz: a 4:1 low-pass FIR (cut at 4.6 kHz); one channel as the receiver's audio setting says (Left,
 *    Right, or both averaged: binaural's two channels differ, a sum is still linear: code review).
 *  - The clock: each 12 kHz sample gets a wall-clock time from the block's arrival, smoothed, so a slot is the
 *    15 s from :00/:15/:30/:45 (UTC), as WSJT-X's. The decoder thread wakes 0.3 s after each slot's end. After any
 *    gap (FT8 off, the AF slider at the bottom, the radio stopped) the clock starts afresh and only what came after
 *    it counts: old sound never gets a new time (code review).
 *  - The level: each slot is scaled so its quietest stretches (the noise: the median 0.1 s) sit at an RMS of 30,
 *    WSJT-X's usual input level, whatever the receiver's AGC gives (code review).
 *  - The decoder's a7 (messages expected from the slot 30 s before) keeps its own table and moves it on at each
 *    slot of that sequence; after a gap or a change of frequency, the first slot of each sequence is decoded
 *    without a priori, which refills the table, so nothing from another band or long ago is tried (code review).
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include "ft8_app.h"
#include "audio_wf.h"

#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

#include "radio.h"
#include "receiver.h"
#include "vfo.h"
#include "tci_audio.h"
#include "ft8_decode.h"
#include "droid_app.h"

/* ---- the 12 kHz ring, with the wall clock ---- */
#define RING (20 * FT8D_RATE)            /* 20 s: a slot and the margin */
static float ring[RING];                 /* the receiver's sound, volume taken out (scaled per slot later) */
static uint64_t written;                 /* 12 kHz samples ever written */
static uint64_t valid_from;              /* what's before this belongs to an older clock (a gap): not used */
static atomic_int need_reset = 1;        /* a gap: the next block starts the clock afresh */
static double clock0;                    /* the wall time of sample 0, smoothed (written / 12000 later = now) */
static int have_clock;
static pthread_mutex_t ring_lock = PTHREAD_MUTEX_INITIALIZER;

static atomic_int on, muted;
static _Atomic float level_db = -200;    /* the last slot's sound, dBFS of the 12 kHz samples */

/* ---- 4:1 decimation: Blackman-windowed sinc ---- */
#define TAPS 63
static float taps[TAPS];
static float hist[TAPS];
static int hpos, phase;

static void make_taps(void) {
  const double fc = 4600.0 / 48000.0;
  double sum = 0;
  for (int i = 0; i < TAPS; i++) {
    double k = i - (TAPS - 1) / 2.0;
    double s = k == 0 ? 2 * fc : sin(2 * M_PI * fc * k) / (M_PI * k);
    double w = 0.42 - 0.5 * cos(2 * M_PI * i / (TAPS - 1)) + 0.08 * cos(4 * M_PI * i / (TAPS - 1));
    taps[i] = (float)(s * w);
    sum += taps[i];
  }
  for (int i = 0; i < TAPS; i++) taps[i] /= (float)sum;
}

static double wall(void) {
  struct timespec t;
  clock_gettime(CLOCK_REALTIME, &t);
  return t.tv_sec + t.tv_nsec * 1e-9;
}

int droid_rx_tap_on(void) { return atomic_load(&on) || tci_audio_is_active(); }

void droid_rx_tap(struct _receiver *r, const float *samples, unsigned frames) {
  RECEIVER *rx = (RECEIVER *)r;
  if (tci_audio_is_active()) tci_audio_rx_block(rx, samples, frames);
  if (!atomic_load(&on) || rx != active_receiver || frames == 0) return;
  /* the AF volume out again (receiver.c rx_set_af_gain); TCI's own scale too */
  double v = rx->volume;
  if (v <= -39.5) { atomic_store(&muted, 1); atomic_store(&need_reset, 1); return; }
  atomic_store(&muted, 0);
  double back = 1.0 / ((v > 0 ? 1.0 : pow(10.0, 0.05 * v)) * (rx->tci_rxaudio_scale > 0 ? rx->tci_rxaudio_scale : 1.0));
  float out[frames / 4 + 2];
  int ch = rx->audio_channel;
  int n = 0;
  for (unsigned i = 0; i < frames; i++) {
    float l = samples[2 * i], rr = samples[2 * i + 1];
    hist[hpos] = ch == LEFT ? l : ch == RIGHT ? rr : 0.5f * (l + rr);
    hpos = (hpos + 1) % TAPS;
    if (++phase < 4) continue;
    phase = 0;
    float acc = 0;
    for (int k = 0; k < TAPS; k++) acc += taps[k] * hist[(hpos + k) % TAPS];
    out[n++] = (float)(acc * back);
  }
  if (n == 0) return;
  double t = wall();
  pthread_mutex_lock(&ring_lock);
  for (int i = 0; i < n; i++) ring[(written + i) % RING] = out[i];
  written += n;
  double c = t - written / (double)FT8D_RATE;   /* when sample 0 would have been, by this block */
  if (atomic_exchange(&need_reset, 0) || !have_clock || fabs(c - clock0) > 1.0) {
    clock0 = c;                    /* the first, after a gap, or a jump: take it, and forget what came before */
    have_clock = 1;
    valid_from = written - (uint64_t)n;
  } else {
    clock0 += 0.01 * (c - clock0);   /* else smoothed: the blocks' arrival jitters */
  }
  double t0 = clock0 + (double)(written - (uint64_t)n) / FT8D_RATE;
  int fresh = valid_from == written - (uint64_t)n;
  pthread_mutex_unlock(&ring_lock);
  if (fresh) awf_reset();   /* the clock started afresh: so does the waterfall's row */
  awf_push(out, n, t0);     /* the screen's waterfall (shared, audio_wf.h) */
}

/* ---- settings and the decodes ---- */
static pthread_mutex_t q_lock = PTHREAD_MUTEX_INITIALIZER;
static ft8d_opts opts;
static int opts_set;
static char save_dir[256];

#define Q 1000
static struct { uint64_t n; int slot; double t; ft8d_msg m; } q[Q];   /* t: when it was decoded (wall clock) */
static uint64_t q_n;
static unsigned slots_done;
static int last_count, last_ms;

void droid_ft8_settings(int depth, int fmin, int fmax, int rx_hz, const char *mycall, const char *hiscall,
                        const char *hisgrid) {
  pthread_mutex_lock(&q_lock);
  ft8d_opts_default(&opts);
  opts.depth = depth;
  opts.fmin = fmin;
  opts.fmax = fmax;
  opts.rx_hz = rx_hz;
  snprintf(opts.mycall, sizeof opts.mycall, "%s", mycall ? mycall : "");
  snprintf(opts.hiscall, sizeof opts.hiscall, "%s", hiscall ? hiscall : "");
  snprintf(opts.hisgrid, sizeof opts.hisgrid, "%s", hisgrid ? hisgrid : "");
  opts_set = 1;
  pthread_mutex_unlock(&q_lock);
}

void droid_ft8_save_slots(const char *dir) {
  pthread_mutex_lock(&q_lock);
  snprintf(save_dir, sizeof save_dir, "%s", dir ? dir : "");
  pthread_mutex_unlock(&q_lock);
}

static void got(void *ctx, const ft8d_msg *m) {
  int slot = *(int *)ctx;
  pthread_mutex_lock(&q_lock);
  uint64_t n = ++q_n;
  q[n % Q].n = n;
  q[n % Q].slot = slot;
  q[n % Q].t = wall();
  q[n % Q].m = *m;
  pthread_mutex_unlock(&q_lock);
  droid_log("FT8 %06d %3d %4.1f %4.0f %s%s", slot, m->snr, m->dt, m->freq, m->text, m->ap ? " a" : "");
}

uint64_t droid_ft8_lines(uint64_t after, char *buf, int size) {
  int used = 0;
  if (size > 0) buf[0] = 0;
  pthread_mutex_lock(&q_lock);
  uint64_t first = q_n > Q ? q_n - Q + 1 : 1;
  if (after + 1 > first) first = after + 1;
  uint64_t last = after;
  for (uint64_t n = first; n <= q_n; n++) {
    char line[96];
    const ft8d_msg *m = &q[n % Q].m;
    int k = snprintf(line, sizeof line, "%llu\t%06d\t%d\t%.1f\t%.0f\t%s\t%d\n", (unsigned long long)n, q[n % Q].slot,
                     m->snr, m->dt, m->freq, m->text, m->ap);
    if (used + k >= size) break;
    memcpy(buf + used, line, (size_t)k + 1);
    used += k;
    last = n;
  }
  pthread_mutex_unlock(&q_lock);
  return last;
}

uint64_t droid_ft8_recent(double secs) {
  pthread_mutex_lock(&q_lock);
  double since = wall() - secs;
  uint64_t first = q_n > Q ? q_n - Q + 1 : 1, n = q_n;
  while (n >= first && n > 0 && q[n % Q].t >= since) n--;
  pthread_mutex_unlock(&q_lock);
  return n;
}

void droid_ft8_status(char *buf, int size) {
  pthread_mutex_lock(&q_lock);
  snprintf(buf, size, "%d,%u,%d,%d,%.0f,%d", atomic_load(&on), slots_done, last_count, last_ms,
           atomic_load(&level_db), atomic_load(&muted));
  pthread_mutex_unlock(&q_lock);
}

static void save_wav(const char *dir, int64_t start, const int16_t *w, int n) {
  time_t s = (time_t)start;
  struct tm tm;
  gmtime_r(&s, &tm);
  char path[320];
  snprintf(path, sizeof path, "%s/%02d%02d%02d_%02d%02d%02d.wav", dir, tm.tm_year % 100, tm.tm_mon + 1, tm.tm_mday,
           tm.tm_hour, tm.tm_min, tm.tm_sec);
  FILE *f = fopen(path, "wb");
  if (!f) return;
  uint32_t data = (uint32_t)n * 2, riff = 36 + data, rate = FT8D_RATE, br = FT8D_RATE * 2, fmt = 16;
  uint16_t pcm = 1, ch = 1, ba = 2, bits = 16;
  fwrite("RIFF", 1, 4, f); fwrite(&riff, 4, 1, f); fwrite("WAVEfmt ", 1, 8, f); fwrite(&fmt, 4, 1, f);
  fwrite(&pcm, 2, 1, f); fwrite(&ch, 2, 1, f); fwrite(&rate, 4, 1, f); fwrite(&br, 4, 1, f);
  fwrite(&ba, 2, 1, f); fwrite(&bits, 2, 1, f); fwrite("data", 1, 4, f); fwrite(&data, 4, 1, f);
  fwrite(w, 2, (size_t)n, f);
  fclose(f);
}

/* ---- the decoder thread: one slot every 15 s, while on ---- */
static pthread_t thread;
static int started;
static pthread_mutex_t run_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t run_cond = PTHREAD_COND_INITIALIZER;

static void *decoder(void *arg) {
  (void)arg;
  static float raw[FT8D_SLOT_SAMPLES];
  static int16_t slot[FT8D_SLOT_SAMPLES];
  double last_start[2] = { 0, 0 };   /* the last slot decoded of each sequence (even/odd 15 s), and its frequency */
  long long last_freq[2] = { -1, -1 };
  for (;;) {
    pthread_mutex_lock(&run_lock);
    while (!atomic_load(&on)) pthread_cond_wait(&run_cond, &run_lock);
    pthread_mutex_unlock(&run_lock);
    double now = wall();
    double end = floor(now / 15.0) * 15.0 + 15.0;
    double wake = end + 0.3;   /* the last blocks of the slot have come in by then */
    while ((now = wall()) < wake) {
      double d = wake - now;
      struct timespec ts = { (time_t)d, (long)((d - (time_t)d) * 1e9) };
      nanosleep(&ts, NULL);
    }
    if (!atomic_load(&on)) continue;
    /* the slot's 15 s out of the ring, by the clock; what isn't there (before the start, or long gone) is silence */
    double start = end - 15.0;
    int have = 0;
    pthread_mutex_lock(&ring_lock);
    if (have_clock) {
      int64_t i0 = (int64_t)llround((start - clock0) * FT8D_RATE);
      for (int k = 0; k < FT8D_SLOT_SAMPLES; k++) {
        int64_t i = i0 + k;
        if (i >= 0 && (uint64_t)i >= valid_from && (uint64_t)i < written && written - (uint64_t)i <= RING) {
          raw[k] = ring[i % RING];
          have++;
        } else {
          raw[k] = 0;
        }
      }
    }
    pthread_mutex_unlock(&ring_lock);
    if (have < 10 * FT8D_RATE) continue;   /* under 10 s of sound (just switched on, or no radio): nothing worth it */
    /* the level: the median 0.1 s RMS (the noise between signals) to 30, WSJT-X's usual input */
    enum { BL = FT8D_RATE / 10, NB = FT8D_SLOT_SAMPLES / BL };
    static double rms[NB];
    int nb = 0;
    double sq = 0;
    for (int b = 0; b < NB; b++) {
      double e = 0;
      for (int k = b * BL; k < (b + 1) * BL; k++) e += (double)raw[k] * raw[k];
      sq += e;
      if (e > 0) rms[nb++] = sqrt(e / BL);
    }
    for (int a = 1; a < nb; a++) { double x = rms[a]; int b = a - 1; while (b >= 0 && rms[b] > x) { rms[b + 1] = rms[b]; b--; } rms[b + 1] = x; }
    double med = nb ? rms[nb / 2] : 0;
    if (med <= 0) continue;   /* digital silence: nothing to decode */
    double gain = 30.0 / med;
    for (int k = 0; k < FT8D_SLOT_SAMPLES; k++) {
      double x = raw[k] * gain;
      slot[k] = x > 32767 ? 32767 : x < -32768 ? -32768 : (int16_t)lrint(x);
    }
    float slot_db = (float)(10 * log10(sq / have + 1e-30));   /* the receiver's sound, dBFS (volume taken out) */
    atomic_store(&level_db, slot_db);
    time_t s = (time_t)start;
    struct tm tm;
    gmtime_r(&s, &tm);
    int hhmmss = tm.tm_hour * 10000 + tm.tm_min * 100 + tm.tm_sec;
    pthread_mutex_lock(&q_lock);
    ft8d_opts o = opts;
    if (!opts_set) ft8d_opts_default(&o);
    char dir[256];
    snprintf(dir, sizeof dir, "%s", save_dir);
    pthread_mutex_unlock(&q_lock);
    o.slot = hhmmss;
    /* a7's table: the first slot of each sequence after a gap or a new frequency goes without a priori */
    int seq = ((int64_t)start / 15) % 2;
    long long fr = 0;   /* what's heard: CTUN's tuned frequency, RIT and the mode count too (code review) */
    if (active_receiver) {
      const struct _vfo *vf = &vfo[active_receiver->id];
      fr = (vf->ctun ? vf->ctun_frequency : vf->frequency) + (vf->rit_enabled ? vf->rit : 0) + (long long)vf->mode * 1000000000000LL;
    }
    if (last_start[seq] != start - 30.0 || last_freq[seq] != fr) o.ap = 0;
    last_start[seq] = start;
    last_freq[seq] = fr;
    if (dir[0]) save_wav(dir, (int64_t)start, slot, FT8D_SLOT_SAMPLES);
    struct timespec t0, t1;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    int count = ft8d_decode_slot(slot, FT8D_SLOT_SAMPLES, &o, got, &hhmmss);
    clock_gettime(CLOCK_MONOTONIC, &t1);
    int ms = (int)((t1.tv_sec - t0.tv_sec) * 1000 + (t1.tv_nsec - t0.tv_nsec) / 1000000);
    pthread_mutex_lock(&q_lock);
    slots_done++;
    last_count = count;
    last_ms = ms;
    pthread_mutex_unlock(&q_lock);
    droid_log("FT8 slot %06d: %d decodes in %d ms (%d s of sound, level %.0f dBFS)", hhmmss, count, ms,
              have / FT8D_RATE, slot_db);
  }
  return NULL;
}

void droid_ft8_on(int v) {
  pthread_mutex_lock(&run_lock);
  if (v && !started) {
    make_taps();
    started = pthread_create(&thread, NULL, decoder, NULL) == 0;
    if (started) pthread_detach(thread);
  }
  if (v && !atomic_load(&on)) atomic_store(&need_reset, 1);   /* switched on: what the ring holds is old */
  atomic_store(&on, v ? 1 : 0);
  pthread_cond_broadcast(&run_cond);
  pthread_mutex_unlock(&run_lock);
  droid_log("FT8 %s", v ? "on: decoding the receiver's sound, slot by slot" : "off");
}

int droid_ft8_is_on(void) { return atomic_load(&on); }
