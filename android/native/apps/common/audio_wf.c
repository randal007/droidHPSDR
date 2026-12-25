/*
 * audio_wf.c — the apps' audio waterfall (audio_wf.h). A 2048-point Hann FFT every 960 samples (80 ms) of the
 * 12 kHz sound; each row the first 512 bins in dB. Zoomed in: 8192 samples (0.68 s, a WSPR tone's
 * length) in a 16384-point FFT, its bins from 1312.5 Hz up. kiss_fftr comes with ft8_lib (third_party/ft8-qmx).
 * GPL v3 or later.
 */
#include "audio_wf.h"

#include <math.h>
#include <pthread.h>
#include <string.h>

#include "fft/kiss_fftr.h"

#define N 2048
#define ZN 16384
#define ZLEN 8192
#define ZFIRST 1792               /* 1312.5 Hz */
#define HOP 960                   /* 12.5 rows a second (it was 6: too coarse, Randal 2026-12-23); the screen slides between them */

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static float buf[ZLEN];
static int sending;           /* the rows are our own signal's */
static double loudest;        /* its strongest bin so far, dB */
static double quiet = 60;     /* the receiver's noise, as a level: the quietest third, smoothed */
static int have;              /* samples in buf */
static double buf_t0;         /* time of buf[0] */
static int zoom;              /* the narrow rows */
static struct { kiss_fftr_cfg cfg; float win[ZLEN]; double wsum; } way[2];   /* [zoom] */
static kiss_fft_cpx spec[ZN / 2 + 1];
static uint8_t rows[AWF_KEEP][AWF_BINS];
static double row_t[AWF_KEEP];
static uint64_t made;         /* rows ever made */

static int len(void) { return zoom ? ZLEN : N; }

static void setup(void) {
  if (way[zoom].cfg) return;
  way[zoom].cfg = kiss_fftr_alloc(zoom ? ZN : N, 0, NULL, NULL);
  way[zoom].wsum = 0;
  for (int i = 0; i < len(); i++) {
    way[zoom].win[i] = (float)(0.5 - 0.5 * cos(2 * M_PI * i / len()));
    way[zoom].wsum += way[zoom].win[i] * way[zoom].win[i];
  }
}

void awf_zoom(int v) {
  pthread_mutex_lock(&lock);
  if (zoom != !!v) { zoom = !!v; have = 0; }
  pthread_mutex_unlock(&lock);
}

void awf_reset(void) {
  pthread_mutex_lock(&lock);
  if (!sending) have = 0;
  pthread_mutex_unlock(&lock);
}

static void one_row(void) {
  static float x[ZN];           /* the end of it stays 0 */
  int l = len(), first = zoom ? ZFIRST : 0;
  for (int i = 0; i < l; i++) x[i] = buf[i] * way[zoom].win[i];
  kiss_fftr(way[zoom].cfg, x, spec);
  uint8_t *r = rows[made % AWF_KEEP];
  double dbs[AWF_BINS], most = -200;
  for (int b = 0; b < AWF_BINS; b++) {
    double p = (double)spec[first + b].r * spec[first + b].r + (double)spec[first + b].i * spec[first + b].i;
    dbs[b] = 10 * log10(p / (way[zoom].wsum * l) + 1e-30);   /* a full-scale sine's bin about 0 dB */
    if (dbs[b] > most) most = dbs[b];
  }
  if (sending && most > loudest) loudest = most;
  for (int b = 0; b < AWF_BINS; b++) {
    double v = sending ? fmax(quiet, quiet + 80 + (dbs[b] - loudest) * 2) : (dbs[b] + 120) * 2;
    r[b] = v < 0 ? 0 : v > 255 ? 255 : (uint8_t)v;
  }
  if (!sending) {
    int hist[256] = { 0 }, acc = 0, q = 0;
    for (int b = 20; b < AWF_BINS; b++) hist[r[b]]++;
    while (q < 255 && (acc += hist[q]) < (AWF_BINS - 20) / 3) q++;
    quiet += fabs(q - quiet) > 24 ? q - quiet : 0.1 * (q - quiet);
  }
  double t = buf_t0 + l / 2.0 / AWF_RATE;   /* the middle of what it looked at */
  row_t[made % AWF_KEEP] = zoom ? -t : t;
  made++;
}

static void push(const float *x, int n, double t0) {   /* locked */
  setup();
  if (way[zoom].cfg) {
    int l = len();
    for (int i = 0; i < n; i++) {
      if (have == 0) buf_t0 = t0 + (double)i / AWF_RATE;
      buf[have++] = x[i];
      if (have == l) {
        one_row();
        memmove(buf, buf + HOP, (size_t)(l - HOP) * sizeof buf[0]);
        have = l - HOP;
        buf_t0 += (double)HOP / AWF_RATE;
      }
    }
  }
}

void awf_push(const float *x, int n, double t0) {
  pthread_mutex_lock(&lock);
  if (!sending) push(x, n, t0);
  pthread_mutex_unlock(&lock);
}

void awf_tx(const float *x, int n, double t0) {
  pthread_mutex_lock(&lock);
  if (!sending) { sending = 1; have = 0; loudest = -30; }
  push(x, n, t0);
  pthread_mutex_unlock(&lock);
}

void awf_tx_end(void) {
  pthread_mutex_lock(&lock);
  if (sending) { sending = 0; have = 0; }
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
