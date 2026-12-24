/* finder.c — the mode finder's engine: finder.h says what it is. GPL v3 or later. */
#include "finder.h"

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "finder_wide.h"

#define RING_S 16                              /* seconds of everything received that are kept */
#define KEEP 256                               /* signals */
#define LIFE 60.0                              /* seconds after it was last heard */

/* the wide look: cells of 2500 Hz for the modes with sync tones, 500 Hz for the narrow ones, on the air's own frequencies */
#define WCELL 2500
#define NCELL 500
#define WRATE 6000                             /* a wide cell's own sample rate: 1650 Hz to each side is clean */
#define NRATE 2000                             /* a narrow one's: 540 Hz */
#define WSECS 16
#define SAID 600                               /* how long an RSID's name holds at most, seconds */
#define NSECS 8

struct finder {
  int rate;
  double hz;
  cpx *ring;                                   /* RING_S seconds */
  long len, at, fresh;                         /* its length; where the next goes; samples since the last change of rate or frequency */
  double now;
  double utc;                                  /* of now = 0; 0: not known */
  /* where there's something: the spectrum, averaged over about four seconds */
  int nfft, fill;
  kiss_fft_cfg fft;
  cpx *in, *out;
  float *win, *avg, *fast, *peak;              /* avg: about four seconds; fast: less than one, and the highest of it, forgotten in twenty */
  int looks;
  double wseen[256], nseen[2048];              /* when a cell was looked at last (by its number, wrapped) */
  uint8_t wtimes[256], ntimes[2048];           /* and how often: the second time soon, then rarely */
  fnd_sig sig[KEEP];
  int nsig;
  int turn;
  double thin_lo, thin_hi, thin_at;            /* found_vara()'s: a thin one inside a wide one */
  int said;                                    /* fnd_rsid() is at work: what it finds has said so itself */
};

/* MFSK32 and MFSK64 have the tones and the speed of Olivia 16/500 and 16/1000 */
int fnd_sure(const fnd_sig *s) { return s->said || s->mode != FND_OLIVIA || (strcmp(s->kind, "16/500") && strcmp(s->kind, "16/1000")); }
const char *fnd_name(int m) {
  static const char *N[FND_MODES] = { "CW", "PSK31", "PSK63", "PSK125", "RTTY", "FT8", "FT4", "FT2", "JS8", "Hell", "WSPR", "MFSK", "Olivia", "DominoEX", "VARA", "RADE", "SSTV", "JTTY", "" };
  return m >= 0 && m < FND_MODES ? N[m] : "";
}

finder *fnd_new(void) { return calloc(1, sizeof(finder)); }
static void drop(finder *f) {
  free(f->ring); free(f->fft); free(f->in); free(f->out); free(f->win); free(f->avg); free(f->fast); free(f->peak);
  f->ring = f->in = f->out = NULL; f->fft = NULL; f->win = f->avg = f->fast = f->peak = NULL; f->rate = 0;
}
void fnd_free(finder *f) { if (f) { drop(f); free(f); } }
double fnd_now(const finder *f) { return f->now; }
void fnd_clock(finder *f, double utc) { f->utc = utc - f->now; }

static int setup(finder *f, int rate) {
  drop(f);
  if (rate < 8000 || rate > 400000) return 0;
  f->len = (long)rate * RING_S;
  f->nfft = 8192;
  while (rate / f->nfft >= 6) f->nfft *= 2;
  f->ring = malloc((size_t)f->len * sizeof(cpx));
  f->fft = kiss_fft_alloc(f->nfft, 0, NULL, NULL);
  f->in = malloc((size_t)f->nfft * sizeof(cpx));
  f->out = malloc((size_t)f->nfft * sizeof(cpx));
  f->win = malloc((size_t)f->nfft * sizeof(float));
  f->avg = malloc((size_t)f->nfft * sizeof(float));
  f->fast = malloc((size_t)f->nfft * sizeof(float));
  f->peak = malloc((size_t)f->nfft * sizeof(float));
  if (!f->ring || !f->fft || !f->in || !f->out || !f->win || !f->avg || !f->fast || !f->peak) { drop(f); return 0; }
  for (int i = 0; i < f->nfft; i++) f->win[i] = (float)(0.5 - 0.5 * cos(2 * M_PI * (i + 0.5) / f->nfft));
  f->rate = rate;
  return 1;
}

void fnd_iq(finder *f, const float *iq, int n, int rate, double hz) {
  if (rate != f->rate) { if (!setup(f, rate)) return; f->hz = hz + 1; }
  if (hz != f->hz) {                           /* tuned: what's in the ring was somewhere else */
    f->hz = hz;
    f->at = f->fresh = 0;
    f->fill = f->looks = 0;
    memset(f->wseen, 0, sizeof f->wseen);
    memset(f->nseen, 0, sizeof f->nseen);
    memset(f->wtimes, 0, sizeof f->wtimes);
    memset(f->ntimes, 0, sizeof f->ntimes);
  }
  f->now += (double)n / rate;
  for (int i = 0; i < n; i++) {
    cpx v = { iq[2 * i], iq[2 * i + 1] };
    f->ring[f->at] = v;
    if (++f->at == f->len) f->at = 0;
    float w = f->win[f->fill];
    f->in[f->fill] = (cpx){ v.r * w, v.i * w };
    if (++f->fill < f->nfft) continue;
    f->fill = 0;
    kiss_fft(f->fft, f->in, f->out);
    f->looks++;
    float keep = 1 - (float)f->nfft / (float)f->rate / 20;
    float a = f->looks < 24 ? 1.0f / (float)f->looks : 1 / 24.0f;
    for (int k = 0; k < f->nfft; k++) { float p = f->out[k].r * f->out[k].r + f->out[k].i * f->out[k].i; if (f->looks == 1) f->avg[k] = f->fast[k] = p, f->peak[k] = 0; else { f->avg[k] += (p - f->avg[k]) * a; f->fast[k] += (p - f->fast[k]) / 4; }
      if (f->looks > 6) f->peak[k] = f->fast[k] > f->peak[k] ? f->fast[k] : f->peak[k] * keep; }
  }
  f->fresh += n;
}

/* ---- one piece of the span, brought down to its own middle and rate ---- */

