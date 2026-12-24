/*
 * cw_read.c — see cw_read.h.
 *
 * The narrow network (DeepCW) sees pieces of about 7 s, a new one every second, which are blended as its author does it; the modern
 * one runs along. What both read alike and at the same time are fixed points; between two of them each makes its best guesses, and
 * the guess that suits both best is taken. Three fixed points within 12 s open the text: until then, and wherever only one of them
 * hears something, the letters are guesses ("sure" 0). GPL v3 or later.
 */
#include "cw_read.h"

#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "cw_code.h"
#include "cw_net.h"
#include "fft/kiss_fft.h"

#define BLOCK 1200              /* 0.1 s */
#define PAST 512
#define NT 121                  /* the narrow one's low-pass, to 800 a second */
#define MT 385                  /* the modern one's, to 500 a second: as its authors', at our rate */
#define TT 241                  /* the tone follower's, to 400 a second */
#define TN 800
#define TF 2048
#define NS 47                   /* blank and the signs both know */
static const char SIGN[NS + 1] = "_ ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/?.,=+kna";
#define N_ROWS 1600             /* 48 s */
#define M_ROWS 3000
#define MAGS 2048
#define MAX_IT 1200
#define HL 56                   /* letters in one guess */

typedef struct { float re, im; } cpx;
typedef struct { int a, z; uint8_t s; } spike;
typedef struct { int n, lo0, lo1; double t, kept, op, near1, near2; int kind; } mark;    /* kind: 1 a fixed point that counts, 2 the end of the 3 s after one, 0 else */

struct cw_reader {
  const cw_ear *e;
  const cw_net *net;
  cwm_state *ms;
  kiss_fft_cfg fft;
  long t0, pos;                 /* samples: where it began, how far it is */
  float hz, off, was, good;     /* good: where it was at the last letter */
  double heard;                 /* ...when that was */
  double ph0, ph;
  cpx z0[PAST + BLOCK], z[PAST + BLOCK];       /* mixed with hz; with the followed tone */
  float nw[NT], mw[MT], tw[TT];
  cpx tr[TN]; int tr_at; float th[TN];
  /* narrow: 800 a second, 3 bins every 15 ms, pieces blended into rows of 30 ms */
  long nm;
  cpx n8[64]; long n8n;
  float mag[MAGS][3]; long mag0, magn;
  long piece_end;               /* in 1/3200 s, as the author counts */
  float sum[N_ROWS][CWN_CLASSES], wgt[N_ROWS], pn[N_ROWS][NS]; long n0, nn, frozen;
  /* modern: 500 a second, 23 numbers every 4 ms, rows of 16 ms */
  long mm;
  cpx m5[64]; long m5n, mf;
  float low[1000], high[1000], mid[1000], ref;
  float pm[M_ROWS][NS]; long m0, mn;
  /* the text */
  long lo[2];
  double t_lo, kept, op, near1, near2;
  double last, guess, wrote;    /* ...the last sure letter that only one of them had, a <KN> */
  cw_letter it[MAX_IT], out[MAX_IT];
  int nit, nout;
  char ended;                   /* the last sign settled */
  int slow;
  double sp_t[12], sp_u[12]; int nsp;
};

#define NROW 0.030
#define MROW 0.016
#define MOFF 0.216

static uint8_t from_n[CWN_CLASSES], from_m[CWM_TOKENS], pro[NS][2];
static float hann16[16], hann32[32], hann64[64];
static cpx tw16[7][16], tw32[7][32], tw64[13][64];
static int units[NS];
static int sign_of(char c) { return (int)(strchr(SIGN, c) - SIGN); }
static void tables(void) {
  static int done;
  if (done) return;
  static const char NC[] = ",./0123456789?ABCDEFGHIJKLMNOPQRSTUVWXYZ _", MC[] = "_ ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/?.,=+-kna!";
  for (int i = 0; i < CWN_CLASSES; i++) from_n[i] = (uint8_t)sign_of(NC[i]);
  for (int i = 0; i < CWM_TOKENS; i++) from_m[i] = MC[i] == '-' || MC[i] == '!' ? 255 : (uint8_t)sign_of(MC[i]);
  static const char *P[] = {"=BT", "+AR", "kSK", "nKN", "aAS"};
  for (int i = 0; i < 5; i++) { int s = sign_of(P[i][0]); pro[s][0] = (uint8_t)sign_of(P[i][1]); pro[s][1] = (uint8_t)sign_of(P[i][2]); }
  float *h[] = {hann16, hann32, hann64};
  cpx *t[] = {tw16[0], tw32[0], tw64[0]};
  for (int r = 0, N = 16; r < 3; r++, N *= 2) {
    int K = r == 2 ? 6 : 3;
    double sq = 0;
    for (int i = 0; i < N; i++) { h[r][i] = (float)(0.5 - 0.5 * cos(2 * M_PI * (i + 0.5) / N)); sq += h[r][i] * h[r][i]; }
    for (int k = -K; k <= K; k++) for (int i = 0; i < N; i++) {
      double a = -2 * M_PI * k * (i - N / 2) / N, w = h[r][i] / sqrt(sq);
      t[r][(k + K) * N + i] = (cpx){(float)(w * cos(a)), (float)(w * sin(a))};
    }
  }
  for (int i = 2; i < NS; i++) {
    const char *c = cwc_code(cwr_text(SIGN[i]));
    for (; c && *c; c++) units[i] += (*c == '-' ? 3 : 1) + (c[1] ? 1 : 0);
  }
  done = 1;
}
const char *cwr_text(char s) {
  static const char ONE[] = " \0A\0B\0C\0D\0E\0F\0G\0H\0I\0J\0K\0L\0M\0N\0O\0P\0Q\0R\0S\0T\0U\0V\0W\0X\0Y\0Z\0" "0\0" "1\0" "2\0" "3\0" "4\0" "5\0" "6\0" "7\0" "8\0" "9\0/\0?\0.\0,\0=\0+";
  switch (s) { case 'k': return "<SK>"; case 'n': return "<KN>"; case 'a': return "<AS>"; case 0: return ""; }
  const char *p = strchr(SIGN + 1, s);
  return p ? ONE + 2 * (p - SIGN - 1) : "";
}

