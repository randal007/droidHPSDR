/*
 * sstv_tx.c — a picture as sound, a sample at a time at any rate (OpenX6100's encoder.c makes a whole file from a PNG, and has no
 * Scottie DX): the modes' published timing, as its decoder's. Every tone ends where the ideal clock says, fractions of a
 * sample carried on; the phase never jumps. GPL v3 or later.
 */
#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "sstv_app.h"

#define VIS_S 0.910
const sstv_kind sstv_modes[] = {
  { SSTV_MODE_ROBOT8_BW,  "r8",  "Robot 8",    160, 120, 2,  VIS_S,         0.0666666667 },
  { SSTV_MODE_ROBOT36,    "r36", "Robot 36",   320, 240, 8,  VIS_S,         0.150 },
  { SSTV_MODE_ROBOT72,    "r72", "Robot 72",   320, 240, 12, VIS_S,         0.300 },
  { SSTV_MODE_MARTIN_M1,  "m1",  "Martin M1",  320, 256, 44, VIS_S,         0.446446 },
  { SSTV_MODE_MARTIN_M2,  "m2",  "Martin M2",  320, 256, 40, VIS_S,         0.226798 },
  { SSTV_MODE_SCOTTIE_S1, "s1",  "Scottie S1", 320, 256, 60, VIS_S + 0.009, 0.428220 },
  { SSTV_MODE_SCOTTIE_S2, "s2",  "Scottie S2", 320, 256, 56, VIS_S + 0.009, 0.277692 },
  { SSTV_MODE_SCOTTIE_DX, "dx",  "Scottie DX", 320, 256, 76, VIS_S + 0.009, 1.050300 },
  { SSTV_MODE_UNKNOWN,    "",    "",           0,   0,   0,  0,             0 },
};
const sstv_kind *sstv_kind_of(sstv_mode_t m) {
  const sstv_kind *k = sstv_modes;
  while (k->mode && k->mode != m) k++;
  return k;
}
const sstv_kind *sstv_kind_by(const char *key) {
  const sstv_kind *k = sstv_modes;
  while (k->mode && strcmp(k->key, key)) k++;
  return k;
}

typedef struct { float hz, ms; } tone;
static tone *tones;
static int count, room, at, rate_;
static double t_end, phase;                    /* where tones[at] ends, in samples */
static long pos;

static void add(double hz, double ms) {
  if (count == room) {
    int r = room ? room * 2 : 4096;
    tone *t = realloc(tones, sizeof *t * (size_t)r);
    if (!t) { room = -1; return; }
    tones = t;
    room = r;
  }
  if (room > 0) tones[count++] = (tone){ (float)hz, (float)ms };
}
static void scan(const float *v, int n, double ms) { for (int i = 0; i < n; i++) add(1500 + 800.0 / 255 * v[i], ms / n); }
/* one line's plane: 0..2 = R, G, B; 3 = Y, 4 = R-Y, 5 = B-Y (full range, as the decoder's) */
static void plane(const uint8_t *q, int w, int what, float *o) {
  for (int i = 0; i < w; i++, q += 3) {
    double y = 0.299 * q[0] + 0.587 * q[1] + 0.114 * q[2];
    double v = what < 3 ? q[what] : what == 3 ? y : what == 4 ? (q[0] - y) / 1.402 + 128 : (q[2] - y) / 1.772 + 128;
    o[i] = (float)(v < 0 ? 0 : v > 255 ? 255 : v);
  }
}

/* MMSSTV's FSK ID (its OutputFSKID): 2100 Hz, then 6 bits a character, the lowest first, 22 ms each, 1900 Hz = 1 */
static void fsk(int c) { for (int i = 0; i < 6; i++) add(c >> i & 1 ? 1900 : 2100, 22); }
static void ident(const char *id) {
  if (!*id) return;
  int sum = 0;
  add(2100, 100);
  add(1900, 22);
  fsk(0x2a);
  for (const char *p = id; *p; p++) { int c = *p - 0x20; sum ^= c; fsk(c); }
  fsk(1);
  fsk(sum & 0x3f);
  add(2100, 100);
}
double sstv_seconds(const sstv_kind *k, const char *id) { return k->head + k->line * k->h + (*id ? 0.222 + 0.132 * (3 + (double)strlen(id)) : 0); }

