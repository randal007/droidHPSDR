/* wefax_image.c — see wefax_app.h: a whole chart straightened and cleaned. GPL v3 or later. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "wefax_app.h"
#include "wefax_pp.h"

/* the network (1.2 MB), built in: WEFAX_MODEL is its path, from the build */
#define TEXT_(x) #x
#define TEXT(x) TEXT_(x)
__asm__(".section .rodata\n.balign 16\nwefax_model_a:\n.incbin \"" TEXT(WEFAX_MODEL) "\"\nwefax_model_b:\n.previous");
extern const char wefax_model_a[] __attribute__((visibility("hidden"))), wefax_model_b[] __attribute__((visibility("hidden")));
FILE *wefax_model_open(const char *path, const char *how) { (void)path; (void)how; return fmemopen((void *)wefax_model_a, (size_t)(wefax_model_b - wefax_model_a), "rb"); }

int wf_clean(uint8_t *g, int w, int h, int threads) {
  wefax_pp_t *m = wefax_pp_load("");
  if (!m) return -1;
  wefax_pp_progress = 0;
  wefax_pp_cancel = 0;
  int r = wefax_pp_run(m, g, g, w, h, threads, 0);
  wefax_pp_free(m);
  return r;
}
int wf_clean_part(void) { return wefax_pp_progress; }
void wf_clean_stop(void) { wefax_pp_cancel = 1; }

static int wrap(int c) { c %= WF_W; return c < 0 ? c + WF_W : c; }

/* What stands upright adds up over the lines, once they are moved back by how they lean. First blocks of B lines are added up at coarse
 * leans (the blur inside a block stays under a point), then the blocks, finely. */
#define B 32
double wf_lean(const uint8_t *g, int rows, double near, double range, double *slant) {
  *slant = near;
  int nb = rows / B;
  if (nb < 1) return 0;
  double coarse = 1.0 / B, fine = 0.7 / rows;
  int nc = 2 * (int)ceil(range / coarse) + 1, nf = 2 * (int)ceil(range / fine) + 1;
  float *p = calloc((size_t)nc * nb * WF_W, sizeof *p), *q = malloc(sizeof(float) * WF_W), *e = malloc(sizeof *e * (size_t)nf);
  float *d = malloc(sizeof(float) * WF_W);
  if (!p || !q || !e || !d) { free(p); free(q); free(e); free(d); return 0; }
  double own = 0;
  for (int r = 0; r < nb * B; r++) {
    const uint8_t *s = g + (size_t)r * WF_W;
    double sum = 0;
    for (int c = 0; c < WF_W; c++) { d[c] = (float)s[wrap(c + 2)] - s[wrap(c - 2)]; sum += d[c] * d[c]; }
    float k = (float)(1 / sqrt(sum / WF_W + 900));       /* a noisy or a crowded line has no more say than another */
    for (int c = 0; c < WF_W; c++) { d[c] *= k; own += d[c] * d[c]; }
    for (int i = 0; i < nc; i++) {
      int sh = wrap((int)lround((near + (i - nc / 2) * coarse) * (r % B - B / 2)));
      float *o = p + ((size_t)i * nb + r / B) * WF_W;
      for (int c = 0, u = sh; c < WF_W; c++) { o[c] += d[u]; if (++u == WF_W) u = 0; }
    }
  }
  int top = 0;
  for (int i = 0; i < nf; i++) {
    double rel = (i - nf / 2) * fine, a = near + rel;
    int k = nc / 2 + (int)lround(rel / coarse);
    k = k < 0 ? 0 : k >= nc ? nc - 1 : k;
    memset(q, 0, sizeof(float) * WF_W);
    for (int b = 0; b < nb; b++) {
      const float *o = p + ((size_t)k * nb + b) * WF_W;
      int u = wrap((int)lround(a * (b * B + B / 2)));
      for (int c = 0; c < WF_W; c++) { q[c] += o[u]; if (++u == WF_W) u = 0; }
    }
    double sum = 0;
    for (int c = 0; c < WF_W; c++) { double v = fabsf(q[c]); if (v > 0) sum += v * v * v; }     /* a few strong lines rather than many weak ones */
    e[i] = (float)sum;
    if (e[i] > e[top]) top = i;
  }
  double mean = 0, num = 0, sum = 0;
  int n = 0;
  for (int i = 0; i < nf; i++) if (abs(i - top) > 12) { mean += e[i]; n++; }
  mean = n ? mean / n : 0;
  for (int i = top - 2; i <= top + 2; i++) if (i >= 0 && i < nf) { double w = e[i] - 0.5 * (mean + e[top]); if (w > 0) { num += w * i; sum += w; } }
  if (sum > 0) *slant = near + (num / sum - nf / 2) * fine;
  /* how much of the picture's height the best column fills, against what chance would give */
  double rel = (top - nf / 2) * fine, tall = 0, chance = sqrt(own / WF_W);
  int k = nc / 2 + (int)lround(rel / coarse);
  k = k < 0 ? 0 : k >= nc ? nc - 1 : k;
  memset(q, 0, sizeof(float) * WF_W);
  for (int b = 0; b < nb; b++) {
    const float *o = p + ((size_t)k * nb + b) * WF_W;
    int u = wrap((int)lround((near + rel) * (b * B + B / 2)));
    for (int c = 0; c < WF_W; c++) { q[c] += o[u]; if (++u == WF_W) u = 0; }
  }
  int at = 0;
  for (int c = 0; c < WF_W; c++) if (fabsf(q[c]) > tall) { tall = fabsf(q[c]); at = c; }
  double other = 0;                            /* a frame has two sides; a meridian that happens to stand up has none */
  for (int c = at + 30; c < at + WF_W - 30; c++) other = fmax(other, fabsf(q[c % WF_W]));
  free(p); free(q); free(e); free(d);
  return chance > 0 ? fmax(0, fmin(1, (tall / chance - 10) / 10)) * (other > 0.4 * tall ? 1 : 0.4) : 0;
}