/* the last secs seconds around hz at rate/M; returns how many samples */
static int piece(finder *f, double hz, int to, int secs, cpx *y) {
  int M = f->rate / to, L = 10 * M;
  long have = f->fresh < f->len ? f->fresh : f->len;
  long n = (have - L) / M;
  if (n > (long)secs * to) n = (long)secs * to;
  if (n <= 0) return 0;
  cpx *h = malloc((size_t)L * sizeof(cpx));
  if (!h) return 0;
  double w = 2 * M_PI * (hz - f->hz) / f->rate, sum = 0;
  for (int k = 0; k < L; k++) {                /* a low pass (Blackman), turned to where the signal is */
    double t = (k - (L - 1) / 2.0) / M, s = t == 0 ? 1 : sin(M_PI * t) / (M_PI * t), b = 2 * M_PI * (k + 0.5) / L;
    double g = s * (0.42 - 0.5 * cos(b) + 0.08 * cos(2 * b));
    sum += g;
    h[k] = (cpx){ (float)(g * cos(w * k)), (float)(-g * sin(w * k)) };
  }
  for (int k = 0; k < L; k++) { h[k].r /= (float)sum; h[k].i /= (float)sum; }
  long a0 = f->at - n * M - L;
  while (a0 < 0) a0 += f->len;
  for (long i = 0; i < n; i++) {
    long a = (a0 + i * M) % f->len;
    float re = 0, im = 0;
    for (int k = 0; k < L;) {
      long m = f->len - a;
      if (m > L - k) m = L - k;
      const cpx *x = f->ring + a, *g = h + k;
      #pragma omp simd reduction(+:re, im)
      for (long j = 0; j < m; j++) { re += x[j].r * g[j].r - x[j].i * g[j].i; im += x[j].r * g[j].i + x[j].i * g[j].r; }
      k += (int)m;
      a = 0;
    }
    double p = -w * (double)(i * M);
    float c = (float)cos(p), s = (float)sin(p);
    y[i] = (cpx){ re * c - im * s, re * s + im * c };
  }
  free(h);
  return (int)n;
}

/* ---- what was found ---- */
static int grouped(int m) { return m == FND_FT8 || m == FND_FT4 || m == FND_FT2 || m == FND_JS8 || m == FND_WSPR; }
/* speech makes something like these now and then, but not twice at the same place */
static int tones(int m) { return m == FND_OLIVIA || m == FND_DOMINO; }
static int broad(int m, double lo, double hi) { return m == FND_VARA || m == FND_RADE || m == FND_SSTV || m == FND_JTTY || (m == FND_OLIVIA && hi - lo > 700); }
static int narrow(const fnd_sig *s) { return !s->said && !grouped(s->mode) && !broad(s->mode, s->lo, s->hi); }
static void forget(finder *f, int i) { f->sig[i] = f->sig[--f->nsig]; }
/* what fills a voice's width, or JTTY's, isn't something narrow besides */
static void clear(finder *f, double lo, double hi) { for (int i = 0; i < f->nsig; i++) if (narrow(&f->sig[i]) && f->sig[i].hz > lo && f->sig[i].hz < hi) forget(f, i--); }

static int hz_in(const fnd_sig *s, double hz) { return hz > s->lo && hz < s->hi; }
static void add(finder *f, int mode, const char *kind, double lo, double hi, double hz, float score) {
  if (f->nsig == KEEP) return;
  fnd_sig *s = &f->sig[f->nsig++];
  *s = (fnd_sig){ .mode = mode, .lo = lo, .hi = hi, .hz = grouped(mode) ? lo : hz, .score = score, .nlo = lo, .nhi = hi, .since = f->now, .seen = f->now, .said = f->said ? f->now + 1 : 0, .once = tones(mode) && !f->said, .first = f->now };
  snprintf(s->kind, sizeof s->kind, "%s", kind);
}
/* s has grown: what it reaches now is part of it */
static void swallow(finder *f, fnd_sig *s, double near) {
  for (int j = 0; j < f->nsig; j++) {
    fnd_sig *o = &f->sig[j];
    if (o == s || o->mode != s->mode || o->said || o->lo > s->hi + near || o->hi < s->lo - near) continue;
    s->lo = fmin(s->lo, o->lo); s->hi = fmax(s->hi, o->hi); s->nlo = fmin(s->nlo, o->nlo); s->nhi = fmax(s->nhi, o->nhi);
    forget(f, j);
    if (s == &f->sig[f->nsig]) s = o;
    j = -1;
  }
}
/* VARA: a control frame doesn't touch both edges of its width every time, and links side by side (VarAC: 500 Hz each, 750 Hz apart) that
 * are on the air at once look like a wide one when they aren't looked at one by one */
