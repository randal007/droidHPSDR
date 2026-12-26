/*
 * band.c — a band for the newer apps: linked with deskHPSDR's radio simulator (tools/apps/build.sh makes build-android/apps/bandsim,
 * run like hpsdrsim -hermeslite2), it plays a sound file into the received samples as a USB signal on the dial, again and again,
 * with noise. APPBAND: the file, 48 kHz mono 32-bit float; APPBAND_DB: its RMS over the noise in 2500 Hz (default 10);
 * APPBAND_HZ: the dial it stays on (without: on whatever the radio is tuned to).
 * Or a whole band: APPIQ: a file of I and Q (32-bit float, 192 kHz, noise and all), APPIQ_HZ: its middle, Hz; the dial moves over it
 * (tools/finder/build.sh --band makes one).
 * Run it in its own network (unshare -rn): it answers discovery like a radio. GPL v3 or later.
 */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <time.h>

static float *wav;
static long wn;
static double gain;
static int rate = 48000, nrx = 1;
static float *iq;
static long iqn;
static double iq_hz, dial;
static double wall(void) { struct timespec t; clock_gettime(CLOCK_REALTIME, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
#define NOISE 2e-5                             /* RMS of the noise it makes itself, all of the bandwidth */
__attribute__((constructor)) static void load(void) {
  FILE *g = getenv("APPIQ") ? fopen(getenv("APPIQ"), "rb") : NULL;
  if (g) {
    fseek(g, 0, SEEK_END); iqn = ftell(g) / 8; rewind(g);
    iq = malloc((size_t)iqn * 8);
    if (fread(iq, 8, (size_t)iqn, g) != (size_t)iqn) iqn = 0;
    fclose(g);
    iq_hz = dial = getenv("APPIQ_HZ") ? atof(getenv("APPIQ_HZ")) : 14080000;
  }
  FILE *f = getenv("APPBAND") ? fopen(getenv("APPBAND"), "rb") : NULL;
  if (!f) return;
  fseek(f, 0, SEEK_END);
  wn = ftell(f) / 4;
  rewind(f);
  wav = malloc((size_t)wn * 4);
  if (fread(wav, 4, (size_t)wn, f) != (size_t)wn) wn = 0;
  fclose(f);
  double p = 0;
  long k = 0;
  for (long i = 0; i < wn; i++) if (wav[i] != 0) { p += wav[i] * wav[i]; k++; }
  gain = k ? pow(10, (getenv("APPBAND_DB") ? atof(getenv("APPBAND_DB")) : 10) / 20) / sqrt(p / k) : 0;
}

ssize_t __real_recvfrom(int, void *, size_t, int, struct sockaddr *, socklen_t *);
ssize_t __wrap_recvfrom(int s, void *b, size_t n, int f, struct sockaddr *a, socklen_t *l) {
  ssize_t r = __real_recvfrom(s, b, n, f, a, l);
  const uint8_t *p = b;
  if (r == 1032 && p[0] == 0xEF && p[1] == 0xFE && p[2] == 1 && p[3] == 2)
    for (int k = 0; k < 2; k++) { const uint8_t *c = p + 8 + k * 512; if (c[3] >> 1 == 0) { nrx = ((c[7] >> 3) & 7) + 1; rate = 48000 << (c[4] & 3); }
      if (c[3] >> 1 == 2) dial = (double)((uint32_t)c[4] << 24 | (uint32_t)c[5] << 16 | (uint32_t)c[6] << 8 | c[7]); }
  return r;
}
ssize_t __real_sendto(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
ssize_t __wrap_sendto(int s, const void *b, size_t n, int f, const struct sockaddr *a, socklen_t l) {
  static double t, at;                         /* the samples' own clock, near the wall's; where in the file */
  uint8_t *p = (uint8_t *)b;
  if (n != 1032 || p[0] != 0xEF || p[1] != 0xFE || p[3] != 6) return __real_sendto(s, b, n, f, a, l);
  if (fabs(wall() - t) > 0.1) t = wall();
  /* a matched antenna: the simulator's reverse power reads as SWR 7 */
  for (int fr = 0; fr < 2; fr++) { uint8_t *c = p + 8 + 512 * fr + 3; if ((c[0] & 0xF8) == 0x10) { int v = (c[1] << 8 | c[2]) / 8; c[1] = (uint8_t)(v >> 8); c[2] = (uint8_t)v; } }
  int sz = 6 * nrx + 2;
  for (int fr = 0; fr < 2; fr++) for (int i = 0; i < 504 / sz; i++, t += 1.0 / rate) {
    if (iqn > 1) {                             /* the band: turned so that the dial is in the middle */
      static double pos, ph;
      long k = (long)pos;
      const float *a0 = iq + 2 * k, *b0 = iq + 2 * ((k + 1) % iqn);
      double u = pos - (double)k, x = 1e-5 * (a0[0] + (b0[0] - a0[0]) * u), y = 1e-5 * (a0[1] + (b0[1] - a0[1]) * u), c = cos(ph), d = sin(ph);
      ph = fmod(ph + 2 * M_PI * (iq_hz - dial) / rate, 2 * M_PI);
      pos += 192000.0 / rate;
      if (pos >= (double)iqn) pos -= (double)iqn;
      double z[2] = { x * d + y * c, x * c - y * d };        /* Q, I */
      for (int j = 0; j < 2; j++) { int w = (int)lrint(z[j] * 8388607); uint8_t *q = p + 8 + 512 * fr + 8 + i * sz + 3 * j; q[0] = (uint8_t)(w >> 16); q[1] = (uint8_t)(w >> 8); q[2] = (uint8_t)w; }
      continue;
    }
    double v = 0;                              /* as audio on the carrier: USB hears it */
    if (wn > 1) {
      long k = (long)at;
      v = NOISE * sqrt(2 * 2500.0 / (rate / 2)) * gain * (wav[k] + (wav[(k + 1) % wn] - wav[k]) * (at - (double)k));
      at += 48000.0 / rate;
      if (at >= (double)wn) at -= (double)wn;
    }
    v += NOISE * sqrt(-2 * log((rand() + 1.0) / (RAND_MAX + 2.0))) * cos(2 * M_PI * rand() / RAND_MAX);
    static double ph;
    static double hz = -1;
    if (hz < 0) hz = getenv("APPBAND_HZ") ? atof(getenv("APPBAND_HZ")) : 0;
    if (hz > 0) ph = fmod(ph + 2 * M_PI * (hz - dial) / rate, 2 * M_PI);
    double z[2] = { v * sin(ph), v * cos(ph) };         /* HPSDR's order: Q, I */
    for (int j = hz > 0 ? 0 : 1; j < 2; j++) { int x = (int)lrint(z[j] * 8388607); uint8_t *q = p + 8 + 512 * fr + 8 + i * sz + 3 * j; q[0] = (uint8_t)(x >> 16); q[1] = (uint8_t)(x >> 8); q[2] = (uint8_t)x; }
  }
  return __real_sendto(s, b, n, f, a, l);
}
