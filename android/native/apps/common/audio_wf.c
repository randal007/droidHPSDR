/*
 * audio_wf.c — the apps' audio waterfall (audio_wf.h). A 2048-point Hann FFT every 960 samples (80 ms) of the
 * 12 kHz sound; each row the first 512 bins in dB. kiss_fftr comes with ft8_lib (third_party/ft8-qmx).
 * GPL v3 or later.
 */
#include "audio_wf.h"

#include <math.h>
#include <pthread.h>
#include <string.h>

#include "fft/kiss_fftr.h"

#define N 2048
#define HOP 960                   /* 12.5 rows a second (it was 6: too coarse, Randal 2026-12-23); the screen slides between them */

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static float buf[N];
static int have;              /* samples in buf */
static double buf_t0;         /* time of buf[0] */
static float win[N];
static double wsum;
static kiss_fftr_cfg cfg;
static kiss_fft_cpx spec[N / 2 + 1];
static uint8_t rows[AWF_KEEP][AWF_BINS];
static double row_t[AWF_KEEP];
static uint64_t made;         /* rows ever made */

static void setup(void) {
  if (cfg) return;
  cfg = kiss_fftr_alloc(N, 0, NULL, NULL);
  wsum = 0;
  for (int i = 0; i < N; i++) {
    win[i] = (float)(0.5 - 0.5 * cos(2 * M_PI * i / N));
    wsum += win[i] * win[i];
  }
}

void awf_reset(void) {
  pthread_mutex_lock(&lock);
  have = 0;
  pthread_mutex_unlock(&lock);
}

static void one_row(void) {
  static float x[N];
  for (int i = 0; i < N; i++) x[i] = buf[i] * win[i];
  kiss_fftr(cfg, x, spec);
  uint8_t *r = rows[made % AWF_KEEP];
  for (int b = 0; b < AWF_BINS; b++) {
    double p = (double)spec[b].r * spec[b].r + (double)spec[b].i * spec[b].i;
    double db = 10 * log10(p / (wsum * N) + 1e-30);   /* a full-scale sine's bin about 0 dB */
    double v = (db + 120) * 2;
    r[b] = v < 0 ? 0 : v > 255 ? 255 : (uint8_t)v;
  }
  row_t[made % AWF_KEEP] = buf_t0 + N / 2.0 / AWF_RATE;   /* the middle of what it looked at */
  made++;
}

void awf_push(const float *x, int n, double t0) {
  pthread_mutex_lock(&lock);
  setup();
  if (cfg) {
    for (int i = 0; i < n; i++) {
      if (have == 0) buf_t0 = t0 + (double)i / AWF_RATE;
      buf[have++] = x[i];
      if (have == N) {
        one_row();
        memmove(buf, buf + HOP, (N - HOP) * sizeof buf[0]);
        have = N - HOP;
        buf_t0 += (double)HOP / AWF_RATE;
      }
    }
  }
  pthread_mutex_unlock(&lock);
}

uint64_t awf_newest(void) {
  pthread_mutex_lock(&lock);
  uint64_t n = made;
  pthread_mutex_unlock(&lock);
  return n;
}

int awf_rows(uint64_t after, uint8_t *out, double *times, int max, uint64_t *last) {
  pthread_mutex_lock(&lock);
  uint64_t first = made > AWF_KEEP ? made - AWF_KEEP + 1 : 1;
  if (after + 1 > first) first = after + 1;
  int k = 0;
  *last = after;
  for (uint64_t r = first; r <= made && k < max; r++, k++) {
    memcpy(out + (size_t)k * AWF_BINS, rows[(r - 1) % AWF_KEEP], AWF_BINS);
    if (times) times[k] = row_t[(r - 1) % AWF_KEEP];
    *last = r;
  }
  pthread_mutex_unlock(&lock);
  return k;
}

int awf_pack(uint64_t *last, uint8_t *out, int cap) {
  static uint8_t r[AWF_KEEP * AWF_BINS];
  static double t[AWF_KEEP];
  static pthread_mutex_t pl = PTHREAD_MUTEX_INITIALIZER;   /* r and t: the phone's bridge and the server's link */
  int max = cap / AWF_PACKED;
  if (max > AWF_KEEP) max = AWF_KEEP;
  if (max <= 0) return 0;
  pthread_mutex_lock(&pl);
  int k = awf_rows(*last, r, t, max, last);
  for (int i = 0; i < k; i++) {
    memcpy(out + (size_t)i * AWF_PACKED, &t[i], 8);   /* arm64 and x86-64 are both little-endian */
    memcpy(out + (size_t)i * AWF_PACKED + 8, r + (size_t)i * AWF_BINS, AWF_BINS);
  }
  pthread_mutex_unlock(&pl);
  return k * AWF_PACKED;
}
