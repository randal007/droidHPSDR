/* finder_wide.c: see finder_wide.h. GPL v3 or later. */
#include "finder_wide.h"

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "rsid_codes.h"

#define RATE 6000
float fnd_wbest[8];
static void best(int k, float v) { if (v > fnd_wbest[k]) fnd_wbest[k] = v; }
static float power(cpx v) { return v.r * v.r + v.i * v.i; }

/* ---- WSPR: four tones 1.46 Hz apart, 0.683 s each. Which of two pairs a symbol is in is always the same (its sync), and when an over
 * begins too: a second after an even minute. So a quarter of one is enough. The sync: K1JT's, as in third_party/openx6100-wspr ---- */
static const uint8_t WSPR_SYNC[162] = {
  1,1,0,0,0,0,0,0,1,0,0,0,1,1,1,0,0,0,1,0,0,1,0,1,1,1,1,0,0,0,0,0,0,0,1,0,0,1,0,1,0,0,
  0,0,0,0,1,0,1,1,0,0,1,1,0,1,0,0,0,1,1,0,1,0,0,0,0,1,1,0,1,0,1,0,1,0,1,0,0,1,0,0,1,0,
  1,1,0,0,0,1,1,0,1,0,1,0,0,0,1,0,0,0,0,0,1,0,0,1,0,0,1,1,1,0,1,1,0,0,1,1,0,1,0,0,0,1,
  1,1,0,0,0,0,0,1,0,1,0,0,1,1,0,0,0,0,0,0,0,1,1,0,1,0,1,1,0,0,0,1,1,0,0,0 };
void fnd_wspr(finder *f, const cpx *y, int n, double hz, double utc) {
  enum { T = 4096, N = 8192, HOP = 1024 };
  if (utc <= 0 || n < 18 * T) return;
  int rows = (n - T) / HOP + 1, half = (int)(1300.0 * N / RATE), W = 2 * half;
  float *p = malloc((size_t)rows * (size_t)W * sizeof(float)), *top = calloc((size_t)W, sizeof(float));
  cpx *in = calloc(N, sizeof(cpx)), *out = malloc(N * sizeof(cpx));
  kiss_fft_cfg c = kiss_fft_alloc(N, 0, NULL, NULL);
  if (p && top && in && out && c) {
    for (int r = 0; r < rows; r++) {
      memcpy(in, y + r * HOP, T * sizeof(cpx));
      kiss_fft(c, in, out);
      for (int k = 0; k < W; k++) p[r * W + k] = power(out[(k - half + N) % N]);
    }
    double from = fmod(utc - (double)n / RATE, 120);                /* when row 0 begins */
    float *good = malloc((size_t)W * 4 * sizeof(float)), *all = good + W, *sq = all + W, *mean = sq + W;
    if (good) for (int k = 0; k < W; k++) { mean[k] = 1e-30f; if (k < W - 8) for (int r = 0; r < rows; r++) { const float *z = p + r * W + k; mean[k] += (z[0] + z[2] + z[4] + z[6]) / (float)rows; } }
    for (int d = -9; good && d <= 9; d++) {                        /* 1.5 s early or late */
      int used = 0;
      memset(good, 0, (size_t)W * 3 * sizeof(float));
      for (int s = 0; s < 2 * 162; s++) {                          /* the over of this minute, and the next one's beginning */
        double at = (s < 162 ? 0 : 120) + 1 + (s % 162) * (double)T / RATE - from;
        int r = (int)lround(at * RATE / HOP) + d;
        if (r < 0 || r >= rows) continue;
        const float *q = p + r * W + 2 * WSPR_SYNC[s % 162], *z = p + r * W;
        for (int k = 0; k < W - 8; k++) {                          /* in a fade there's only noise: it counts less */
          float e = z[k] + z[k + 2] + z[k + 4] + z[k + 6], m = 1 / (e + mean[k]);
          good[k] += (q[k] + q[k + 4]) * m; all[k] += e * m; sq[k] += e * m * e * m;
        }
        used++;
      }
      if (used < 16) continue;
      /* six times what chance does; that's 0.22 for one symbol */
      for (int k = 0; k < W - 8; k++) { float v = 0.78f * (good[k] / all[k] - 0.5f) / (6.2f * 0.22f * sqrtf(sq[k]) / all[k]); if (v > top[k]) top[k] = v; }
    }
    free(good);
    for (int k = 0; k < W - 8; k++) {
      best(0, top[k]);
      if (top[k] < 0.78f) continue;
      int m = k;
      for (int j = k; j < k + 8 && j < W - 8; j++) if (top[j] > top[m]) m = j;
      double lo = hz + (double)(m - half) * RATE / N;
      fnd_found(f, FND_WSPR, "", lo - 1, lo + 6, lo, top[m] / 0.78f);
      k = m + 8;
    }
  }
  free(p); free(top); free(in); free(out); free(c);
}

