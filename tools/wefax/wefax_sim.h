/*
 * wefax_sim.h — made-up charts and the sound of their broadcast, through a made-up HF path, for wefax_test.c. The idea (paths that
 * fade each on its own, so that black and white fade at different moments) is Hany El Imam's wefax_gen.c. GPL v3 or later.
 */
#pragma once
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define SR 12000
#define W 1810

static uint64_t rng = 88172645463325252ull;
static double rnd(void) { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return ((rng >> 11) + 0.5) / 9007199254740992.0; }
static double gauss(void) { return sqrt(-2 * log(rnd())) * cos(2 * M_PI * rnd()); }

/* ---- a chart ---- */
static void dot(uint8_t *g, int h, double x, double y, double r, int v) {
  for (int j = (int)floor(y - r); j <= y + r; j++) for (int i = (int)floor(x - r); i <= x + r; i++)
    if (i >= 0 && i < W && j >= 0 && j < h && (i - x) * (i - x) + (j - y) * (j - y) <= r * r) g[j * W + i] = (uint8_t)v;
}
static void stroke(uint8_t *g, int h, double x0, double y0, double x1, double y1, double r) {
  int n = 1 + (int)(2 * hypot(x1 - x0, y1 - y0));
  for (int i = 0; i <= n; i++) dot(g, h, x0 + (x1 - x0) * i / n, y0 + (y1 - y0) * i / n, r, 0);
}
static void letters(uint8_t *g, int h, int x, int y, int n, int s) {   /* not real ones: strokes the size of them */
  for (int k = 0; k < n; k++, x += 7 * s) for (int j = 0; j < 4; j++) if (rnd() < 0.75) {
    int a = (int)(rnd() * 3) * 2 * s, b = (int)(rnd() * 3) * 4 * s, d = rnd() < 0.5;
    stroke(g, h, x + a, y + b, x + (d ? a : 4 * s), y + (d ? 8 * s : b), s * 0.45);
  }
}
/* kind 0: a weather map in a frame; 1: the same without a frame, not even margins; 2: a satellite picture (greys) */
static uint8_t *chart(int h, int kind, int seed) {
  rng = 88172645463325252ull + (uint64_t)seed * 7919;
  uint8_t *g = malloc((size_t)W * h);
  memset(g, 255, (size_t)W * h);
  int m = kind == 1 ? 0 : 45;
  if (kind == 2) {
    double a[12][4];
    for (int i = 0; i < 12; i++) { a[i][0] = (rnd() - 0.5) * 0.03; a[i][1] = (rnd() - 0.5) * 0.03; a[i][2] = rnd() * 6; a[i][3] = 1 / (1 + 60 * hypot(a[i][0], a[i][1])); }
    for (int y = 0; y < h; y++) for (int x = m; x < W - m; x++) {
      double v = 0;
      for (int i = 0; i < 12; i++) v += a[i][3] * sin(a[i][0] * x + a[i][1] * y + a[i][2] + 2 * sin(0.004 * x + i));
      g[y * W + x] = (uint8_t)fmax(10, fmin(225, 120 + 40 * v));
    }
    for (int i = 0; i < W; i += 300) for (int y = 0; y < h; y += 1) if (y % 12 < 6) dot(g, h, 100 + i + y * 0.00015 * (i - 750), y, 1, 0);
    letters(g, h, 80, 20, 60, 3);
    return g;
  }
  for (int i = 0; i < 9; i++) {                /* coasts */
    double x = m + rnd() * (W - 2 * m), y = rnd() * h, d = rnd() * 6;
    for (int k = 0; k < 260; k++) { d += 0.9 * (rnd() - 0.5) * 2; double nx = x + 5 * cos(d), ny = y + 5 * sin(d); if (nx < m || nx > W - m) d = M_PI - d; else { stroke(g, h, x, y, nx, ny, 1.0); x = nx; y = ny; } }
  }
  for (int i = 0; i < 14; i++) {               /* isobars */
    double cx = (0.2 + 0.6 * rnd()) * W, cy = rnd() * h, r = 60 + 420 * rnd(), p = rnd() * 6, q = 0.15 + 0.2 * rnd();
    double ox = 0, oy = 0;
    for (int k = 0; k <= 200; k++) {
      double t = 2 * M_PI * k / 200, R = r * (1 + q * sin(3 * t + p)), x = cx + 1.3 * R * cos(t), y = cy + 0.8 * R * sin(t);
      if (k && x > m && x < W - m && ox > m && ox < W - m) stroke(g, h, ox, oy, x, y, 1.1);
      ox = x; oy = y;
    }
    letters(g, h, (int)fmin(W - m - 90, fmax(m + 5, cx)), (int)cy, 4, 3);
  }
  for (int i = 1; i < 8; i++) for (int y = 0; y < h; y++) if (y % 9 < 5) { double x = 905 + (i - 4) * (180 + 0.12 * y); if (x > m && x < W - m) dot(g, h, x, y, 0.8, 90); }     /* meridians: none upright but one */
  if (!m) return g;
  for (int y = 20; y < h - 20; y++) { dot(g, h, m, y, 1.3, 0); dot(g, h, W - m, y, 1.3, 0); }
  stroke(g, h, m, 20, W - m, 20, 1.3); stroke(g, h, m, h - 20, W - m, h - 20, 1.3);
  if (h > 300) {                               /* the title's box */
    for (int y = h - 190; y < h - 30; y++) memset(g + y * W + m + 25, 255, 560);
    for (int k = 0; k < 4; k++) letters(g, h, m + 40, h - 175 + 36 * k, 22, 3);
    stroke(g, h, m + 25, h - 190, m + 585, h - 190, 1.2); stroke(g, h, m + 585, h - 190, m + 585, h - 30, 1.2); stroke(g, h, m + 25, h - 30, m + 585, h - 30, 1.2); stroke(g, h, m + 25, h - 190, m + 25, h - 30, 1.2);
  }
  return g;
}

