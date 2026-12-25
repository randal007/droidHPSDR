/*
 * app_tap.c — see app_tap.h.
 *
 * The way in: receiver.c hands each block of the receiver's sound (48 kHz, stereo, after WDSP: AGC, filter, NR,
 * and the AF volume) to TCI; CMakeLists.txt renames that hand-off in receiver.c to droid_rx_tap_on()/droid_rx_tap()
 * here, which feed the apps and pass the block on to TCI unchanged. Nothing in src/ is edited.
 *  - The AF volume is taken back out (WDSP's panel gain), so the slider doesn't change what the decoders get;
 *    at the slider's bottom (-39.5 dB and under: silence) there's nothing to decode, and app_tap_muted() says so.
 *  - 48 kHz to 12 kHz: a 4:1 low-pass FIR (cut at 4.6 kHz); one channel as the receiver's audio setting says (Left,
 *    Right, or both averaged: binaural's two channels differ, a sum is still linear: code review).
 *  - The clock: each 12 kHz sample gets a wall-clock time from the block's arrival, smoothed. After any gap (no app
 *    listening, the AF slider at the bottom, the radio stopped) it starts afresh: old sound never gets a new time.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include "app_tap.h"
#include "audio_wf.h"
#include "recorder.h"

#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <string.h>
#include <time.h>

#include "radio.h"
#include "receiver.h"
#include "tci_audio.h"

static app_sound_fn apps[TAP_APPS];      /* under apps_lock */
static pthread_mutex_t apps_lock = PTHREAD_MUTEX_INITIALIZER;
static atomic_int listening, muted;
static atomic_int need_reset = 1;        /* a gap: the next block starts the clock afresh */
static uint64_t written;                 /* 12 kHz samples ever; the receiver's thread only, as the clock is */
static double clock0;                    /* the wall time of sample 0, smoothed */
static int have_clock;

/* ---- 4:1 decimation: Blackman-windowed sinc ---- */
#define TAPS 63
static float taps[TAPS];
static float hist[TAPS];
static int hpos, phase;

static pthread_once_t taps_once = PTHREAD_ONCE_INIT;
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

int droid_rx_tap_on(void) { return atomic_load(&listening) || rec_is_on() || tci_audio_is_active(); }

void droid_rx_tap(struct _receiver *r, const float *samples, unsigned frames) {
  RECEIVER *rx = (RECEIVER *)r;
  if (tci_audio_is_active()) tci_audio_rx_block(rx, samples, frames);
  if ((!atomic_load(&listening) && !rec_is_on()) || rx != active_receiver || frames == 0) return;
  /* the AF volume out again (receiver.c rx_set_af_gain); TCI's own scale too */
  double v = rx->volume;
  if (v <= -39.5) {
    atomic_store(&muted, 1);
    atomic_store(&need_reset, 1);
    if (rec_is_on()) { float z[frames]; memset(z, 0, sizeof z); rec_feed(z, (int)frames); }   /* the recording's time goes on */
    return;
  }
  atomic_store(&muted, 0);
  double back = 1.0 / ((v > 0 ? 1.0 : pow(10.0, 0.05 * v)) * (rx->tci_rxaudio_scale > 0 ? rx->tci_rxaudio_scale : 1.0));
  if (rec_is_on()) {                      /* the Recorder: all of its bandwidth */
    float m[frames];
    int c = rx->audio_channel;
    for (unsigned i = 0; i < frames; i++) m[i] = (float)(back * (c == LEFT ? samples[2 * i] : c == RIGHT ? samples[2 * i + 1] : 0.5f * (samples[2 * i] + samples[2 * i + 1])));
    rec_feed(m, (int)frames);
    if (!atomic_load(&listening)) { atomic_store(&need_reset, 1); return; }
  }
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
  written += n;
  double c = t - written / 12000.0;   /* when sample 0 would have been, by this block */
  int fresh = atomic_exchange(&need_reset, 0) || !have_clock || fabs(c - clock0) > 1.0;
  if (fresh) {
    clock0 = c;                    /* the first, after a gap, or a jump: take it */
    have_clock = 1;
  } else {
    clock0 += 0.01 * (c - clock0);   /* else smoothed: the blocks' arrival jitters */
  }
  double t0 = clock0 + (double)(written - (uint64_t)n) / 12000.0;
  pthread_mutex_lock(&apps_lock);
  for (int a = 0; a < TAP_APPS; a++) if (apps[a]) apps[a](out, n, t0, fresh);
  pthread_mutex_unlock(&apps_lock);
  if (fresh) awf_reset();   /* the clock started afresh: so does the waterfall's row */
  awf_push(out, n, t0);     /* the screen's waterfall (shared, audio_wf.h) */
}

int app_tap_on(void) { return atomic_load(&listening); }
int app_tap_muted(void) { return atomic_load(&muted); }

void app_tap(int app, app_sound_fn fn) {
  pthread_once(&taps_once, make_taps);
  pthread_mutex_lock(&apps_lock);
  if (fn && !apps[app]) atomic_store(&need_reset, 1);   /* switched on: it starts from here */
  apps[app] = fn;
  int any = 0;
  for (int a = 0; a < TAP_APPS; a++) any |= apps[a] != NULL;
  atomic_store(&listening, any);
  pthread_mutex_unlock(&apps_lock);
}
