/*
 * sstv_test.c — SSTV without a radio: a picture made into sound (apps/sstv/sstv_tx.c), through noise, a clock that's off, a wrong
 * tuning, a cut, into the receiver (sstv_rx.c, sstv_work.c), and what comes out compared with what went in (PSNR, dB). The app's own code.
 *   sstv_test                       all of it      sstv_test quick    a part, a minute
 *   sstv_test make MODE OUT.f32 [CALL [seconds of silence first]]   48 kHz mono float, for tools/apps' bandsim
 *   sstv_test read IN.f32 [OUT.ppm]    48 kHz: what's in it, against the test picture
 *   sstv_test real FILE.f32 DIR        12 kHz: every picture in it as DIR/<id>-raw.ppm, -clean.ppm
 * GPL v3 or later.
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "sstv_app.h"
#include "sstv_dnn.h"

static uint8_t pic[320 * 256 * 3];
static void scene(int w, int h) {              /* 160 wide: grey, Robot 8's. sky, sun, hills, thin lines, bars: soft and sharp, every colour */
  for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
    double u = (double)x / w, v = (double)y / h, r = 70 + 150 * v, g = 120 + 90 * v, b = 225 - 40 * v;
    if (hypot((u - 0.75) * 1.25, v - 0.25) < 0.11) { r = 255; g = 225; b = 60; }
    double hill = 0.62 + 0.09 * sin(u * 7) + 0.03 * sin(u * 23);
    if (v > hill) { r = 40 + 30 * sin(u * 60); g = 130 - 90 * (v - hill); b = 50; }
    if (v > 0.1 && v < 0.2 && u > 0.08 && u < 0.5 && ((x / (1 + w / 160)) & 1)) r = g = b = 250;
    if (u > 0.1 && u < 0.3 && v > 0.45 && v < 0.75) { r = 190; g = 40; b = 40; if (u > 0.18 && u < 0.22) r = g = b = 20; }
    if (v > 0.87) { static const int C[8][3] = { {255,255,255},{255,255,0},{0,255,255},{0,255,0},{255,0,255},{255,0,0},{0,0,255},{0,0,0} }; int k = (int)(u * 8); r = C[k][0]; g = C[k][1]; b = C[k][2]; }
    uint8_t *q = pic + (y * w + x) * 3;
    if (w == 160) r = g = b = 0.299 * r + 0.587 * g + 0.114 * b;
    q[0] = (uint8_t)fmax(0, fmin(255, r)); q[1] = (uint8_t)fmax(0, fmin(255, g)); q[2] = (uint8_t)fmax(0, fmin(255, b));
  }
}

/* ---- the screen ---- */
static struct got { sstv_pic *p; int ok; } got[64];
static int ngot, starts, gones, live, clean_ = 2, unsup, nothing_;
static double start_at, finish_ms;
static uint8_t seen[320 * 256 * 3];
static char call[32];
static double fed;
static void o_start(const sstv_pic *p) { (void)p; starts++; live = 0; start_at = fed; memset(seen, 0, sizeof seen); }
static void o_row(const sstv_pic *p, int row, const uint8_t *q) { memcpy(seen + (size_t)row * p->kind->w * 3, q, (size_t)p->kind->w * 3); live++; }
static void o_gone(const sstv_pic *p) { (void)p; gones++; }
static void step(int w) { (void)w; }
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
static void o_finish(sstv_pic *p, float *x, long n) {
  sstv_pic *c = malloc(sizeof *c);
  *c = *p;
  double t = now();
  if (sstv_finish(c, x, n, clean_, step) && ngot < 64) got[ngot++].p = c;
  finish_ms = now() - t;
  free(x);
}
static void o_unsup(const char *n) { printf("  heard: %s at %.0f s\n", n, fed / SR); unsup++; }
static void o_nothing(void) { nothing_++; }
static void o_who(const char *id, const char *c) { (void)id; snprintf(call, sizeof call, "%s", c); }
static const sstv_out OUT = { o_start, o_row, o_gone, o_finish, o_unsup, o_nothing, o_who };