/* ---- RSID: 15 tones of 93 ms, each one of 16 that are 10.77 Hz apart, say in 1.4 s what comes next. fldigi's (rsid.cxx, Encode()) ---- */
#define CODES ((int)(sizeof RSID / sizeof *RSID))
static uint8_t word[CODES][15];
static void words(void) {
  static const uint8_t SQ[256] = {
    0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15, 0,2,4,6,8,10,12,14,9,11,13,15,1,3,5,7, 0,3,6,5,12,15,10,9,1,2,7,4,13,14,11,8,
    0,4,8,12,9,13,1,5,11,15,3,7,2,6,10,14, 0,5,10,15,13,8,7,2,3,6,9,12,14,11,4,1, 0,6,12,10,1,7,13,11,2,4,14,8,3,5,15,9, 0,7,14,9,5,2,11,12,10,13,4,3,15,8,1,6,
    0,8,9,1,11,3,2,10,15,7,6,14,4,12,13,5, 0,9,11,2,15,6,4,13,7,14,12,5,8,1,3,10, 0,10,13,7,3,9,14,4,6,12,11,1,5,15,8,2, 0,11,15,4,7,12,8,3,14,5,1,10,9,2,6,13,
    0,12,1,13,2,14,3,15,4,8,5,9,6,10,7,11, 0,13,3,14,6,11,5,8,12,1,15,2,10,7,9,4, 0,14,5,11,10,4,15,1,13,3,8,6,7,9,2,12, 0,15,7,8,14,1,9,6,5,10,2,13,11,4,12,3 };
  static const uint8_t AT[12] = { 2, 4, 8, 9, 11, 15, 7, 14, 5, 10, 13, 3 };
  for (int c = 0; c < CODES; c++) {
    uint8_t *w = word[c];
    w[0] = (uint8_t)(RSID[c].id >> 8); w[1] = (RSID[c].id >> 4) & 15; w[2] = RSID[c].id & 15;
    for (int i = 0; i < 12; i++) {
      for (int j = 14; j > 0; j--) w[j] = w[j - 1] ^ SQ[(w[j] << 4) + AT[i]];
      w[0] = SQ[(w[0] << 4) + AT[i]];
    }
  }
}
void fnd_rsid(finder *f, const cpx *y, int n, double hz) {
  enum { N = 1120 };                           /* its bins are half a tone apart, near enough: a third of a Hz too few over all 16 */
  const double T = RATE * 1024 / 11025.0, hop = T / 4;
  const int L = (int)T;
  if (!word[0][1] && !word[0][2]) words();
  int rows = (int)((n - L) / hop) + 1, half = (int)(1350.0 * N / RATE), W = 2 * half;
  if (rows < 57) return;
  float *p = malloc((size_t)rows * (size_t)W * 3 * sizeof(float)), *part = p + rows * W, *all = part + rows * W;
  uint8_t *tone = malloc((size_t)rows * (size_t)W);
  cpx *in = calloc(N, sizeof(cpx)), *out = malloc(N * sizeof(cpx));
  kiss_fft_cfg c = kiss_fft_alloc(N, 0, NULL, NULL);
  if (p && tone && in && out && c) {
    for (int r = 0; r < rows; r++) {
      memcpy(in, y + (long)(r * hop), (size_t)L * sizeof(cpx));
      kiss_fft(c, in, out);
      for (int k = 0; k < W; k++) p[r * W + k] = power(out[(k - half + N) % N]);
    }
    /* what the strongest of 16 tones has of each symbol, and which one it is: nothing like it in noise */
    for (int r = 0; r < rows; r++) for (int k = 0; k + 30 < W; k++) {
      const float *q = p + r * W + k;
      float a = 1e-30f, m = 0; int at = 0;
      for (int t = 0; t < 16; t++) { float v = q[2 * t]; a += v; if (v > m) { m = v; at = t; } }
      part[r * W + k] = m / a; all[r * W + k] = a; tone[r * W + k] = (uint8_t)at;
    }
    for (int r = 0; r + 56 < rows; r++) for (int k = 0; k + 30 < W; k++) {
      int o = r * W + k, d = 4 * W;
      if (part[o] + part[o + d] + part[o + 2 * d] + part[o + 3 * d] < 1.5f) continue;
      float sum = 0; uint8_t h[15]; int j;
      for (j = 0; j < 15; j++) { sum += part[o + j * d]; h[j] = tone[o + j * d]; }
      if (sum < 0.5f * 15) continue;
      for (int i = 0; i < CODES; i++) {
        int same = 0;
        for (j = 0; j < 15; j++) same += h[j] == word[i][j];
        if (same < 11) continue;
        float v = 0;
        for (j = 0; j < 15; j++) v += p[(r + 4 * j) * W + k + 2 * word[i][j]] / all[o + j * d];
        v /= 15;
        best(1, v);
        if (v < 0.5f) continue;
        double mid = hz + ((double)(k - half) + 15) * RATE / N;
        static const double WIDE[FND_MODES] = { [FND_CW] = 60, [FND_PSK31] = 50, [FND_PSK63] = 100, [FND_PSK125] = 200, [FND_RTTY] = 220, [FND_HELL] = 250, [FND_MFSK] = 316, [FND_DOMINO] = 260 };
        double w = WIDE[RSID[i].mode] > 0 ? WIDE[RSID[i].mode] : 172;
        const char *s = strchr(RSID[i].kind, '/');
        if (s && atoi(s + 1) >= 100 && RSID[i].mode != FND_RTTY) w = atoi(s + 1);
        fnd_found(f, RSID[i].mode, RSID[i].kind, mid - w / 2, mid + w / 2, mid, v * 2);
        break;
      }
    }
  }
  free(p); free(tone); free(in); free(out); free(c);
}

