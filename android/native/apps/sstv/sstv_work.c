/*
 * sstv_work.c — see sstv_app.h: the whole picture from its sound once it has all come, on a thread of its own (a second or
 * three on a phone), by OpenX6100's decoder and its two denoisers. GPL v3 or later.
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "sstv_app.h"
#include "sstv_denoise.h"
#include "sstv_dnn.h"
#include "syncgrid.h"

/* the neural denoiser's network (62 kB), built in: SSTV_MODEL is its path, from the build */
#define TEXT_(x) #x
#define TEXT(x) TEXT_(x)
__asm__(".section .rodata\n.balign 16\nsstv_model_a:\n.incbin \"" TEXT(SSTV_MODEL) "\"\nsstv_model_b:\n.previous");
extern const char sstv_model_a[] __attribute__((visibility("hidden"))), sstv_model_b[] __attribute__((visibility("hidden")));
FILE *sstv_model_open(const char *path, const char *how) { (void)path; (void)how; return fmemopen((void *)sstv_model_a, (size_t)(sstv_model_b - sstv_model_a), "rb"); }

/* Robot 36's and 72's last colour points run into the sync that follows (a green edge): they take the colour of the one before them */
void sstv_edge(sstv_mode_t m, uint8_t *row) {
  if (m != SSTV_MODE_ROBOT36 && m != SSTV_MODE_ROBOT72) return;
  const uint8_t *g = row + 312 * 3;
#define LUMA(q) (0.299 * (q)[0] + 0.587 * (q)[1] + 0.114 * (q)[2])
  double y = LUMA(g);
  for (int x = 313; x < 320; x++) {
    uint8_t *q = row + x * 3;
    double d = LUMA(q) - y;
    for (int c = 0; c < 3; c++) q[c] = (uint8_t)fmin(255, fmax(0, g[c] + d + 0.5));
  }
}

void sstv_free(sstv_pic *p) { if (!p) return; free(p->raw); free(p->clean); free(p); }

/* OpenX6100's rule: the network only works on a noisy picture; without memory for it, the classic one does */
static uint8_t *cleaned(const uint8_t *rgb, int w, int h, int rows, int how) {
  sstv_denoise_stats_t st;
  if (how == 2 && (sstv_denoise_measure(rgb, w, rows, &st) <= 0 || st.rows < 5)) return NULL;
  uint8_t *o = malloc((size_t)w * h * 3);
  if (!o) return NULL;
  memcpy(o, rgb, (size_t)w * h * 3);
  if (how == 2) {
    static sstv_dnn_t *net;                    /* one thread only */
    if (!net) net = sstv_dnn_load("");
    if (net && sstv_dnn_run(net, o, w, st.rows, 4) == 0) return o;
  }
  if (sstv_denoise(o, w, rows, &st) == 0) return o;
  free(o);
  return NULL;
}

int sstv_finish(sstv_pic *p, const float *x, long n, int clean, void (*step)(int)) {
  const sstv_kind *k = p->kind;
  uint8_t *rgb = calloc(320 * 256, 3);
  if (!rgb) return 0;
  step(1);
  if (p->forced) {
    long ev = 0;
    sstv_mode_t m = sstv_linesync_classify(x, n, k->mode, &ev);
    if (m != k->mode) p->looks = m;
  }
  sstv_info_t in;
  int rows = p->joined ? sstv_decode_cont_samples(x, n, k->mode, rgb, &in) : sstv_decode_samples(x, n, k->mode, rgb, &in);
  if (rows <= 0) { free(rgb); return 0; }
  int h = p->joined ? p->rows : k->h;
  if (p->rows < 1 || p->rows > k->h) p->rows = k->h;
  if (h < 1 || h > k->h) h = k->h;
  /* lines that never came (it was ended early) aren't noise to look at: black */
  if (!p->joined && p->rows < k->h) memset(rgb + (size_t)p->rows * k->w * 3, 0, (size_t)(k->h - p->rows) * k->w * 3);
  for (int y = 0; y < k->h; y++) sstv_edge(k->mode, rgb + (size_t)y * k->w * 3);
  p->raw = rgb;
  if (clean) { step(2); p->clean = cleaned(rgb, k->w, k->h, p->rows, clean); }
  return 1;
}