static void lowpass(float *w, int n, double hz, int blackman) {
  double s = 0;
  for (int i = 0; i < n; i++) {
    double m = i - (n - 1) / 2.0, a = 2 * M_PI * i / (n - 1), x = 2 * M_PI * hz * m / CWE_RATE;
    double v = (m == 0 ? 1 : sin(x) / x) * (blackman ? 0.42 - 0.5 * cos(a) + 0.08 * cos(2 * a) : 0.54 - 0.46 * cos(a));
    w[i] = (float)v;
    s += v;
  }
  for (int i = 0; i < n; i++) w[i] /= (float)s;
}

cw_reader *cwr_new(const cw_ear *e, float hz, long from) {
  tables();
  const cw_net *net = cw_net_get();
  cw_reader *r = net ? calloc(1, sizeof *r) : NULL;
  if (!r) return NULL;
  r->e = e;
  r->net = net;
  r->ms = cwm_new(net);
  r->fft = kiss_fft_alloc(TF, 0, NULL, NULL);
  if (!r->ms || !r->fft) { cwr_free(r); return NULL; }
  if (from < e->n - CWE_KEEP + 2 * CWE_RATE) from = e->n - CWE_KEEP + 2 * CWE_RATE;
  if (from < 0) from = 0;
  r->t0 = r->pos = from;
  r->hz = hz;
  lowpass(r->nw, NT, 300, 1);
  lowpass(r->mw, MT, 150, 0);
  lowpass(r->tw, TT, 130, 1);
  for (int i = 0; i < TN; i++) r->th[i] = (float)(0.5 - 0.5 * cos(2 * M_PI * i / (TN - 1)));
  r->piece_end = 6400;
  r->ended = ' ';
  r->kept = r->op = r->near1 = r->near2 = r->last = r->guess = r->wrote = r->heard = -1e9;
  return r;
}
void cwr_free(cw_reader *r) { if (r) { free(r->ms); kiss_fft_free(r->fft); free(r); } }

static cpx fir(const cpx *z, const float *w, int n) {
  float re = 0, im = 0;
  /* four sums side by side, for the compiler's vectors */
  float a[8] = {0};
  int i = 0;
  for (; i + 4 <= n; i += 4) for (int k = 0; k < 4; k++) { a[2 * k] += z[i + k].re * w[i + k]; a[2 * k + 1] += z[i + k].im * w[i + k]; }
  for (; i < n; i++) { re += z[i].re * w[i]; im += z[i].im * w[i]; }
  for (int k = 0; k < 4; k++) { re += a[2 * k]; im += a[2 * k + 1]; }
  return (cpx){re, im};
}

/* the peak of the last 2 s within 15 Hz of where it was, if it stands out; a third of the way there */
static void follow(cw_reader *r) {
  double heard = r->last > r->guess ? r->last : r->guess;
  if (heard > r->heard) { r->heard = heard; r->good = r->hz + r->off; }
  if (heard > 0 && (r->pos - r->t0) / (double)CWE_RATE - heard > 6) {          /* silent: it would walk off into the noise. Back to where the last letter was */
    if (r->good > 0 && fabsf(r->good - r->hz) < 60) r->off = r->good - r->hz;
    r->good = 0;
    return;
  }
  kiss_fft_cpx in[TF], o[TF];
  memset(in, 0, sizeof in);
  for (int i = 0; i < TN; i++) { cpx v = r->tr[(r->tr_at + i) % TN]; in[i].r = v.re * r->th[i]; in[i].i = v.im * r->th[i]; }
  kiss_fft(r->fft, in, o);
  float far[1300], best = -1, at = 0;
  int n = 0;
  const float step = 400.0f / TF;
  for (int i = -500; i <= 500; i++) {
    float f = i * step, d = fabsf(f - r->off);
    if (d > 80) continue;
    kiss_fft_cpx v = o[(i + TF) % TF];
    float p = v.r * v.r + v.i * v.i;
    if (d <= 15) { if (p > best) { best = p; at = f; } } else if (d > 20 && n < 1300) far[n++] = p;
  }
  if (n && best > 12 * cwe_nth(far, n, n / 2) && fabsf(at - r->off) < 14.5f) r->off += 0.35f * (at - r->off);
}