/* ---- as wide as a voice ---- */

/* OFDM: the end of every symbol is sent before it too. That much of the sound is alike, L samples apart, at the same place in every
 * symbol of S. Returns how much alike it is there more than elsewhere, the best of any four seconds */
static float ofdm(const cpx *x, int n, int L, int S, int guard) {
  int K = 4 * RATE / S, w = guard * 3 / 4;
  float top = 0;
  for (int at = 0; at + K * S + L <= n || at == 0; at += K * S / 2) {
    int k0 = K;
    if (at + K * S + L > n) k0 = (n - L - at) / S;
    if (k0 < K / 2) break;
    double re[256] = { 0 }, im[256] = { 0 }, pw[256] = { 0 };
    for (int k = 0; k < k0; k++) {
      double e = 1e-30;                        /* each symbol counts the same */
      const cpx *a = x + at + k * S, *b = a + L;
      for (int i = 0; i < S; i++) e += power(a[i]);
      for (int i = 0; i < S; i++) {
        re[i] += (a[i].r * b[i].r + a[i].i * b[i].i) / e; im[i] += (a[i].i * b[i].r - a[i].r * b[i].i) / e;
        pw[i] += (power(a[i]) + power(b[i])) / 2 / e;
      }
    }
    for (int i = 0; i < S; i++) {
      double r = 0, q = 0, p = 1e-30, r2 = 0, q2 = 0, p2 = 1e-30;
      for (int j = 0; j < S; j++) {
        int t = (i + j) % S;
        if (j < w) { r += re[t]; q += im[t]; p += pw[t]; }
        else if (j >= guard + guard / 2 && j < S - guard / 2 - guard / 4) { r2 += re[t]; q2 += im[t]; p2 += pw[t]; }
      }
      float v = (float)(hypot(r, q) / p - 2 * hypot(r2, q2) / p2);
      if (v > top) top = v;
    }
  }
  return top;
}

