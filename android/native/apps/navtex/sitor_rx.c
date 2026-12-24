/* sitor_rx.c — see sitor_rx.h. GPL v3 or later. */
#include "sitor_rx.h"

#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* M.625 table 1: A..Z, then these; B is the higher tone */
enum { W_CR = 26, W_LF, W_LTRS, W_FIGS, W_SP, W_NUL, W_BETA, W_ALPHA, W_RQ, WORDS };
static const char CODE[WORDS][8] = {
  "BBBYYYB", "YBYYBBB", "BYBBBYY", "BBYYBYB", "YBBYBYB", "BBYBBYY", "BYBYBBY", "BYYBYBB", "BYBBYYB", "BBBYBYY", "YBBBBYY", "BYBYYBB",
  "BYYBBBY", "BYYBBYB", "BYYYBBB", "BYBBYBY", "YBBBYBY", "BYBYBYB", "BBYBYYB", "YYBYBBB", "YBBBYYB", "YYBBBBY", "BBBYYBY", "YBYBBBY",
  "BBYBYBY", "BBYYYBB", "YYYBBBB", "YYBBYBB", "YBYBBYB", "YBBYBBY", "YYBBBYB", "YBYBYBB", "BBYYBBY", "BBBBYYY", "YBBYYBB",
};
static const char FIGS[27] = "-?:$3!&#8\a().,9014'57=2/6+";

#define FS 2000                                 /* after mixing down, samples/s */
#define DEC 6
#define BIT 10                                  /* ms */
#define PAIR 140                                /* a character and a repetition of another, ms */
#define REP 350                                 /* from a character to its repetition, ms */
#define NH 13                                   /* frequencies tried, 10 Hz apart */
#define NB (NH + 17)                            /* tones listened to, 10 Hz apart: the low one of h is bin h, the high one h + 17 */
#define NG 12                                   /* places beside them, for the noise of the moment */
#define RING 16384                              /* ms kept */
#define M(t) ((t) & (RING - 1))
#define LOOK 260                                /* the strength of a tone: this many ms before and after */
#define LAG 1100                                /* a character waits this long, ms: a slip is seen before it's printed */
#define TAPS 97
#define NOT_YET 999.0f

struct sitor_rx {
  float centre;
  sitor_cb cb;
  void *u;
  /* to 2 kHz around the centre */
  float h[TAPS], fr[2 * TAPS], fi[2 * TAPS];
  int fp, fd;
  double ph;
  float zr[20], zi[20];
  int zp;
  float rc[NB + NG][20], rs[NB + NG][20];
  int half;
  float yr[200], yi[200], far;                  /* the last 100 ms; the noise further out, only for the dB: a strong station spoils what's right beside it */
  int yp;
  /* per millisecond */
  int64_t now;                                  /* ms heard */
  float e[RING][NB], g[RING];                   /* power of each tone over the 10 ms from here; noise beside them */
  double sum[RING][NB];                         /* of e where there's no static, added up; */
  int cnt[RING];                                /*   how many of those */
  double run[NB];
  int runs;
  float floor[NB], quiet;                       /* each tone's level while the other is sent; the usual noise */
  float llr[NH][RING], lc[NH][RING];
  int64_t done;                                 /* ms with an llr */
  /* the 1820 */
  float ev[NH][PAIR], track[NH][PAIR], before[NH];
  int64_t from[NH][PAIR];
  int8_t last[NH][PAIR][2];                     /* the words before */
  /* the station */
  int locked, bh, idle, figs, doubt, odd;
  int over;                                     /* it said it's at its end: characters of idle still to be waited out */
  int64_t next;                                 /* where its next character starts */
  int nheld;                                    /* lost ones, only said when something follows them */
  struct { int c; int64_t t; } held[64];
  float db, off, tones[NH];                     /* tones: how strong the two tones of each frequency are, on average */
  float sgn[WORDS][8];
  int8_t rot[WORDS];                            /* idle read at another bit */
};