/* far from where it was found: that's its new place, and what's kept is turned to it */
static void move(cw_reader *r) {
  double d = 2 * M_PI * r->off;
  for (int i = 0; i < TN; i++) {                               /* the oldest first; the next one is at this block's end */
    cpx *v = &r->tr[(r->tr_at + i) % TN], x = *v;
    double a = d * (TN - i) / 400;
    float c = (float)cos(a), s = (float)sin(a);
    *v = (cpx){x.re * c - x.im * s, x.re * s + x.im * c};
  }
  for (int i = 0; i < PAST + BLOCK; i++) {
    cpx *v = &r->z0[i], x = *v;
    double a = d * (PAST + BLOCK - i) / CWE_RATE;
    float c = (float)cos(a), s = (float)sin(a);
    *v = (cpx){x.re * c - x.im * s, x.re * s + x.im * c};
  }
  r->hz += r->off;
  r->was -= r->off;
  r->off = 0;
}

static void norm_probs(float *p) {
  float s = 0;
  for (int i = 0; i < NS; i++) s += p[i] = p[i] > 1e-13f ? p[i] : 1e-13f;
  for (int i = 0; i < NS; i++) p[i] /= s;
}
static float smooth(float x) { x = x < 0 ? 0 : x > 1 ? 1 : x; return x * x * (3 - 2 * x); }

/* one piece through the narrow network, blended into the rows; end: in 1/3200 s */
static void piece(cw_reader *r, long start, long end, int last) {
  static _Thread_local float in[CWN_FRAMES][3], lp[(CWN_FRAMES + 1) / 2][CWN_CLASSES], di[(CWN_FRAMES + 1) / 2][CWN_CLASSES], v[CWN_FRAMES * 3];
  int F = (int)((end - start * 96) / 48) + 1;
  if (F > CWN_FRAMES) F = CWN_FRAMES;
  if (start * 2 + F > r->magn) F = (int)(r->magn - start * 2);
  if (F < 6) { if (last) r->frozen = r->nn; return; }
  memcpy(in, r->mag[start * 2 - r->mag0], sizeof(float) * 3 * (size_t)F);
  memcpy(v, in, sizeof(float) * 3 * (size_t)F);
  float top = 0;
  for (int i = 0; i < 3 * F; i++) top = v[i] > top ? v[i] : top;
  float noise = cwe_nth(v, 3 * F, (int)(0.9 * (3 * F - 1))) / 2.14596603f;      /* where 90 % of noise stays under: sqrt(-2 ln 0.1) */
  noise = fmaxf(fmaxf(noise, top * 1e-3f), 1e-5f);
  for (int i = 0; i < F; i++) for (int k = 0; k < 3; k++) in[i][k] = log1pf(in[i][k] / noise);
  int R = cwn_run(r->net, (const float (*)[3])in, F, lp);
  /* a letter may come a row earlier or later in the next piece */
  for (int t = 0; t < R; t++) {
    float m = -1e9f, s = 0;
    for (int c = 0; c < CWN_CLASSES; c++) {
      float a = lp[t][c];
      if (c != CWN_CLASSES - 1) { if (t && lp[t - 1][c] > a) a = lp[t - 1][c]; if (t < R - 1 && lp[t + 1][c] > a) a = lp[t + 1][c]; }
      di[t][c] = a;
      m = a > m ? a : m;
    }
    for (int c = 0; c < CWN_CLASSES; c++) s += expf(di[t][c] - m);
    s = m + logf(s);
    for (int c = 0; c < CWN_CLASSES; c++) di[t][c] -= s;
  }
  if (start + R - r->n0 > N_ROWS) return;                     /* can't be: settle() keeps it short */
  for (; r->nn < start + R; r->nn++) { memset(r->sum[r->nn - r->n0], 0, sizeof r->sum[0]); r->wgt[r->nn - r->n0] = 0; }
  int from = (int)(r->frozen > start ? r->frozen - start : 0);
  if (from < r->n0 - start) from = (int)(r->n0 - start);
  for (int t = from; t < R; t++) {
    float a = start == 0 ? 1 : smooth(t * 0.03f / 2), b = last ? 1 : smooth((R - 1 - t) * 0.03f), w = fmaxf(a * b, 1e-3f);
    long i = start + t - r->n0;
    r->wgt[i] += w;
    for (int c = 0; c < CWN_CLASSES; c++) r->sum[i][c] += w * di[t][c];
    float *p = r->pn[i];
    memset(p, 0, sizeof r->pn[0]);
    for (int c = 0; c < CWN_CLASSES; c++) p[from_n[c]] = expf(r->sum[i][c] / r->wgt[i]);
    norm_probs(p);
  }
  long f = last ? r->nn : start + R - 67;
  if (f > r->frozen) r->frozen = f;
}
static long piece_from(const cw_reader *r, long end) {
  long a = r->frozen - 133, b = (end - 38400 + 95) / 96;
  if (a < 0) a = 0;
  return a > b ? a : b;
}