/* VARA's control frames, which every link sends all the time, however fast its data is: one tone after another, 2048 / 48000 s each, on
 * a grid of 23.44 Hz, all over its width, for half a second or more. Each burst has its own beginning. x: reach Hz to each side; share: how
 * much of the sound a tone is, at least. Returns how many links: their scores and their tones' edges */
#define LINKS 6
typedef struct { double lo, hi, sum; int syms; uint8_t tones[32]; float score; } link_t;
static int hopping(const cpx *x, int n, double reach, float share, link_t *link) {
  enum { L = 256, S = 4, HOP = L / S, N = 512, RUN = 8 };
  const double R = 23.4375;
  int rows = (n - L) / HOP + 1, links = 0;
  if (rows < 100) return 0;
  kiss_fft_cfg c = kiss_fft_alloc(N, 0, NULL, NULL);
  cpx *in = calloc(N, sizeof(cpx)), *out = malloc(N * sizeof(cpx));
  float *con = malloc((size_t)rows * 2 * sizeof(float)), *hz = con + rows;
  if (c && in && out && con) {
    int B = (int)(reach * N / RATE);
    if (B > N / 2 - 1) B = N / 2 - 1;
    for (int r = 0; r < rows; r++) {
      const cpx *z = x + r * HOP;
      double e = 1e-30;
      for (int i = 0; i < L; i++) { in[i] = z[i]; e += power(z[i]); }
      kiss_fft(c, in, out);
      float m = 0; int at = 0;
      for (int k = -B; k <= B; k++) { float v = power(out[(k + N) % N]); if (v > m) { m = v; at = k; } }
      con[r] = (float)(m / (L * e));
      float l = power(out[(at - 1 + N) % N]), h = power(out[(at + 1 + N) % N]);
      hz[r] = (float)((at + 0.5 * (h - l) / (2 * m - l - h + 1e-30)) * RATE / N);
    }
    /* a burst: the symbols' middles stand out, S rows apart, and hardly two after each other are the same */
    for (int r = 0; r + S * RUN < rows;) {
      int run = 0, jumps = 0, k = 0; float mid = 0, top = 0; double ur = 0, ui = 0;
      while (r + S * run < rows && con[r + S * run] > share) {
        double p = 2 * M_PI * hz[r + S * run] / R; ur += cos(p); ui += sin(p);
        if (r + S * run + S / 2 < rows) mid += con[r + S * run + S / 2];
        top += con[r + S * run];
        if (run) jumps += fabsf(hz[r + S * run] - hz[r + S * run - S]) > 0.6f * R;
        run++;
      }
      if (run < RUN || mid > 0.8f * top || jumps < 0.7f * (run - 1) || hypot(ur, ui) < 0.8 * run) { r++; continue; }
      link_t u = { 1e9, -1e9, hypot(ur, ui), run, { 0 }, 0 };
      for (int i = 0; i < run; i++) {
        double v = hz[r + S * i];
        if (v < u.lo) u.lo = v;
        if (v > u.hi) u.hi = v;
        k = (int)lround(v / R) + 128;
        if (k >= 0 && k < 256) u.tones[k / 8] |= (uint8_t)(1 << (k & 7));
      }
      r += S * run;
      /* with the bursts it overlaps: VarAC's links are side by side, 750 Hz apart */
      for (int i = 0; i < links; i++) {
        link_t *q = &link[i];
        if (u.lo > q->hi || u.hi < q->lo) continue;
        if (q->lo < u.lo) u.lo = q->lo;
        if (q->hi > u.hi) u.hi = q->hi;
        u.sum += q->sum; u.syms += q->syms;
        for (int j = 0; j < 32; j++) u.tones[j] |= q->tones[j];
        *q = link[--links]; i = -1;
      }
      if (links < LINKS) link[links++] = u;
    }
    for (int i = 0; i < links; i++) {
      link_t *q = &link[i]; int kinds = 0;
      for (int j = 0; j < 32; j++) kinds += __builtin_popcount(q->tones[j]);
      if (q->syms >= 16 && kinds >= 8 && q->hi - q->lo > 250) q->score = (float)(q->sum / q->syms) / 0.85f;           /* two stations aren't on the same Hz */
      q->lo -= R / 2; q->hi += R / 2;
    }
  }
  free(c); free(in); free(out); free(con);
  return links;
}
const char *fnd_vara(double wide) { return wide <= 700 ? "500" : wide < 2520 ? "2300" : "2750"; }
/* what hopping() finds of x, whose middle is hz; cell: only with their middle in it. How many */
static int links(finder *f, const cpx *x, int n, double hz, double reach, float share, double cell) {
  link_t l[LINKS];
  int m = hopping(x, n, reach, share, l), found = 0;
  for (int i = 0; i < m; i++) {
    double mid = (l[i].lo + l[i].hi) / 2;
    best(5, l[i].score);
    if (l[i].score < 1 || mid < -cell / 2 || mid >= cell / 2 || fnd_inside(f, hz + mid)) continue;
    fnd_found(f, FND_VARA, fnd_vara(l[i].hi - l[i].lo), hz + l[i].lo, hz + l[i].hi, hz + mid, l[i].score);
    found++;
  }
  return found;
}
void fnd_hopping(finder *f, const cpx *y, int n, double hz, double cell) { links(f, y, n, hz, 1650, 0.2f, cell); }

