/*
 * station.c: a station to link to, for the Winlink app's test: linked with deskHPSDR's radio simulator (tools/winlink/build.sh station makes
 * build-android/winlink/stationsim, run like hpsdrsim -hermeslite2). The other station has a VerityRF of its own (its ports: 8310, 8311); what our
 * transmitter sends goes to it through the HL2's buffer (40 ms), what it sends comes back as a USB signal on STATION_HZ, with noise.
 * STATION_DB: over the noise in 3 kHz (default 20). STATION_LOG: a file, a line for each time the transmitter is keyed: when (s), how long, the
 * silence before its first sound and after its last, the peak; and how long it was from the other station's last sound to our first.
 * STATION_KISS: a port; it's an APRS station then, a program on that port sends and gets its packets (KISS).
 * STATION_40M: "dB,swing,crashes"; below 10 MHz the noise is that much louder, 3 times a second another level (+- swing dB), and so many of a
 * hundred of these are static crashes (15 dB up, 50 ms).
 * STATION_NEWS: its modem's lines on stdout. Run it in its own network (unshare -rn). GPL v3 or later.
 */
#include <math.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include "droid_verity.h"

static double wall(void) { struct timespec t; clock_gettime(CLOCK_REALTIME, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
static int rate = 48000, nrx = 1;
static double dial, hz, amp;
static dv *it;
static atomic_int its_key;
static FILE *lg;
#define RING 65536
static float air[RING];                        /* what's sent to us: written by the network's thread, taken by the clock below */
static atomic_uint in, out;
static atomic_int mox;
static int key(void *c, int on) { (void)c; atomic_store(&its_key, on); return 0; }

__attribute__((constructor)) static void start(void) {
  hz = getenv("STATION_HZ") ? atof(getenv("STATION_HZ")) : 14105000;
  amp = pow(10, (getenv("STATION_DB") ? atof(getenv("STATION_DB")) : 20) / 20);
  if (getenv("STATION_LOG")) { lg = fopen(getenv("STATION_LOG"), "w"); setvbuf(lg, NULL, _IOLBF, 0); }
  char e[200] = "";
  int kiss = getenv("STATION_KISS") ? atoi(getenv("STATION_KISS")) : 0;
  dv_config c = { kiss ? 500 : 2300, 8310, 0.020, 0.030, 0.010, 20, 0.19, key, NULL, kiss };
  it = dv_start(&c, e, sizeof e);
  if (!it) { fprintf(stderr, "station: %s\n", e); exit(1); }
}

ssize_t __real_recvfrom(int, void *, size_t, int, struct sockaddr *, socklen_t *);
ssize_t __wrap_recvfrom(int s, void *b, size_t n, int f, struct sockaddr *a, socklen_t *l) {
  ssize_t r = __real_recvfrom(s, b, n, f, a, l);
  const uint8_t *p = b;
  if (r != 1032 || p[0] != 0xEF || p[1] != 0xFE || p[2] != 1 || p[3] != 2) return r;
  for (int k = 0; k < 2; k++) {
    const uint8_t *c = p + 8 + k * 512;
    int tx = c[3] & 1;
    if (c[3] >> 1 == 0) { nrx = ((c[7] >> 3) & 7) + 1; rate = 48000 << (c[4] & 3); }
    if (c[3] >> 1 == 2) dial = (double)((uint32_t)c[4] << 24 | (uint32_t)c[5] << 16 | (uint32_t)c[6] << 8 | c[7]);
    if (tx && !atomic_load(&mox)) atomic_store(&out, atomic_load(&in));          /* the buffer is empty */
    atomic_store(&mox, tx);
    if (tx) for (int i = 0; i < 63; i++) { const uint8_t *q = c + 8 + 8 * i; unsigned w = atomic_load(&in); air[w % RING] = (float)(int16_t)(q[4] << 8 | q[5]) / 32768; atomic_store(&in, w + 1); }
  }
  return r;
}

static void note(int tx, float x, double t) {  /* a line per over */
  static double on, first, last, peak, theirs; static int was;
  if (tx && !was) { on = t; first = last = peak = 0; }
  if (tx && fabsf(x) > 1e-3) { if (!first) first = t; last = t; if (fabs(x) > peak) peak = fabs(x); }
  if (!tx && was && lg) fprintf(lg, "%.3f %.3f %.3f %.3f %.2f %.3f\n", on, t - on, first ? first - on : -1, last ? t - last : -1, peak, first && theirs ? first - theirs : -1);
  was = tx;
  if (atomic_load(&its_key)) theirs = t;
}

ssize_t __real_sendto(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
ssize_t __wrap_sendto(int s, const void *b, size_t n, int f, const struct sockaddr *a, socklen_t l) {
  static double t, v; static int k, at = 64, fifo; static float mine[64], heard[64];
  uint8_t *p = (uint8_t *)b;
  if (n != 1032 || p[0] != 0xEF || p[1] != 0xFE || p[3] != 6) return __real_sendto(s, b, n, f, a, l);
  if (fabs(wall() - t) > 0.1) t = wall();
  if (getenv("STATION_NEWS")) { char l[DV_LINE]; while (dv_news(it, l, sizeof l)) if (*l != 'g') { printf("news %.2f %s\n", wall(), l); fflush(stdout); } }
  for (int fr = 0; fr < 2; fr++) { uint8_t *c = p + 8 + 512 * fr + 3; if ((c[0] & 0xF8) == 0x10) { int w = (c[1] << 8 | c[2]) / 8; c[1] = (uint8_t)(w >> 8); c[2] = (uint8_t)w; } }   /* a matched antenna, as in band.c */
  int sz = 6 * nrx + 2;
  for (int fr = 0; fr < 2; fr++) for (int i = 0; i < 504 / sz; i++, t += 1.0 / rate) {
    if (--k <= 0) {                            /* 48 kHz: the other station's next sample, and ours to it */
      k = rate / 48000;
      if (at == 64) { dv_feed(it, heard, 64); dv_render(it, mine, 64, 0.005); at = 0; }
      int tx = atomic_load(&mox);
      float x = 0;
      if (!tx) fifo = 0;
      else if (fifo < 1920) fifo++;            /* 40 ms */
      else { unsigned r = atomic_load(&out); if (r != atomic_load(&in)) { x = air[r % RING]; atomic_store(&out, r + 1); } }
      note(tx, x, t);
      heard[at] = (atomic_load(&its_key) || !tx ? 0 : x) + 1e-3f * (float)(sqrt(-2 * log((rand() + 1.0) / (RAND_MAX + 2.0))) * cos(2 * M_PI * rand() / RAND_MAX));
      v = atomic_load(&its_key) ? mine[at] : 0;
      at++;
    }
    static double ph;
    ph = fmod(ph + 2 * M_PI * (hz - dial) / rate, 2 * M_PI);
    double no = 2e-5, q[2], y = v / 0.19 * amp * no * sqrt(3000.0 / rate) * M_SQRT2 * M_SQRT2;          /* a real sound: half of it is above the dial, and that half against 3 kHz of the noise in both */
    static double loud = -1, now = 1, swing, crash; static long left;
    if (loud < 0) { double d = 0; if (getenv("STATION_40M")) sscanf(getenv("STATION_40M"), "%lf,%lf,%lf", &d, &swing, &crash); loud = pow(10, d / 20); }
    if (--left <= 0) { left = rate / 3; now = pow(10, swing * (2.0 * rand() / RAND_MAX - 1) / 20); if (rand() % 100 < crash) { left = rate / 20; now *= 6; } }
    double band = dial < 10e6 && loud > 1 ? loud * now : 1;
    for (int j = 0; j < 2; j++) q[j] = band * no * sqrt(-2 * log((rand() + 1.0) / (RAND_MAX + 2.0))) * cos(2 * M_PI * rand() / RAND_MAX);
    q[0] += y * sin(ph); q[1] += y * cos(ph);  /* HPSDR's order: Q, I */
    if (atomic_load(&mox)) q[0] = q[1] = 0;
    for (int j = 0; j < 2; j++) { int x = (int)lrint(q[j] * 8388607); uint8_t *u = p + 8 + 512 * fr + 8 + i * sz + 3 * j; u[0] = (uint8_t)(x >> 16); u[1] = (uint8_t)(x >> 8); u[2] = (uint8_t)x; }
  }
  return __real_sendto(s, b, n, f, a, l);
}
