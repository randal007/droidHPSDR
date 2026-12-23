/*
 * band.c — a WSPR band for looking at the app: linked with deskHPSDR's radio simulator (tools/wspr/build.sh --band makes
 * build-android/wspr/bandsim, run like hpsdrsim -hermeslite2), it puts made-up beacons into the received samples, each in
 * some of the slots. Run it in its own network (unshare -rn): it answers discovery like a radio. GPL v3 or later.
 */
#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <time.h>
#include "wspr_encode.h"

static const struct { const char *call, *grid; int dbm; double hz, dt, db; int every, first; } B[] = {   /* db: in 2500 Hz */
  { "K1ABC", "FN42", 37, 1410, 0.1, -8, 1, 0 }, { "W9XYZ", "EN52", 23, 1432, -0.6, -14, 2, 0 }, { "G4XYZ", "IO91", 20, 1451, 0.3, -24, 2, 1 },
  { "JA1XYZ", "PM95", 33, 1463, 1.1, -17, 1, 0 }, { "ZL2ABC", "RE78", 23, 1481, 0.0, -25, 3, 0 }, { "VK3ABC", "QF22", 30, 1509, 0.4, -20, 2, 0 },
  { "DL1ABC", "JO62", 27, 1523, 0.2, -19, 1, 0 }, { "PY2ABC", "GG66", 37, 1541, 0.5, -22, 2, 1 }, { "KH6XYZ", "BL11", 10, 1559, -0.3, -15, 1, 0 },
  { "N5ABC", "EM12", 17, 1590, 0.1, -3, 2, 0 }, { "ZS6ABC", "KG33", 37, 1571, 0.0, -26, 1, 0 }, { "K7XYZ", "DN40", 23, 1444, 0.7, 2, 3, 1 },
};
enum { N = sizeof B / sizeof B[0] };
static uint8_t tones[N][162];
static double ph[N];
static int rate = 48000, nrx = 1;
static double wall(void) { struct timespec t; clock_gettime(CLOCK_REALTIME, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
__attribute__((constructor)) static void make(void) { for (int i = 0; i < N; i++) wspr_encode(B[i].call, B[i].grid, B[i].dbm, tones[i]); }

ssize_t __real_recvfrom(int, void *, size_t, int, struct sockaddr *, socklen_t *);
ssize_t __wrap_recvfrom(int s, void *b, size_t n, int f, struct sockaddr *a, socklen_t *l) {
  ssize_t r = __real_recvfrom(s, b, n, f, a, l);
  const uint8_t *p = b;
  if (r == 1032 && p[0] == 0xEF && p[1] == 0xFE && p[2] == 1 && p[3] == 2)
    for (int k = 0; k < 2; k++) { const uint8_t *c = p + 8 + k * 512; if (c[3] >> 1 == 0) { nrx = ((c[7] >> 3) & 7) + 1; rate = 48000 << (c[4] & 3); } }
  return r;
}
ssize_t __real_sendto(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
ssize_t __wrap_sendto(int s, const void *b, size_t n, int f, const struct sockaddr *a, socklen_t l) {
  static double t;                                      /* the samples' own clock, near the wall's */
  uint8_t *p = (uint8_t *)b;
  if (n != 1032 || p[0] != 0xEF || p[1] != 0xFE || p[3] != 6) return __real_sendto(s, b, n, f, a, l);
  if (fabs(wall() - t) > 0.1) t = wall();
  /* a matched antenna: the simulator's reverse power reads as SWR 7 */
  for (int fr = 0; fr < 2; fr++) { uint8_t *c = p + 8 + 512 * fr + 3; if ((c[0] & 0xF8) == 0x10) { int v = (c[1] << 8 | c[2]) / 8; c[1] = (uint8_t)(v >> 8); c[2] = (uint8_t)v; } }
  int sz = 6 * nrx + 2;
  double in = fmod(t, 120);
  long slot = (long)(t / 120);
  const double noise = 2e-5;                            /* RMS of the noise it makes itself, all of the bandwidth */
  for (int fr = 0; fr < 2; fr++) for (int i = 0; i < 504 / sz; i++, t += 1.0 / rate, in += 1.0 / rate) {
    double v = 0;                                       /* as audio on the carrier: USB hears it */
    for (int k = 0; k < N; k++) {
      double at = in - 1 - B[k].dt;
      if (slot % B[k].every != B[k].first || at < 0 || at >= 110.59) continue;
      ph[k] += 2 * M_PI * (B[k].hz + 12000.0 / 8192 * (tones[k][(int)(at * 12000 / 8192)] - 1.5)) / rate;
      if (ph[k] > 2 * M_PI) ph[k] -= 2 * M_PI;
      v += noise * sqrt(2 * 2500.0 / (rate / 2)) * pow(10, B[k].db / 20) * sin(ph[k]);
    }
    v += noise * sqrt(-2 * log((rand() + 1.0) / (RAND_MAX + 2.0))) * cos(2 * M_PI * rand() / RAND_MAX);
    uint8_t *q = p + 8 + 512 * fr + 8 + i * sz + 3;     /* HPSDR's order: Q, I; only the beacons and the noise, not the simulator's carriers */
    int x = (int)lrint(v * 8388607);
    q[0] = (uint8_t)(x >> 16); q[1] = (uint8_t)(x >> 8); q[2] = (uint8_t)x;
  }
  return __real_sendto(s, b, n, f, a, l);
}