/* ---- its broadcast ---- */
typedef struct {
  const uint8_t *pic; int h;
  double lpm; int ioc;                         /* 0, 0: 120, 576 */
  double lead, start, phasing, stop, tail;     /* seconds; 0: 3, 5, 30, 5, 10; negative: none */
  int white_phasing;                           /* white lines with a black pulse */
  double shift;                                /* 0: 800 between black and white */
  double snr;                                  /* dB in 2500 Hz; 0: 40 */
  double off, ppm;                             /* Hz; the sender's line too long */
  int paths; double doppler, delay;            /* 0: one steady path; ms */
  double flat, depth;                          /* the whole signal fading: a period in s, dB */
  double hole_at, hole;                        /* the receiver heard nothing for a while */
} cast;
typedef struct { double f[12], p[12]; } fade;
static void fade_init(fade *p, double d) { for (int k = 0; k < 12; k++) { p->f[k] = d * cos(2 * M_PI * (k + rnd()) / 12); p->p[k] = 2 * M_PI * rnd(); } }
static void fade_at(const fade *p, double t, double *re, double *im) {
  *re = *im = 0;
  for (int k = 0; k < 12; k++) { double a = 2 * M_PI * p->f[k] * t + p->p[k]; *re += cos(a) / sqrt(12); *im += sin(a) / sqrt(12); }
}
static double dur(double v, double d) { return v == 0 ? d : v < 0 ? 0 : v; }
static double cast_line(const cast *c) { return 60.0 / (c->lpm ? c->lpm : 120) * (1 + c->ppm * 1e-6); }
static double cast_phasing(const cast *c) { return round(dur(c->phasing, 30) / cast_line(c)) * cast_line(c); }     /* whole lines */
static double cast_pic_at(const cast *c) { return dur(c->lead, 3) + dur(c->start, 5) + cast_phasing(c); }
static double cast_grey(const cast *c, double t) {    /* -1 black .. 1 white; 2: nothing on the air */
  double L = cast_line(c);
  if ((t -= dur(c->lead, 3)) < 0) return 2;
  if (t < dur(c->start, 5)) return sin(2 * M_PI * (c->ioc == 288 ? 675 : 300) * t) > 0 ? 1 : -1;
  if ((t -= dur(c->start, 5)) < cast_phasing(c)) { int in = fmod(t, L) / L >= 0.95; return in ^ c->white_phasing ? 1 : -1; }
  if ((t -= cast_phasing(c)) < c->h * L) {
    double u = t / L, x = (u - floor(u)) * W;
    const uint8_t *r = c->pic + (size_t)u * W;
    int i = (int)x;
    double f = x - i, a = r[i], b = r[i + 1 < W ? i + 1 : i];
    return (a + (b - a) * f) / 127.5 - 1;
  }
  if ((t -= c->h * L) < dur(c->stop, 5)) return sin(2 * M_PI * 450 * t) > 0 ? 1 : -1;
  if ((t -= dur(c->stop, 5)) < dur(c->tail, 10)) return -1;
  return 2;
}
static double cast_secs(const cast *c) { return cast_pic_at(c) + c->h * cast_line(c) + dur(c->stop, 5) + dur(c->tail, 10); }
/* the receiver's sound, 12 kHz, extra seconds of nothing but noise after it */
static float *sound(const cast *c, double extra, long *out) {
  long n = (long)((cast_secs(c) + extra) * SR);
  float *x = malloc(sizeof(float) * (size_t)n);
  enum { H = 256 };
  static double hi[H], hq[H];
  memset(hi, 0, sizeof hi); memset(hq, 0, sizeof hq);
  int np = c->paths > 1 ? c->paths : 1;
  fade f[3];
  for (int i = 0; i < np; i++) fade_init(&f[i], c->doppler ? c->doppler : 0.2);
  double a = 0.1, snr = c->snr ? c->snr : 40, sd = sqrt(a * a / 2 / pow(10, snr / 10) * 6000 / 2500), ph = 0, sh = (c->shift ? c->shift : 800) / 2;
  double gr[3] = { 1, 0, 0 }, gi[3] = { 0, 0, 0 }, level = 1;
  for (long i = 0; i < n; i++) {
    double t = (double)i / SR, g = cast_grey(c, t);
    ph += 2 * M_PI * (1900 + c->off + (g > 1.5 ? 0 : g * sh)) / SR;
    if (ph > M_PI) ph -= 2 * M_PI;
    hi[i % H] = g > 1.5 ? 0 : cos(ph); hq[i % H] = g > 1.5 ? 0 : sin(ph);
    if (i % 32 == 0) {
      if (np > 1) for (int k = 0; k < np; k++) { fade_at(&f[k], t, &gr[k], &gi[k]); gr[k] /= sqrt(np); gi[k] /= sqrt(np); }
      if (c->flat) level = pow(10, -c->depth / 20 * (0.5 - 0.5 * cos(2 * M_PI * t / c->flat)));
    }
    double y = 0;
    for (int k = 0; k < np; k++) { long d = k * lround((c->delay ? c->delay : 1.5) * SR / 1000 * (k > 1 ? 0.85 : 1)); int j = (int)((i - d + 4 * H) % H); y += gr[k] * hi[j] - gi[k] * hq[j]; }
    x[i] = (float)(a * level * y + sd * gauss());
    if (c->hole && t >= c->hole_at && t < c->hole_at + c->hole) x[i] = 0;
  }
  *out = n;
  return x;
}