int sstv_tx_make(const sstv_kind *k, const uint8_t *rgb, const char *id, int rate) {
  free(tones);
  tones = NULL;
  count = room = at = 0;
  pos = 0;
  phase = 0;
  rate_ = rate;
  int ones = 0;
  add(1900, 300); add(1200, 10); add(1900, 300); add(1200, 30);
  for (int i = 0; i < 7; i++) { int b = k->vis >> i & 1; ones += b; add(b ? 1100 : 1300, 30); }
  add(ones & 1 ? 1100 : 1300, 30); add(1200, 30);
  if (k->head > VIS_S) add(1200, 9);
  float a[320], b[320];
  for (int y = 0; y < k->h; y++) {
    const uint8_t *q = rgb + (size_t)y * k->w * 3;
#define SCAN(what, ms) (plane(q, k->w, what, a), scan(a, k->w, ms))
    switch (k->mode) {
      case SSTV_MODE_ROBOT8_BW: add(1200, 10); SCAN(3, k->line * 1000 - 10); break;
      case SSTV_MODE_ROBOT36: {                /* the colour of two lines together: R-Y with the even one, B-Y with the odd */
        add(1200, 9); add(1500, 3); SCAN(3, 88);
        add(y & 1 ? 2300 : 1500, 4.5); add(1900, 1.5);
        plane(q, k->w, y & 1 ? 5 : 4, a);
        plane(rgb + (size_t)(y ^ 1) * k->w * 3, k->w, y & 1 ? 5 : 4, b);
        for (int i = 0; i < k->w; i++) a[i] = (a[i] + b[i]) / 2;
        scan(a, k->w, 44);
        break;
      }
      case SSTV_MODE_ROBOT72:
        add(1200, 9); add(1500, 3); SCAN(3, 138); add(1500, 4.5); add(1900, 1.5); SCAN(4, 69); add(2300, 4.5); add(1500, 1.5); SCAN(5, 69);
        break;
      case SSTV_MODE_MARTIN_M1: case SSTV_MODE_MARTIN_M2: {
        double ch = k->mode == SSTV_MODE_MARTIN_M1 ? 146.432 : 73.216;
        add(1200, 4.862); add(1500, 0.572); SCAN(1, ch); add(1500, 0.572); SCAN(2, ch); add(1500, 0.572); SCAN(0, ch); add(1500, 0.572);
        break;
      }
      default: {
        double ch = k->mode == SSTV_MODE_SCOTTIE_S1 ? 138.240 : k->mode == SSTV_MODE_SCOTTIE_S2 ? 88.064 : 345.600;
        add(1500, 1.5); SCAN(1, ch); add(1500, 1.5); SCAN(2, ch); add(1200, 9); add(1500, 1.5); SCAN(0, ch);
      }
    }
  }
  ident(id);
  if (room <= 0) { count = 0; return 0; }
  t_end = tones[0].ms * rate / 1000;
  return 1;
}

int sstv_tx_next(float *x, int n) {
  int i = 0;
  for (; i < n; i++, pos++) {
    while (at < count && (double)pos >= t_end) if (++at < count) t_end += (double)tones[at].ms * rate_ / 1000;
    if (at >= count) break;
    x[i] = (float)sin(phase);
    phase += 2 * M_PI * tones[at].hz / rate_;
    if (phase > 2 * M_PI) phase -= 2 * M_PI;
  }
  if (i < n) { free(tones); tones = NULL; count = room = at = 0; }
  return i;
}
