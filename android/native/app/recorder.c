/*
 * recorder.c — see recorder.h. A ring with one writer and one reader; 48 to 24 kHz through a low-pass (cut at 10.5 kHz: ESSB, AM and FM fit).
 * GPL v3 or later.
 */
#include "recorder.h"

#include <math.h>
#include <pthread.h>
#include <stdatomic.h>

#define RING (REC_RATE * 8)                    /* 8 s: the phone may be busy */
#define TAPS 71
static short ring[RING];
static atomic_uint in_n, out_n, lost;
static atomic_int on, afresh, playing;
static _Atomic float gain = 1;
static float taps[TAPS], hist[TAPS];
static int hpos, odd;

static void make(void) {
  double sum = 0;
  for (int i = 0; i < TAPS; i++) {
    double k = i - (TAPS - 1) / 2.0, fc = 10500.0 / 48000.0;
    double s = k == 0 ? 2 * fc : sin(2 * M_PI * fc * k) / (M_PI * k);
    taps[i] = (float)(s * (0.42 - 0.5 * cos(2 * M_PI * i / (TAPS - 1)) + 0.08 * cos(4 * M_PI * i / (TAPS - 1))));
    sum += taps[i];
  }
  for (int i = 0; i < TAPS; i++) taps[i] /= (float)sum;
}

void rec_on(int o) {
  static pthread_once_t once = PTHREAD_ONCE_INIT;
  pthread_once(&once, make);
  if (o && !atomic_load(&on)) { atomic_store(&out_n, atomic_load(&in_n)); atomic_store(&lost, 0); atomic_store(&afresh, 1); }
  atomic_store(&on, o != 0);
}
void rec_gain(float g) { atomic_store(&gain, g); }
void rec_play(int o) { atomic_store(&playing, o != 0); }
int rec_playing(void) { return atomic_load(&playing); }
int rec_is_on(void) { return atomic_load(&on); }
unsigned rec_lost(void) { return atomic_load(&lost); }

void rec_feed(const float *x, int n) {
  if (!atomic_load(&on)) return;
  if (atomic_exchange(&afresh, 0)) { for (int i = 0; i < TAPS; i++) hist[i] = 0; hpos = odd = 0; }
  unsigned in = atomic_load(&in_n);
  float g = atomic_load(&gain) * 32767.f;
  for (int i = 0; i < n; i++) {
    hist[hpos] = x[i];
    hpos = (hpos + 1) % TAPS;
    if ((odd ^= 1)) continue;
    if (in - atomic_load(&out_n) >= RING) { atomic_fetch_add(&lost, 1); continue; }
    float a = 0;
    for (int k = 0; k < TAPS; k++) a += taps[k] * hist[(hpos + k) % TAPS];
    a *= g;
    ring[in % RING] = (short)(a > 32767.f ? 32767.f : a < -32768.f ? -32768.f : a);
    in++;
  }
  atomic_store(&in_n, in);
}

int rec_take(short *out, int max) {
  unsigned a = atomic_load(&out_n), b = atomic_load(&in_n);
  int n = (int)(b - a) < max ? (int)(b - a) : max;
  for (int i = 0; i < n; i++) out[i] = ring[(a + (unsigned)i) % RING];
  atomic_store(&out_n, a + (unsigned)n);
  return n;
}