static void narrow_frames(cw_reader *r) {                      /* 64 of 800 a second: a Hann window's 3 middle bins */
  static cpx tw[3][64];
  static int done;
  if (!done) { for (int k = 0; k < 3; k++) for (int i = 0; i < 64; i++) { double w = 4 * (0.5 - 0.5 * cos(2 * M_PI * i / 64)), a = -2 * M_PI * (k - 1) * i / 64; tw[k][i] = (cpx){(float)(w * cos(a)), (float)(w * sin(a))}; } done = 1; }
  while (r->magn * 12 + 31 < r->n8n) {
    if (r->magn - r->mag0 == MAGS) { memmove(r->mag, r->mag[MAGS / 2], sizeof r->mag / 2); r->mag0 += MAGS / 2; }
    long a = r->magn * 12 - 32;
    for (int k = 0; k < 3; k++) {
      float re = 0, im = 0;
      for (int i = 0; i < 64; i++) {
        if (a + i < 0) continue;
        cpx v = r->n8[(a + i) & 63], w = tw[k][i];
        re += v.re * w.re - v.im * w.im;
        im += v.re * w.im + v.im * w.re;
      }
      r->mag[r->magn - r->mag0][k] = sqrtf(re * re + im * im);
    }
    r->magn++;
    while (r->magn * 48 > r->piece_end) { piece(r, piece_from(r, r->piece_end), r->piece_end, 0); r->piece_end += r->slow ? 6400 : 3200; }
  }
}

static float power(const cpx *v, const cpx *w, int n) {
  float re = 0, im = 0;
  for (int i = 0; i < n; i++) { re += v[i].re * w[i].re - v[i].im * w[i].im; im += v[i].re * w[i].im + v[i].im * w[i].re; }
  return re * re + im * im;
}
static void modern_frame(cw_reader *r) {                       /* the 23 numbers of frame mf */
  cpx v[64];
  long a = r->mf * 2 - 32;
  for (int i = 0; i < 64; i++) v[i] = a + i < 0 ? (cpx){0, 0} : r->m5[(a + i) & 63];
  float p[CWM_FEATS], s[7];
  int n = 0;
  for (int k = 0; k < 7; k++) s[k] = power(v + 24, tw16[k], 16);
  for (int k = 2; k < 5; k++) p[n++] = s[k];
  for (int k = 0; k < 7; k++) p[n++] = power(v + 16, tw32[k], 32);
  for (int k = 0; k < 13; k++) p[n++] = power(v, tw64[k], 64);
  int at = (int)(r->mf % 1000);
  r->low[at] = logf((s[0] + s[1]) / 2 + 1e-12f);
  r->high[at] = logf((s[5] + s[6]) / 2 + 1e-12f);
  r->mid[at] = p[6];
  if (r->mf % 25 == 0) {                                       /* the noise: what a fifth of the last 4 s stays under beside it; not less than 39 dB under the tone */
    int m = r->mf < 999 ? (int)r->mf + 1 : 1000, k = (int)(0.2 * (m - 1));
    float c[1000], x, y, top = 0;
    memcpy(c, r->low, sizeof(float) * (size_t)m); x = cwe_nth(c, m, k);
    memcpy(c, r->high, sizeof(float) * (size_t)m); y = cwe_nth(c, m, k);
    for (int i = 0; i < m; i++) top = r->mid[i] > top ? r->mid[i] : top;
    r->ref = fmaxf(fmaxf(x, y), logf(top + 1e-12f) - 9);
  }
  float f[CWM_FEATS], o[CWM_TOKENS];
  for (int i = 0; i < CWM_FEATS; i++) { float q = logf(p[i] + 1e-12f) - r->ref; f[i] = (q < -3 ? -3 : q > 12 ? 12 : q) / 4; }
  r->mf++;
  if (!cwm_push(r->ms, f, o) || r->mn - r->m0 == M_ROWS) return;
  float *q = r->pm[r->mn++ - r->m0], m = o[0];
  memset(q, 0, sizeof r->pm[0]);
  for (int i = 1; i < CWM_TOKENS; i++) m = o[i] > m ? o[i] : m;
  for (int i = 0; i < CWM_TOKENS; i++) if (from_m[i] != 255) q[from_m[i]] = expf(o[i] - m);
  norm_probs(q);
}

static void block(cw_reader *r) {
  memmove(r->z0, r->z0 + BLOCK, sizeof(cpx) * PAST);
  memmove(r->z, r->z + BLOCK, sizeof(cpx) * PAST);
  float x[BLOCK];
  for (int i = 0; i < BLOCK; i++) { long p = r->pos + i; x[i] = p >= 0 && p < r->e->n ? r->e->x[p % CWE_KEEP] : 0; }
  double d = 2 * M_PI * r->hz / CWE_RATE;
  for (int i = 0; i < BLOCK; i++) { float a = (float)(r->ph0 + d * i); r->z0[PAST + i] = (cpx){x[i] * cosf(a), -x[i] * sinf(a)}; }
  r->ph0 = fmod(r->ph0 + d * BLOCK, 2 * M_PI);
  for (int i = 0; i < 40; i++) { r->tr[r->tr_at] = fir(r->z0 + PAST + 30 * i - TT + 1, r->tw, TT); r->tr_at = (r->tr_at + 1) % TN; }
  r->was = r->off;
  follow(r);
  for (int i = 0; i < BLOCK; i++) {
    r->ph += 2 * M_PI * (r->hz + r->was + (r->off - r->was) * (i + 0.5) / BLOCK) / CWE_RATE;
    float a = (float)r->ph;
    r->z[PAST + i] = (cpx){x[i] * cosf(a), -x[i] * sinf(a)};
  }
  r->ph = fmod(r->ph, 2 * M_PI);
  if (fabsf(r->off) > 15) move(r);
  long base = r->pos - r->t0 - PAST, end = base + PAST + BLOCK;  /* z[0]'s sample, and one past the last */
  r->pos += BLOCK;
  for (; r->nm * 15 + NT / 2 < end; r->nm++) {
    long a = r->nm * 15 - NT / 2 - base;
    r->n8[r->n8n++ & 63] = a < 0 ? (cpx){0, 0} : fir(r->z + a, r->nw, NT);
    narrow_frames(r);
  }
  for (; r->mm * 24 < end; r->mm++) {
    r->m5[r->m5n++ & 63] = fir(r->z + r->mm * 24 - (MT - 1) - base, r->mw, MT);
    while (r->mf * 2 + 31 < r->m5n) modern_frame(r);
  }
}

