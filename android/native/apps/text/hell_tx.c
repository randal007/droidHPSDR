/*
 * hell_tx.c — see hell.h. 48 kHz. The columns come one at a time; what a dot becomes depends on the kind. Edges are rounded by two
 * running means (4 ms in all at Feld-Hell's speed, fldigi's soft edge), which keeps a keyed carrier's sidebands down.
 * The RSID is fldigi's (rsid.cxx, Encode()): Copyright (C) 2008-2012 Dave Freese W1HKJ, Stelios Bounanos M0GLD, after Patrick
 * Lindecker F6CTE. GPL v3 or later.
 */
#include "hell.h"

#include <math.h>
#include <string.h>

#include "hell_fonts.h"

#define FS 48000.0

int hell_glyph_cols(int font, int c, uint16_t *cols) {
  if (font < 0 || font >= HELL_FONTS || c < ' ' || c > '~') return 0;
  const hell_glyph *g = &hell_font[font][c - ' '];
  memcpy(cols, g->c, sizeof(uint16_t) * g->n);
  return g->n;
}
/* the pairs of dots from the bottom; the top one is always blank in the 7x7 font, which is the one it's meant for */
uint16_t hell_six(uint16_t c) {
  int d = 0, o = 0;
  for (int i = 0; i < 6; i++) if (c >> (2 * i) & 3) d |= 1 << i;
  for (int r = 0; r < 14; r++) if (d >> (r * 6 / 14) & 1) o |= 1 << r;
  return (uint16_t)o;
}

/* a running mean */
#define LONG 2048
typedef struct { double b[LONG], sum; int n, i; } mean;
static void mean_set(mean *m, double n, double v) {
  m->n = n < 1 ? 1 : n > LONG ? LONG : (int)lround(n);
  m->i = 0;
  for (int i = 0; i < m->n; i++) m->b[i] = v;
  m->sum = v * m->n;
}
static double mean_put(mean *m, double v) {
  m->sum += v - m->b[m->i];
  m->b[m->i] = v;
  if (++m->i == m->n) m->i = 0;
  return m->sum / m->n;
}

static const hell_kind *k;
static hell_send s;
static double hz;
static mean a1, a2, b1, b2;
static double pa, pb, tone[14];                /* phases */
static double left;                            /* of this dot, in samples */
static long told;                              /* samples of this over */
static int col, row, up2, ended;               /* the column on the air (Duplo: and the one beside it), the dot in it */
static int nx, have_nx;                        /* PSK, SEQ: the dot after it has to be known */
static double level;                           /* PSK: which way the phase is */
static int tail;
static int id[15], idn;                        /* the RSID; still to be sent */
static double part;

static void rsid(int code) {
  static const int SQ[256] = {                 /* products in the field of 16 */
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9,10,11,12,13,14,15, 0, 2, 4, 6, 8,10,12,14, 9,11,13,15, 1, 3, 5, 7,
    0, 3, 6, 5,12,15,10, 9, 1, 2, 7, 4,13,14,11, 8, 0, 4, 8,12, 9,13, 1, 5,11,15, 3, 7, 2, 6,10,14,
    0, 5,10,15,13, 8, 7, 2, 3, 6, 9,12,14,11, 4, 1, 0, 6,12,10, 1, 7,13,11, 2, 4,14, 8, 3, 5,15, 9,
    0, 7,14, 9, 5, 2,11,12,10,13, 4, 3,15, 8, 1, 6, 0, 8, 9, 1,11, 3, 2,10,15, 7, 6,14, 4,12,13, 5,
    0, 9,11, 2,15, 6, 4,13, 7,14,12, 5, 8, 1, 3,10, 0,10,13, 7, 3, 9,14, 4, 6,12,11, 1, 5,15, 8, 2,
    0,11,15, 4, 7,12, 8, 3,14, 5, 1,10, 9, 2, 6,13, 0,12, 1,13, 2,14, 3,15, 4, 8, 5, 9, 6,10, 7,11,
    0,13, 3,14, 6,11, 5, 8,12, 1,15, 2,10, 7, 9, 4, 0,14, 5,11,10, 4,15, 1,13, 3, 8, 6, 7, 9, 2,12,
    0,15, 7, 8,14, 1, 9, 6, 5,10, 2,13,11, 4,12, 3 };
  static const int IX[] = { 2, 4, 8, 9, 11, 15, 7, 14, 5, 10, 13, 3 };
  memset(id, 0, sizeof id);
  id[0] = code >> 8; id[1] = code >> 4 & 15; id[2] = code & 15;
  for (int i = 0; i < 12; i++) {
    for (int j = 14; j > 0; j--) id[j] = id[j - 1] ^ SQ[(id[j] << 4) + IX[i]];
    id[0] = SQ[(id[0] << 4) + IX[i]];
  }
}