static float ln_i0(float x) {                   /* ln of the Bessel function I0 */
  if (x < 3.75f) { float t = x / 3.75f; t *= t; return logf(1 + t * (3.5156229f + t * (3.0899424f + t * (1.2067492f + t * (0.2659732f + t * (0.0360768f + t * 0.0045813f)))))); }
  float t = 3.75f / x;
  return x - 0.5f * logf(x) + logf(0.39894228f + t * (0.01328592f + t * (0.00225319f - t * 0.00157565f)));
}

static float nth(float *v, int n, int k) {      /* the k-th smallest */
  int l = 0, r = n - 1;
  while (l < r) {
    float x = v[k];
    int i = l, j = r;
    do {
      while (v[i] < x) i++;
      while (x < v[j]) j--;
      if (i <= j) { float y = v[i]; v[i++] = v[j]; v[j--] = y; }
    } while (i <= j);
    if (j < k) l = i;
    if (k < i) r = j;
  }
  return v[k];
}
static void noise_far(sitor_rx *s) {
  float v[8];
  for (int f = 0; f < 8; f++) {
    float A = 0, B = 0, w = (float)(2 * M_PI / FS * (f & 1 ? 1 : -1) * (330 + 50 * (f / 2)));
    for (int k = 0; k < 200; k++) {
      int j = s->yp + k < 200 ? s->yp + k : s->yp + k - 200;
      float h = 0.5f - 0.5f * cosf((float)(2 * M_PI / 200) * (float)k), c = h * cosf(w * (float)k), d = h * sinf(w * (float)k);
      A += s->yr[j] * c + s->yi[j] * d;
      B += s->yi[j] * c - s->yr[j] * d;
    }
    v[f] = (A * A + B * B) * 20 / 75;           /* as the 10 ms of a tone would have it */
  }
  float m = nth(v, 8, 3) / 0.55f;
  if (s->now < 200) return;
  if (!s->far) s->far = m;
  s->far += (s->now < 1000 ? 0.2f : 0.04f) * (fminf(m, 4 * s->far) - s->far);
}

/* the levels each 50 ms, from the last two seconds and a half */
static void levels(sitor_rx *s) {
  noise_far(s);
  int n = s->now < 2560 ? (int)(s->now / 10) : 256;
  float v[256];
  if (n < 16) return;
  for (int i = 0; i < n; i++) v[i] = s->g[M(s->now - 1 - i * 10)];
  s->quiet = nth(v, n, n / 2) + 1e-20f;
  for (int b = 0; b < NB; b++) {
    for (int i = 0; i < n; i++) v[i] = s->e[M(s->now - 1 - i * 10)][b];
    s->floor[b] = nth(v, n, n / 4) / 0.6f + 1e-20f;     /* the tone is off half of the time: a quarter is the middle of what's left */
  }
}

/* how much likelier high than low, at every frequency, for the 10 ms from t */
static void likelihoods(sitor_rx *s, int64_t t) {
  int64_t a = t - LOOK < 0 ? 0 : t - LOOK, b = t + LOOK;
  int n = s->cnt[M(b)] - s->cnt[M(a)];
  float g = s->g[M(t)], extra = g > 2.5f * s->quiet ? g - 1.5f * s->quiet : 0, f[NB];
  for (int i = 0; i < NB; i++) {
    float no = s->floor[i], av = n > 60 ? (float)(s->sum[M(b)][i] - s->sum[M(a)][i]) / (float)n : no, a2 = 2 * (av - no);
    if (a2 < 1.5f * no) a2 = 1.5f * no;
    no += extra;
    f[i] = -a2 / no + ln_i0(2 * sqrtf(a2 * s->e[M(t)][i]) / no);
  }
  for (int h = 0; h < NH; h++) {
    float l = f[h + 17] - f[h];
    l = l > 14 ? 14 : l < -14 ? -14 : l;
    s->llr[h][M(t)] = l;
    l = fabsf(l);
    s->lc[h][M(t)] = 0.5f * l + log1pf(expf(-l)) - (float)M_LN2;
  }
}

static inline void word(const float *L, int64_t t, float *v) { for (int i = 0; i < 7; i++) v[i] = L[M(t + BIT * i)]; }

