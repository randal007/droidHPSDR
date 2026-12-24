/*
 * dsc_sig.h — made-up DSC calls as sound (ITU-R M.493), for the tests: random calls of every kind, coded as a ship's transmitter
 * does, through noise, fading, a wrong frequency and a wrong clock. Audio at 12 kHz. GPL v3 or later.
 */
#pragma once
#include <complex.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint64_t rng_ = 88172645463325252ull;
static double urand(void) { rng_ ^= rng_ << 13; rng_ ^= rng_ >> 7; rng_ ^= rng_ << 17; return ((double)(rng_ >> 11) + 0.5) / 9007199254740992.0; }
static double gauss(void) { return sqrt(-2 * log(urand())) * cos(2 * M_PI * urand()); }
static int pick(int n) { return (int)(urand() * n); }
static void seed(int s) { rng_ = 88172645463325252ull ^ (uint64_t)(s + 1) * 0x9E3779B97F4A7C15ull; for (int i = 0; i < 20; i++) urand(); }

typedef struct { int sym[40], n; } call;       /* format, message, end, error check; the format once */
static void put_(call *c, int v) { c->sym[c->n++] = v; }
static void mmsi_(call *c, int coast) {
  char d[11];
  for (int i = 0; i < 10; i++) d[i] = (char)('0' + pick(10));
  if (coast) d[0] = d[1] = '0', d[2] = (char)('2' + pick(6)); else d[0] = (char)('2' + pick(6));
  d[9] = '0';
  for (int i = 0; i < 5; i++) put_(c, (d[2 * i] - '0') * 10 + d[2 * i + 1] - '0');
}
static void pos_(call *c) {
  char d[11];
  snprintf(d, sizeof d, "%d%02d%02d%03d%02d", pick(4), pick(90), pick(60), pick(180), pick(60));
  for (int i = 0; i < 5; i++) put_(c, (d[2 * i] - '0') * 10 + d[2 * i + 1] - '0');
}
static void freq_(call *c) { put_(c, pick(23)); put_(c, pick(100)); put_(c, pick(100)); }
static void none_(call *c, int n) { while (n--) put_(c, 126); }
static void end_(call *c, int eos) {
  put_(c, eos);
  int x = 0;
  for (int i = 0; i < c->n; i++) x ^= c->sym[i];
  put_(c, x);
}
/* kind: 0 a test call, 1 a call on a frequency, 2 all ships, 3 an area, 4 a distress alert, 5 its acknowledgement, 6 a relay, 7 a position,
 * 8 a telephone call, 9 a group */
static call make_call(int kind) {
  call c = { .n = 0 };
  static const int eos[3] = { 117, 122, 127 };
  switch (kind) {
    case 0: put_(&c, 120); mmsi_(&c, 1); put_(&c, 108); mmsi_(&c, 0); put_(&c, 118); put_(&c, 126); none_(&c, 6); end_(&c, eos[pick(2)]); break;
    case 1: put_(&c, 120); mmsi_(&c, pick(2)); put_(&c, pick(2) ? 100 : 108); mmsi_(&c, 0); put_(&c, 109); put_(&c, 126); freq_(&c); freq_(&c); end_(&c, eos[pick(2)]); break;
    case 2: put_(&c, 116); put_(&c, pick(2) ? 108 : 110); mmsi_(&c, 1); put_(&c, 109); put_(&c, 126); freq_(&c); freq_(&c); end_(&c, 127); break;
    case 3: put_(&c, 102); pos_(&c); put_(&c, 108); mmsi_(&c, 1); put_(&c, 109); put_(&c, 126); freq_(&c); none_(&c, 3); end_(&c, 127); break;
    case 4: put_(&c, 112); mmsi_(&c, 0); put_(&c, 100 + pick(10)); pos_(&c); put_(&c, pick(24)); put_(&c, pick(60)); put_(&c, pick(2) ? 109 : 113); end_(&c, 127); break;
    case 5: put_(&c, 116); put_(&c, 112); mmsi_(&c, 1); put_(&c, 110); mmsi_(&c, 0); put_(&c, 100 + pick(10)); pos_(&c); put_(&c, pick(24)); put_(&c, pick(60)); put_(&c, 109); end_(&c, 127); break;
    case 6: put_(&c, 120); mmsi_(&c, 1); put_(&c, 112); mmsi_(&c, 0); put_(&c, 112); mmsi_(&c, 0); put_(&c, 107); pos_(&c); put_(&c, pick(24)); put_(&c, pick(60)); put_(&c, 109); end_(&c, 117); break;
    case 7: put_(&c, 120); mmsi_(&c, 1); put_(&c, 108); mmsi_(&c, 0); put_(&c, 121); put_(&c, 126); put_(&c, 55); pos_(&c); put_(&c, pick(24)); put_(&c, pick(60)); end_(&c, 122); break;
    case 8: put_(&c, 123); mmsi_(&c, 1); put_(&c, 100); mmsi_(&c, 0); put_(&c, 109); put_(&c, 126); freq_(&c); freq_(&c); put_(&c, 106); for (int i = 0; i < 5; i++) put_(&c, pick(100)); end_(&c, 117); break;
    default: put_(&c, 114); mmsi_(&c, 0); c.sym[1] = pick(10); put_(&c, 100); mmsi_(&c, 1); put_(&c, 109); put_(&c, 126); freq_(&c); freq_(&c); end_(&c, 127);
  }
  return c;
}