#define THIN 700
static void found_vara(finder *f, double lo, double hi, float score) {
  int thin = hi - lo <= THIN, most = thin ? THIN : 2850, inside = 0, same = -1;
  for (int i = 0; i < f->nsig; i++) {
    fnd_sig *s = &f->sig[i];
    if (s->mode != FND_VARA || s->said || lo > s->hi || hi < s->lo) continue;
    int slim = s->hi - s->lo <= THIN;
    if (slim == thin) { if (same < 0 && fmax(hi, s->hi) - fmin(lo, s->lo) <= most) same = i; }
    else if (!thin) { if (s->hz > lo && s->hz < hi && f->now - s->seen < 60) inside++; }
    else if (hz_in(s, (lo + hi) / 2)) {
      /* a part of the wide one, or one of two that it was taken for: then the look finds the other too */
      if (f->now - f->thin_at < 0.5 && (lo > f->thin_hi || hi < f->thin_lo)) {
        forget(f, i);
        add(f, FND_VARA, fnd_vara(f->thin_hi - f->thin_lo), f->thin_lo, f->thin_hi, (f->thin_lo + f->thin_hi) / 2, score);
        add(f, FND_VARA, fnd_vara(hi - lo), lo, hi, (lo + hi) / 2, score);
        return;
      }
      f->thin_lo = lo; f->thin_hi = hi; f->thin_at = f->now;
      s->seen = f->now;
      return;
    }
  }
  if (inside >= 2) return;
  if (same < 0) add(f, FND_VARA, fnd_vara(hi - lo), lo, hi, (lo + hi) / 2, score);
  else {
    fnd_sig *s = &f->sig[same];
    s->lo = lo = fmin(lo, s->lo); s->hi = hi = fmax(hi, s->hi); s->hz = (lo + hi) / 2; s->score = score; s->seen = f->now;
    snprintf(s->kind, sizeof s->kind, "%s", fnd_vara(hi - lo));
  }
  clear(f, lo, hi);
  if (!thin) for (int i = 0; i < f->nsig; i++) { const fnd_sig *s = &f->sig[i]; if (s->mode == FND_VARA && !s->said && s->hi - s->lo <= THIN && s->hz > lo && s->hz < hi) forget(f, i--); }
}
void fnd_found(finder *f, int mode, const char *kind, double lo, double hi, double hz, float score) {
  int group = grouped(mode);
  /* what a station said of itself holds while anything is heard there, ten minutes at most; only it can say something else */
  for (int i = 0; i < f->nsig; i++) {
    fnd_sig *s = &f->sig[i];
    if (!s->said || hz < s->lo - 30 || hz > s->hi + 30) continue;
    if (!f->said && f->now - s->said < SAID) { s->seen = f->now; return; }
    if (!f->said && s->mode == mode) { s->said = 0; continue; }          /* still the same, by its sound */
    forget(f, i--);
  }
  if (f->said) {
    for (int i = 0; i < f->nsig; i++) if (!grouped(f->sig[i].mode) && f->sig[i].hz > lo && f->sig[i].hz < hi) forget(f, i--);
    add(f, mode, kind, lo, hi, hz, score);
    return;
  }
  if (!group && !broad(mode, lo, hi)) for (int i = 0; i < f->nsig; i++) { const fnd_sig *s = &f->sig[i]; if (broad(s->mode, s->lo, s->hi) && !s->once && f->now - s->seen < 30 && hz > s->lo && hz < s->hi) return; }
  if (mode == FND_VARA) { found_vara(f, lo, hi, score); return; }
  double near = mode == FND_WSPR ? 200 : group ? 1000 : 25;
  for (int i = 0; i < f->nsig; i++) {
    fnd_sig *s = &f->sig[i];
    int psk = mode >= FND_PSK31 && mode <= FND_PSK125 && s->mode >= FND_PSK31 && s->mode <= FND_PSK125;
    if (s->said || (s->mode != mode && !psk) || lo > s->hi + near || hi < s->lo - near) continue;
    if (s->once && (fabs(s->hz - hz) > fmax(45, 0.12 * (s->hi - s->lo)) || strcmp(s->kind, kind))) { forget(f, i--); continue; }       /* not the same thing twice: begin again */
    /* Olivia: a part of it in a fade looks like half of it */
    if (mode == FND_OLIVIA && hi - lo < 0.7 * (s->hi - s->lo) && f->now - s->seen < 40) return;
    if (group) {
      /* a group's edges are where it was heard in the last minute or two, not ever */
      if (f->now - s->since > 60) { s->lo = s->nlo; s->hi = s->nhi; s->nlo = lo; s->nhi = hi; s->since = f->now; }
      s->nlo = fmin(s->nlo, lo); s->nhi = fmax(s->nhi, hi); s->lo = fmin(s->lo, lo); s->hi = fmax(s->hi, hi);
      if (score > s->score) s->score = score;
      swallow(f, s, near);
      for (int j = 0; j < f->nsig; j++) if (f->sig[j].mode == mode) f->sig[j].hz = f->sig[j].lo;
      for (int j = 0; j < f->nsig; j++) if (f->sig[j].mode == mode && lo >= f->sig[j].lo && hi <= f->sig[j].hi) f->sig[j].seen = f->now;
      return;
    }
    s->mode = mode; snprintf(s->kind, sizeof s->kind, "%s", kind); s->lo = lo; s->hi = hi; s->hz = hz; s->score = score;
    if (s->once && f->now - s->first >= 4.5) s->once = 0;
    s->seen = f->now;
    if (broad(mode, lo, hi) && !s->once) clear(f, lo, hi);
    return;
  }
  if (broad(mode, lo, hi) && !tones(mode)) clear(f, lo, hi);
  add(f, mode, kind, lo, hi, hz, score);
}
/* in a group: no other mode is looked for there */
int fnd_inside(const finder *f, double hz) {
  for (int i = 0; i < f->nsig; i++) { const fnd_sig *s = &f->sig[i]; if (grouped(s->mode) && hz > s->lo - 20 && hz < s->hi + 20) return 1; }
  return 0;
}
static float occupied(const finder *f, double lo, double hi, float floor_) {   /* the strongest bin over the noise */
  int a = (int)ceil((lo - f->hz) / f->rate * f->nfft), b = (int)floor((hi - f->hz) / f->rate * f->nfft), h = f->nfft / 2;
  if (a < -h) a = -h;
  if (b >= h) b = h - 1;
  float m = 0;
  for (int k = a; k <= b; k++) { float v = f->avg[(k + f->nfft) % f->nfft]; if (v > m) m = v; }
  return m / floor_;
}
static float burst(const finder *f, double lo, double hi, float floor_) {      /* a short one: an RSID, VARA's */
  int a = (int)ceil((lo - f->hz) / f->rate * f->nfft), b = (int)floor((hi - f->hz) / f->rate * f->nfft), h = f->nfft / 2;
  if (a < -h) a = -h;
  if (b >= h) b = h - 1;
  float m = 0;
  for (int k = a; k <= b; k++) { float v = f->peak[(k + f->nfft) % f->nfft]; if (v > m) m = v; }
  return m / floor_;
}
static float noise_at(const finder *f, double hz) {      /* a fifth of the bins within 5 kHz are lower */
  int c = (int)((hz - f->hz) / f->rate * f->nfft), w = (int)(5000.0 / f->rate * f->nfft), h = f->nfft / 2, n = 0;
  int hist[400] = { 0 };
  for (int k = c - w; k <= c + w; k += 2) if (k >= -h && k < h) { int b = (int)(100 + 40 * log10f(f->avg[(k + f->nfft) % f->nfft] + 1e-20f) / 4 + 100); hist[b < 0 ? 0 : b > 399 ? 399 : b]++; n++; }
  int acc = 0, b = 0;
  while (b < 399 && (acc += hist[b]) < n / 5) b++;
  return powf(10, (float)(b + 1 - 200) / 10) * 1.15f;
}

static int by_hz(const void *a, const void *b) { double x = ((const fnd_sig *)a)->hz, y = ((const fnd_sig *)b)->hz; return (x > y) - (x < y); }
int fnd_list(finder *f, fnd_sig *o, int max) {
  int n = 0;
  for (int i = 0; i < f->nsig; i++) {
    fnd_sig *s = &f->sig[i];
    /* one that named itself, maybe in a mode nothing here knows: still there while something is, ten minutes at most */
    if (s->said && f->now - s->said < SAID && f->looks > 6 && fabs(s->hz - f->hz) < f->rate * 0.47 && occupied(f, s->lo, s->hi, noise_at(f, s->hz)) > 3) s->seen = f->now;
    if (f->now - s->seen <= LIFE) f->sig[n++] = *s;
  }
  f->nsig = n;
  qsort(f->sig, (size_t)n, sizeof *f->sig, by_hz);
  int m = 0;
  for (int i = 0; i < n && m < max; i++) if (!f->sig[i].once) o[m++] = f->sig[i];
  return m;
}

/* ---- sync tones: FT8, FT4, JS8 ----
 * What counts is how much of each symbol's power is in the tone it should be in, of the tones it could be in: 1 = all, 1/7 (FT4: 1/4) =
 * noise, and at most about 0.45 for another one's pattern, however strong it is. Each symbol counts the same, so voice and
 * lightning don't add up. */