/* SSTV: one tone whose pitch is the picture, and at the same place in every line, for 5 to 20 ms, the lowest of all: 1200 Hz. Returns the score;
 * low: that tone in x; which: the mode by its lines' length */
static const struct { double ms, sync; const char *name; } LINES[] = { { 446.446, 4.9, "Martin 1" }, { 226.798, 4.9, "Martin 2" }, { 428.22, 9, "Scottie 1" }, { 277.692, 9, "Scottie 2" }, { 1050.3, 9, "Scottie DX" },
  { 150, 9, "Robot 36" }, { 300, 9, "Robot 72" }, { 388.16, 20, "PD50" }, { 703.04, 20, "PD90" }, { 508.48, 20, "PD120" }, { 804.416, 20, "PD160" }, { 754.24, 20, "PD180" }, { 1000, 20, "PD240" }, { 937.28, 20, "PD290" } };
static float sstv(const cpx *x, int n, double *low, int *which) {
  enum { L = 36, HOP = 6, N = 128, HALF = 34, W = 2 * HALF, LONGEST = 1100 };        /* 6 ms, each ms; 47 Hz */
  int m = (n - L) / HOP;
  if (m < 6000) return 0;
  kiss_fft_cfg c = kiss_fft_alloc(N, 0, NULL, NULL);
  float *p = malloc((size_t)m * W * sizeof(float)), *fold = malloc(LONGEST * W * sizeof(float)), score = 0;
  cpx in[N], out[N];
  double mean[W] = { 0 };
  if (c && p && fold) {
    memset(in, 0, sizeof in);
    for (int t = 0; t < m; t++) {              /* how much of the sound is in each pitch */
      double e = 1e-30;
      for (int i = 0; i < L; i++) { in[i] = x[t * HOP + i]; e += power(in[i]); }
      kiss_fft(c, in, out);
      for (int k = 0; k < W; k++) { float v = (float)(power(out[(k - HALF + N) % N]) / (e * L)); p[t * W + k] = v; mean[k] += v / m; }
    }
    for (int q = 0; q < (int)(sizeof LINES / sizeof *LINES); q++) {
      double T = LINES[q].ms;
      int P = (int)T, len = (int)LINES[q].sync, lines = (int)((m - 2) / T);
      if (lines < 7) continue;
      /* the lines on top of each other */
      memset(fold, 0, (size_t)P * W * sizeof(float));
      for (int l = 0; l < lines; l++) { int t0 = (int)lround(l * T); for (int i = 0; i < P; i++) { const float *a = p + (t0 + i) * W; float *b = fold + i * W; for (int k = 0; k < W; k++) b[k] += a[k] / (float)lines; } }
      for (int k = 2; k < W - 6; k++) {
        /* the picture is 300 to 1100 Hz over it */
        double over = 0, all = 1e-30;
        for (int j = 0; j < W; j++) { all += mean[j]; if (j >= k + 5 && j <= k + 25) over += mean[j]; }
        if (over < 0.6 * all) continue;
        float top = 0; int at = 0;
        for (int i = 0; i < P; i++) { float v = fold[i * W + k]; if (v > top) { top = v; at = i; } }
        double rest = 0, half = 0; int nr = 0, longer = 0;
        for (int i = 0; i < P; i++) { int d = abs(i - at); if (d > P / 2) d = P - d; float v = fold[i * W + k]; if (d > len + 8) { rest += v; nr++; if (v > half) half = v; } else if (v > top * 0.6f) longer++; }
        rest /= nr;
        if (top * (len < 7 ? 7 : len) < 0.2 * mean[k] * P) continue;               /* it's heard then and hardly else */
        if (top < 0.3f || half > 0.55 * top || longer > len + 8 || (len > 15 && longer < 10)) continue;
        if (fold[at * W + k - 1] > top || fold[at * W + k + 1] > top) continue;      /* its own pitch, not a neighbour's */
        float v = (float)((top - rest) / 0.3);
        if (v > score * 1.12f) {
          float l = fold[at * W + k - 1], r = fold[at * W + k + 1];
          score = v; *which = q;
          *low = (k - HALF + 0.5 * (r - l) / (2 * top - l - r + 1e-9)) * RATE / N;
        }
      }
    }
  }
  free(c); free(p); free(fold);
  return score;
}

