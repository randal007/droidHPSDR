/*
 * hell_read.c — see hell.h. Hell is read by eye; this is for the callsigns and the log. It looks for the row of letters that explains
 * the ink best, letters of fldigi's fonts or blank columns one after another, in whichever font and wherever in our columns the
 * sender's begin (a Viterbi search over every sample of the picture: S[e] is how well the best text that ends at sample e fits). A
 * letter counts when it's clearly better than blank paper; what's only noise gives nothing. A clock that's off by up to half a
 * percent is followed a sample at a time. GPL v3 or later.
 */
#include "hell.h"

#include <math.h>
#include <string.h>

#include "hell_fonts.h"

#define R HELL_R
#define COLS 256                               /* how far back it can still change its mind; a power of two */
#define N (COLS * R)
#define NEAR 1024                              /* samples whose ink is still needed; a power of two */
#define HYP (2 * HELL_FONTS + 2)
#define WAIT 14                                /* columns until a letter is final */
#define COST 11.0f                             /* what a letter must be better than blank paper */
#define SWITCH 14.0f                           /* another font in the middle of a text */
#define SLIP 1.5f                              /* a sample to the side */

typedef struct { uint8_t c, n; uint16_t col[16]; float cost; } letter;
typedef struct { int n, zero; float rare; letter l[95]; } face;                   /* zero: its 0 and O are the same */
static face six;                               /* 7x7 as PSK-Hell 105 draws it */
static face faces[HELL_FONTS];
static const face *hyp[HYP];
static int times[HYP], hyps;

static float ink[NEAR], low[NEAR][128], high[NEAR][128];
static float S[HYP][N], best[N];
static uint8_t bestof[N];
static int16_t from[HYP][N];                   /* letter * 4 + slip + 1 (letter 0 = a blank column); -1 = nothing before; -2 - h: from font h */
static long e0, e1;                            /* samples from .. to */
static long done;                              /* letters up to here are out */
static long ph;
static int two = 1, behind;                    /* Duplo: a carrier's next column is two on, so it reads one column behind what it has */
static int ph_ok, any, before;                 /* before: the last letter */