/* ---- two readings, one text ---- */

static int spikes(const float (*p)[NS], int from, int n, spike *to, int cap) {
  int k = 0, q = 0;
  for (int t = from; t < n; t++) {
    int c = 0;
    for (int i = 1; i < NS; i++) if (p[t][i] > p[t][c]) c = i;
    if (c > 1 && c != q) { if (k == cap) return k; to[k++] = (spike){t, t, (uint8_t)c}; } else if (c > 1) to[k - 1].z = t;
    q = c;
  }
  return k;
}

typedef struct { int n; uint8_t s[HL]; } guess;
static int same(const guess *a, const guess *b) { return a->n == b->n && !memcmp(a->s, b->s, (size_t)a->n); }

static guess best(const float (*p)[NS], int n) {
  guess g = {0};
  int q = 0;
  for (int t = 0; t < n; t++) {
    int c = 0;
    for (int i = 1; i < NS; i++) if (p[t][i] > p[t][c]) c = i;
    if (c && c != q && g.n < HL) g.s[g.n++] = (uint8_t)c;
    q = c;
  }
  return g;
}

#define W 6
typedef struct { guess g; double b, l; } path;                 /* ending in a blank, in its last letter */
static int beam(const float (*p)[NS], int n, guess *to) {
  path a[W] = {{.b = 1}}, c[W];
  int na = 1;
  struct { double b, l; int from, add; } x[W * NS];
  for (int t = 0; t < n; t++) {
    const float *l = p[t];
    int ks[NS], nk = 0, nx = 0;
    for (int i = 1; i < NS; i++) if (l[i] > 0.00247875f) ks[nk++] = i;
    for (int i = 0; i < na; i++) { x[nx].from = i; x[nx].add = 0; x[nx].b = (a[i].b + a[i].l) * l[0]; x[nx++].l = a[i].g.n ? a[i].l * l[a[i].g.s[a[i].g.n - 1]] : 0; }
    for (int i = 0; i < na; i++) for (int j = 0; j < nk; j++) {
      int k = ks[j], m = a[i].g.n, old = -1;
      double v = (m && a[i].g.s[m - 1] == k ? a[i].b : a[i].b + a[i].l) * l[k];
      if (m == HL) continue;
      for (int u = 0; u < na && old < 0; u++) if (a[u].g.n == m + 1 && a[u].g.s[m] == k && !memcmp(a[u].g.s, a[i].g.s, (size_t)m)) old = u;
      if (old >= 0) x[old].l += v; else { x[nx].from = i; x[nx].add = k; x[nx].b = 0; x[nx++].l = v; }
    }
    double top = 0;
    int nc = 0;
    for (; nc < W && nc < nx; nc++) {
      int m = -1;
      for (int i = 0; i < nx; i++) if (x[i].from >= 0 && (m < 0 || x[i].b + x[i].l > x[m].b + x[m].l)) m = i;
      if (m < 0) break;
      c[nc].g = a[x[m].from].g;
      if (x[m].add) c[nc].g.s[c[nc].g.n++] = (uint8_t)x[m].add;
      c[nc].b = x[m].b;
      c[nc].l = x[m].l;
      if (!nc) top = 1 / (x[m].b + x[m].l + 1e-300);
      x[m].from = -1;
    }
    na = nc;
    for (int i = 0; i < na; i++) { a[i] = c[i]; a[i].b *= top; a[i].l *= top; }
  }
  for (int i = 0; i < na; i++) to[i] = a[i].g;
  return na;
}

/* ln P(the letters | the sound): CTC's sum over every way they can lie in it */
static double fits(const float (*p)[NS], int n, const guess *g, int two_letters) {
  int e[4 * HL + 1], m = 0;
  e[m++] = 0;
  for (int i = 0; i < g->n; i++) {
    int s = g->s[i];
    if (two_letters && pro[s][0]) { e[m++] = pro[s][0]; e[m++] = 0; s = pro[s][1]; }
    e[m++] = s;
    e[m++] = 0;
  }
  double a[4 * HL + 3] = {0}, *v = a + 2, ln = 0;
  if (!n) return m == 1 ? 0 : -30.0 * m;
  v[0] = p[0][0];
  if (m > 1) v[1] = p[0][e[1]];
  for (int t = 1; t < n; t++) {
    double s = 0;
    int hi = 2 * t + 2 < m ? 2 * t + 2 : m;
    for (int i = hi - 1; i >= 0; i--) {
      double q = v[i] + v[i - 1];
      if ((i & 1) && i > 1 && e[i] != e[i - 2]) q += v[i - 2];
      s += v[i] = q * p[t][e[i]];
    }
    if (s < 1e-100) { if (s <= 0) return -1e9; for (int i = 0; i < hi; i++) v[i] *= 1e100; ln -= 230.25850929940458; }
  }
  double s = v[m - 1] + (m > 1 ? v[m - 2] : 0);
  return s > 0 ? log(s) + ln : -1e9;
}

