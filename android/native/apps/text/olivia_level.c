/* olivia_level.c — see olivia_level.h. GPL v3 or later. */
#include "olivia_level.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#define FS 8000
#define TAPS 601                               /* 60 Hz from all to nothing */
#define ROUNDS 3                               /* limited and filtered so often: the filter brings a part of the peaks back */
#define BLOCK 256
#define PEAK 0.76                              /* olivia_mod.c's, every mode (measured) */
#define LIMIT_DB 4.0                           /* 2: 21 W average of a 40 W peak, 4: 25.5, 6: 27, and more of it beside the signal */
#define LOOK 65                                /* the last limiter's window, odd */

typedef struct { float re[TAPS - 1 + BLOCK], im[TAPS - 1 + BLOCK]; } line;
static line *in;                               /* the filters' inputs: ROUNDS + 1 of them */
static float h[TAPS], win[LOOK];
static float zr[2 * LOOK], zi[2 * LOOK], need[2 * LOOK], low[2 * LOOK];   /* the last limiter's, twice over: no wrapping round inside a window */
static int at;
static double w0, down, up;

int olivia_level_delay(void) { return (ROUNDS + 1) * (TAPS / 2) + 2 * (LOOK / 2); }

void olivia_level_end(void) { free(in); in = NULL; }

int olivia_level_begin(double hz, double width) {
  olivia_level_end();
  in = calloc(ROUNDS + 1, sizeof(line));
  if (!in) return 0;
  double half = width / 2 + 25, sum = 0;      /* the outer tones are half a spacing inside the width */
  for (int i = 0; i < TAPS; i++) {
    int k = i - TAPS / 2;
    double w = 0.42 + 0.5 * cos(2 * M_PI * k / (TAPS - 1)) + 0.08 * cos(4 * M_PI * k / (TAPS - 1));
    h[i] = (float)(w * (k ? sin(2 * M_PI * half * k / FS) / (M_PI * k) : 2 * half / FS));
    sum += h[i];
  }
  for (int i = 0; i < TAPS; i++) h[i] /= (float)sum;
  sum = 0;
  for (int i = 0; i < LOOK; i++) sum += win[i] = (float)(0.5 - 0.5 * cos(2 * M_PI * (i + 1) / (LOOK + 1)));
  for (int i = 0; i < LOOK; i++) win[i] /= (float)sum;
  memset(zr, 0, sizeof zr);
  memset(zi, 0, sizeof zi);
  for (int i = 0; i < 2 * LOOK; i++) need[i] = low[i] = 1;
  at = 0;
  w0 = 2 * M_PI * hz / FS;
  down = 0;
  up = -w0 * olivia_level_delay();
  return 1;
}

static void filter(line *l, float *re, float *im, int n) {   /* the new samples are in the line behind the old ones */
  memset(re, 0, sizeof(float) * (size_t)n);
  memset(im, 0, sizeof(float) * (size_t)n);
  for (int k = 0; k < TAPS; k++) {             /* a tap over all samples: this the compiler does eight at a time */
    const float c = h[k], *a = l->re + k, *b = l->im + k;
    for (int i = 0; i < n; i++) re[i] += c * a[i];
    for (int i = 0; i < n; i++) im[i] += c * b[i];
  }
  memmove(l->re, l->re + n, sizeof(float) * (TAPS - 1));
  memmove(l->im, l->im + n, sizeof(float) * (TAPS - 1));
}

/* what's still over 1 after the last filter: turned down smoothly, beginning before it comes */
static void last(float *re, float *im) {
  float m = hypotf(*re, *im), g = 1, s = 0;
  zr[at] = zr[at + LOOK] = *re;
  zi[at] = zi[at + LOOK] = *im;
  need[at] = need[at + LOOK] = m > 1 ? 1 / m : 1;
  const float *p = need + at + 1;              /* the last LOOK of them, the oldest first (at + LOOK is the newest) */
  for (int i = 0; i < LOOK; i++) if (p[i] < g) g = p[i];
  low[at] = low[at + LOOK] = g;
  p = low + at + 1;
  for (int i = 0; i < LOOK; i++) s += win[i] * p[i];
  *re = zr[at + 1] * s;                        /* LOOK - 1 ago */
  *im = zi[at + 1] * s;
  at = (at + 1) % LOOK;
}

void olivia_level(float *x, int n) {
  const float gain = (float)(2 * pow(10, LIMIT_DB / 20) / PEAK);   /* 2: half of a real signal is at -hz, and filtered off */
  float re[BLOCK], im[BLOCK];
  for (; n > 0; x += BLOCK, n -= BLOCK) {
    int k = n < BLOCK ? n : BLOCK;
    for (int i = 0; i < k; i++, down += w0) { re[i] = x[i] * gain * (float)cos(down); im[i] = -x[i] * gain * (float)sin(down); }
    for (int r = 0; r <= ROUNDS; r++) {
      if (r) for (int i = 0; i < k; i++) { float m = hypotf(re[i], im[i]); if (m > 1) { re[i] /= m; im[i] /= m; } }
      memcpy(in[r].re + TAPS - 1, re, sizeof(float) * (size_t)k);
      memcpy(in[r].im + TAPS - 1, im, sizeof(float) * (size_t)k);
      filter(&in[r], re, im, k);
    }
    for (int i = 0; i < k; i++, up += w0) { last(&re[i], &im[i]); x[i] = (float)(re[i] * cos(up) - im[i] * sin(up)); }
    down = fmod(down, 2 * M_PI);
    up = fmod(up, 2 * M_PI);
  }
}