static void cut(face *f, int font, int as_six) {
  f->n = f->zero = 0;
  f->rare = font == 0 || font == 4 ? 0 : 12;   /* 7x7 and Hell, fldigi's usual ones */
  for (int i = 1; i < 95; i++) {
    const hell_glyph *g = &hell_font[font][i];
    letter l = { .c = (uint8_t)(32 + i), .n = g->n };
    if (!g->n) continue;
    for (int c = 0; c < g->n; c++) l.col[c] = as_six ? hell_six(g->c[c]) : g->c[c];
    int same = 0;                              /* small letters drawn as capitals */
    for (int j = 0; j < f->n && !same; j++) if ((same = f->l[j].n == l.n && !memcmp(f->l[j].col, l.col, sizeof l.col)) && l.c == 'O') { f->zero = 1; f->l[j].c = 'O'; }
    if (same) continue;
    int c = l.c, plain = (c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z');
    l.cost = COST + (plain ? 0 : strchr(".,?/-=", c) ? 2 : 6);
    f->l[f->n++] = l;
  }
}

int hell_read_set(const hell_kind *k) {
  static int have;
  hyps = 0;
  two = hell_two(k);
  if (hell_picture(k)) return 0;
  if (!have) {
    for (int f = 0; f < HELL_FONTS; f++) cut(&faces[f], f, 0);
    cut(&six, 0, 1);
    have = 1;
  }
  if (k->dots == 6 || !strcmp(k->id, "fm105")) for (int m = 1; m <= 2; m++) { hyp[hyps] = &six; times[hyps++] = m; }
  if (k->dots != 6) for (int m = 1; m <= (k->cols > 30 ? 1 : 2); m++) for (int f = 0; f < HELL_FONTS; f++) { hyp[hyps] = &faces[f]; times[hyps++] = m; }
  hell_read_reset(0);
  return 1;
}

void hell_read_reset(long col) {
  e0 = e1 = done = col * R;
  ph_ok = 0;
  behind = 0;
  any = before = 0;
  memset(ink, 0, sizeof ink);
  memset(low, 0, sizeof low);
  memset(high, 0, sizeof high);
}

static inline int slot(long e) { return (int)(e % N); }
static inline float line_at(long p, uint16_t bits) { int i = (int)(p & (NEAR - 1)); return low[i][bits & 127] + high[i][bits >> 7]; }

/* sample r of a column that begins at p: past the end of ours it goes on in the next one of the same carrier */
static inline float ink_at(long p, int r) { return ink[(p + r + (p % R + r >= R ? (two - 1) * R : 0)) & (NEAR - 1)]; }

/* the tables for a column that begins at p: ink under any set of its lower and upper 7 dots */
static void table(long p) {
  int i = (int)(p & (NEAR - 1));
  float d[14];
  for (int r = 0; r < 14; r++) d[r] = ink_at(p, 2 * r) + ink_at(p, 2 * r + 1);
  low[i][0] = high[i][0] = 0;
  for (int b = 0; b < 7; b++) for (int j = 0; j < 1 << b; j++) {
    low[i][(1 << b) + j] = low[i][j] + d[b];
    high[i][(1 << b) + j] = high[i][j] + d[b + 7];
  }
}

static float slip(int h, long e, int *way) {   /* the best end at e or beside it */
  float v = S[h][slot(e)];
  *way = 0;
  if (e - 1 >= e0 && S[h][slot(e - 1)] - SLIP > v) { v = S[h][slot(e - 1)] - SLIP; *way = -1; }
  if (S[h][slot(e + 1)] - SLIP > v) { v = S[h][slot(e + 1)] - SLIP; *way = 1; }
  return v;
}

static void step(long e) {                     /* the picture up to, not with, sample e is there */
  int s = slot(e);
  best[s] = -1e9f;
  for (int h = 0; h < hyps; h++) {
    float v = -hyp[h]->rare;
    int f = -1;
    if (e - R >= e0) {
      int way;
      v = slip(h, e - R, &way);
      f = way + 1;
      float o = best[slot(e - R)] - SWITCH - hyp[h]->rare;
      if (o > v) { v = o; f = -2 - bestof[slot(e - R)]; }
      const face *a = hyp[h];
      int m = times[h];
      for (int j = 0; j < a->n; j++) {
        const letter *l = &a->l[j];
        long b = e - (long)(l->n * m + 1) * R; /* a blank column, then the letter */
        if (b < e0) continue;
        float g = -l->cost;
        long p = b + R;
        for (int c = 0; c < l->n; c++) for (int q = 0; q < m; q++, p += R) g += line_at(p, l->col[c]);
        if (g <= 0) continue;
        g += slip(h, b, &way);
        if (g > v) { v = g; f = (j + 1) * 4 + way + 1; }
      }
    }
    S[h][s] = v;
    from[h][s] = (int16_t)f;
    if (v > best[s]) { best[s] = v; bestof[s] = (uint8_t)h; }
  }
}

/* letters of the best text so far that end before `until` and aren't out yet */
static int trace(long until, hell_char *out, int max) {
  long e = e1;
  for (long i = e1 - 1; i > e1 - R && i > e0; i--) if (best[slot(i)] > best[slot(e)] + 0.01f) e = i;
  int h = bestof[slot(e)], n = 0;
  static struct { long b, e; int h, j; float g; } l[COLS];
  while (e > e0 && e > done && n < COLS) {
    int f = from[h][slot(e)];
    if (f == -1) break;
    if (f <= -2) { h = -2 - f; e -= R; continue; }
    int j = f / 4, way = f % 4 - 1;
    if (!j) { e += way - R; continue; }
    const letter *t = &hyp[h]->l[j - 1];
    long b = e - (long)(t->n * times[h] + 1) * R;
    if (e <= until && b >= done - R / 2) {
      l[n].b = b; l[n].e = e; l[n].h = h; l[n].j = j - 1;
      l[n++].g = S[h][slot(e)] - S[h][slot(b + way)] - (way ? -SLIP : 0) + t->cost;
    }
    e = b + way;
  }
  int m = 0;
  while (n-- && m < max - 1) {
    const letter *t = &hyp[l[n].h]->l[l[n].j];
    /* how much of the ink in its place it explains */
    float all = 0;
    if (e1 - l[n].b < NEAR - 2 * R) for (long p = l[n].b + R; p < l[n].e; p += R) for (int r = 0; r < R; r++) { float v = ink_at(p, r); if (v > 0) all += v; }
    int sure = all > 0 ? (int)(100 * l[n].g / all) : 60;
    if (sure < 0) sure = 0;
    if (sure > 100) sure = 100;
    long gap = l[n].b + R - done;
    if (any && gap >= 5 * R - R / 2) out[m++] = (hell_char){ ' ', done / R, (int)(gap / R), 100, 0, 0 };
    int c = t->c >= 'a' && t->c <= 'z' ? t->c - 32 : t->c, fits = sure >= 60 && l[n].g > 1.6f * COST;
    if (c == 'O' && hyp[l[n].h]->zero && before >= '0' && before <= '9') c = '0';
    before = gap >= 5 * R - R / 2 ? 0 : c;
    done = l[n].e;
    any = 1;
    if (fits) {
      long p = l[n].b % R;
      if (ph_ok) p += (ph - p + (ph >= p ? R / 2 : -R / 2)) / R * R;       /* the nearest to where it was */
      ph = p;
      ph_ok = 1;
    }
    out[m++] = (hell_char){ c, (l[n].b + R - ph) / R, t->n * times[l[n].h], sure, ph, fits };
  }
  return m;
}

int hell_read(const float *v, hell_char *out, int max) {
  if (!hyps) return 0;
  for (int r = 0; r < R; r++) {
    ink[(e1 + behind * R + r) & (NEAR - 1)] = v[r];
  }
  if (behind < two - 1) { behind++; return 0; }
  if (e1 == e0) for (int h = 0; h < hyps; h++) { S[h][slot(e1)] = -hyp[h]->rare; from[h][slot(e1)] = -1; best[slot(e1)] = 0; bestof[slot(e1)] = 0; }
  for (int r = 1; r <= R; r++) {
    long e = e1 + r;
    if (e - R >= e0) table(e - R);
    step(e);
  }
  e1 += R;
  if (e1 - e0 > N - 4 * R) e0 += R;
  if (e1 / R % 64 == 0) {                      /* the numbers stay small */
    float b = best[slot(e1)];
    for (int h = 0; h < hyps; h++) for (int i = 0; i < N; i++) S[h][i] -= b;
    for (int i = 0; i < N; i++) best[i] -= b;
  }
  int n = trace(e1 - WAIT * R, out, max);
  if (e1 - done > (COLS - 40) * R) done = e1 - (COLS - 40) * R;            /* a long pause */
  return n;
}

int hell_read_end(hell_char *out, int max) { return hyps && e1 > e0 ? trace(e1, out, max) : 0; }