static guess between(const float (*p)[NS], int np, const float (*q)[NS], int nq, int *narrow_says) {
  guess g[2] = {best(p, np), best(q, nq)}, c[2 + 2 * W + 60];
  *narrow_says = 0;
  for (int i = 0; i < g[0].n; i++) *narrow_says |= g[0].s[i] > 1;
  if (same(&g[0], &g[1])) return g[0];
  int n = 0;
  c[n++] = g[0];
  c[n++] = g[1];
  guess b[2 * W];
  int nb = beam(p, np, b);
  nb += beam(q, nq, b + nb);
  for (int i = 0; i < nb; i++) { int old = 0; for (int k = 0; k < n; k++) old |= same(&b[i], &c[k]); if (!old) c[n++] = b[i]; }
  for (int i = 0, m = n; i < m; i++) for (int k = 0; k + 1 < c[i].n; k++) for (int s = 2; s < NS; s++) if (pro[s][0] && c[i].s[k] == pro[s][0] && c[i].s[k + 1] == pro[s][1] && n < 2 + 2 * W + 60) {
    guess x = c[i];
    x.s[k] = (uint8_t)s;
    memmove(x.s + k + 1, x.s + k + 2, (size_t)(x.n - k - 2));
    x.n--;
    int old = 0;
    for (int u = 0; u < n; u++) old |= same(&x, &c[u]);
    if (!old) c[n++] = x;
  }
  int top = 0;
  double most = -1e300;
  for (int i = 0; i < n; i++) { double v = 0.7 * fits(p, np, &c[i], 1) + fits(q, nq, &c[i], 0); if (v > most) { most = v; top = i; } }
  return c[top];
}

/* the longest stretch both read alike, then the same before and after it */
static void alike(const spike *a, int a0, int a1, const spike *b, int b0, int b1, int *to) {
  int best = 0, ba = 0, bb = 0, run[M_ROWS / 4 + 1];
  memset(run, 0, sizeof run);
  for (int i = a0; i < a1; i++) {
    int d = 0;
    for (int j = b0; j < b1; j++) {
      int up = run[j - b0];
      run[j - b0] = a[i].s == b[j].s ? d + 1 : 0;
      d = up;
      if (run[j - b0] > best) { best = run[j - b0]; ba = i - best + 1; bb = j - best + 1; }
    }
  }
  if (!best) return;
  for (int i = 0; i < best; i++) if (fabs(a[ba + i].a * NROW - b[bb + i].a * MROW - MOFF) < 1) to[ba + i] = bb + i;
  alike(a, a0, ba, b, b0, bb, to);
  alike(a, ba + best, a1, b, bb + best, b1, to);
}

typedef struct {
  cw_reader *r;
  int i0, i1;                   /* rows gone, from lo */
  double t;
  mark m[400]; int nm;
  mark now;
} writer;

static void put(cw_reader *r, int sym, int sure) {
  if (sym == 1 && (r->nit ? r->it[r->nit - 1].sym : r->ended) == ' ') return;
  if (r->nit < MAX_IT) r->it[r->nit++] = (cw_letter){SIGN[sym], (char)sure};
}
static void set_mark(writer *w, int kind) {
  if (w->nm == 400) return;
  mark *m = &w->m[w->nm++];
  *m = w->now;
  m->n = w->r->nit; m->lo0 = w->i0; m->lo1 = w->i1; m->t = w->t; m->kind = kind;
}
/* the letters up to these rows; sure: 0, 1, or 2: if the narrow one hears any (it's the one that keeps quiet) */
static void write_to(writer *w, int h0, int h1, double t, int sure) {
  cw_reader *r = w->r;
  const float (*p)[NS] = (const float (*)[NS])r->pn[r->lo[0] - r->n0], (*q)[NS] = (const float (*)[NS])r->pm[r->lo[1] - r->m0];
  int says;
  guess g = between(p + w->i0, h0 > w->i0 ? h0 - w->i0 : 0, q + w->i1, h1 > w->i1 ? h1 - w->i1 : 0, &says);
  for (int i = 0; i < g.n; i++) put(r, g.s[i], sure == 1 || (sure == 2 && says) || (g.s[i] == 1 && sure));
  if (g.n > (g.n && g.s[0] == 1) && (sure == 1 || (sure == 2 && says))) {
    double at = -1e9;
    for (int i = w->i0; i < h0; i++) if (p[i][0] + p[i][1] < 0.5f && (i == w->i0 || p[i - 1][0] + p[i - 1][1] >= 0.5f)) at = (i + r->lo[0]) * NROW;
    for (int i = w->i1; i < h1; i++) if (q[i][0] + q[i][1] < 0.5f && (i == w->i1 || q[i - 1][0] + q[i - 1][1] >= 0.5f) && (i + r->lo[1]) * MROW + MOFF > at + 0.2) at = (i + r->lo[1]) * MROW + MOFF;
    if (at > r->wrote) r->wrote = at;
  }
  if (h0 > w->i0) w->i0 = h0;
  if (h1 > w->i1) w->i1 = h1;
  w->t = t;
}
static void cut_at(writer *w, double t, int sure) {            /* the same up to a time, cut where both are silent */
  cw_reader *r = w->r;
  const float (*p)[NS] = (const float (*)[NS])r->pn[r->lo[0] - r->n0], (*q)[NS] = (const float (*)[NS])r->pm[r->lo[1] - r->m0];
  int n0 = (int)(r->nn - r->lo[0]), n1 = (int)(r->mn - r->lo[1]), c = (int)(t / NROW) - (int)r->lo[0], k0 = c, k1;
  float v = -1;
  for (int o = 0; o <= 10; o++) for (int s = -1; s < 2; s += 2) { int i = c + s * o; if (i > w->i0 && i < n0 && p[i][0] > v + 0.02f) { v = p[i][0]; k0 = i; } }
  t = (k0 + r->lo[0]) * NROW;
  c = k1 = (int)((t - MOFF) / MROW) - (int)r->lo[1];
  v = -1;
  for (int i = c; i <= c + 20; i++) if (i > w->i1 && i < n1 && q[i][0] > v + 0.02f) { v = q[i][0]; k1 = i; }
  if (k0 > n0) k0 = n0;
  if (k1 > n1) k1 = n1;
  write_to(w, k0, k1, t, sure);
}
/* everything up to `t` (rows h0, h1), from w->t on; P and N: the fixed points that count before and after, or +-1e9 */
static void stretch(writer *w, int h0, int h1, double t, double P, double N) {
  if (N - P <= 8) { write_to(w, h0, h1, t, 1); return; }
  while (1) {
    double c = t;
    int sure = 0, kind = 0;
    if (w->t < P + 3 - 0.3) { sure = 2; c = P + 3; kind = 2; }
    else if (w->t >= N - 3.35) sure = 2;
    else if (N - 3 < t) c = N - 3;
    if (!sure && c - w->t > 8) c = w->t + 6;
    if (c >= t - 0.05) { write_to(w, h0, h1, t, sure); return; }
    double was = w->t;
    cut_at(w, c, sure);
    if (w->t < was + 0.05) w->t = was + 0.05;
    if (kind != 2) put(w->r, 1, sure);
    set_mark(w, kind);
  }
}