/* the character whose first copy starts at t: how likely each word is; returns how much likelier than noise, nats */
static float weigh(const sitor_rx *s, int h, int64_t t, float *p, int *best) {
  float d[7], r[7], x[WORDS], top = -1e30f, sum = 0, c = 0, ph = 0;
  const float *L = s->llr[h], *C = s->lc[h];
  word(L, t, d);
  word(L, t + REP, r);
  for (int i = 0; i < 7; i++) {
    c += C[M(t + BIT * i)] + C[M(t + REP + BIT * i)];
    ph += s->sgn[W_RQ][i] * d[i] + s->sgn[W_ALPHA][i] * r[i];
    d[i] += r[i];
  }
  for (int w = 0; w < WORDS; w++) {
    x[w] = 0;
    for (int i = 0; i < 7; i++) x[w] += s->sgn[w][i] * d[i];
  }
  x[W_RQ] = ph;                                 /* phasing: RQ first, alpha where the repetitions go */
  for (int w = 0; w < WORDS; w++) if (x[w] > top) { top = x[w]; *best = w; }
  for (int w = 0; w < WORDS; w++) {
    float q = top - x[w] < 40 ? expf(0.5f * (x[w] - top)) : 0;
    if (p) p[w] = q;
    sum += q;
  }
  if (p) for (int w = 0; w < WORDS; w++) p[w] /= sum;
  return 0.5f * top + logf(sum / WORDS) - c;
}

static void forget(sitor_rx *s) {
  memset(s->ev, 0, sizeof s->ev);
  memset(s->track, 0, sizeof s->track);
  memset(s->before, 0, sizeof s->before);
  memset(s->last, -1, sizeof s->last);
}
static void gone(sitor_rx *s) {
  if (!s->locked) return;
  s->locked = s->nheld = 0;
  s->cb(s->u, SITOR_OFF, 0, (int)(s->now - s->next));
}

static void put(sitor_rx *s, int c, int sure, int64_t t) {
  if (!sure) {                                  /* the end of a station is lost ones only: they're not said */
    if (s->nheld < 64) { s->held[s->nheld].c = c; s->held[s->nheld++].t = t; }
    return;
  }
  for (int i = 0; i < s->nheld; i++) s->cb(s->u, s->held[i].c, 0, (int)(s->now - s->held[i].t));
  s->nheld = 0;
  s->cb(s->u, c, sure, (int)(s->now - t));
}

/* a millisecond earlier or later, or the next frequency, if the characters around this one read better there */
static void steer(sitor_rx *s) {
  static const int DH[5] = { 0, 0, 0, -1, 1 }, DT[5] = { 0, -1, 1, 0, 0 };
  float most = 0;
  int to = 0;
  for (int k = 0; k < 5; k++) {
    int h = s->bh + DH[k], w;
    float sum = k ? -1 : 0;
    if (DH[k] && s->off != NOT_YET && DH[k] * (s->off - 10 * (s->bh - NH / 2)) > 6) sum += 1.5f;      /* a strong one reads as well beside its frequency: nearer to where its tones are */
    if (h < 0 || h >= NH) continue;
    for (int64_t t = s->next + DT[k] - 3 * PAIR; t <= s->next + DT[k] + 6 * PAIR; t += PAIR) if (t >= 0 && t + REP + 7 * BIT <= s->done) sum += weigh(s, h, t, NULL, &w);
    if (!k || sum > most) { most = sum; to = k; }
  }
  s->bh += DH[to];
  s->next += DT[to];
}