typedef struct { finder *f; const cpx *x; int n; kiss_fft_cfg big, back; cpx *a, *q, *b; } wide_t;
#define FULL (16 * XRATE)
/* from lo to hi Hz of x, the middle in the middle, at half the rate; how many samples, 0 = no memory */
static int cut(wide_t *w, double lo, double hi) {
  if (!w->big) {
    w->big = kiss_fft_alloc(FULL, 0, NULL, NULL); w->back = kiss_fft_alloc(FULL / 2, 1, NULL, NULL);
    w->a = malloc((size_t)FULL * sizeof(cpx)); w->q = calloc((size_t)FULL, sizeof(cpx)); w->b = malloc((size_t)FULL / 2 * sizeof(cpx));
    if (!w->big || !w->back || !w->a || !w->q || !w->b) return 0;
    memcpy(w->q, w->x, (size_t)w->n * sizeof(cpx));
    kiss_fft(w->big, w->q, w->a);
  }
  if (!w->a || !w->q || !w->b || !w->back) return 0;
  int H = FULL / 2, o = (int)lround((lo + hi) / 2 * FULL / XRATE), e = (int)((hi - lo) / 2 * FULL / XRATE);
  for (int k = 0; k < H; k++) { int d = k < H / 2 ? k : k - H; w->q[k] = abs(d) <= e ? w->a[((d + o) % FULL + FULL) % FULL] : (cpx){ 0, 0 }; }
  kiss_fft(w->back, w->q, w->b);
  return w->n / 2;
}
/* one signal, from lo to hi Hz of x; hz: x's middle; bursts: it's only there some of the time */
static void one_wide(wide_t *w, double hz, double lo, double hi, int bursts) {
  finder *f = w->f;
  double wide = hi - lo, mid = (lo + hi) / 2;
  int h = cut(w, lo - 50, hi + 50);
  if (!h) return;
  if (!bursts) {
    float v = ofdm(w->b, h, 128, 144, 16) / 0.25f, v1 = ofdm(w->b, h, 120, 144, 24) / 0.2f, v2 = ofdm(w->b, h, 96, 120, 24) / 0.2f;     /* speech: 0.19, 0.15, 0.15 */
    best(2, v); best(3, v1); best(4, v2);
    if (v1 >= 1 && v1 > v * 1.25f && v1 > v2 && wide > 1000) { fnd_found(f, FND_RADE, "V1", hz + lo, hz + hi, hz + mid, v1); return; }
    if (v2 >= 1 && v2 > v * 1.25f && v2 > v1 && wide > 600) { fnd_found(f, FND_RADE, "V2", hz + lo, hz + hi, hz + mid, v2); return; }
    if (v >= 1) { fnd_found(f, FND_VARA, fnd_vara(wide), hz + lo, hz + hi, hz + mid, v); return; }
  }
  if (links(f, w->b, h, hz + mid, wide / 2 + 60, 0.3f, 1e9)) return;
  if (bursts) return;
  if (wide > 560) fnd_olivia(f, w->b, h, hz + mid, wide);
  if (wide > 400 && wide < 1600) for (int side = 0; side < 2; side++) {
    /* the sync is on its own, 300 Hz beside the picture; so little of the time that it may not be in lo to hi */
    double a = side ? lo - 50 : lo - 500, b = side ? hi + 500 : hi + 50, low = 0; int which = 0;
    h = cut(w, a, b);
    if (side) for (int j = 0; j < h; j++) w->b[j].i = -w->b[j].i;       /* the lower sideband: the sync is the highest */
    float u = sstv(w->b, h, &low, &which);
    best(6, u);
    if (u < 1) continue;
    double dial = hz + (a + b) / 2 + (side ? -low + 1200 : low - 1200);
    char name[20];
    snprintf(name, sizeof name, "%s%s", LINES[which].name, side ? " LSB" : "");
    if (side) fnd_found(f, FND_SSTV, name, dial - 2300, dial - 1100, dial, u); else fnd_found(f, FND_SSTV, name, dial + 1100, dial + 2300, dial, u);
    return;
  }
}
void fnd_voicewide(finder *f, const cpx *x, int n, double hz, double cell) {
  enum { N = 2400, B = N / 2, A = B - 3300 / 5, Z = B + 3300 / 5, FEW = 8 };          /* 5 Hz; FEW: 0.9 s */
  if (n < 6 * XRATE) return;
  if (n > FULL) n = FULL;
  float s[2][N] = { { 0 } }, now[N] = { 0 }, sm[N];
  cpx in[N], out[N];
  kiss_fft_cfg c = kiss_fft_alloc(N, 0, NULL, NULL);
  if (!c) return;
  int row = 0;
  for (int r = 0; r + N <= n; r += N / 2) {
    for (int i = 0; i < N; i++) { float w = (float)(0.5 - 0.5 * cos(2 * M_PI * (i + 0.5) / N)); in[i] = (cpx){ x[r + i].r * w, x[r + i].i * w }; }
    kiss_fft(c, in, out);
    for (int i = 0; i < N; i++) { float p = power(out[(i + N / 2) % N]); s[0][i] += p; now[i] += p; }
    if (++row % FEW) continue;
    for (int i = A; i < Z; i++) { float v = 0; int m = 0; for (int j = i - 6; j <= i + 6; j++) if (j >= A && j < Z) { v += now[j]; m++; } v /= (float)m; if (v > s[1][i]) s[1][i] = v; }
    memset(now, 0, sizeof now);
  }
  free(c);
  wide_t w = { .f = f, .x = x, .n = n };
  double was[8][2]; int nwas = 0;
  /* what's there most of the time, then what was in the loudest second */
  for (int pass = 0; pass < 2; pass++) {
    float sorted[Z - A];
    if (pass) memcpy(sm, s[1], sizeof sm);
    else for (int i = A; i < Z; i++) { float v = 0; int m = 0; for (int j = i - 6; j <= i + 6; j++) if (j >= A && j < Z) { v += s[0][j]; m++; } sm[i] = v / (float)m; }
    memcpy(sorted, sm + A, sizeof sorted);
    for (int i = 1; i < Z - A; i++) { float v = sorted[i]; int j = i; for (; j > 0 && sorted[j - 1] > v; j--) sorted[j] = sorted[j - 1]; sorted[j] = v; }
    float edge = sorted[(Z - A) / 10] * (pass ? 2.2f : 1.7f);
    for (int i = A; i < Z;) {
      if (sm[i] < edge) { i++; continue; }
      int l = i, r = i;
      for (int j = i, gap = 0; j < Z && gap < (pass ? 30 : 14); j++) if (sm[j] >= edge) { r = j; gap = 0; } else gap++;
      i = r + 1;
      double lo = (l - B) * 5.0, hi = (r - B) * 5.0, mid = (lo + hi) / 2;
      if (hi - lo < 350 || hi - lo > 3400 || mid < -cell / 2 || mid >= cell / 2 || fnd_inside(f, hz + mid)) continue;
      int same = 0;
      for (int j = 0; j < nwas; j++) same |= fabs(was[j][0] - lo) + fabs(was[j][1] - hi) < 0.2 * (hi - lo);
      if (same) continue;
      if (nwas < 8) { was[nwas][0] = lo; was[nwas++][1] = hi; }
      one_wide(&w, hz, lo, hi, pass);
    }
  }
  free(w.big); free(w.back); free(w.a); free(w.q); free(w.b);
}