void hell_tx_begin(const hell_kind *kind, const hell_send *send, double f, int with_id) {
  k = kind; s = *send; hz = f;
  double dot = FS / (k->cols * 14) * hell_two(k);         /* of the 14 */
  double edge = dot * 0.98 * (s.edge == 2 ? 0.25 : s.edge == 1 ? 0.5 : 1);   /* 4 ms in Feld-Hell */
  if (k->how == HELL_SEQ || k->how == HELL_CHORD) edge = FS / k->shift * 0.3;
  if (k->how == HELL_FM) edge = dot * 0.6;
  double idle = k->how == HELL_FM ? (s.reverse ? -1 : 1) : 0;
  mean_set(&a1, edge / 2, idle); mean_set(&a2, edge / 2, idle);
  mean_set(&b1, edge / 2, 0); mean_set(&b2, edge / 2, 0);
  pa = pb = 0;
  /* phases that keep fourteen tones together from adding up (Newman's) */
  for (int i = 0; i < 14; i++) tone[i] = M_PI * i * i / 14;
  left = 0;
  told = 0;
  col = up2 = 0; row = 99;
  ended = have_nx = 0;
  level = 1;
  tail = 0;
  idn = with_id && k->rsid ? 15 : 0;
  part = 0;
  if (idn) rsid(k->rsid);
}

static int fetch(int (*next)(void)) {
  int c = next();
  if (c < 0) ended = 1;
  return c < 0 ? 0 : c;
}
/* the next dot of PSK's and SEQ's columns: 1 black, 0 white; -1 = no more */
static int dot(int (*next)(void)) {
  if (row >= k->dots) {
    col = fetch(next);
    if (ended) return -1;
    row = 0;
    if (k->dots == 6) { int d = 0; for (int i = 0; i < 6; i++) if (col >> (i * 14 + 7) / 6 & 1) d |= 1 << i; col = d; }
    if (k->dots == 7) { int d = 0; for (int i = 0; i < 7; i++) if (col >> (2 * i) & 3) d |= 1 << i; col = d; }
  }
  int d = col >> row++ & 1;
  return k->how == HELL_PSK && s.reverse ? !d : d;
}