static void character(sitor_rx *s) {
  float p[WORDS];
  int w;
  weigh(s, s->bh, s->next, p, &w);
  float wrong = 0;
  for (int i = 0; i < WORDS; i++) if (i != w) wrong += p[i];
  int sure = wrong > 0.5f ? 0 : wrong < 0.001f ? 9 : (int)(-3 * log10f(wrong));
  int64_t t = s->next;
  if (sure && sure < 1) sure = 1;
  if (!sure && wrong <= 0.5f) sure = 1;
  s->idle = w == W_ALPHA && sure > 3 ? s->idle + 1 : 0;
  if (sure < 3) s->doubt = 1;                   /* it could have been a shift */
  if (w >= W_BETA || w == W_NUL) { if (!sure) put(s, '*', 0, t); return; }
  if (w == W_LTRS || w == W_FIGS) {
    if (sure) { s->figs = w == W_FIGS; s->doubt = sure < 3; s->odd = 0; }
    else put(s, '*', 0, t);
    return;
  }
  if (w == W_CR) { if (!sure) put(s, '*', 0, t); return; }
  if (w == W_LF) { put(s, '\n', sure, t); return; }
  if (w == W_SP) { put(s, ' ', sure, t); return; }
  /* signs that these messages hardly ever have, after a doubtful one, or twice: the shift back to letters was lost */
  if (s->figs && strchr("$!&#?\a'=+", FIGS[w])) {
    s->odd += FIGS[w] != '\'' && FIGS[w] != '=' && FIGS[w] != '+';
    if (s->doubt || s->odd > 1) s->figs = 0;
  }
  put(s, s->figs ? FIGS[w] == '\a' ? '*' : FIGS[w] : 'A' + w, sure, t);
}

static float power(const sitor_rx *s, int tone, int64_t k) { return (float)(s->sum[M(k + LOOK)][tone] - s->sum[M(k - LOOK > 0 ? k - LOOK : 0)][tone]); }
#define FOUND 18.0f                             /* nats; noise alone came to 11 in hours of it (tools/navtex) */
#define MOST 45.0f
static void millisecond(sitor_rx *s) {          /* now has gone up by one */
  if (s->now % 50 == 0) levels(s);
  int64_t t = s->now - 1 - LOOK;                /* the sums reach this far beyond it */
  if (t < 0 || !s->quiet) { s->done = t + 1; return; }
  likelihoods(s, t);
  s->done = t + 1;
  int64_t c = t - REP - 6 * BIT;                /* a character that can now be weighed */
  if (c < 0) return;
  int T = (int)(c % PAIR);
  for (int h = 0; h < NH; h++) {
    int w;
    float e = weigh(s, h, c, NULL, &w);
    /* idle at the end is the same word at every bit, and next to its frequency it looks like others, over and over: it says nothing */
    int8_t *l = s->last[h][T], *k = s->last[h][(T + PAIR / 2) % PAIR];
    if (e > 0 && w != W_RQ && (s->rot[w] || w == l[0] || w == l[1] || w == k[0] || w == k[1])) e = 0;
    l[1] = l[0];
    l[0] = (int8_t)w;
    if (e < -6) e = -6;
    float *v = &s->ev[h][T];
    if (*v <= 0) s->from[h][T] = c;
    *v += e - 0.25f;
    if (*v < 0) *v = 0;
    if (*v > MOST) *v = MOST;
    /* the same for following it, forgetting: its clock may be off, so what was found a millisecond beside counts, for a little less */
    float was = s->track[h][T], side = s->track[h][T == PAIR - 1 ? 0 : T + 1];
    if (s->before[h] > side) side = s->before[h];
    s->before[h] = was;
    if (side - 1 > was) was = side - 1;
    s->track[h][T] = was * 0.97f + e;
    if (!s->locked && !s->over && *v > FOUND) {
      /* the best of them all: its neighbours come over the line at the same time */
      float m = 0;
      int bt = 0;
      for (int i = 0; i < NH; i++) for (int j = 0; j < PAIR; j++) if (s->track[i][j] > m && s->ev[i][j] > 0.6f * FOUND) { m = s->track[i][j]; s->bh = i; bt = j; }
      s->next = s->from[s->bh][bt];
      if (s->next < s->now - RING + 3000) s->next += PAIR * ((s->now - RING + 3000 - s->next) / PAIR + 1);
      s->locked = 1;
      s->off = NOT_YET;
      memset(s->tones, 0, sizeof s->tones);
      s->idle = s->figs = s->odd = s->nheld = 0;
      s->doubt = 1;
      s->cb(s->u, SITOR_ON, 0, (int)(s->now - s->next));
    }
  }
  while (s->over && s->next + REP + 7 * BIT + LAG <= s->done) { /* the idle after a station and its stop look like all kinds of things */
    int w;
    weigh(s, s->bh, s->next, NULL, &w);
    s->next += PAIR;
    if (w == W_ALPHA) s->over = 3;
    else if (!--s->over) forget(s);
  }
  if (!s->locked) return;
  if (s->now % 70 == 0) {                       /* somewhere else altogether: lost audio, or the wrong one was taken */
    int bt = (int)(s->next % PAIR), h1 = s->bh, d1 = 0;
    float m = 0, top = 0;
    for (int j = -8; j <= 8; j++) for (int i = s->bh ? -1 : 0; i < 2 && s->bh + i < NH; i++) m = fmaxf(m, s->track[s->bh + i][(bt + j + PAIR) % PAIR]);
    m += 4;
    for (int i = 0; i < NH; i++) for (int j = 0; j < PAIR; j++) {
      if (s->track[i][j] > m) { m = s->track[i][j]; h1 = i; d1 = (j - bt + PAIR + PAIR / 2) % PAIR - PAIR / 2; }
      if (s->ev[i][j] > top) top = s->ev[i][j];
    }
    s->bh = h1;
    s->next += d1;
    if (top <= 0) { gone(s); return; }
    int64_t k = s->next;
    int best = 0;
    for (int i = 0; i < NH; i++) {
      float p = power(s, i + 17, k) + power(s, i, k);
      s->tones[i] += 0.08f * (p - s->tones[i]);
      if (s->tones[i] > s->tones[best]) best = i;
    }
    float l = best ? s->tones[best - 1] : 0, u = best < NH - 1 ? s->tones[best + 1] : 0, c = s->tones[best], at = 10.0f * (best - NH / 2);
    if (l > 0 && u > 0 && 2 * c - l - u > 0) at += 5 * (u - l) / (2 * c - l - u);
    s->off = s->off == NOT_YET ? at : s->off + 0.1f * (at - s->off);
    float hi = power(s, s->bh + 17, k), lo = power(s, s->bh, k);
    int n = s->cnt[M(k + LOOK)] - s->cnt[M(k - LOOK > 0 ? k - LOOK : 0)];
    if (n > 60) { float no = s->far, a = (hi + lo) / n - 2 * no; if (a > 0.02f * no) s->db += 0.1f * (10 * log10f(a / no) - 14 - s->db); }
  }
  while (s->locked && s->next + REP + 7 * BIT + LAG <= s->done) {
    steer(s);
    character(s);
    s->next += PAIR;
    if (s->idle >= 3) { gone(s); s->over = 3; }
  }
}

