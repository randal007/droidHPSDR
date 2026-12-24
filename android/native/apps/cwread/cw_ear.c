/* cw_ear.c — see cw_ear.h. GPL v3 or later. */
#include "cw_ear.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "fft/kiss_fftr.h"

#define WIN (CWE_HOP * 4)       /* 40 ms */

cw_ear *cwe_new(void) {
  cw_ear *e = calloc(1, sizeof *e);
  if (!e) return NULL;
  if (!(e->fft = kiss_fftr_alloc(CWE_FFT, 0, NULL, NULL))) { free(e); return NULL; }
  double s = 0;
  for (int i = 0; i < WIN; i++) { double a = 2 * M_PI * i / WIN; s += e->win[i] = (float)(0.42 - 0.5 * cos(a) + 0.08 * cos(2 * a)); }
  for (int i = 0; i < WIN; i++) e->win[i] /= (float)s;
  return e;
}
void cwe_free(cw_ear *e) { if (e) { kiss_fftr_free(e->fft); free(e); } }
void cwe_reset(cw_ear *e) { e->n = e->rows = 0; memset(e->x, 0, sizeof e->x); }

void cwe_add(cw_ear *e, const float *x, int n) {
  float in[CWE_FFT];
  kiss_fft_cpx o[CWE_FFT / 2 + 1];
  for (int i = 0; i < n; i++) {
    e->x[e->n++ % CWE_KEEP] = isfinite(x[i]) ? x[i] : 0;
    if (e->n < e->rows * CWE_HOP + WIN / 2) continue;
    memset(in, 0, sizeof in);
    long a = e->rows * CWE_HOP - WIN / 2;
    for (int k = 0; k < WIN; k++) if (a + k >= 0) in[k] = e->x[(a + k) % CWE_KEEP] * e->win[k];
    kiss_fftr(e->fft, in, o);
    float *r = e->db[e->rows++ % CWE_ROWS];
    for (int b = 0; b < CWE_BINS; b++) r[b] = 10 * log10f(o[b].r * o[b].r + o[b].i * o[b].i + 1e-14f);
  }
}

float cwe_nth(float *v, int n, int k) {
  int a = 0, b = n - 1;
  while (a < b) {
    float p = v[(a + b) / 2];
    int i = a, j = b;
    while (i <= j) {
      while (v[i] < p) i++;
      while (v[j] > p) j--;
      if (i <= j) { float t = v[i]; v[i] = v[j]; v[j] = t; i++; j--; }
    }
    if (k <= j) b = j; else if (k >= i) a = i; else break;
  }
  return v[k];
}

#define SPAN 600                /* 6 s */
static float level(const cw_ear *e, float hz, long from, int n, float *to) {      /* the rows at hz, without their mean; returns what 15 % of them are above */
  float b = hz / CWE_BINHZ, m = 0, s[SPAN];
  int k = (int)b;
  b -= k;
  for (int i = 0; i < n; i++) { const float *r = e->db[(from + i) % CWE_ROWS]; m += to[i] = r[k] + b * (r[k + 1] - r[k]); }
  memcpy(s, to, sizeof(float) * (size_t)n);
  m /= n;
  for (int i = 0; i < n; i++) to[i] -= m;
  return cwe_nth(s, n, n * 85 / 100);
}
int cwe_shift_keyed(const cw_ear *e, float hz, long at) {
  static const float AWAY[] = {75, 100, 125, 150, 170, 200, 240, 300, 360, 425, 480};
  int n = e->rows < SPAN ? (int)e->rows : SPAN, m = 0;
  long from = at / CWE_HOP - n / 2;
  if (from > e->rows - n) from = e->rows - n;
  if (from < 0) from = 0;
  if (from < e->rows - CWE_ROWS) from = e->rows - CWE_ROWS;
  if (n < SPAN / 2) return 0;                                  /* not yet */
  float own[SPAN], v[SPAN], c[22], low = 1, top = level(e, hz, from, n, own), ss = 1e-6f;
  for (int i = 0; i < n; i++) ss += own[i] * own[i];
  float high = hz + 480 > 1500 ? hz + 480 : 1500;
  if (high > (CWE_BINS - 2) * CWE_BINHZ) high = (CWE_BINS - 2) * CWE_BINHZ;
  for (int k = 0; k < 22; k++) {
    float f = hz + (k & 1 ? -AWAY[k / 2] : AWAY[k / 2]), vv = 1e-6f, sv = 0;
    if (f <= 150 || f >= high) continue;
    float t = level(e, f, from, n, v);
    for (int i = 0; i < n; i++) { vv += v[i] * v[i]; sv += v[i] * own[i]; }
    c[m] = sv / sqrtf(vv * ss);
    if (t > top - 12 && c[m] < low) low = c[m];
    m++;
  }
  return m > 3 && low < -0.7f && cwe_nth(c, m, m / 2) > -0.35f;
}