int hell_tx(float *x, int n, int (*next)(void)) {
  int i = 0;
  const double T = 2 * M_PI / FS, MAX = 0.98;
  while (i < n && idn) {                       /* 15 tones of 1024 / 11025 s, 11025 / 1024 Hz apart, the lowest 7 of them under the middle */
    long at = told++, each = 4458;             /* 48000 * 1024 / 11025 */
    int q = (int)(at / each);
    if (q >= 15) {                             /* and a moment's silence, as fldigi leaves */
      if (at >= 15 * each + 4800) { idn = 0; told = 0; pa = 0; break; }
      x[i++] = 0;
      continue;
    }
    pa += T * (hz + (id[q] - 7) * 11025.0 / 1024);
    double e = at < 240 ? at / 240.0 : at > 15 * each - 240 ? (15 * each - at) / 240.0 : 1;
    x[i++] = (float)(MAX * e * sin(pa));
  }
  double per = FS / (k->cols * k->dots) * hell_two(k);
  switch (k->how) {
    case HELL_AM: case HELL_DUPLO:
      while (i < n) {
        if (left <= 0) {
          if (++row >= 14) {
            row = 0;
            col = ended ? 0 : fetch(next);
            up2 = 0;
            if (k->how == HELL_DUPLO && !ended) up2 = fetch(next);
            if (ended && !col && !up2 && tail++ >= 1) return i;
          }
          left += per;
        }
        left--;
        double a = mean_put(&a2, mean_put(&a1, col >> row & 1));
        if (k->how == HELL_AM) { pa += T * hz; x[i++] = (float)(MAX * a * sin(pa)); }
        else {
          double b = mean_put(&b2, mean_put(&b1, up2 >> row & 1)), d = (s.reverse ? -1 : 1) * k->shift / 2;
          pa += T * (hz - d); pb += T * (hz + d);
          x[i++] = (float)(MAX / 2 * (a * sin(pa) + b * sin(pb)));
        }
      }
      return i;
    case HELL_FM:
      while (i < n) {
        if (left <= 0) {
          if (++row >= 14) { row = 0; col = ended ? 0 : fetch(next); if (ended && tail++ >= 1) return i; }
          left += per;
        }
        left--;
        double w = (col >> row & 1 ? -1 : 1) * (s.reverse ? -1 : 1);
        pa += T * (hz + mean_put(&a2, mean_put(&a1, w)) * k->shift / 2);
        double e = told < 480 ? told / 480.0 : 1;
        if (ended) { double z = (14 - row) * per + left - per; if (z < 480) e = z < 0 ? 0 : z / 480; }
        told++;
        x[i++] = (float)(MAX * e * sin(pa));
      }
      return i;
    case HELL_PSK:
      /* A white dot begins with the phase turned round, its strength going through nothing there as half a sine; a black one goes
       * straight on from the dot before (ZL1BPU). */
      while (i < n) {
        if (left <= 0) {
          if (!have_nx) { nx = dot(next); have_nx = 1; if (nx < 0) return i; }
          if (tail) return i;
          up2 = nx;                            /* this dot */
          nx = dot(next);
          if (nx < 0) { nx = 0; tail = 1; }    /* the last: down to nothing */
          if (!up2) level = -level;
          left += per;
          part = left;
        }
        double u = 1 - left / part, e = 1;
        left--;
        if (u < 0.5 ? !up2 || told < per / 2 : !nx) e = sin(M_PI * u);
        told++;
        pa += T * hz;
        x[i++] = (float)(MAX * level * e * sin(pa));
      }
      return i;
    case HELL_SEQ:
      /* a tone a row, from the bottom; a white dot is passed in under half the time, so letters keep their shape and don't lean over */
      while (i < n) {
        if (left <= 0) {
          int d = dot(next);
          if (d < 0) { if (tail++ >= 3) return i; d = 0; }
          up2 = d;
          left += FS / k->shift * (d ? 1 : 0.4);
          if (d) level = (s.reverse ? -1 : 1) * (row - 4);
        }
        left--;
        double a = mean_put(&a2, mean_put(&a1, up2));
        pa += T * (hz + mean_put(&b2, mean_put(&b1, level)) * k->shift);
        x[i++] = (float)(MAX * a * sin(pa));
      }
      return i;
    case HELL_CHORD: {
      static mean m[14];
      if (!told) for (int r = 0; r < 14; r++) mean_set(&m[r], FS / k->shift * 0.5, 0);
      while (i < n) {
        if (left <= 0) {
          col = ended ? 0 : fetch(next);
          if (ended && tail++ >= 2) return i;
          left += FS / k->shift;
        }
        left--;
        told++;
        double v = 0;
        for (int r = 0; r < 14; r++) {
          tone[r] += T * (hz + (s.reverse ? -1 : 1) * (r - 6.5) * k->shift);
          v += mean_put(&m[r], col >> r & 1) * sin(tone[r]);
        }
        v *= 1 / 6.5;                          /* tones that stand up together: ten rows are seldom all black, and then for a moment */
        x[i++] = (float)(v > MAX ? MAX : v < -MAX ? -MAX : v);
      }
      return i;
    }
  }
  return i;
}