void sitor_hear(sitor_rx *s, const float *x, int n) {
  double w = 2 * M_PI * s->centre / 12000;
  for (int i = 0; i < n; i++) {
    float re = x[i] * (float)cos(s->ph), im = -x[i] * (float)sin(s->ph);
    if ((s->ph += w) > 2 * M_PI) s->ph -= 2 * M_PI;
    s->fr[s->fp] = s->fr[s->fp + TAPS] = re;
    s->fi[s->fp] = s->fi[s->fp + TAPS] = im;
    if (++s->fp == TAPS) s->fp = 0;
    if (++s->fd < DEC) continue;
    s->fd = 0;
    float a = 0, b = 0;
    const float *r = s->fr + s->fp, *q = s->fi + s->fp;
    for (int k = 0; k < TAPS; k++) { a += s->h[k] * r[k]; b += s->h[k] * q[k]; }
    s->zr[s->zp] = a;
    s->zi[s->zp] = b;
    if (++s->zp == 20) s->zp = 0;
    s->yr[s->yp] = a;
    s->yi[s->yp] = b;
    if (++s->yp == 200) s->yp = 0;
    if ((s->half ^= 1)) continue;
    /* each tone's power over the last 10 ms: what started 10 ms ago */
    float v[NB + NG];
    for (int f = 0; f < NB + NG; f++) {
      float A = 0, B = 0;
      const float *c = s->rc[f], *d = s->rs[f];
      for (int k = 0, j = s->zp; k < 20; k++, j = j == 19 ? 0 : j + 1) { A += s->zr[j] * c[k] + s->zi[j] * d[k]; B += s->zi[j] * c[k] - s->zr[j] * d[k]; }
      v[f] = A * A + B * B;
    }
    int m = M(s->now);
    memcpy(s->e[m], v, NB * sizeof *v);
    float *g = v + NB;                          /* the middle one of the noise */
    for (int k = 1; k < NG; k++) { float y = g[k]; int j = k; while (j > 0 && g[j - 1] > y) { g[j] = g[j - 1]; j--; } g[j] = y; }
    s->g[m] = (g[NG / 2 - 1] + g[NG / 2]) / 2 / 0.69f;
    if (!s->quiet || s->g[m] < 4 * s->quiet) { for (int k = 0; k < NB; k++) s->run[k] += v[k]; s->runs++; }
    s->now++;
    m = M(s->now);
    for (int k = 0; k < NB; k++) s->sum[m][k] = s->run[k];
    s->cnt[m] = s->runs;
    millisecond(s);
  }
}