static double rnd(void) { return (rand() + 1.0) / (RAND_MAX + 2.0); }
static double gauss(void) { return sqrt(-2 * log(rnd())) * cos(2 * M_PI * rnd()); }
static void feed(const float *x, long n) { for (long i = 0; i < n; i += 32) { int m = n - i < 32 ? (int)(n - i) : 32; sstv_rx_feed(x + i, m, 1e9 + fed / SR); fed += m; } }   /* the size of the receiver's blocks */
static void fresh(void) {
  for (int i = 0; i < ngot; i++) sstv_free(got[i].p);
  ngot = starts = gones = live = unsup = nothing_ = 0;
  call[0] = 0;
  fed = 0;
  sstv_rx_close();
  sstv_rx_open(&OUT);
}

/* the picture's sound at 12 kHz with quiet before and after, slanted, moved, in noise (snr: dB in 2500 Hz; 99: none) */
static float *sound(const sstv_kind *k, const char *id, double snr, double ppm, double hz, double before, double after, long *n) {
  int rate = (int)lround(SR * (1 + ppm / 1e6) * 1000);
  (void)rate;
  /* the rate must be whole: made at 48 kHz and read at the slanted speed */
  sstv_tx_make(k, pic, id, 48000);
  long m = (long)(sstv_seconds(k, id) * 48000) + 4800;
  float *a = calloc((size_t)m + 8, sizeof *a);
  for (long at = 0, g; (g = sstv_tx_next(a + at, 4096 < m - at ? 4096 : (int)(m - at))) > 0; at += g) if (g < 4096) break;
  long s = (long)(m / 4 / (1 + ppm / 1e6));
  *n = s + (long)((before + after) * SR);
  float *x = calloc((size_t)*n, sizeof *x), *y = malloc(sizeof *y * (size_t)*n);
  static float fir[63];                        /* as app_tap.c's */
  double sum = 0;
  for (int i = 0; i < 63; i++) { double t = i - 31, f = 2 * 4600.0 / 48000; fir[i] = (float)((t == 0 ? f : sin(M_PI * f * t) / (M_PI * t)) * (0.42 - 0.5 * cos(2 * M_PI * i / 62) + 0.08 * cos(4 * M_PI * i / 62))); sum += fir[i]; }
  float *lp = calloc((size_t)m + 8, sizeof *lp);
  for (long i = 31; i < m - 31; i++) { double v = 0; for (int j = 0; j < 63; j++) v += fir[j] * a[i + j - 31]; lp[i] = (float)(v / sum); }
  for (long i = 0; i < s; i++) { double t = i * 4 * (1 + ppm / 1e6); long j = (long)t; if (j < m) x[i + (long)(before * SR)] = 0.3f * (float)(lp[j] + (lp[j + 1] - lp[j]) * (t - (double)j)); }
  free(a); free(lp);
  if (hz != 0) { sstv_shift(x, *n, -hz, y); memcpy(x, y, sizeof *x * (size_t)*n); }
  free(y);
  if (snr < 90) { double p = 0.045, sd = sqrt(p / pow(10, snr / 10) * 6000 / 2500); for (long i = 0; i < *n; i++) x[i] += (float)(sd * gauss()); }
  return x;
}
/* against the test picture from line `from` on, the best of a few shifts; the first and last lines left out */
static double psnr(const uint8_t *a, int w, int rows, int from, int *shift) {
  double best = 0;
  for (int dy = -3; dy <= 3; dy++) for (int dx = -2; dx <= 2; dx++) {
    double e = 0;
    long n = 0;
    for (int y = 4; y < rows - 4; y++) { int yy = y + from + dy; if (yy < 0 || yy * w * 3 >= (int)sizeof pic) continue;
      for (int x = 4; x < w - 4; x++) for (int c = 0; c < 3; c++) { double d = a[(y * w + x) * 3 + c] - pic[(yy * w + x + dx) * 3 + c]; e += d * d; n++; } }
    double p = n ? 10 * log10(255 * 255 / (e / n + 1e-9)) : 0;
    if (p > best) { best = p; if (shift) *shift = dy * 100 + dx; }
  }
  return best;
}
static void ppm(const char *f, const uint8_t *a, int w, int h) { FILE *o = fopen(f, "wb"); if (!o) return; fprintf(o, "P6\n%d %d\n255\n", w, h); fwrite(a, 3, (size_t)w * h, o); fclose(o); }