#define GOOD 1
static void settle(cw_reader *r, int last) {
  double now = (r->pos - r->t0) / (double)CWE_RATE;
  int n0 = (int)(r->nn - r->lo[0]), n1 = (int)(r->mn - r->lo[1]);
  if (n0 < 0) n0 = 0;
  if (n1 < 0) n1 = 0;
  static _Thread_local spike a[N_ROWS / 2], b[M_ROWS / 2];
  static _Thread_local writer w;
  const float (*p)[NS] = (const float (*)[NS])r->pn[r->lo[0] - r->n0], (*q)[NS] = (const float (*)[NS])r->pm[r->lo[1] - r->m0];
  int na = spikes(p, 0, n0, a, 400), nb = spikes(q, 0, n1, b, M_ROWS / 4), to[400], an = 0, at[400], keep[400] = {0}, ok[400];
  for (int i = 0; i < na; i++) { a[i].a += (int)r->lo[0]; a[i].z += (int)r->lo[0]; to[i] = -1; }
  for (int i = 0; i < nb; i++) { b[i].a += (int)r->lo[1]; b[i].z += (int)r->lo[1]; }
  alike(a, 0, na, b, 0, nb, to);
  for (int i = 0; i < na; i++) if (to[i] >= 0) at[an++] = i;
  double ta[400], g[402];
  int real[402] = {0};
  int gi[402], ng = 0;                                         /* the good ones, the last two settled ones first */
  g[ng] = r->near2; gi[ng++] = -1;
  g[ng] = r->near1; gi[ng++] = -1;
  int was = -1, bad = 0;
  for (int i = 0; i < an; i++) {
    ta[i] = a[at[i]].a * NROW;
    int k = (int)(ta[i] * 4);
    if (k != was) { bad = cwe_shift_keyed(r->e, r->hz + r->off, r->t0 + k * (CWE_RATE / 4L)); was = k; }
    ok[i] = !bad;
    if (ok[i]) { g[ng] = ta[i]; real[ng] = units[a[at[i]].s] > 3; gi[ng++] = i; }
  }
  double op = r->op, ops[400];
  for (int j = 2; j < ng; j++) {
    for (int m = 0; m < 3; m++) if (j - m >= 0 && j - m + 2 < ng && g[j - m + 2] - g[j - m] < 12 && (real[j - m] | real[j - m + 1] | real[j - m + 2])) { op = g[j]; break; }
    if (g[j] - op <= 60) { keep[gi[j]] = 1; if (g[j] - 30 > op) op = g[j] - 30; }
    ops[gi[j]] = op;
  }
  memset(&w, 0, sizeof w);
  w.r = r;
  w.t = r->t_lo;
  w.now = (mark){.kept = r->kept, .op = r->op, .near1 = r->near1, .near2 = r->near2};
  r->nit = 0;
  set_mark(&w, 0);
  int before = -1, silent = 0;
  for (int i = 0; i < an; i++) {
    double N = 1e9;
    for (int j = i; j < an; j++) if (keep[j]) { N = ta[j]; break; }
    const spike *x = &a[at[i]], *y = &b[to[at[i]]];
    int n = r->nit, sure = keep[i] || N - w.now.kept <= 8 || ta[i] >= N - 3 || ta[i] <= w.now.kept + 3;
    stretch(&w, x->a - (int)r->lo[0], y->a - (int)r->lo[1], ta[i], w.now.kept, N);
    silent = r->nit == n;
    put(r, x->s, sure);
    /* the speed: from one letter to the next is that one's length and the gap */
    if (keep[i] && before == at[i] - 1 && before >= 0 && silent && ta[i] > r->last) {
      int k = r->nsp++ % 12;
      r->sp_t[k] = ta[i] - a[before].a * NROW;
      r->sp_u[k] = units[x->s] + 3;
    }
    before = at[i];
    w.i0 = x->z + 1 - (int)r->lo[0];
    w.i1 = y->z + 1 - (int)r->lo[1];
    w.t = (x->z + 1) * NROW;
    if (ok[i]) { w.now.near2 = w.now.near1; w.now.near1 = ta[i]; w.now.op = ops[i]; }
    r->guess = ta[i] > r->guess ? ta[i] : r->guess;
    if (keep[i]) { w.now.kept = ta[i]; if (ta[i] > r->last) r->last = ta[i]; }
    set_mark(&w, keep[i] ? GOOD : 0);
  }
  double end = r->nn * NROW;
  if (end > w.t) stretch(&w, n0, n1, end, w.now.kept, 1e9);
  set_mark(&w, 0);
  /* what won't change any more */
  int m = 0;
  for (int i = 1; i < w.nm; i++) {
    const mark *k = &w.m[i];
    if (k->lo0 + r->lo[0] > r->frozen - 1 || k->t > now - 3.3) break;
    if (k->kind == GOOD || (k->kind == 2 && now - 3.3 > k->kept + 8.5) || k->t < now - 13) m = i;
  }
  if (last) m = w.nm - 1;
  const mark *k = &w.m[m];
  for (int i = 0; i < k->n && r->nout < MAX_IT; i++) { r->out[r->nout++] = r->it[i]; r->ended = r->it[i].sym; }
  memmove(r->it, r->it + k->n, sizeof(cw_letter) * (size_t)(r->nit - k->n));
  r->nit -= k->n;
  r->lo[0] += k->lo0;
  r->lo[1] += k->lo1;
  if (m) { r->t_lo = k->t; r->kept = k->kept; r->op = k->op; r->near1 = k->near1; r->near2 = k->near2; }
  if (r->lo[0] - r->n0 > N_ROWS / 4) {
    long d = r->lo[0] - r->n0, u = r->nn - r->lo[0];
    memmove(r->sum, r->sum[d], sizeof r->sum[0] * (size_t)u);
    memmove(r->wgt, r->wgt + d, sizeof r->wgt[0] * (size_t)u);
    memmove(r->pn, r->pn[d], sizeof r->pn[0] * (size_t)u);
    r->n0 += d;
  }
  if (r->lo[1] - r->m0 > M_ROWS / 4) { long d = r->lo[1] - r->m0; memmove(r->pm, r->pm[d], sizeof r->pm[0] * (size_t)(r->mn - r->lo[1])); r->m0 += d; }
}

