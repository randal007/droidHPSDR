/*
 * jtty_hear.c — see jtty_app.h: what OpenX6100's JTTY receiver lacked, around it (its files stay as they came). Measured with
 * tools/jtty/build.sh:
 * - Static crashes: it adds up a frame's energy as it comes, so one crash outweighs the other fifty symbols: 5 messages of 60
 *   read at -4 dB with a crash every 2.5 s. Here the noise is levelled first: 60 of 60.
 * - Carriers, keying and crashes made it show some 30 made-up messages an hour, half of them with a good-looking callsign. Each frame
 *   gets a second look, every symbol counting the same.
 * - A weak station beside strong ones was hardly tried: more places, and either side of a strong one by itself.
 * jtty_rx.c calls these three in place of jtty_demod.c's (every build renames them, in that file only). GPL v3 or later.
 */
#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "jtty_app.h"
#include "jtty_demod.h"
#include "fft/kiss_fft.h"

/* ---- the noise, level ---- */

#define N 256                                  /* 21 ms, a new one every half of it */
#define HOP (JTTY_HEAR_LATE / 2)
#define BIN0 5                                 /* 234..2813 Hz */
#define BINS 56
static float in[N], win[N], rest[HOP], done[HOP];
static int have;
static float gain = 1, floor_;
static int seen;
static kiss_fft_cfg fft;

void jtty_hear_fresh(void) {
  memset(in, 0, sizeof in);
  memset(done, 0, sizeof done);
  have = seen = 0;
  gain = 1;
}

/* The lower third of the bins, so that stations, however strong, don't count as noise until they fill two thirds of the band; it moves
 * with a crash, and with the receiver's AGC after one. Sudden steps of more than 3 dB against the last seconds' are taken out; slow ones don't matter. */
static float quiet(void) {
  kiss_fft_cpx a[N], b[N];
  float p[BINS];
  for (int i = 0; i < N; i++) { a[i].r = in[i] * win[i]; a[i].i = 0; }
  kiss_fft(fft, a, b);
  for (int i = 0; i < BINS; i++) {
    float v = b[i + BIN0].r * b[i + BIN0].r + b[i + BIN0].i * b[i + BIN0].i;
    int k = i;
    for (; k > 0 && p[k - 1] > v; k--) p[k] = p[k - 1];
    p[k] = v;
  }
  return (p[BINS / 3 - 1] + p[BINS / 3]) / 2 + 1e-20f;
}

void jtty_hear_level(const float *x, float *y, int n) {
  if (!fft) {
    if (!(fft = kiss_fft_alloc(N, 0, NULL, NULL))) { memcpy(y, x, sizeof(float) * (size_t)n); return; }
    for (int i = 0; i < N; i++) win[i] = 0.5f - 0.5f * cosf(2 * (float)M_PI * (i + 0.5f) / N);
  }
  for (int k = 0; k < n; k++) {
    rest[have] = x[k];
    y[k] = done[have++];
    if (have < HOP) continue;
    have = 0;
    memmove(in, in + HOP, sizeof(float) * (N - HOP));
    memcpy(in + N - HOP, rest, sizeof rest);
    float now = quiet();
    if (seen < 16) floor_ = seen ? floor_ + (now - floor_) / (float)(seen + 1) : now;
    else floor_ *= now > floor_ ? 1.02f : 1 / 1.02f;
    if (floor_ < 1e-16f) seen = 0; else seen++;                     /* nothing at all: the sound hasn't come yet */
    float r = now / floor_, g = r > 2 || r < 0.5f ? 1 / sqrtf(r) : 1;
    if (g > 10) g = 10;
    for (int i = 0; i < HOP; i++) done[i] = in[i] * (gain + (g - gain) * ((float)i + 0.5f) / HOP);
    gain = g;
  }
}

/* ---- the second look ---- */

int jtty_hear_refused;

/* The part of each symbol's energy that is on the frame's own tone, and how often that tone is its strongest: both 1 for a clean
 * signal, a quarter for noise; the best of many tries on noise and carriers comes to 0.45 and 38 of 59 */