static int fails, tests;
static void ck(const char *what, int ok, const char *info) { tests++; if (!ok) fails++; printf("%s %s   [%s]\n", ok ? "PASS" : "FAIL", what, info); fflush(stdout); }
static char I[400];
typedef struct { double raw, clean, live; int sh; } mark;
static mark run(const sstv_kind *k, double snr, double ppm_, double hz) {
  mark m = { 0 };
  long n;
  scene(k->w, k->h);
  float *x = sound(k, "VE7XYZ", snr, ppm_, hz, 1.5, 5, &n);
  fresh();
  feed(x, n);
  free(x);
  if (!ngot) return m;
  const sstv_pic *p = got[0].p;
  if (p->kind != k) return m;
  m.raw = psnr(p->raw, k->w, k->h, 0, &m.sh);
  m.clean = p->clean ? psnr(p->clean, k->w, k->h, 0, NULL) : m.raw;
  /* the live lines in brightness for all, as they came */
  m.live = psnr(seen, k->w, k->h, 0, NULL);
  return m;
}

int main(int c, char **v) {
  srand(1);
  if (c > 3 && !strcmp(v[1], "make")) {
    const sstv_kind *k = sstv_kind_by(v[2]);
    if (!k->mode) return 1;
    scene(k->w, k->h);
    sstv_tx_make(k, pic, c > 4 ? v[4] : "", 48000);
    FILE *f = fopen(v[3], "wb");
    float b[4096] = { 0 };
    for (long i = (long)((c > 5 ? atof(v[5]) : 1) * 48000); i > 0; i -= 4096) fwrite(b, 4, (size_t)(i < 4096 ? i : 4096), f);
    int n;
    while ((n = sstv_tx_next(b, 4096)) > 0) fwrite(b, 4, (size_t)n, f);
    memset(b, 0, sizeof b);
    for (int i = 0; i < 48; i++) fwrite(b, 4, 4000, f);
    return fclose(f);
  }
  if (c > 3 && !strcmp(v[1], "scene")) { const sstv_kind *k = sstv_kind_by(v[2]); scene(k->w, k->h); ppm(v[3], pic, k->w, k->h); return 0; }
  if (c > 2 && (!strcmp(v[1], "read") || !strcmp(v[1], "real"))) {
    int real = v[1][3] == 'l', d = real ? 1 : 4;
    FILE *f = fopen(v[2], "rb");
    if (!f) return 1;
    fresh();
    float b[1024], x[256];
    while (fread(b, 4, (size_t)(256 * d), f) == (size_t)(256 * d)) { for (int i = 0; i < 256; i++) x[i] = d == 1 ? b[i] : (b[4 * i] + b[4 * i + 1] + b[4 * i + 2] + b[4 * i + 3]) / 4; feed(x, 256); }
    memset(x, 0, sizeof x);
    for (int i = 0; i < 24000 / 256 * 12; i++) feed(x, 256);
    for (int i = 0; i < ngot; i++) {
      const sstv_pic *p = got[i].p;
      scene(p->kind->w, p->kind->h);
      int h = p->joined ? p->rows : p->kind->h;
      printf("%s %s %d lines, off %.1f Hz, %.0f ppm, %.1f dB, call %s\n", p->kind->key, p->joined ? "joined" : "header", p->rows, p->off, p->ppm, psnr(p->raw, p->kind->w, h, 0, NULL), call);
      char t[600];
      if (real) { snprintf(t, sizeof t, "%s/%s-raw.ppm", v[3], p->id); ppm(t, p->raw, p->kind->w, h); if (p->clean) { snprintf(t, sizeof t, "%s/%s-clean.ppm", v[3], p->id); ppm(t, p->clean, p->kind->w, h); } }
      else if (c > 3) ppm(v[3], p->raw, p->kind->w, h);
    }
    return ngot ? 0 : 1;
  }
  int quick = c > 1 && !strcmp(v[1], "quick");
  long n;

  printf("PSNR in dB of what comes out against what went in: as received / cleaned / the lines as they came\n");
  static const double S[] = { 99, 20, 12, 8, 5, 2 };
  for (const sstv_kind *k = sstv_modes; k->mode; k++) {
    if (quick && k->line > 0.3) continue;
    char t[400] = "";
    double need = 99, t0 = now(), last = 0;
    int ok = 1;
    for (int i = 0; i < 6; i++) {
      mark m = run(k, S[i], 0, 0);
      snprintf(t + strlen(t), sizeof t - strlen(t), "%s%.0f dB: %.1f/%.1f/%.1f  ", i ? "" : "", S[i], m.raw, m.clean, m.live);
      if (i == 0) { ok = m.raw > 20 && m.sh / 100 == 0 && m.live > 15 && !strcmp(call, "VE7XYZ"); snprintf(t + strlen(t), sizeof t - strlen(t), "(%s) ", call); }
      if (m.raw > 10) need = S[i];
      last = finish_ms;
    }
    snprintf(I, sizeof I, "%s; %.0f ms at the end, %.1f s in all", t, last, (now() - t0) / 1000);
    char nm[60];
    snprintf(nm, sizeof nm, "%-10s in noise", k->name);
    ck(nm, ok && need <= 5, I);
  }
  for (const sstv_kind *k = sstv_modes; k->mode; k++) {
    if (quick && k->line > 0.3) continue;
    char t[400] = "";
    int ok = 1;
    static const double P[][2] = { { 300, 0 }, { -500, 0 }, { 0, 60 }, { 0, -110 }, { 200, 40 } };
    double ref = run(k, 15, 0, 0).raw;
    for (int i = 0; i < 5; i++) {
      mark m = run(k, 15, P[i][0], P[i][1]);
      snprintf(t + strlen(t), sizeof t - strlen(t), "%+.0f ppm %+.0f Hz: %.1f (%.0f ppm, %.0f Hz)  ", P[i][0], P[i][1], m.raw, ngot ? got[0].p->ppm : 0, ngot ? got[0].p->off : 0);
      if (m.raw < ref - 2.5) ok = 0;
    }
    snprintf(I, sizeof I, "at 15 dB; straight: %.1f; %s", ref, t);
    char nm[60];
    snprintf(nm, sizeof nm, "%-10s slanted, off tune", k->name);
    ck(nm, ok, I);
  }
  /* from the middle, by itself: the header never heard */
  for (const sstv_kind *k = sstv_modes; k->mode; k++) {
    if (quick && k->line > 0.3) continue;
    char t[400] = "";
    int ok = 1;
    for (int i = 0; i < 4; i++) {
      static const double Q[][3] = { { 0.35, 99, 0 }, { 0.35, 10, 0 }, { 0.2, 10, 70 }, { 0.5, 6, -40 } };
      scene(k->w, k->h);
      float *x = sound(k, "K1ABC", Q[i][1], 100, Q[i][2], 0, 14, &n);
      long cut = (long)((k->head + k->line * k->h * Q[i][0]) * SR);
      fresh();
      feed(x + cut, n - cut);
      free(x);
      int from = (int)(k->h * Q[i][0]);
      double p = ngot ? psnr(got[0].p->raw, k->w, got[0].p->rows, from, NULL) : 0;
      snprintf(t + strlen(t), sizeof t - strlen(t), "%.0f%% %.0f dB %+.0f Hz: %s %d of %d lines %.1f dB, found after %.1f s (%s)  ", 100 * Q[i][0], Q[i][1], Q[i][2], ngot ? got[0].p->kind->key : "-", ngot ? got[0].p->rows : 0, k->h - from, p, start_at / SR, call);
      if (ngot != 1 || got[0].p->kind != k || got[0].p->rows < k->h - from - 6 || got[0].p->rows > k->h - from + 3 || p < (Q[i][1] > 90 ? 19 : 11)) ok = 0;
    }
    char nm[60];
    snprintf(nm, sizeof nm, "%-10s joined", k->name);
    snprintf(I, sizeof I, "%s", t);
    ck(nm, ok, I);
  }
  { /* now: as a mode, found, and nothing there */
    const sstv_kind *k = sstv_kind_by("s2");
    scene(k->w, k->h);
    float *x = sound(k, "", 12, 0, 0, 0, 14, &n);
    fresh(); sstv_rx_set(1, 0); feed(x + 20 * SR, 5 * SR); int a = starts; sstv_rx_now(SSTV_MODE_UNKNOWN); feed(x + 25 * SR, n - 25 * SR);
    snprintf(I, sizeof I, "by itself, joining off: %d; then %d picture, %d lines", a, ngot, ngot ? got[0].p->rows : 0);
    ck("now: finds it, from what was heard already", a == 0 && ngot == 1 && got[0].p->rows > 180, I);
    fresh(); sstv_rx_now(SSTV_MODE_SCOTTIE_S2); feed(x + 20 * SR, n - 20 * SR);
    snprintf(I, sizeof I, "%d, %d lines", ngot, ngot ? got[0].p->rows : 0);
    ck("now: as Scottie S2", ngot == 1 && got[0].p->rows > 180 && !got[0].p->looks, I);
    fresh(); sstv_rx_now(SSTV_MODE_MARTIN_M1); feed(x + 20 * SR, n - 20 * SR); feed(x + 20 * SR, n - 20 * SR);
    snprintf(I, sizeof I, "%d, looks like %s, nosync %d", ngot, ngot ? sstv_kind_of(got[0].p->looks)->key : "", ngot ? got[0].p->nosync : 0);
    ck("now: as the wrong mode: it says what it looks like", ngot == 1 && got[0].p->looks == SSTV_MODE_SCOTTIE_S2, I);
    memset(x, 0, sizeof *x * (size_t)n); for (long i = 0; i < n; i++) x[i] = (float)(0.1 * gauss());
    fresh(); sstv_rx_now(SSTV_MODE_UNKNOWN); feed(x, 12 * SR);
    snprintf(I, sizeof I, "%d pictures, said %d", starts, nothing_);
    ck("now: nothing there: it says so", starts == 0 && nothing_ == 1, I);
    free(x);
    sstv_rx_set(1, 1);
  }
  { /* a new header during a picture; and one right after another; ended early */
    const sstv_kind *a = sstv_kind_by("m2"), *b = sstv_kind_by("r36");
    long na, nb;
    scene(320, 256);
    float *x = sound(a, "", 15, 0, 0, 1, 0, &na);
    scene(320, 240);
    float *y = sound(b, "K1ABC", 15, 0, 30, 0, 6, &nb);
    fresh(); feed(x, 8 * SR); feed(y, nb);
    snprintf(I, sizeof I, "%d finished, %d dropped, %s %.1f dB", ngot, gones, ngot ? got[0].p->kind->key : "", ngot ? psnr(got[0].p->raw, 320, 240, 0, NULL) : 0);
    ck("a new header during a picture: the new one, whole", ngot == 1 && gones == 1 && got[0].p->kind == b && psnr(got[0].p->raw, 320, 240, 0, NULL) > 15, I);
    fresh(); sstv_rx_set(0, 1); feed(x, 30 * SR); feed(y, nb); sstv_rx_set(1, 1);
    snprintf(I, sizeof I, "%d finished, the first %s", ngot, ngot ? got[0].p->kind->key : "");
    ck("...with that switched off: the first goes on", ngot >= 1 && got[0].p->kind == a, I);
    fresh(); feed(x, na - SR); feed(y, nb);
    snprintf(I, sizeof I, "%d finished", ngot);
    ck("one right after another (the first cut a second short): both", ngot == 2 && got[1].p->kind == b && psnr(got[1].p->raw, 320, 240, 0, NULL) > 15, I);
    scene(320, 256);
    fresh(); feed(x, 30 * SR); sstv_rx_end(1); int r = ngot ? got[0].p->rows : 0; double p = ngot ? psnr(got[0].p->raw, 320, r, 0, NULL) : 0; feed(x + 30 * SR, na - 30 * SR);
    snprintf(I, sizeof I, "%d lines, %.1f dB, %d started in all", r, p, starts);
    ck("kept half way: what's there, and the rest isn't taken for another", ngot == 1 && r > 110 && r < 130 && p > 15 && starts == 1, I);
    fresh(); feed(x, 30 * SR); sstv_rx_end(0); feed(x + 30 * SR, na - 30 * SR); feed(y, nb);
    snprintf(I, sizeof I, "%d finished, %d dropped", ngot, gones);
    ck("dropped half way: gone, and the next one is received", ngot == 1 && gones == 1 && got[0].p->kind == b, I);
    fresh(); feed(x, 8 * SR); sstv_rx_end(SSTV_KEEP_ASKED); r = ngot ? got[0].p->rows : 0;
    snprintf(I, sizeof I, "%d finished, %d lines", ngot, r);
    ck("a few lines, Keep tapped: kept", ngot == 1 && r >= 4 && r < 256 / 8, I);
    fresh(); feed(x, 8 * SR); sstv_rx_end(1);
    snprintf(I, sizeof I, "%d finished, %d dropped", ngot, gones);
    ck("...ended by itself (on the air, the app closed): not kept, a black picture among the others", ngot == 0 && gones == 1, I);
    free(x); free(y);
  }
  { /* what isn't a picture */
    int mins = quick ? 3 : 10;
    float x[256];
    fresh();
    double t0 = now();
    for (long i = 0; i < (long)mins * 60 * SR / 256; i++) { for (int k = 0; k < 256; k++) x[k] = (float)(0.1 * gauss()); feed(x, 256); }
    double ms = now() - t0;
    snprintf(I, sizeof I, "%d started, %d other modes; %.1f ms a second of sound", starts, unsup, ms / (mins * 60));
    ck("ten minutes of noise: no picture", starts == 0 && unsup == 0, I);
    fresh();                                   /* Morse, a carrier, RTTY and something like speech, one after another */
    double ph = 0, env = 0, f1 = 300, f2 = 1200, a1 = 0;
    for (long i = 0; i < (long)mins * 60 * SR / 256; i++) {
      int what = (int)(i * 256 / SR / 15) % 4;
      for (int k = 0; k < 256; k++) {
        long t = i * 256 + k;
        double s = 0;
        if (what == 0) { int on = "1011101000101010100011100010001"[(t / 720) % 31] == '1'; env += 0.02 * (on - env); ph += 2 * M_PI * 1200 / SR; s = env * sin(ph); }
        else if (what == 1) { ph += 2 * M_PI * 1900 / SR; s = 0.5 * sin(ph); }
        else if (what == 2) { static int b; if (t % 264 == 0) b = rand() & 1; ph += 2 * M_PI * (b ? 1200 : 1370) / SR; s = 0.5 * sin(ph); }
        else { if (t % 1800 == 0) { f1 = 250 + 500 * rnd(); f2 = 900 + 1500 * rnd(); a1 = rnd() > 0.25; } double pt = fmod((double)t, 92); s = a1 * exp(-pt / 25) * (sin(2 * M_PI * f1 * pt / SR) + 0.7 * sin(2 * M_PI * f2 * pt / SR)); }
        x[k] = (float)(0.3 * s + 0.02 * gauss());
      }
      feed(x, 256);
    }
    snprintf(I, sizeof I, "%d started, %d other modes", starts, unsup);
    ck("Morse, a carrier, RTTY, speech: no picture", starts == 0 && unsup == 0, I);
  }
  printf("SSTV: %d/%d\n", tests - fails, tests);
  return fails != 0;
}
