/*
 * RADE without a radio: a voice (made up, or a 16 kHz WAV) through rade_voice.c's transmitter, noise, a tuning error, and
 * its receiver, both versions. Checks that the voice comes back at the right times, the callsign, the closing frame, that
 * an over cut short doesn't spoil the next, and how long it all takes. GPL v3 or later.
 *   voice_test [voice.wav [out-prefix]]
 * and for the host test (tools/host-test/rade_test.py), files of 48 kHz floats:
 *   voice_test make VERSION CALL signal.f32 voice.f32     an over of the made-up voice, 3 s of nothing before and after
 *   voice_test read VERSION signal.f32                    what the receiver makes of a signal
 *   voice_test like voice.f32 heard-12k.f32               is that voice in there (12 kHz)
 */
#include "rade_voice.h"
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define MAX (48000 * 40)
static float voice[MAX], air[MAX], out[MAX];
static int bad;
static void ck(const char *n, int ok, const char *i) { printf("%s %s   [%s]\n", ok ? "PASS" : "FAIL", n, i); if (!ok) bad++; }
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
static double cpu(void) { struct timespec t; clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
static float gauss(void) { double u = (rand() + 1.0) / (RAND_MAX + 2.0), v = rand() / (RAND_MAX + 1.0); return sqrt(-2 * log(u)) * cos(2 * M_PI * v); }

/* four "words" of a buzzing throat behind three resonances, with pauses */
static int made_up(void) {
  static const double F[4][3] = {{700, 1200, 2500}, {300, 2200, 2900}, {500, 900, 2400}, {400, 1900, 2600}};
  int n = 48000 * 9;
  double y[3][2] = {{0}}, ph = 0;
  for (int i = 0; i < n; i++) {
    double t = i / 48000.0, in = fmod(t, 1.0);
    int w = (int)t % 4, on = in < 0.6;
    ph += (110 + 25 * sin(2 * M_PI * 0.7 * t)) / 48000;
    double e = 0;
    if (ph >= 1) { ph -= 1; e = on ? 1 : 0; }
    double a = 0;
    for (int k = 0; k < 3; k++) {
      double r = exp(-M_PI * 90 / 48000), c = 2 * r * cos(2 * M_PI * F[w][k] / 48000);
      double v = e + c * y[k][0] - r * r * y[k][1];
      y[k][1] = y[k][0]; y[k][0] = v;
      a += v * (k ? 0.5 : 1) * 0.02;
    }
    voice[i] = (float)(a * 2);
  }
  return n;
}
static double level(const float *x, int n) { double s = 0; for (int i = 0; i < n; i++) s += x[i] * x[i]; return sqrt(s / n); }

/* as fast as the thread can, in the sound's own steps */
static int send_over(const float *x, int n, float *y, int *all_out) {
  int k = 0;
  double t0 = now();
  for (int i = 0; i < n; i++) { y[k++] = rv_tx(x[i]); if (i % 480 == 0) usleep(1500); }
  rv_tx_end();
  while (!rv_tx_done() && k < MAX - 1 && now() - t0 < 60) { y[k++] = rv_tx(0.5f); if (k % 480 == 0) usleep(1500); }
  *all_out = rv_tx_done();
  rv_tx_stop();
  return k;
}
static void hear(const float *x, float *y, int n, float between, float *best_snr, float *off, int *mis, double *synced) {
  *best_snr = -99; *off = 0; *mis = 0; *synced = 0;
  for (int i = 0; i + 512 <= n; i += 512) {
    rv_rx(x + i, y + i, 512, between);
    usleep(1600);
    rv_state s; rv_get_state(&s);
    if (s.sync) { *synced += 512 / 48000.0; if (s.snr > *best_snr) *best_snr = s.snr; *off = s.offset; }
    if (s.mistune) *mis = s.mistune;
  }
}
static void save(const char *p, const char *what, int v, const float *x, int n) {
  if (!p) return;
  char f[300]; snprintf(f, sizeof f, "%s-v%d-%s.wav", p, v, what);
  FILE *o = fopen(f, "wb"); if (!o) return;
  uint32_t h[11] = {0x46464952, 36 + n * 2, 0x45564157, 0x20746d66, 16, 0x00010001, 48000, 96000, 0x00100002, 0x61746164, n * 2};
  fwrite(h, 4, 11, o);
  for (int i = 0; i < n; i++) { float a = x[i] * 0.7f; int16_t s = (int16_t)(32767 * (a > 1 ? 1 : a < -1 ? -1 : a)); fwrite(&s, 2, 1, o); }
  fclose(o);
}

static int load(const char *f, float *x) { FILE *i = fopen(f, "rb"); if (!i) return 0; int n = (int)fread(x, 4, MAX, i); fclose(i); return n; }
static void store(const char *f, const float *x, int n) { FILE *o = fopen(f, "wb"); if (o) { fwrite(x, 4, (size_t)n, o); fclose(o); } }
static double tone(const float *x, int n, double hz) {
  double re = 0, im = 0;
  for (int i = 0; i < n; i++) { double w = 0.5 - 0.5 * cos(2 * M_PI * i / n), t = 2 * M_PI * hz * i / 48000; re += w * x[i] * cos(t); im += w * x[i] * sin(t); }
  return re * re + im * im;
}
static int tool(int c, char **a) {
  if (!strcmp(a[1], "make") && c == 6) {
    int all, n = made_up();
    rv_set(atoi(a[2])); rv_call(a[3]);
    int k = send_over(voice, n, air + 144000, &all);
    store(a[4], air, k + 288000); store(a[5], voice, n);
    return !all;
  }
  if (!strcmp(a[1], "read") && c == 4) {
    float snr, off; int mis; double sy;
    int n = load(a[3], air) + 48000;           /* and a second of nothing: the closing frame is known by what follows */
    if (n > MAX) n = MAX;
    rv_set(atoi(a[2]));
    hear(air, out, n, 0, &snr, &off, &mis, &sy);
    rv_state s; rv_get_state(&s);
    double in = 1e-20, by = 1e-20;             /* beside it: 2400..2700 Hz against 1100..1900 Hz */
    for (int hz = 1100; hz < 1900; hz += 10) in += tone(air + 48000, 96000, hz) / 80;
    for (int hz = 2400; hz < 2700; hz += 10) by += tone(air + 48000, 96000, hz) / 30;
    printf("sync %.1f overs %d call %s snr %.0f off %.0f beside %.0f\n", sy, s.overs, s.call[0] ? s.call : "-", snr, off, 10 * log10(by / in));
    return 0;
  }
  if (!strcmp(a[1], "like") && c == 4) {       /* 20 ms at a time */
    static double A[4000], B[8000];
    int m = load(a[2], voice) / 960, q = load(a[3], air) / 240;
    double best = -1; int bd = 0;
    for (int i = 0; i < m; i++) A[i] = sqrt(level(voice + i * 960, 960));
    for (int i = 0; i < q; i++) B[i] = sqrt(level(air + i * 240, 240));
    for (int d = 0; d + m <= q; d++) { double sa = 0, sb = 0, aa = 0, bb = 0, ab = 0; int k = m - 60; for (int i = 60; i < m; i++) { sa += A[i]; sb += B[i + d]; aa += A[i] * A[i]; bb += B[i + d] * B[i + d]; ab += A[i] * B[i + d]; } double co = (ab - sa * sb / k) / sqrt((aa - sa * sa / k) * (bb - sb * sb / k) + 1e-12); if (co > best) { best = co; bd = d; } }
    printf("alike %.2f at %.2f level %.4f\n", best, bd * 0.02, level(air + bd * 240, m * 240));
    return 0;
  }
  return 2;
}

int main(int c, char **a) {
  char i1[200];
  if (c > 1 && (!strcmp(a[1], "make") || !strcmp(a[1], "read") || !strcmp(a[1], "like"))) return tool(c, a);
  int n = 0;
  if (c > 1) {
    FILE *f = fopen(a[1], "rb"); int16_t s; if (!f) return 2;
    fseek(f, 44, 0);
    while (n + 3 <= 48000 * 25 && fread(&s, 2, 1, f) == 1) for (int k = 0; k < 3; k++) voice[n++] = s / 32768.0f;   /* its images above 8 kHz: our filter takes them */
    fclose(f);
  } else n = made_up();
  const char *p = c > 2 ? a[2] : NULL;
  for (int v = 1; v <= 2; v++) {
    int all, mis; float snr, off; double sy, t = cpu();
    printf("-- RADE V%d\n", v);
    rv_set(v);
    rv_call("VE7XYZ");
    memset(air, 0, sizeof air);
    /* an over cut off in the middle, then the real one straight away */
    for (int i = 0; i < 24000; i++) { rv_tx(voice[i]); if (i % 480 == 0) usleep(1500); }
    rv_tx_stop();
    int g = 48000;                               /* a second of noise first */
    int k = send_over(voice, n, air + g, &all);
    double pk = 0; for (int i = 0; i < k; i++) if (fabs(air[g + i]) > pk) pk = fabs(air[g + i]);
    snprintf(i1, sizeof i1, "%.2f s after the voice's end", (k - n) / 48000.0);
    ck("the closing frame goes out after the last word, and it ends", all && k - n > 4800 && k - n < 48000, i1);
    snprintf(i1, sizeof i1, "peak %.2f, level %.2f", pk, level(air + g + 24000, n - 24000));
    ck("the signal is as strong as it should be", pk > 0.9 && pk < 1.06, i1);
    double in = 0, all_p = 0;                    /* how wide: the power within the filter we give it */
    { int m = 48000; for (int f = 50; f < 6000; f += 10) { double re = 0, im = 0; for (int i = 0; i < m; i++) { double w = 0.5 - 0.5 * cos(2 * M_PI * i / m), q = 2 * M_PI * f * i / 48000.0; re += w * air[g + 96000 + i] * cos(q); im += w * air[g + 96000 + i] * sin(q); } double e = re * re + im * im; all_p += e; if (f >= (v == 1 ? 700 : 1000) && f <= (v == 1 ? 2300 : 2000)) in += e; } }
    snprintf(i1, sizeof i1, "%.1f %% inside", 100 * in / all_p);
    ck(v == 1 ? "it fits 700 to 2300 Hz, but for a little" : "it fits 1000 to 2000 Hz", in / all_p > (v == 1 ? 0.94 : 0.985), i1);
    int total = g + k + 48000;
    save(p, "signal", v, air, total);
    /* noise in 3 kHz as strong as the signal */
    static float rx[MAX];
    double sig = level(air + g + 24000, n - 24000), sd = sig * sqrt(24000.0 / 3000);
    srand(7);
    for (int i = 0; i < total; i++) rx[i] = 0.1f * (float)(air[i] + sd * gauss());
    rv_state s0, s1; rv_get_state(&s0);
    hear(rx, out, total, 0, &snr, &off, &mis, &sy);
    rv_get_state(&s1);
    save(p, "heard-0dB", v, out, total);
    snprintf(i1, sizeof i1, "in step for %.1f s of %.1f, says %.0f dB", sy, k / 48000.0, snr);
    ck("heard at 0 dB", sy > 0.85 * n / 48000.0, i1);
    ck("nothing but silence before it (receiver between overs: off)", level(out, g) < 1e-4, "");
    snprintf(i1, sizeof i1, "%d", s1.overs - s0.overs);
    ck("its closing frame is heard", s1.overs - s0.overs == 1, i1);
    /* the voice's own ups and downs, 20 ms at a time, at the best delay */
    { int m = n / 960; double best = -1; int bd = 0; static double A[4000], B[4000];
      for (int i = 0; i < m; i++) A[i] = sqrt(level(voice + i * 960, 960));
      for (int d = 0; d < 48000; d += 240) { double sa = 0, sb = 0, aa = 0, bb = 0, ab = 0; for (int i = 60; i < m; i++) { B[i] = sqrt(level(out + g + d + i * 960, 960)); sa += A[i]; sb += B[i]; aa += A[i] * A[i]; bb += B[i] * B[i]; ab += A[i] * B[i]; } int q = m - 60; double co = (ab - sa * sb / q) / sqrt((aa - sa * sa / q) * (bb - sb * sb / q) + 1e-12); if (co > best) { best = co; bd = d; } }
      snprintf(i1, sizeof i1, "%.2f alike, %.2f s later, level %.3f from %.3f", best, bd / 48000.0, level(out + g + 48000, n - 48000), level(voice + 48000, n - 48000));
      ck("the voice that comes out is the one that went in", best > 0.7, i1); }
    /* the receiver's own sound between overs */
    rv_rx_gap();
    for (int i = 0; i < 96000; i++) rx[i] = 0.1f * gauss();
    hear(rx, out, 96000, 1, &snr, &off, &mis, &sy);
    snprintf(i1, sizeof i1, "%.3f of %.3f", level(out + 9600, 86000), level(rx + 9600, 86000));
    ck("no station: the band's noise is heard", level(out + 9600, 86000) > 0.8 * level(rx + 9600, 86000), i1);
    snprintf(i1, sizeof i1, "%.2f s of processor for %.0f s of sound", cpu() - t, (2.0 * n + k + 240000) / 48000);
    ck("quick enough", cpu() - t < 0.5 * n / 48000, i1);
  }
  /* V2 off tune: by single sideband, as a wrong dial would do it (Hilbert by the FFT-less way: two paths of a wide FIR) */
  int all, mis; float snr, off; double sy;
  static float hil[MAX];
  int k = send_over(voice, n, air, &all), calls = 0;
  for (int i = 0; i < k; i++) { double h = 0; for (int j = 1; j < 400; j += 2) { double w = 0.54 + 0.46 * cos(M_PI * j / 400), g1 = i - j >= 0 ? air[i - j] : 0, g2 = air[i + j]; h += w * (g1 - g2) * 2 / (M_PI * j); } hil[i] = (float)h; }
  for (int t = 0; t < 4; t++) {
    static const double by[] = {25, -25, 60, -60};
    static float rx[MAX];
    float strong = t == 1 ? 0.002f : 1;        /* -25: also far too quiet */
    for (int i = 0; i < k; i++) { double q = 2 * M_PI * by[t] * i / 48000; rx[i] = 0.2f * (float)(air[i] * cos(q) - hil[i] * sin(q)) + 0.02f * gauss(); rx[i] *= strong; }
    rv_rx_gap();
    hear(rx, out, k, 0, &snr, &off, &mis, &sy);
    rv_state q; rv_get_state(&q);
    snprintf(i1, sizeof i1, "%+.0f Hz: in step %.1f s, says %+.0f Hz, arrow %+d, callsigns so far %d %s", by[t], sy, off, mis, q.calls, q.call);
    if (t < 2) ck("V2 off tune by a little: heard", sy > 5 && fabs(off - by[t]) < 6, i1);
    else ck("V2 off tune by more: it says which way", sy < 1 && mis == (by[t] > 0 ? 1 : -1), i1);
    if (t == 0) calls = q.calls;
    if (t == 1) ck("the callsign came with both", calls > 0 && q.calls > calls && !strcmp(q.call, "VE7XYZ"), q.call);
  }
  printf(bad ? "%d FAILED\n" : "all right\n", bad);
  return bad != 0;
}