static int looks_right(const float *x, int n, jtty_decode_t *d, float need) {
  uint8_t t[JTTY_NSYM];
  float turn[JTTY_TONES][2], part = 0, own = 0;
  int hits = 0;
  jtty_frame_tones(d->payload, t);
  for (int k = 0; k < JTTY_TONES; k++) {
    double w = 2 * M_PI * (d->freq + k * JTTY_BAUD) / JTTY_RATE;
    turn[k][0] = (float)cos(w);
    turn[k][1] = (float)sin(w);
  }
  for (int s = 0; s < JTTY_NSYM; s++) {
    int from = d->start + s * JTTY_NSPS;
    float e[JTTY_TONES], sum = 1e-20f;
    if (from < 0 || from + JTTY_NSPS > n) continue;
    for (int k = 0; k < JTTY_TONES; k++) {
      float c = 1, q = 0, re = 0, im = 0;
      for (int i = 0; i < JTTY_NSPS; i++) {
        float v = x[from + i], c1 = c * turn[k][0] - q * turn[k][1];
        re += v * c;
        im += v * q;
        q = c * turn[k][1] + q * turn[k][0];
        c = c1;
      }
      e[k] = re * re + im * im;
      sum += e[k];
    }
    int top = 0;
    for (int k = 1; k < JTTY_TONES; k++) if (e[k] > e[top]) top = k;
    hits += top == t[s];
    part += e[t[s]] / sum;
    own += e[t[s]] / JTTY_NSYM;
  }
  /* its strength against the noise itself (floor_: the lower third of noise is 0.405 of its mean; the window's squares: 3/8 N) */
  float sd2 = floor_ / 0.405f / (0.375f * N), sig = 2 * (own - JTTY_NSPS * sd2) / ((float)JTTY_NSPS * JTTY_NSPS);
  if (floor_ > 0 && sig > 0) d->snr = 10 * log10f(sig / (sd2 * 2500 / (JTTY_RATE / 2)));
  return (part + (float)hits) / JTTY_NSYM >= need;
}

static int same(const jtty_decode_t *a, const jtty_decode_t *b) {
  return abs(a->start - b->start) < JTTY_NSPS / 2 && fabsf(a->freq - b->freq) < JTTY_BAUD / 2;
}
/* It tries the 30 likeliest places in each half second, and a few strong stations have more than that, all their own: a weaker one was
 * never tried while they sent. So three times as many. And it drops a frame within 250 Hz of one 10 dB stronger, for the strong one's
 * own splatter: either side of a strong one is searched again by itself. Ten stations at once: 114 of 120 messages, were 82. */
int jtty_hear_search(const float *x, int n, const jtty_search_t *s, jtty_decode_t *out, int max_out) {
  jtty_search_t more = *s;
  more.max_candidates *= 3;
  int k = jtty_demod_search(x, n, &more, out, max_out), m = 0;
  for (int i = 0, all = k; i < all; i++) if (out[i].snr > -4) for (int side = -1; side <= 1; side += 2) {
    jtty_decode_t d[4];
    jtty_search_t t = *s;
    float f = out[i].freq + (float)side * 1.5f * JTTY_BW_HZ;
    t.fmin = fmaxf(s->fmin, f - JTTY_BW_HZ / 2);
    t.fmax = fminf(s->fmax, f + JTTY_BW_HZ / 2);
    t.max_candidates = 10;
    if (t.fmax - t.fmin < 10) continue;
    int c = jtty_demod_search(x, n, &t, d, 4);
    for (int j = 0; j < c && k < max_out; j++) {
      int known = 0;
      for (int l = 0; l < k; l++) known |= same(&out[l], &d[j]) || jtty_demod_copy(out[l].start, out[l].payload, d[j].start, d[j].payload);
      if (!known) out[k++] = d[j];
    }
  }
  for (int i = 0; i < k; i++) if (looks_right(x, n, &out[i], 1.18f)) out[m++] = out[i];
  jtty_hear_refused += k - m;
  return m;
}

/* in jtty_rx.c, for frames of an earlier half second: two on top of each other can't both be */
bool jtty_hear_ghost(int64_t weak_start, float weak_freq, float weak_q, float weak_snr, int64_t strong_start, float strong_freq, float strong_q, float strong_snr) {
  (void)weak_snr; (void)strong_snr;
  int64_t d = weak_start - strong_start;
  return llabs(d) < JTTY_FRAME_SAMPLES - JTTY_NSPS && fabsf(weak_freq - strong_freq) < JTTY_BW_HZ && strong_q > weak_q;
}

/* the next frame of a message, where it has to be */
bool jtty_hear_try(const float *x, int n, int start, float freq, jtty_decode_t *d) {
  if (!jtty_demod_try(x, n, start, freq, d)) return false;
  if (looks_right(x, n, d, 1.10f)) return true;
  jtty_hear_refused++;
  return false;
}