int cwr_run(cw_reader *r, int last) {
  int did = 0;
  while (r->pos + BLOCK <= r->e->n) { long p = r->piece_end; block(r); if (r->piece_end != p) { settle(r, 0); did = 1; } }
  if (!last) return did;
  for (int i = 0; i < 13; i++) block(r);                       /* silence, for what looks ahead */
  long end = (r->magn - 1) * 48, from = r->frozen - 133 > 0 ? r->frozen - 133 : 0;
  while (from * 96 + 38400 < end) { piece(r, from, from * 96 + 38400, 0); from = r->frozen - 133; }
  piece(r, from, end, 1);
  settle(r, 1);
  return 1;
}

int cwr_take(cw_reader *r, cw_letter *to, int cap) {
  int n = r->nout < cap ? r->nout : cap;
  memcpy(to, r->out, sizeof *to * (size_t)n);
  memmove(r->out, r->out + n, sizeof *to * (size_t)(r->nout - n));
  r->nout -= n;
  return n;
}
int cwr_tail(const cw_reader *r, cw_letter *to, int cap) {
  int n = r->nit < cap ? r->nit : cap;
  memcpy(to, r->it, sizeof *to * (size_t)n);
  return n;
}
void cwr_slow(cw_reader *r, int on) { r->slow = on; }
float cwr_hz(const cw_reader *r) { return r->hz + r->off; }
float cwr_wpm(const cw_reader *r) {
  int n = r->nsp < 12 ? r->nsp : 12;
  double t = 0, u = 0;
  for (int i = 0; i < n; i++) { t += r->sp_t[i]; u += r->sp_u[i]; }
  return n < 4 || t <= 0 ? 0 : (float)(1.2 * u / t);
}
long cwr_last(const cw_reader *r) { return r->last < 0 ? -1 : r->t0 + (long)(r->last * CWE_RATE); }
long cwr_read_to(const cw_reader *r) { double t = fmax(r->wrote, fmax(r->last, r->guess)); return t < 0 ? -1 : r->t0 + (long)(t * CWE_RATE); }
long cwr_guess(const cw_reader *r) { return r->guess < 0 ? -1 : r->t0 + (long)(r->guess * CWE_RATE); }