typedef struct { int mode; float sym; int tones, blocks, len, step; float need; uint8_t s[4][13]; } sync_t;   /* sym: seconds; step: symbols from block to block */
static const sync_t SYNC[] = {
  { FND_FT8, 0.160f, 7, 3, 7, 36, 0.52f, { { 3, 1, 4, 0, 6, 5, 2 }, { 3, 1, 4, 0, 6, 5, 2 }, { 3, 1, 4, 0, 6, 5, 2 } } },
  { FND_FT4, 0.048f, 4, 4, 4, 33, 0.72f, { { 0, 1, 3, 2 }, { 1, 0, 2, 3 }, { 2, 3, 1, 0 }, { 3, 2, 0, 1 } } },
  { FND_FT2, 0.024f, 4, 4, 4, 33, 0.72f, { { 0, 1, 3, 2 }, { 1, 0, 2, 3 }, { 2, 3, 1, 0 }, { 3, 2, 0, 1 } } },
  { FND_JS8, 0.160f, 7, 3, 7, 36, 0.52f, { { 4, 2, 5, 6, 1, 3, 0 }, { 4, 2, 5, 6, 1, 3, 0 }, { 4, 2, 5, 6, 1, 3, 0 } } },          /* normal */
  { FND_JS8, 0.100f, 7, 3, 7, 36, 0.52f, { { 0, 6, 2, 3, 5, 4, 1 }, { 1, 5, 0, 2, 3, 6, 4 }, { 2, 5, 0, 6, 4, 1, 3 } } },          /* fast */
  { FND_JS8, 0.050f, 7, 3, 7, 36, 0.57f, { { 0, 6, 2, 3, 5, 4, 1 }, { 1, 5, 0, 2, 3, 6, 4 }, { 2, 5, 0, 6, 4, 1, 3 } } },          /* turbo */
  { FND_JTTY, 0.032f, 4, 2, 13, 59, 0.60f, { { 0, 2, 2, 3, 0, 0, 3, 2, 1, 3, 1, 2, 0 }, { 0, 2, 2, 3, 0, 0, 3, 2, 1, 3, 1, 2, 0 } } },
  /* not JS8's slow one: two of its blocks take 14 s, nearly all that's kept */
};
float fnd_best[12];                            /* the test's: the highest score of each kind, found or not */
typedef struct { int kind; double lo; float v; } hit;

static void sync_look(finder *f, const cpx *y, int n, double hz) {
  enum { HITS = 200 };
  hit h[HITS];
  int nh = 0, half = 0, W = 0, rows = 0, N = 0;
  float *p = NULL, last = 0;
  for (size_t q = 0; q < sizeof SYNC / sizeof *SYNC; q++) {
    static const int ORDER[] = { 0, 3, 1, 2, 4, 5, 6 };           /* those with the same symbols one after the other */
    const sync_t *m = &SYNC[ORDER[q]];
    int T = (int)lround(m->sym * WRATE), hop = T / 4;
    if (m->sym != last) {
      free(p);
      last = m->sym; N = 2 * T; rows = (n - T) / hop + 1;
      half = (int)(1500.0 / WRATE * N); W = 2 * half;          /* the cell and 250 Hz to each side */
      p = rows > 0 ? malloc((size_t)rows * (size_t)W * sizeof(float)) : NULL;
      cpx *in = calloc((size_t)N, sizeof(cpx)), *out = malloc((size_t)N * sizeof(cpx));
      kiss_fft_cfg c = kiss_fft_alloc(N, 0, NULL, NULL);
      if (p && in && out && c) for (int r = 0; r < rows; r++) {
        memcpy(in, y + r * hop, (size_t)T * sizeof(cpx));
        kiss_fft(c, in, out);
        for (int k = 0; k < W; k++) { cpx v = out[(k - half + N) % N]; p[r * W + k] = v.r * v.r + v.i * v.i; }
      } else { free(p); p = NULL; }
      free(in); free(out); free(c);
    }
    int blk = 4 * m->len, stp = 4 * m->step, K = W - 2 * m->tones, want = m->blocks == 4 ? 3 : 2, R = rows - blk + 1;
    if (!p || rows < stp * (want - 1) + blk) continue;
    float *B = calloc((size_t)m->blocks * (size_t)R * (size_t)K, sizeof(float)), *best = calloc((size_t)K, sizeof(float));
    if (B && best) {
      for (int b = 0; b < m->blocks; b++) for (int r = 0; r < R; r++) {
        float *o = B + ((size_t)b * (size_t)R + (size_t)r) * (size_t)K;
        for (int j = 0; j < m->len; j++) {
          const float *z = p + (r + 4 * j) * W, *w = z + 2 * m->s[b][j];
          if (m->tones == 7) for (int k = 0; k < K; k++) o[k] += w[k] / (z[k] + z[k + 2] + z[k + 4] + z[k + 6] + z[k + 8] + z[k + 10] + z[k + 12] + 1e-30f);
          else for (int k = 0; k < K; k++) o[k] += w[k] / (z[k] + z[k + 2] + z[k + 4] + z[k + 6] + 1e-30f);
        }
      }
      float g = 1.0f / (float)(m->len * want), least = 0.7f * m->need * (float)m->len;
      for (int b = 0; b + want <= m->blocks; b++) for (int r = 0; r + stp * (want - 1) < R; r++) {
        const float *x0 = B + ((size_t)b * (size_t)R + (size_t)r) * (size_t)K, *x1 = x0 + ((size_t)R + (size_t)stp) * (size_t)K, *x2 = want == 3 ? x1 + ((size_t)R + (size_t)stp) * (size_t)K : NULL;
        for (int k = 0; k < K; k++) {
          float v = x0[k] + x1[k] + (x2 ? x2[k] : 0);
          if (x0[k] < least || x1[k] < least || (x2 && x2[k] < least)) continue;
          if (v * g > best[k]) best[k] = v * g;
        }
      }
      for (int k = 0; k < K; k++) {
        if (best[k] > fnd_best[ORDER[q]]) fnd_best[ORDER[q]] = best[k];
        if (best[k] < m->need || nh == HITS) continue;
        int top = k;
        for (int j = k + 1; j < K && j <= top + m->tones; j++) if (best[j] > best[top]) top = j;
        h[nh++] = (hit){ ORDER[q], hz + (double)(top - half) * WRATE / N, best[top] / m->need };
        k = top + m->tones;
      }
    }
    free(B); free(best);
  }
  free(p);
  for (int i = 0; i < nh; i++) {               /* of different kinds in one place only the best */
    int beaten = 0;
    double w = (SYNC[h[i].kind].tones == 4 ? 4 : 8) / SYNC[h[i].kind].sym;
    for (int j = 0; j < nh; j++) { double u = (SYNC[h[j].kind].tones == 4 ? 4 : 8) / SYNC[h[j].kind].sym;
      if (h[j].kind != h[i].kind && h[j].v > h[i].v && h[j].lo < h[i].lo + w + 15 && h[j].lo + u + 15 > h[i].lo) beaten = 1; }
    if (!beaten) fnd_found(f, SYNC[h[i].kind].mode, "", h[i].lo - 3, h[i].lo + w, h[i].lo, h[i].v);
  }
}