void sitor_flush(sitor_rx *s) {
  static const float hush[1200];
  for (int i = 0; i < 25 && s->locked; i++) sitor_hear(s, hush, 1200);
  gone(s);
}

sitor_state sitor_now(const sitor_rx *s) {
  sitor_state r = { s->locked, s->off == NOT_YET ? 0 : s->off, s->db, 0 };
  for (int i = 0; i < NH; i++) for (int j = 0; j < PAIR; j++) if (s->ev[i][j] > r.lead) r.lead = s->ev[i][j];
  r.lead = s->locked || r.lead > FOUND ? 1 : r.lead / FOUND;
  return r;
}

void sitor_reset(sitor_rx *s) {
  forget(s);
  s->locked = s->nheld = s->over = 0;
  s->now = s->done = 0;
  s->quiet = s->far = 0;
  s->runs = 0;
  memset(s->run, 0, sizeof s->run);
  memset(s->sum[0], 0, sizeof s->sum[0]);
  s->cnt[0] = 0;
}

sitor_rx *sitor_new(float centre, sitor_cb cb, void *u) {
  sitor_rx *s = calloc(1, sizeof *s);
  if (!s) return NULL;
  s->centre = centre;
  s->cb = cb;
  s->u = u;
  double sum = 0;
  for (int i = 0; i < TAPS; i++) {
    double t = i - (TAPS - 1) / 2.0, fc = 750.0 / 12000, w = 0.42 - 0.5 * cos(2 * M_PI * i / (TAPS - 1)) + 0.08 * cos(4 * M_PI * i / (TAPS - 1));
    sum += s->h[i] = (float)((t == 0 ? 2 * fc : sin(2 * M_PI * fc * t) / (M_PI * t)) * w);
  }
  for (int i = 0; i < TAPS; i++) s->h[i] /= (float)sum;
  for (int f = 0; f < NB + NG; f++) {
    int k = f - NB;
    double hz = f < NB ? 10 * (f - NH / 2) - 85 : (k & 1 ? 1 : -1) * (200 + 55 * (k / 2));
    for (int i = 0; i < 20; i++) { s->rc[f][i] = (float)cos(2 * M_PI * hz * i / FS); s->rs[f][i] = (float)sin(2 * M_PI * hz * i / FS); }
  }
  for (int w = 0; w < WORDS; w++) {
    for (int i = 0; i < 7; i++) s->sgn[w][i] = CODE[w][i] == 'B' ? 1 : -1;
    char two[16];
    memcpy(two, CODE[W_ALPHA], 7);
    memcpy(two + 7, CODE[W_ALPHA], 8);
    s->rot[w] = strstr(two, CODE[w]) != NULL;
  }
  sitor_reset(s);
  return s;
}
void sitor_free(sitor_rx *s) { free(s); }
