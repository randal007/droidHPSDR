/*
 * navtex_sim.h — a coast station and what's between it and the receiver, for the tests: text in SITOR-B (ITU-R M.625, FEC mode B:
 * phasing, each character twice, idle at the end) with noise, fading, static crashes, clock error, drift and neighbours. The code
 * table is written from the recommendation again, not taken from the receiver, so a mistake there would show. GPL v3 or later.
 */
#ifndef NAVTEX_SIM_H
#define NAVTEX_SIM_H
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* M.625 table 1: letters A..Z, then CR, LF, letters, figures, space, blank, beta, alpha, RQ; B is the higher tone */
static const char *const SIM_CODE[35] = {
  "BBBYYYB", "YBYYBBB", "BYBBBYY", "BBYYBYB", "YBBYBYB", "BBYBBYY", "BYBYBBY", "BYYBYBB", "BYBBYYB", "BBBYBYY", "YBBBBYY", "BYBYYBB",
  "BYYBBBY", "BYYBBYB", "BYYYBBB", "BYBBYBY", "YBBBYBY", "BYBYBYB", "BBYBYYB", "YYBYBBB", "YBBBYYB", "YYBBBBY", "BBBYYBY", "YBYBBBY",
  "BBYBYBY", "BBYYYBB", "YYYBBBB", "YYBBYBB", "YBYBBYB", "YBBYBBY", "YYBBBYB", "YBYBYBB", "BBYYBBY", "BBBBYYY", "YBBYYBB",
};
enum { SIM_CR = 26, SIM_LF, SIM_LTRS, SIM_FIGS, SIM_SP, SIM_NUL, SIM_BETA, SIM_ALPHA, SIM_RQ };
static const char SIM_FIG[27] = "-?:$3!&#8\a().,9014'57=2/6+";

static unsigned long long rs = 88172645463325252ull;
static void seed(int n) { rs = 88172645463325252ull ^ (unsigned long long)(n + 1) * 0x9E3779B97F4A7C15ull; }
static double uni(void) { rs ^= rs << 13; rs ^= rs >> 7; rs ^= rs << 17; return ((double)(rs >> 11) + 0.5) / 9007199254740992.0; }
static double gauss(void) {
  static double spare;
  static int have;
  if (have) { have = 0; return spare; }
  double u, v, s;
  do { u = 2 * uni() - 1; v = 2 * uni() - 1; s = u * u + v * v; } while (s >= 1 || s == 0);
  s = sqrt(-2 * log(s) / s);
  spare = v * s;
  have = 1;
  return u * s;
}

#define SIM_RATE 12000
#define SIM_MAX (SIM_RATE * 1300)
static float band[SIM_MAX];
static int bn;
static void noise(double secs, double sd) { bn = (int)(secs * SIM_RATE); for (int i = 0; i < bn; i++) band[i] = (float)(sd * gauss()); }

/* text as codes; *n of them. Lower case is sent as capitals, what the code hasn't got is left out */
static int *sim_codes(const char *t, int phasing, int idle, int *n) {
  int *q = malloc(sizeof *q * (strlen(t) * 2 + phasing + idle + 16)), k = 0, figs = -1;
  for (int i = 0; i < phasing; i++) q[k++] = SIM_RQ;
  for (; *t; t++) {
    int c = *t >= 'a' && *t <= 'z' ? *t - 32 : *t;
    if (c == '\n') { q[k++] = SIM_CR; q[k++] = SIM_LF; }
    else if (c == ' ') q[k++] = SIM_SP;
    else if (c >= 'A' && c <= 'Z') { if (figs) q[k++] = SIM_LTRS; figs = 0; q[k++] = c - 'A'; }
    else { const char *p = strchr(SIM_FIG, c); if (p) { if (figs != 1) q[k++] = SIM_FIGS; figs = 1; q[k++] = (int)(p - SIM_FIG); } }
  }
  for (int i = 0; i < idle; i++) q[k++] = SIM_ALPHA;
  *n = k;
  return q;
}