/* ---- the bits: 1 = Y, the lower tone */
typedef struct { signed char b[1200]; int n; } bits;
static void char_(bits *o, int v) {
  int ones = 0;
  for (int k = 0; k < 7; k++) { int b = v >> k & 1; o->b[o->n++] = (signed char)b; ones += b; }
  for (int k = 2; k >= 0; k--) o->b[o->n++] = (signed char)((7 - ones) >> k & 1);
}
/* dots: 200 bits on the distress channels and to ships on HF, 20 elsewhere */
static bits code_call(const call *c, int dots) {
  static const int phase[8] = { 111, 110, 109, 108, 107, 106, 105, 104 };
  bits o = { .n = 0 };
  int dx[80], nd = 0;
  dx[nd++] = c->sym[0];
  for (int i = 0; i < c->n; i++) dx[nd++] = c->sym[i];
  dx[nd++] = c->sym[c->n - 2];                 /* the end twice more */
  dx[nd++] = c->sym[c->n - 2];
  for (int i = 0; i < dots; i++) o.b[o.n++] = (signed char)(i & 1);
  for (int k = 0; k < nd + 6; k++) {           /* RX: the same, five characters later */
    char_(&o, k < 6 ? 125 : dx[k - 6]);
    int r = k - 8;
    char_(&o, r < 0 ? phase[k] : dx[r]);
  }
  return o;
}

/* what the way does to it */
typedef struct {
  double off, ppm;                             /* Hz off; the sender's clock, millionths */
  double doppler, delay;                       /* two ways, each fading by itself: Hz, ms; 0 = steady */
} way;
/* one fading way's gain: noise through two one-pole filters. */
typedef struct { double complex a, b; double k, g; } fade_;
static void fade_init(fade_ *f, double hz) {
  f->k = 1 - exp(-2 * M_PI * hz * 32 / 12000);
  f->a = f->b = 0;
  double p = 0;
  f->g = 1;
  for (int i = 0; i < 200000; i++) { f->a += f->k * (gauss() + I * gauss() - f->a); f->b += f->k * (f->a - f->b); if (i > 100000) p += cabs(f->b) * cabs(f->b); }
  f->g = 1 / sqrt(p / 99999);
}
static double complex fade_next(fade_ *f) { f->a += f->k * (gauss() + I * gauss() - f->a); f->b += f->k * (f->a - f->b); return f->b * f->g; }

/* adds the call to x from sample `at`; RMS 1 (times amp); returns how long it is, samples. centre: the middle of its tones, Hz */
static int add_call(float *x, int max, double at, const bits *b, double centre, double amp, const way *w) {
  double spb = 12000 / 100.0 * (1 - w->ppm * 1e-6), ph = urand() * 6;
  int len = (int)(b->n * spb), d = (int)(w->delay * 12);
  double complex *s = malloc(sizeof *s * (size_t)(len + 1)), g1 = 1, g2 = 0, h1 = 0, h2 = 0;
  for (int i = 0; i < len; i++) {
    int k = (int)(i / spb);
    ph += 2 * M_PI * (centre + w->off + (b->b[k < b->n ? k : b->n - 1] ? -85 : 85)) / 12000;
    s[i] = cexp(I * ph);
  }
  fade_ f1, f2;
  if (w->doppler > 0) { fade_init(&f1, w->doppler); fade_init(&f2, w->doppler); h1 = fade_next(&f1); h2 = fade_next(&f2); }
  for (int i = 0; i < len + d; i++) {
    double complex v = i < len ? s[i] : 0;
    if (w->doppler > 0) {
      static double complex n1, n2;
      if (i % 32 == 0) { if (i) h1 = n1, h2 = n2; n1 = fade_next(&f1); n2 = fade_next(&f2); }
      double t = i % 32 / 32.0;
      g1 = (h1 + (n1 - h1) * t) * M_SQRT1_2; g2 = (h2 + (n2 - h2) * t) * M_SQRT1_2;
      v = v * g1 + (i >= d ? s[i - d] : 0) * g2;
    }
    int o = (int)at + i;
    if (o >= 0 && o < max) x[o] += (float)(amp * M_SQRT2 * creal(v));
  }
  free(s);
  return len + d;
}
/* white noise whose RMS in 2500 Hz is rms */
static void add_noise(float *x, int n, double rms) { double s = rms * sqrt(6000 / 2500.0); for (int i = 0; i < n; i++) x[i] += (float)(s * gauss()); }
