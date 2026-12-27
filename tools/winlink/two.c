/* FADE=good|moderate|poor: two paths, each fading (Watterson: 0.5 ms 0.1 Hz, 1 ms 0.5 Hz, 2 ms 1 Hz). LOG=1: what each modem said. IDLE=S: no link, S seconds of noise.
  
   two: two bridged modems, their sound crossed over, no radio and no network.
   two DELAY_MS(each way: in + out) BLOCK SNR_dB(in 3 kHz) BYTES [TOLD_MS: the delay the modem is told] [BANDWIDTH] [LOW HIGH: filter before the modem, Hz]
   The noise is 100-3100 Hz, as after a receiver's filter: the modem judges by the whole level, so noise over all 24 kHz misleads it. */
#include "droid_verity.h"
#include <arpa/inet.h>
#include <complex.h>
#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#define D 48000
static struct side { dv *m; int key, cmd, dat, ups; long wrong, on; double e; float line[D]; } s[2];
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
static int ptt(void *c, int on) { struct side *p = c; if (on && !p->key) p->ups++; __atomic_store_n(&p->key, on, __ATOMIC_SEQ_CST); return 0; }
static int block; static double delay, sig, told; static volatile int run = 1;
#define TAPS 801                                      /* 8 ms late */
typedef struct { float h[TAPS], x[2 * TAPS]; int p; } fir;
static void band(fir *f, double lo, double hi) { memset(f, 0, sizeof *f); for (int i = 0; i < TAPS; i++) { int k = i - TAPS / 2; double w = 0.42 + 0.5 * cos(M_PI * k / (TAPS / 2 + 1.0)) + 0.08 * cos(2 * M_PI * k / (TAPS / 2 + 1.0)), a = hi / 24000, b = lo / 24000; f->h[i] = w * (k ? (sin(M_PI * a * k) - sin(M_PI * b * k)) / (M_PI * k) : a - b); } }
static float through(fir *f, float v) { f->x[f->p] = f->x[f->p + TAPS] = v; f->p = (f->p + 1) % TAPS; float y = 0; const float *x = f->x + f->p; for (int i = 0; i < TAPS; i++) y += f->h[i] * x[i]; return y; }
typedef struct { double f[2][48], p[2][48]; double complex a[2], b[2]; float re[TAPS], im[TAPS], x[2 * TAPS]; double complex d[512]; int q; long n; } fade;
static double spread, late; static fade fd[2];
static double complex tap(fade *f, int k, double t) { double complex c = 0; for (int i = 0; i < 48; i++) c += cexp(I * (2 * M_PI * f->f[k][i] * t + f->p[k][i])); return c / sqrt(48); }
static float faded(fade *f, float v) {                  /* the signal and itself a quarter turn on, each path with its own slowly turning strength */
  if (f->n % 480 == 0) for (int k = 0; k < 2; k++) { f->a[k] = tap(f, k, f->n / 48000.0); f->b[k] = tap(f, k, f->n / 48000.0 + 0.01); }
  f->x[f->q] = f->x[f->q + TAPS] = v; f->q = (f->q + 1) % TAPS; const float *x = f->x + f->q; float im = 0; for (int i = 0; i < TAPS; i++) im += f->im[i] * x[i];
  double complex z = x[TAPS / 2] + I * im, w = f->d[(f->n - (long)(late * 48) + 512) & 511]; f->d[f->n & 511] = z; double u = f->n++ % 480 / 480.0;
  return creal(z * (f->a[0] + (f->b[0] - f->a[0]) * u) + w * (f->a[1] + (f->b[1] - f->a[1]) * u)) * M_SQRT1_2;
}
static fir nf[2], rf[2]; static int cut;
static double gs(void) { double u = (rand() + 1.0) / (RAND_MAX + 2.0), v = (rand() + 1.0) / (RAND_MAX + 2.0); return sqrt(-2 * log(u)) * cos(2 * M_PI * v); }
static void *radio(void *a) {
  (void)a; int d = (int)(delay * 48); long pos = 0; double t0 = now(); float x[4096], y[4096];
  while (run) {
    for (int k = 0; k < 2; k++) {                     /* what each sends, on the air `delay` later */
      dv_render(s[k].m, x, block, told / 1000);
      int key = __atomic_load_n(&s[k].key, __ATOMIC_SEQ_CST);
      for (int i = 0; i < block; i++) { if (x[i] != 0 && !key) s[k].wrong++; if (x[i] != 0) { s[k].on++; s[k].e += x[i] * x[i]; } s[k].line[(pos + d + i) % D] = x[i]; }
    }
    for (int k = 0; k < 2; k++) {                     /* hears the other, not itself while it sends */
      for (int i = 0; i < block; i++) { float h = s[!k].line[(pos + i) % D]; if (spread > 0) h = faded(&fd[k], h); y[i] = (s[k].key ? 0 : h) + through(&nf[k], sig * gs()); if (cut) y[i] = through(&rf[k], y[i]); }
      dv_feed(s[k].m, y, block);
    }
    pos += block;
    double w = t0 + pos / 48000.0 - now(); if (w > 0) usleep(w * 1e6);
  }
  return NULL;
}
static int dial(int port) { int f = socket(AF_INET, SOCK_STREAM, 0); struct sockaddr_in a = { .sin_family = AF_INET, .sin_port = htons(port), .sin_addr.s_addr = htonl(INADDR_LOOPBACK) }; if (connect(f, (void *)&a, sizeof a)) { perror("connect"); exit(1); } return f; }
static void say(int f, const char *t) { char b[99]; int n = snprintf(b, sizeof b, "%s\r", t); if (write(f, b, n) != n) exit(1); usleep(200000); }
static char log_[2][65536]; static size_t ln[2];
static void *hear(void *a) { long k = (long)a; char b[512]; ssize_t n; while ((n = read(s[k].cmd, b, sizeof b)) > 0) if (ln[k] + n < 65535) { memcpy(log_[k] + ln[k], b, n); ln[k] += n; } return NULL; }
int main(int c, char **v) {
  if (c < 5) { fprintf(stderr, "two DELAY_MS BLOCK SNR_dB BYTES [TOLD_MS] [BANDWIDTH] [LOW HIGH]\n"); return 2; }
  delay = atof(v[1]); block = atoi(v[2]); double snr = atof(v[3]); int bytes = atoi(v[4]); told = c > 5 ? atof(v[5]) : delay; int bw = c > 6 ? atoi(v[6]) : 2300; char b[20]; snprintf(b, sizeof b, "BW%d", bw); cut = c > 8;
  const char *fa = getenv("FADE"); if (fa) { spread = *fa == 'g' ? 0.1 : *fa == 'm' ? 0.5 : 1; late = *fa == 'g' ? 0.5 : *fa == 'm' ? 1 : 2; }
  for (int k = 0; k < 2; k++) { for (int j = 0; j < 96; j++) { fd[k].f[j / 48][j % 48] = gs() * spread / 2; fd[k].p[j / 48][j % 48] = 2 * M_PI * rand() / RAND_MAX; }
    for (int i = 0; i < TAPS; i++) { int n = TAPS / 2 - i; double w = 0.42 + 0.5 * cos(M_PI * n / (TAPS / 2 + 1.0)) + 0.08 * cos(2 * M_PI * n / (TAPS / 2 + 1.0)); fd[k].im[i] = n & 1 ? 2 / (M_PI * n) * w : 0; } }
  for (int k = 0; k < 2; k++) { band(&nf[k], 100, 3100); if (cut) band(&rf[k], atof(v[7]), atof(v[8])); }
  srand(getenv("SEED") ? atoi(getenv("SEED")) : time(0)); sig = 0.094 / pow(10, snr / 20) * sqrt(24000 / 3000.0);
  for (int k = 0; k < 2; k++) {
    char e[200] = ""; dv_config f = { bw, 8300 + 10 * k, 8320 + 10 * k, told / 1000, 0.030, 0.010, 20, 0.19, ptt, &s[k] };
    double t = now(); s[k].m = dv_start(&f, e, sizeof e); if (!s[k].m) { printf("start: %s\n", e); return 1; } printf("started in %.2f s\n", now() - t);
  }
  pthread_t t, h; pthread_create(&t, 0, radio, 0); sleep(3);
  for (long k = 0; k < 2; k++) { s[k].cmd = dial(8300 + 10 * k); s[k].dat = dial(8301 + 10 * k); pthread_create(&h, 0, hear, (void *)k); say(s[k].cmd, k ? "MYCALL K1ABC" : "MYCALL VE7XYZ"); say(s[k].cmd, b); say(s[k].cmd, "COMPRESSION OFF"); say(s[k].cmd, "LISTEN ON"); }
  if (getenv("IDLE")) {                                /* only noise: how often does it take it for a signal? */
    sleep(atoi(getenv("IDLE")));
    for (int k = 0; k < 2; k++) { int n = 0; for (char *q = log_[k]; (q = strstr(q, "BUSY ON")); q++) n++; printf("noise only, %s s: busy %d times, keyed %d\n", getenv("IDLE"), n, s[k].ups); }
    exit(0);
  }
  double t0 = now(); say(s[0].cmd, "CONNECT VE7XYZ K1ABC");
  while (now() - t0 < 60 && !strstr(log_[0], "CONNECTED VE7")) usleep(50000);
  if (!strstr(log_[0], "CONNECTED VE7")) { printf("no link\n%s\n", log_[0]); run = 0; return 1; }
  printf("linked after %.1f s\n", now() - t0);
  unsigned char *p = malloc(bytes), *q = malloc(bytes); for (int i = 0; i < bytes; i++) p[i] = rand(); if (write(s[0].dat, p, bytes) != bytes) return 1;
  int got = 0; t0 = now(); struct timeval tv = { 90, 0 }; setsockopt(s[1].dat, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv);
  while (got < bytes && now() - t0 < 150) { ssize_t n = read(s[1].dat, q + got, bytes - got); if (n <= 0) break; got += n; }
  double el = now() - t0; int ok = got == bytes && !memcmp(p, q, bytes);
  printf("%d of %d bytes, %s, %.0f bit/s; keyed %d and %d times, sound while not keyed: %ld and %ld samples; RMS %.3f\n", got, bytes, ok ? "all right" : memcmp(p, q, got) ? "WRONG" : "right as far as it got", got * 8 / el, s[0].ups, s[1].ups, s[0].wrong, s[1].wrong, sqrt(s[0].e / s[0].on));
  if (getenv("LOG")) for (int k = 0; k < 2; k++) { for (size_t i = 0; i < ln[k]; i++) if (log_[k][i] == 13) log_[k][i] = 10; printf("--- %d\n%s\n", k, log_[k]); }
  say(s[0].cmd, "DISCONNECT"); sleep(8); printf("%s; keyed now: %d %d\n", strstr(log_[0], "DISCONNECTED") ? "said goodbye" : "NO GOODBYE", s[0].key, s[1].key);
  sleep(6); int busy = 0; for (int k = 0; k < 2; k++) { char *on = NULL, *off = NULL, *q = log_[k]; while ((q = strstr(q, "BUSY O"))) { if (q[6] == 'N') on = q; else off = q; q++; } if (on > off) { busy = 1; printf("BUSY and nobody is there: %d\n", k); } }
  t0 = now(); dv_stop(s[0].m); run = 0; pthread_join(t, 0); dv_stop(s[1].m); printf("stopped in %.1f s\n", now() - t0);
  return !(ok && !busy && !s[0].wrong && !s[1].wrong);
}