/* fading as over the air: a fader is a slowly changing complex gain, Rayleigh, so many Hz wide; mean power 1 */
typedef struct { double re, im, a; } fader;
static fader sim_fader(double hz) { fader f = { gauss() * M_SQRT1_2, gauss() * M_SQRT1_2, hz > 0 ? exp(-2 * M_PI * hz * 0.01) : 1 }; return f; }
static void sim_fade(fader *f) { double b = sqrt((1 - f->a * f->a) / 2); f->re = f->re * f->a + b * gauss(); f->im = f->im * f->a + b * gauss(); }

typedef struct { double hz, at, db, ppm, drift, fade, sel, amp; int phasing, idle, rev; } sim_tx; /* db: in 2.5 kHz against noise of sd 1; fade: Hz; sel: each tone by itself */
static double sim_end;                          /* when it stopped, s */
static int *sim_seq, sim_n; static double sim_t0;
/* a transmission added to the band; its length in seconds */
static double station(const char *text, sim_tx o) {
  int n, ph0 = o.phasing ? o.phasing : 24;
  int *q = sim_codes(text, ph0, o.idle ? o.idle : 24, &n);
  double a = o.amp > 0 ? o.amp : sqrt(2 * pow(10, o.db / 10) * 2500 / (SIM_RATE / 2)), ph = 6 * uni(), bit = SIM_RATE / 100.0 * (1 + o.ppm * 1e-6), t = o.at * SIM_RATE;
  long i = (long)ceil(t);
  sim_t0 = t;
  fader f = sim_fader(o.fade), g = sim_fader(o.sel);
  for (int sl = 0; sl < 2 * n; sl++) {
    int m = sl / 2, c = sl & 1 ? (m - 2 >= ph0 ? q[m - 2] : SIM_ALPHA) : q[m];
    for (int b = 0; b < 7; b++) {
      int hi = (SIM_CODE[c][b] == 'B') ^ o.rev;
      double hz = o.hz + (hi ? 85 : -85), mag = 1;
      if (o.fade > 0) { sim_fade(&f); mag = hypot(f.re, f.im); }
      if (o.sel > 0) { sim_fade(&g); if (hi) mag = hypot(g.re, g.im); }
      for (t += bit; i < t; i++) {
        ph += 2 * M_PI * (hz + o.drift * (i / (double)SIM_RATE - o.at)) / SIM_RATE;
        if (i >= 0 && i < bn) band[i] += (float)(a * mag * sin(ph));
      }
    }
  }
  free(sim_seq);
  sim_seq = q; sim_n = n;
  sim_end = t / SIM_RATE;
  return sim_end - o.at;
}
/* static: crashes at random, on average one every so many seconds, 20 to 45 dB over the noise, 20 to 200 ms */
static void crashes(double every) {
  for (double t = uni() * every; t * SIM_RATE < bn; t += -log(uni()) * every) {
    double a = pow(10, (20 + 25 * uni()) / 20), tau = SIM_RATE * (0.01 + 0.06 * uni());
    for (int i = (int)(t * SIM_RATE), k = 0; i < bn && k < tau * 6; i++, k++) band[i] += (float)(a * exp(-k / tau) * gauss());
  }
}
static void carrier(double hz, double db) { double a = sqrt(2 * pow(10, db / 10) * 2500 / (SIM_RATE / 2)), p = 0; for (int i = 0; i < bn; i++) band[i] += (float)(a * sin(p += 2 * M_PI * hz / SIM_RATE)); }

/* edits from a to b (Levenshtein), at most 6000 characters */
static int edits(const char *a, const char *b) {
  int n = (int)strlen(a), m = (int)strlen(b);
  int *p = malloc(sizeof *p * (size_t)(m + 1));
  for (int j = 0; j <= m; j++) p[j] = j;
  for (int i = 1; i <= n; i++) {
    int d = p[0];
    p[0] = i;
    for (int j = 1; j <= m; j++) {
      int u = p[j], v = d + (a[i - 1] != b[j - 1]);
      if (u + 1 < v) v = u + 1;
      if (p[j - 1] + 1 < v) v = p[j - 1] + 1;
      d = u;
      p[j] = v;
    }
  }
  int r = p[m];
  free(p);
  return r;
}
#endif