/* ---- the narrow ones ---- */
static void turned(const cpx *x, int n, double hz, cpx *y) {      /* hz to the middle */
  double w = -2 * M_PI * hz / NRATE, c = 1, s = 0, dc = cos(w), ds = sin(w);
  for (int i = 0; i < n; i++) {
    y[i] = (cpx){ (float)(x[i].r * c - x[i].i * s), (float)(x[i].r * s + x[i].i * c) };
    double t = c * dc - s * ds; s = c * ds + s * dc; c = t;
    if ((i & 1023) == 1023) { double g = 1 / sqrt(c * c + s * s); c *= g; s *= g; }
  }
}
static void smooth(cpx *y, int n, int L) {     /* a running mean over L, twice: the last 2L are lost to it (they become 0) */
  for (int pass = 0; pass < 2; pass++) {
    double r = 0, i = 0;
    for (int k = 0; k < L && k < n; k++) { r += y[k].r; i += y[k].i; }
    for (int k = 0; k < n; k++) {
      cpx o = y[k];
      cpx in = k + L < n ? y[k + L] : (cpx){ 0, 0 };
      y[k] = (cpx){ (float)(r / L), (float)(i / L) };
      r += in.r - o.r; i += in.i - o.i;
    }
  }
}

/* PSK31, 63, 125: squared, the two phases become one line at twice the frequency; the envelope beats at the speed. Returns the score, 0 = no */
#define SN 16000                               /* NSECS * NRATE */
static float psk(const cpx *x, int n, double hz, double baud, kiss_fft_cfg fft, cpx *a, cpx *b, double *mid) {
  if (n < SN * 3 / 4) return 0;
  turned(x, n, hz, a);
  smooth(a, n, (int)(NRATE / baud / 2.2));
  double df = (double)NRATE / SN, all = 0, line = 0;
  /* a line in its middle: a carrier or Morse, not PSK */
  for (int i = 0; i < SN; i++) b[i] = i < n ? a[i] : (cpx){ 0, 0 };
  static const int BACK = SN;
  cpx *q = malloc(sizeof(cpx) * SN);
  if (!q) return 0;
  kiss_fft(fft, b, q);
  int w = (int)(baud / df);
  for (int k = -w; k <= w; k++) { cpx v = q[(k + BACK) % SN]; double p = v.r * v.r + v.i * v.i; all += p; }
  for (int k = -w; k <= w; k++) { double s = 0; for (int j = -4; j <= 4; j++) { cpx v = q[(k + j + 2 * BACK) % SN]; s += v.r * v.r + v.i * v.i; } if (s > line && fabs(k * df) < baud / 4) line = s; }
  if (line > 0.4 * all) { free(q); return 0; }
  for (int i = 0; i < SN; i++) { cpx v = b[i]; b[i] = (cpx){ v.r * v.r - v.i * v.i, 2 * v.r * v.i }; }
  kiss_fft(fft, b, q);
  double sum = 0, top = 0; int at = 0, m = 0;
  for (int k = -w; k <= w; k++) {
    cpx v = q[(k + BACK) % SN]; double p = v.r * v.r + v.i * v.i;
    sum += p; m++;
    if (abs(k) <= (int)(baud * 0.7 / df) && p > top) { top = p; at = k; }
  }
  double sq = top / ((sum - top) / m + 1e-30);
  *mid = hz + at * df / 2;
  double mean = 0;
  for (int i = 0; i < n; i++) mean += a[i].r * a[i].r + a[i].i * a[i].i;
  mean /= n;
  for (int i = 0; i < SN; i++) b[i] = i < n ? (cpx){ (float)(a[i].r * a[i].r + a[i].i * a[i].i - mean), 0 } : (cpx){ 0, 0 };
  kiss_fft(fft, b, q);
  int c = (int)lround(baud / df), wide = (int)(baud * 0.35 / df);
  top = sum = 0; m = 0;
  for (int k = c - wide; k <= c + wide; k++) { cpx v = q[k]; double p = v.r * v.r + v.i * v.i; sum += p; m++; if (abs(k - c) <= 2 && p > top) top = p; }
  double beat = top / ((sum - top) / m + 1e-30);
  free(q);
  float s1 = (float)(sq / 60), s2 = (float)(beat / 25);
  return s1 < s2 ? s1 : s2;
}

/* RTTY: two tones; characters that begin with a space and end with a mark, one after the other. Returns the score */
static float rtty(const cpx *x, int n, double lo, double hi, double baud, int *rev, cpx *a, cpx *b) {
  turned(x, n, lo, a);
  turned(x, n, hi, b);
  int bit = (int)lround(NRATE / baud), L = bit * 2 / 5;
  smooth(a, n, L);
  smooth(b, n, L);
  n -= 2 * L;
  float *d = malloc((size_t)n * sizeof(float));
  if (!d) return 0;
  double pa = 0, pb = 0, both = 0, mean = 0;
  for (int i = 0; i < n; i++) { float u = hypotf(a[i].r, a[i].i), v = hypotf(b[i].r, b[i].i); pa += u; pb += v; both += u < v ? u : v; d[i] = u - v; mean += fabsf(d[i]); }
  mean /= n;
  float best = 0;
  if (both < 0.55 * (pa < pb ? pa : pb) || both < 0.3 * (pa + pb) / 2) {     /* one or the other, not both */
    double step = NRATE / baud;
    for (int r = 0; r < 2; r++) {
      float g = r ? 1.0f : -1.0f;              /* mark is the upper one, as on the air, or the lower */
      int good = 0, bad = 0;
      for (int i = 1; i + (int)(7 * step) < n;) {
        if (!(g * d[i - 1] > 0 && g * d[i] <= 0)) { i++; continue; }
        int st = g * d[i + (int)(0.5 * step)] < 0, en = g * d[i + (int)(6.6 * step)] > 0;
        if (!st) { i++; continue; }
        if (fabsf(d[i + (int)(0.5 * step)]) < 0.35 * mean) { i += (int)step; continue; }        /* a fade */
        if (en) { good++; i += (int)(6.7 * step); } else { bad++; i += (int)step; }
      }
      float s = good >= 8 ? (float)good / 12 * (1 - 4 * (float)bad / (float)good) : 0;
      if (s > best) { best = s; *rev = r; }
    }
  }
  free(d);
  return best;
}