double wf_seam(const uint8_t *g, int rows, double slant, double *shift) {
  *shift = 0;
  if (rows < 8) return 0;
  float ink[WF_W], jump[WF_W];
  int step = rows > 400 ? rows / 400 : 1, n = 0;
  memset(ink, 0, sizeof ink); memset(jump, 0, sizeof jump);
  double white = 0;
  { long h[256] = { 0 }, t = 0; for (long i = 0; i < (long)rows * WF_W; i += 97) { h[g[i]]++; t++; } long s = 0; int v = 255; while (v > 0 && (s += h[v]) < t / 4) v--; white = v; }
  for (int r = 0; r < rows; r += step, n++) {
    const uint8_t *s = g + (size_t)r * WF_W;
    int o = wrap((int)lround(slant * r));
    for (int c = 0, u = o; c < WF_W; c++) {
      double a = (s[wrap(u - 3)] + s[wrap(u - 2)] + s[wrap(u - 1)]) / 3.0, b = (s[u] + s[wrap(u + 1)] + s[wrap(u + 2)]) / 3.0;
      ink[c] += (float)fmax(0, white - (a + b) / 2);
      jump[c] += (float)fabs(a - b);
      if (++u == WF_W) u = 0;
    }
  }
  float low = 1e9f, mean = 0;
  for (int c = 0; c < WF_W; c++) { ink[c] /= (float)n; jump[c] /= (float)n; if (ink[c] < low) low = ink[c]; mean += ink[c] / WF_W; }
  float lim = low + 0.12f * (mean - low);
  /* the widest blank strip, but one with an edge on both sides: a cloud has none */
  float edge = 1;
  for (int c = 0; c < WF_W; c++) edge = fmaxf(edge, jump[c]);
  int run = 0;
  double best = 0, middle = 0, wide = 0;
  for (int c = 0; c < 2 * WF_W; c++) {
    if (ink[c % WF_W] <= lim) { run++; continue; }
    if (run >= 24 && run < WF_W) {
      float l = 0, r = 0;
      for (int i = -6; i <= 6; i++) { l = fmaxf(l, jump[wrap(c - run + i)]); r = fmaxf(r, jump[wrap(c + i)]); }
      double v = fmin(run, 90) * (0.1 + fmin(l, r) / edge);
      if (v > best) { best = v; middle = c - run / 2.0; wide = run; }
    }
    run = 0;
  }
  if (best > 0 && mean > low + 1) { *shift = wrap((int)lround(middle)); if (*shift > WF_W / 2) *shift -= WF_W; return wide >= 60 ? 1 : 0.6; }
  double m = 0;                                /* no margins: where neighbours have the least to do with one another */
  int top = 0;
  for (int c = 0; c < WF_W; c++) { m += jump[c] / WF_W; if (jump[c] > jump[top]) top = c; }
  double sd = 0;
  for (int c = 0; c < WF_W; c++) sd += (jump[c] - m) * (jump[c] - m) / WF_W;
  sd = sqrt(sd);
  *shift = top > WF_W / 2 ? top - WF_W : top;
  return sd > 0 && jump[top] > m + 6 * sd ? 0.5 : 0;
}

void wf_cut(const uint8_t *g, int rows, double shift, double slant, uint8_t *out) {
  long n = (long)rows * WF_W;
  for (int r = 0; r < rows; r++) {
    long a = (long)r * WF_W + lround(shift + slant * r);
    uint8_t *o = out + (size_t)r * WF_W;
    for (int c = 0; c < WF_W; c++, a++) o[c] = a >= 0 && a < n ? g[a] : 255;
  }
}

/* A finished chart, afterwards: near what it has, then wider and wider (a player whose clock is far off). */
double wf_straight(const uint8_t *g, int rows, int asked, double *slant, double *shift) {
  double k = *slant, best, to = k, a, least = asked ? 0.35 : 0.5;
  if ((best = wf_lean(g, rows, k, 0.06, &a)) >= 0.5) to = a;
  else if ((best = wf_lean(g, rows, 0, 0.6, &a)) >= least) to = a;
  else {
    best = 0;
    for (int i = -8; i <= 8; i++) {            /* so many tries: only if it's plain */
      double w = abs(i) < 2 ? 0 : wf_lean(g, rows, i * 0.5, 0.3, &a);
      if (w >= 0.8 && w > best) { best = w; to = a; }
    }
  }
  *slant = to;
  wf_seam(g, rows, to, shift);
  return best >= least ? best : 0;
}