/* ---- what isn't a chart: 12 kHz, one sample at a time (t counts from 0) ---- */
enum { NOISE, MORSE, RTTY, SPEECH, MUSIC, CARRIER, SECONDS, FT8, OTHERS };
static const char *const OTHER[] = { "noise", "Morse", "RTTY, 45 to 100 baud, idling too", "speech", "music", "a carrier", "a time station's seconds", "FT8" };
static double other(int what, long t) {
  static double ph, env, f0, f[3], bw[3], y[3][2], to, note[4], np[4], bph;
  static int on, voiced, bit, left, baud, idle;
  double s = 0;
  if (t == 0) { ph = env = bph = 0; f0 = 120; memset(y, 0, sizeof y); on = voiced = 0; }
  switch (what) {
    case MORSE: on = "10111010001010100011100010111010001110111011100011101010001"[(t / 720) % 59] == '1'; env += 0.02 * (on - env); ph += 2 * M_PI * 1500 / SR; s = env * sin(ph); break;
    case RTTY: {
      if (t % (60L * SR) == 0) { static const int B[] = { 45, 50, 75, 100 }; baud = B[(t / (60L * SR)) % 4]; bph = 0; left = 0; }
      idle = (t / (20L * SR)) % 3 == 0;
      bph += (baud == 45 ? 45.45 : baud) / SR * 2;       /* half bits: a stop bit of one and a half */
      if (bph >= 1) { bph -= 1; if (--left <= 0) { static int c, k; if (k == 0) c = idle ? 31 : (int)(rnd() * 32); k++; bit = k == 1 ? 0 : k <= 6 ? c >> (k - 2) & 1 : 1; left = k == 7 ? 3 : 2; if (k == 7) k = 0; } }
      double sh = baud == 45 ? 170 : baud == 50 ? 450 : 850;
      ph += 2 * M_PI * (1900 + (bit ? sh : -sh) / 2) / SR; s = sin(ph);
      break;
    }
    case SPEECH: {                             /* a buzz or a hiss through three resonances that move, words and pauses */
      if (t % 960 == 0) {
        double u = fmod((double)t / SR, 4.0);
        on = u < 3.2 && rnd() > 0.12; voiced = rnd() > 0.25; to = 90 + 130 * rnd() * (fmod((double)t / SR, 24) < 12 ? 1 : 2);
        f[0] = 250 + 550 * rnd(); f[1] = 850 + 1400 * rnd(); f[2] = 2300 + 700 * rnd(); bw[0] = 60; bw[1] = 90; bw[2] = 140;
      }
      f0 += 0.0008 * (to - f0); ph += f0 / SR; env += 0.003 * (on - env);
      double x = voiced ? (ph >= 1 ? 8 : 0) : 0.6 * gauss();
      if (ph >= 1) ph -= 1;
      for (int i = 0; i < 3; i++) { double r = exp(-M_PI * bw[i] / SR), v = x * (1 - r) + 2 * r * cos(2 * M_PI * f[i] / SR) * y[i][0] - r * r * y[i][1]; y[i][1] = y[i][0]; y[i][0] = v; s += v * (i ? 0.6 : 1) * 3; }
      s *= env;
      break;
    }
    case MUSIC:
      if (t % (3 * SR) == 0) for (int i = 0; i < 4; i++) { static const double N[] = { 293.7, 329.6, 440, 349.2, 392, 587.3, 659.3, 880, 1174.7, 300, 450 }; note[i] = N[(int)(rnd() * 11)]; }
      env = exp(-(double)(t % (3 * SR)) / SR / 2);
      for (int i = 0; i < 4; i++) for (int h = 1; h < 6; h++) { if (h == 1) np[i] += note[i] / SR; s += env / h * sin(2 * M_PI * h * np[i]) / 3; }
      break;
    case CARRIER: ph += 2 * M_PI * 1905 / SR; s = sin(ph); break;
    case SECONDS: { long k = t % SR, m = (t / SR) % 60; s = (k < 60 ? sin(2 * M_PI * 1000 * k / SR) * 3 : k > 360 && k < 11880 && (t / SR / 60) % 2 ? 0.5 * sin(2 * M_PI * (m % 2 ? 500 : 600) * k / SR) : 0) + (k >= 120 && k < 6000 && m > 30 && m < 40 ? sin(2 * M_PI * (rnd() < 0.5 ? 2025 : 2225) * k / SR) : 0); break; }
    case FT8: for (int i = 0; i < 4; i++) { if (t % 1920 == 0) note[i] = 700 + 450 * i + 6.25 * (int)(rnd() * 8); np[i] += note[i] / SR; if (t % (15L * SR) < 151680) s += sin(2 * M_PI * np[i]) / 2; } break;
    default: break;
  }
  return 0.1 * s + (what == NOISE ? 0.1 : 0.02) * gauss();
}