/* Morse: one frequency on and off, long and short as 3 to 1. Returns the score */
static float morse(const cpx *x, int n, double hz, cpx *a) {
  turned(x, n, hz, a);
  smooth(a, n, 24);
  n -= 48;
  int m = n / 4;                               /* 500 a second */
  if (m < 2000) return 0;
  float *e = malloc((size_t)m * 2 * sizeof(float));
  if (!e) return 0;
  float *o = e + m;
  for (int i = 0; i < m; i++) o[i] = e[i] = hypotf(a[4 * i].r, a[4 * i].i);
  /* the levels of on and off */
  float lo = 1e30f, hi = 0;
  for (int i = 0; i < m; i++) { if (o[i] > hi) hi = o[i]; if (o[i] < lo) lo = o[i]; }
  float mid = (lo + hi) / 2;
  for (int t = 0; t < 12; t++) { double s0 = 0, s1 = 0; int n0 = 0, n1 = 0; for (int i = 0; i < m; i++) if (o[i] > mid) { s1 += o[i]; n1++; } else { s0 += o[i]; n0++; }
    if (!n0 || !n1) break; lo = (float)(s0 / n0); hi = (float)(s1 / n1); mid = (lo + hi) / 2; }
  float score = 0;
  if (hi > 2.7f * lo) {
    for (int i = 0; i < m; i++) {              /* o: the highest within half a second to each side */
      if (i % 25) { o[i] = o[i - i % 25]; continue; }
      float h = 0;
      for (int j = i - 250; j <= i + 275; j += 5) if (j >= 0 && j < m && e[j] > h) h = e[j];
      o[i] = h > 2.7f * lo ? lo + (h - lo) * 0.42f : 1e30f;
    }
    int run[400], up[400], k = 0, st = e[0] > o[0], r0 = 0;
    double coh = 0, amp = 0;
    for (int i = 1; i <= m && k < 400; i++) {
      int s = i < m ? e[i] > (st ? o[i] * 0.8f : o[i] * 1.2f) : !st;
      if (s == st) continue;
      if (r0 > 0 && i < m) {
        run[k] = i - r0; up[k++] = st;
        if (st) { double r = 0, q = 0, w = 0; for (int j = r0; j < i; j++) { r += a[4 * j].r; q += a[4 * j].i; w += e[j]; } coh += hypot(r, q); amp += w; }
      }
      st = s; r0 = i;
    }
    int marks = 0;
    for (int i = 0; i < k; i++) marks += up[i];
    /* another tone whenever this one is off: that's a tone of something else */
    double beside[2] = { 0, 0 }, own = 0; int nb[2] = { 0, 0 };
    for (int i = 0; i < m; i++) {
      double t = 0; for (int j = 0; j < 4; j++) { const cpx *z = &x[4 * i + 24 + j]; t += z->r * z->r + z->i * z->i; }
      int s = e[i] > o[i]; t = t / 4 - e[i] * e[i]; beside[s] += t; nb[s]++; if (s) own += e[i] * e[i];
    }
    int alone = nb[0] && nb[1] && beside[0] / nb[0] - beside[1] / nb[1] < 0.3 * own / nb[1];
    if (marks >= 10 && alone && coh > 0.8 * amp) {
      /* the dot: what the most marks fit, as one or three of it, and the gaps as one, three or more */
      for (float dot = 10; dot <= 120; dot *= 1.04f) {
        int fit = 0, dots = 0, dahs = 0, gaps = 0, of = 0;
        for (int i = 0; i < k; i++) {
          float u = (float)run[i] / dot;
          if (up[i]) { if (u > 0.65f && u < 1.4f) { fit++; dots++; } else if (u > 2.4f && u < 3.7f) { fit++; dahs++; } }
          else { of++; if ((u > 0.6f && u < 1.5f) || (u > 2.2f && u < 4)) gaps++; else if (u >= 4) of--; }
        }
        if (dots < 3 || dahs < 3 || of < 6) continue;
        float s = (float)fit / (float)marks, g = (float)gaps / (float)of;
        float v = s >= 0.85f && g >= 0.8f ? (s * g - 0.6f) * 4 * (marks > 20 ? 1.5f : 1) : 0;
        if (v > score) score = v;
      }
    }
  }
  free(e);
  return score;
}

/* Hellschreiber: 17.5 columns a second, each blank above and below, so the level beats at 17.5 Hz and its multiples */
static float hell(const cpx *x, int n, double hz, kiss_fft_cfg fft, cpx *a, cpx *b) {
  turned(x, n, hz, a);
  smooth(a, n, 7);
  double mean = 0;
  for (int i = 0; i < n; i++) mean += a[i].r = hypotf(a[i].r, a[i].i);
  mean /= n;
  for (int i = 0; i < SN; i++) a[i] = i < n ? (cpx){ (float)(a[i].r - mean), 0 } : (cpx){ 0, 0 };
  kiss_fft(fft, a, b);
  double df = (double)NRATE / SN;
  float least = 1e9f;
  for (int h = 1; h <= 2; h++) {
    int c = (int)lround(17.5 * h / df), m = 0;
    double top = 0, sum = 0;
    for (int k = c - 60; k <= c + 60; k++) {
      double p = b[k].r * b[k].r + b[k].i * b[k].i;
      if (abs((k - c) % 20) <= 3 && abs(k - c) > 3) continue;          /* the characters' own 2.5 Hz */
      if (abs(k - c) <= 2) { if (p > top) top = p; } else { sum += p; m++; }
    }
    float v = (float)(top / (sum / m + 1e-30) / 30);
    if (v < least) least = v;
  }
  return least;
}

/* One tone at a time, each as long as 1/R seconds and R Hz from the next: the MFSK family. A window on just one symbol has all its power in
 * one line; between two it hasn't. Returns the score; the tones' lowest, how many there's room for, and whether the same or the next one
 * never follows (DominoEX, THOR: they send the steps). */
static float grid(const cpx *x, int n, int rate, double R, double *low, int *tones, int *steps) {
  double T = rate / R;
  int L = (int)floor(T), N = 32, syms = (int)((n - L) / T) - 1;
  while (N < 4 * L) N *= 2;
  if (syms > 200) syms = 200;
  if (syms < 16) return 0;
  kiss_fft_cfg c = kiss_fft_alloc(N, 0, NULL, NULL);
  cpx *in = calloc((size_t)N, sizeof(cpx)), *out = malloc((size_t)N * sizeof(cpx));
  float con[8], hz[8][200], pw[8][200], score = 0;
  if (c && in && out) {
    for (int ph = 0; ph < 8; ph++) {
      double sum = 0, all = 1e-30;
      for (int i = 0; i < syms; i++) {
        const cpx *z = x + (long)((i + ph / 8.0) * T);
        double e = 0;
        for (int k = 0; k < L; k++) { in[k] = z[k]; e += z[k].r * z[k].r + z[k].i * z[k].i; }
        kiss_fft(c, in, out);
        float top = 0; int at = 0;
        for (int k = 0; k < N; k++) { float p = out[k].r * out[k].r + out[k].i * out[k].i; if (p > top) { top = p; at = k; } }
        sum += top / L; all += e;               /* the strong ones count more: fading */
        pw[ph][i] = top;
        hz[ph][i] = (float)((at >= N / 2 ? at - N : at) * (double)rate / N);
      }
      con[ph] = (float)(sum / all);
    }
    int b = 0; float worst = 1;
    for (int ph = 0; ph < 8; ph++) { if (con[ph] > con[b]) b = ph; if (con[ph] < worst) worst = con[ph]; }
    double re = 0, im = 0, al = 1e-30;
    for (int i = 0; i < syms; i++) { double p = 2 * M_PI * hz[b][i] / R; re += pw[b][i] * cos(p); im += pw[b][i] * sin(p); al += pw[b][i]; }
    float on = (float)(hypot(re, im) / al), lock = (con[b] - worst) / con[b];
    double off = atan2(im, re) / (2 * M_PI) * R;
    int count[256] = { 0 }, same = 0, used = 0, lo = 255, hi = 0, prev = -999;
    int heard = 0;
    for (int i = 0; i < syms; i++) { int t = (int)lround((hz[b][i] - off) / R) + 128; if (t < 0 || t > 255 || pw[b][i] < 0.15 * al / syms) { prev = -999; continue; } heard++; count[t]++; if (abs(t - prev) <= 1) same++; prev = t; }
    for (int t = 0; t < 256; t++) if (count[t] * 100 >= heard) { used++; if (t < lo) lo = t; if (t > hi) hi = t; }
    if (used >= 3 && hi - lo < 70) {
      score = on / 0.80f;
      if (lock / 0.22f < score) score = lock / 0.22f;
      if (con[b] / 0.5f < score) score = con[b] / 0.5f;
      *low = off + (lo - 128) * R;
      *tones = hi - lo + 1;
      *steps = same * 18 < heard;
    }
  }
  free(c); free(in); free(out);
  return score;
}
/* which of them it is; mid, wide: where the signal is in x */
static float family(const cpx *x, int n, int rate, double mid, double wide, int *mode, char kind[12], double *lo, double *hi, cpx *a) {
  static const double SPEED[] = { 7.8125, 10.766, 15.625, 21.533, 31.25, 62.5 };
  float best = 0;
  double w = -2 * M_PI * mid / rate;
  /* only it: a low pass as wide as it is */
  int L = (int)(rate / (wide + 60) * 0.6);
  for (int i = 0; i < n; i++) { float c = (float)cos(w * i), s = (float)sin(w * i); a[i] = (cpx){ x[i].r * c - x[i].i * s, x[i].r * s + x[i].i * c }; }
  if (L > 1) smooth(a, n, L); else L = 0;
  n -= 2 * L;
  for (int q = 0; q < 6; q++) {
    double low = 0; int t = 0, st = 0;
    if (wide > SPEED[q] * 75 || wide < SPEED[q] * 2) continue;
    float v = grid(a, n, rate, SPEED[q], &low, &t, &st);
    if (v < 1 || v <= best) continue;
    int m = FND_OLIVIA; char k[24] = "";
    if (st && t >= 8 && t <= 20 && SPEED[q] < 30) { m = FND_DOMINO; snprintf(k, 12, "%d", (int)SPEED[q]); }
    else if (q == 0) { if (t < 20) continue; m = FND_MFSK; snprintf(k, 12, "8"); }
    else if (q == 2) { if (t < 9 || t > 17) continue; m = FND_MFSK; snprintf(k, 12, "16"); }
    else if (q >= 4) {
      int of = t <= 4 ? 4 : t <= 8 ? 8 : t <= 16 ? 16 : t <= 32 ? 32 : 64;
      if (of > 4 && t <= 0.75 * of && wide < 0.8 * of * SPEED[q]) of /= 2;        /* a tone beside it was counted */
      while (of < 64 && wide > 1.5 * of * SPEED[q]) of *= 2;                /* the outer ones weren't heard */
      snprintf(k, sizeof k, "%d/%d", of, (int)(of * SPEED[q]));
    }
    else continue;
    best = v; *mode = m; memcpy(kind, k, 12);
    *lo = mid + low - SPEED[q] / 2; *hi = mid + low + (t - 0.5) * SPEED[q];
  }
  return best;
}

/* hz: the cell's middle */
static void narrow_look(finder *f, const cpx *x, int n, double hz) {
  enum { N = 1000 };                           /* 2 Hz */
  static const double PSK[3] = { 31.25, 62.5, 125 };
  float s[N] = { 0 }, sm[N];
  cpx in[N], out[N];
  kiss_fft_cfg c = kiss_fft_alloc(N, 0, NULL, NULL), big = kiss_fft_alloc(SN, 0, NULL, NULL);
  cpx *a = malloc(sizeof(cpx) * SN), *b = malloc(sizeof(cpx) * SN);
  if (!c || !big || !a || !b || n < SN / 2) goto out;
  for (int r = 0; r + N <= n; r += N / 2) {
    for (int i = 0; i < N; i++) { float w = (float)(0.5 - 0.5 * cos(2 * M_PI * (i + 0.5) / N)); in[i] = (cpx){ x[r + i].r * w, x[r + i].i * w }; }
    kiss_fft(c, in, out);
    for (int i = 0; i < N; i++) { cpx v = out[(i + N / 2) % N]; s[i] += v.r * v.r + v.i * v.i; }
  }
  /* only what's clean: 540 Hz to each side is 230..770 */
  enum { A = 232, B = 768 };
  float sorted[B - A];
  memcpy(sorted, s + A, sizeof sorted);
  for (int i = 1; i < B - A; i++) { float v = sorted[i]; int j = i; for (; j > 0 && sorted[j - 1] > v; j--) sorted[j] = sorted[j - 1]; sorted[j] = v; }
  float floor_ = sorted[(B - A) / 5] * 1.2f;
  #define HZ(i) (((i) - N / 2) * 2.0)
  double taken[24][2]; int nt = 0;
  /* RTTY first: its tones aren't Morse */
  static const int SHIFT[] = { 170, 85, 200, 450 };
  static const double BAUD[] = { 45.45, 50, 75 };
  for (int i = A; i < B; i++) { float v = 0; for (int j = -10; j <= 10; j++) v += s[i + j]; sm[i] = v / 21; }
  for (int q = 0; q < 4; q++) {
    int d = SHIFT[q] / 2;
    for (int tries = 0; tries < 3; tries++) {
      int at = -1; float top = 3 * floor_;
      for (int i = A; i + d < B; i++) {
        double mid = HZ(i) + SHIFT[q] / 2.0;
        if (mid < -NCELL / 2 || mid >= NCELL / 2) continue;
        float v = sm[i] < sm[i + d] ? sm[i] : sm[i + d], g = sm[i + d / 2];
        int used = 0;
        for (int t = 0; t < nt; t++) if (HZ(i) < taken[t][1] && HZ(i + d) > taken[t][0]) used = 1;
        if (!used && v > top && g < 0.5f * v) { top = v; at = i; }
      }
      if (at < 0) break;
      /* the tones themselves, not the hump */
      double w = 0, u = 0; for (int j = -10; j <= 10; j++) { w += s[at + j] + s[at + d + j]; u += (s[at + j] + s[at + d + j]) * j; }
      double lo = HZ(at) + 2 * u / w, hi = lo + SHIFT[q];
      taken[nt][0] = lo - 5; taken[nt][1] = hi + 5;
      float best = 0; int rev = 0, of = 0;
      for (int k = 0; k < 3; k++) { int r = 0; float v = rtty(x, n, lo, hi, BAUD[k], &r, a, b); if (v > best) { best = v; rev = r; of = k; } }
      char kind[12]; snprintf(kind, sizeof kind, "%d/%d%s", (int)BAUD[of], SHIFT[q], rev ? "r" : "");   /* the mark is the upper tone on the air */
      if (best > fnd_best[7]) fnd_best[7] = best;
      if (best >= 1) {
        fnd_found(f, FND_RTTY, kind, hz + lo - 25, hz + hi + 25, hz + (lo + hi) / 2, best);
        taken[nt][0] = lo - 60; taken[nt][1] = hi + 60;
        if (nt < 23) nt++;
      } else { for (int j = -6; j <= 6; j++) sm[at + j] = 0; }
    }
  }
  /* one signal after the other, the strongest first */
  for (int tries = 0; tries < 12; tries++) {
    int at = -1; float top = 4 * floor_;
    for (int i = A; i < B; i++) if (s[i] > top) {
      int used = 0;
      for (int t = 0; t < nt; t++) if (HZ(i) > taken[t][0] && HZ(i) < taken[t][1]) used = 1;
      if (!used) { top = s[i]; at = i; }
    }
    if (at < 0) break;
    float edge = top * 0.01f > 2.5f * floor_ ? top * 0.01f : 2.5f * floor_;
    int l = at, r = at;
    for (int i = at - 1, g = 0; i >= A && g < 6; i--) if (s[i] > edge) { l = i; g = 0; } else g++;
    for (int i = at + 1, g = 0; i < B && g < 6; i++) if (s[i] > edge) { r = i; g = 0; } else g++;
    double w = 0, u = 0; for (int i = l; i <= r; i++) { w += s[i]; u += s[i] * HZ(i); }
    double mid = u / w, wide = HZ(r) - HZ(l) + 2;
    int here = mid >= -NCELL / 2 && mid < NCELL / 2 && !fnd_inside(f, hz + mid);
    if (here && wide > 20 && wide < 330) {
      float best = 0; double where = mid; int which = 0;
      for (int q = 0; q < 3; q++) { double m = mid; float v = psk(x, n, mid, PSK[q], big, a, b, &m); if (v > best) { best = v; where = m; which = q; } }
      if (best > fnd_best[8]) fnd_best[8] = best;
      if (best >= 1) { double h = PSK[which] * 0.8; fnd_found(f, FND_PSK31 + which, "", hz + where - h, hz + where + h, hz + where, best); here = 0; }
    }
    if (here && wide > 100) {
      float v = hell(x, n, mid, big, a, b);
      if (v > fnd_best[9]) fnd_best[9] = v;
      if (v >= 1) { fnd_found(f, FND_HELL, "", hz + mid - 125, hz + mid + 125, hz + mid, v); here = 0; }
    }
    if (here && wide > 80 && wide < 560) {
      int m = 0; char k[12]; double lo = 0, hi = 0;
      float v = family(x, n, NRATE, (HZ(l) + HZ(r)) / 2, wide, &m, k, &lo, &hi, a);
      if (v > fnd_best[10]) fnd_best[10] = v;
      if (v >= 1) { fnd_found(f, m, k, hz + lo, hz + hi, hz + (lo + hi) / 2, v); here = 0; }
    }
    if (here) { float v = morse(x, n, HZ(at), a); if (v >= 1) fnd_found(f, FND_CW, "", hz + HZ(at) - 30, hz + HZ(at) + 30, hz + HZ(at), v); }
    if (nt == 24) break;
    taken[nt][0] = HZ(l) - 3; taken[nt++][1] = HZ(r) + 3;
  }
out:
  free(c); free(big); free(a); free(b);
}

/* Olivia as wide as a voice doesn't fit into a narrow cell; b: only it, its middle in the middle */
void fnd_olivia(finder *f, const cpx *b, int n, double hz, double wide) {
  if (n > 10 * WRATE) { b += n - 10 * WRATE; n = 10 * WRATE; }
  cpx *a = malloc((size_t)n * sizeof(cpx));
  int m = 0; char k[12]; double lo = 0, hi = 0;
  float v = a ? family(b, n, WRATE, 0, wide, &m, k, &lo, &hi, a) : 0;
  if (v >= 1 && m == FND_OLIVIA) fnd_found(f, m, k, hz + lo, hz + hi, hz + (lo + hi) / 2, v);
  free(a);
}

/* ---- which cell next ---- */
int fnd_work(finder *f) {
  if (!f->rate || f->looks < 6) return 0;
  double low = f->hz - f->rate * 0.47, high = f->hz + f->rate * 0.47, have = (double)f->fresh / f->rate;
  /* the cell that has waited longest; the narrow ones and the wide ones take turns */
  for (int t = 0; t < 2; t++) {
    int wide = (f->turn++ & 1), cell = wide ? WCELL : NCELL, size = wide ? 256 : 2048;
    double *seen = wide ? f->wseen : f->nseen, need = wide ? 9 : 6.5;
    uint8_t *times = wide ? f->wtimes : f->ntimes;
    if (have < need) continue;
    double best = 0; long which = 0;
    for (long c = (long)ceil(low / cell); (double)(c + 1) * cell <= high; c++) {
      double last = seen[c & (size - 1)], wait = last == 0 ? 1e6 : f->now - last;
      if (wait < (times[c & (size - 1)] < 2 ? 5 : 12) || wait <= best) continue;
      double lo = (double)c * cell;
      float noise = noise_at(f, lo + cell / 2.0);
      if (occupied(f, lo, lo + cell, noise) < (wide ? 2.6f : 3.2f) && !(wide && burst(f, lo, lo + cell, noise) > 8)) continue;
      best = wait; which = c;
    }
    if (best <= 0) continue;
    seen[which & (size - 1)] = f->now;
    if (times[which & (size - 1)] < 9) times[which & (size - 1)]++;
    double mid = ((double)which + 0.5) * cell;
    int rate = wide ? WRATE : NRATE, secs = wide ? WSECS : NSECS;
    cpx *y = malloc((size_t)rate * (size_t)secs * sizeof(cpx));
    if (!y) return 0;
    int n = piece(f, mid, rate, secs, y);
    if (!wide) narrow_look(f, y, n, mid);
    else {
      sync_look(f, y, n, mid);
      if (f->utc > 0) fnd_wspr(f, y, n, mid, f->utc + f->now);
      f->said = 1; fnd_rsid(f, y, n, mid); f->said = 0;
      cpx *x = malloc((size_t)XRATE * WSECS * sizeof(cpx));
      int m = 0;
      if (x) m = piece(f, mid, XRATE, WSECS, x);
      if (m) fnd_voicewide(f, x, m, mid, WCELL);
      free(x);
      fnd_hopping(f, y, n, mid, WCELL);          /* after that: weaker ones, but without telling one from another as well */
    }
    free(y);
    return 1;
  }
  return 0;
}
