/*
 * text_test.c — PSK31, RTTY and Olivia without a radio: what one side sends goes through noise (and fading) into the other's
 * receiver, and the wrong characters are counted. The app's own code (apps/text/), with the frame (apps.c) played by this file.
 * GPL v3 or later.
 */
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "app_tap.h"
#include "app_tx.h"
#include "apps.h"
#include "text_app.h"

extern const droid_app app_psk, app_rtty, app_olivia;

static int sending, sends;
static char got[65536], sent[65536], other[65536], state[256];
static void app(char *to, const char *s) {
  size_t n = strlen(to);
  for (; *s && n < 65000; s++) { if (*s == '\\' && s[1] == 'n') { to[n++] = '\n'; s++; } else to[n++] = *s; }
  to[n] = 0;
}
void app_say(const char *f, ...) {
  char b[4096];
  va_list a;
  va_start(a, f);
  vsnprintf(b, sizeof b, f, a);
  va_end(a);
  if (!strncmp(b, "r\t", 2)) app(got, b + 2);
  else if (!strncmp(b, "o\t", 2)) app(sent, b + 2);
  else if (!strncmp(b, "s\t", 2)) snprintf(state, sizeof state, "%.250s", b);
  else { app(other, b); app(other, "|"); }
}
int app_send(int lo, int hi, double secs) { (void)lo; (void)hi; (void)secs; sending = 1; sends++; return 1; }
int app_sending(void) { return sending; }
int app_on_air(void) { return sending; }
void app_send_cut(void) {}
int app_tap_muted(void) { return 0; }

static const droid_app *a;
static void cmd(const char *f, ...) {
  char b[2048], *w[17];
  va_list v;
  va_start(v, f);
  vsnprintf(b, sizeof b, f, v);
  va_end(v);
  int n = 0;
  for (char *p = b; n < 16;) { w[n++] = p; p = strchr(p, '\t'); if (!p) break; *p++ = 0; }
  for (int i = n; i < 17; i++) w[i] = "";
  a->cmd(n, w);
}

/* the over, whole, at 48 kHz */
static float *wav;
static int wn;
static void over(void) {
  free(wav);
  wav = malloc(sizeof(float) * 48000 * 900);
  wn = 0;
  int n;
  do { n = a->tx(wav + wn, 480); wn += n; } while (n == 480 && wn < 48000 * 899);
  sending = 0;
  a->tx_end(FTS_DONE);
}

static double gauss(void) {
  double u = (rand() + 1.0) / (RAND_MAX + 2.0), v = (rand() + 1.0) / (RAND_MAX + 2.0);
  return sqrt(-2 * log(u)) * cos(2 * M_PI * v);
}

/* The sound over two ways, the second 3 ms longer and 1 dB weaker, its length changing by a wave in `secs`: one tone of an RTTY
 * signal after the other goes, as on 80 m at night */
static void two_ways(double secs) {
  float *y = malloc(sizeof(float) * (size_t)wn);
  for (int i = 0; i < wn; i++) {
    double w = fmod(i / 48000.0 / secs, 2);    /* 2.5 to 3.5 ms and back */
    double d = i - (0.0025 + (w < 1 ? w : 2 - w) / 1000) * 48000;
    int k = (int)floor(d);
    float f = (float)(d - k);
    y[i] = wav[i] + 0.9f * (k >= 0 ? wav[k] * (1 - f) + wav[k + 1] * f : 0);
  }
  memcpy(wav, y, sizeof(float) * (size_t)wn);
  free(y);
}
static double ways;

/* into the receiver at 12 kHz: snr in 2.5 kHz; fade: all of it down 20 dB and back so many times a second */
static void hear(double snr, double fade, double before, double after) {
  static float h[97];
  static int have;
  if (!have) {
    double s = 0;
    for (int i = 0; i < 97; i++) { double t = (i - 48) / 4.0; h[i] = (float)((t == 0 ? 1 : sin(M_PI * t * 0.9) / (M_PI * t * 0.9)) * (0.54 + 0.46 * cos(M_PI * (i - 48) / 48))); s += h[i]; }
    for (int i = 0; i < 97; i++) h[i] /= (float)s;
    have = 1;
  }
  double p = 0;
  for (int i = 0; i < wn; i++) p += wav[i] * wav[i];
  p /= wn ? wn : 1;
  double sd = snr > 90 ? 1e-6 : sqrt(p / pow(10, snr / 10) * 6000 / 2500);
  long total = (long)((before + after) * 12000) + wn / 4, off = (long)(before * 12000);
  float x[256];
  int tick = 0;
  for (long k = 0; k < total; k += 256) {
    for (int i = 0; i < 256; i++) {
      long c = (k + i - off) * 4;
      double v = 0;
      if (c > -48 && c < wn + 48) for (int j = 0; j < 97; j++) { long q = c + j - 48; if (q >= 0 && q < wn) v += h[j] * wav[q]; }
      double g = fade > 0 ? 0.55 + 0.45 * sin(2 * M_PI * fade * (k + i) / 12000.0) : 1;
      x[i] = (float)(0.1 * (v * g + sd * gauss()));
    }
    a->audio(x, 256, 0, k == 0);
    tick += 256;
    if (tick >= 1200) { tick -= 1200; a->tick(); }
  }
}

/* the fewest changes that turn s into some piece of t: what noise printed before and after the over doesn't count */
static int distance(const char *s, const char *t) {
  int n = (int)strlen(s), m = (int)strlen(t), *d = malloc(sizeof(int) * (size_t)(m + 1));
  for (int j = 0; j <= m; j++) d[j] = 0;
  for (int i = 1; i <= n; i++) {
    int up = d[0];
    d[0] = i;
    for (int j = 1; j <= m; j++) {
      int o = d[j], c = up + (s[i - 1] != t[j - 1]);
      up = o;
      if (d[j] + 1 < c) c = d[j] + 1;
      if (d[j - 1] + 1 < c) c = d[j - 1] + 1;
      d[j] = c;
    }
  }
  int r = n;
  for (int j = 0; j <= m; j++) if (d[j] < r) r = d[j];
  free(d);
  return r;
}

static int pass, all;
static void ok(int good, const char *f, ...) {
  char b[300];
  va_list v;
  va_start(v, f);
  vsnprintf(b, sizeof b, f, v);
  va_end(v);
  all++;
  pass += good;
  printf("%s %s\n", good ? "ok  " : "FAIL", b);
}

static const char fox[] = "CQ CQ CQ DE K1ABC K1ABC K1ABC PSE K\nTHE QUICK BROWN FOX JUMPS OVER THE LAZY DOG 0123456789\n"
                          "W9XYZ DE K1ABC UR RST 599 599 NAME JOHN QTH BOSTON, MA - TNX FER CALL. HW CPY? K\n";
static void text(char *b, int times) { b[0] = 0; for (int i = 0; i < times; i++) strcat(b, fox); }

static double run(const char *t, double snr, double fade, int off) {   /* wrong characters, % */
  char b[4096];
  snprintf(b, sizeof b, "send\t%s", t);
  for (char *p; (p = strchr(b, '\n'));) { memmove(p + 2, p + 1, strlen(p + 1) + 1); p[0] = '\\'; p[1] = 'n'; }
  char *w[17] = { b, b + 5 };
  b[4] = 0;
  for (int i = 2; i < 17; i++) w[i] = "";
  sent[0] = 0;
  a->cmd(2, w);
  over();
  if (ways > 0) two_ways(ways);
  if (off) { cmd("hz\t%d", text_hz + off); }
  got[0] = 0;
  hear(snr, fade, 2, 3);
  if (off) cmd("hz\t1000");
  return 100.0 * distance(t, got) / (double)strlen(t);
}

int main(int argc, char **argv) {
  char t[4096];
  srand(7);
  if (argc > 2 && !strcmp(argv[1], "olivia")) {   /* olivia MODE dB: one over after another, each with its own noise and moment */
    a = &app_olivia;
    a->open();
    cmd("sql\t0");
    cmd("set\tmode\t%s", argv[2]);
    cmd("hz\t1500");
    text(t, 1);
    for (int i = 0; i < 12; i++) {
      srand(i + 1);
      got[0] = 0;
      cmd("resync");
      char b[4096];
      snprintf(b, sizeof b, "send\t%s", fox);
      for (char *p = b; *p; p++) if (*p == '\n') *p = ' ';
      cmd("%s", b);
      over();
      hear(atof(argv[3]), 0, 5 + i * 1.37, 6);
      for (char *p = got; *p; p++) if (*p == '\n') *p = '~';
      if (!strcmp(argv[3], "noise")) { free(wav); wav = calloc(48000, 4); wn = 48000; for (int j = 0; j < wn; j++) wav[j] = 1e-3f; got[0] = 0; cmd("resync"); hear(-60, 0, 600, 0); printf("10 min of noise: %zu characters  %s\n", strlen(got), state); continue; }
      printf("%5.1f%% wrong, %3zu characters more  %s\n", 100.0 * distance(b + 5, got) / (double)strlen(b + 5), strlen(got) > strlen(b + 5) ? strlen(got) - strlen(b + 5) : 0, state);
    }
    return 0;
  }
  text(t, 3);
  double e;

  if (argc > 4 && (!strcmp(argv[1], "make") || !strcmp(argv[1], "read"))) {
    /* make MODE FILE HZ TEXT [WHAT V]...: an over, 48 kHz floats, for band.c;  read MODE FILE HZ [WHAT V]...: what's in one */
    int mk = argv[1][0] == 'm', o = mk ? 6 : 5;
    a = !strcmp(argv[2], "psk") ? &app_psk : !strcmp(argv[2], "rtty") ? &app_rtty : &app_olivia;
    a->open();
    cmd("sql\t0");
    for (; o + 1 < argc; o += 2) cmd("set\t%s\t%s", argv[o], argv[o + 1]);
    cmd("hz\t%s", argv[4]);
    FILE *f = fopen(argv[3], mk ? "wb" : "rb");
    if (!f) return 1;
    if (mk) { cmd("send\t%s", argv[5]); over(); fwrite(wav, 4, (size_t)wn, f); static float q[48000]; fwrite(q, 4, 48000, f); }
    else { wav = malloc(4 * 48000 * 600); wn = (int)fread(wav, 4, 48000 * 600, f); hear(60, 0, 2, 3); fputs(got, stdout); }
    fclose(f);
    return 0;
  }
  if (argc > 1 && !strcmp(argv[1], "rtty")) {     /* how many wrong at which noise */
    a = &app_rtty;
    a->open();
    cmd("sql\t0");
    if (argc > 3) { printf("%.1f%%\n", run(t, atof(argv[2]), atof(argv[3]), argc > 4 ? atoi(argv[4]) : 0)); puts(got); return 0; }
    for (int s = 0; s >= -12; s -= 2) { e = 0; for (int i = 0; i < 6; i++) e += run(t, s, 0, i % 2 * 8) / 6; printf("%d dB: %.1f%%  12 dB better, fading in 10, 5, 3, 2, 1 s:", s, e);
      static const double in[] = { 10, 5, 3, 2, 1 };
      for (int i = 0; i < 5; i++) printf(" %.1f%%", run(t, s + 12, 1 / in[i], 0));
      printf("  one tone at a time:");
      for (int i = 0; i < 5; i++) { ways = in[i]; printf(" %.1f%%", run(t, s + 12, 0, 0)); ways = 0; }
      printf("\n"); }
    return 0;
  }
  a = &app_psk;
  a->open();
  cmd("hz\t1000");
  cmd("sql\t0");
  e = run(t, 100, 0, 0);
  ok(e < 1.5 && !strcmp(sent, t), "PSK31, no noise: %.1f%% wrong, and what went out is said (%.1f s)", e, wn / 48000.0);
  if (e >= 1.5) printf("[%s]\n", got);
  for (double s = -6; s >= -12; s -= 2) { e = run(t, s, 0, 0); ok(e < (s > -9 ? 2 : s > -11 ? 4 : 15), "PSK31 at %.0f dB: %.1f%% wrong", s, e); }
  e = run(t, 12, 0.3, 0);
  ok(e < 4, "PSK31 fading 20 dB every 3 s: %.1f%% wrong", e);
  { cmd("sql\t4"); e = run(t, -8, 0, 0); ok(e < 5, "PSK31 at -8 dB with the squelch at 4: %.1f%% wrong", e); }
  got[0] = 0; wn = 0; hear(-10, 0, 60, 0); /* no signal: p = 0 */
  { free(wav); wav = calloc(48000, 4); wn = 48000; for (int i = 0; i < wn; i++) wav[i] = 1e-3f; got[0] = 0; hear(-30, 0, 60, 0); ok(strlen(got) < 5, "PSK31, a minute of noise through the squelch: %zu characters", strlen(got)); }
  /* snap: tapped 25 Hz off */
  { char b[4096]; snprintf(b, sizeof b, "send\t%s", fox); for (char *p = b; *p; p++) if (*p == '\n') *p = ' '; cmd("%s", b); over(); cmd("hz\t1025\tsnap"); hear(-5, 0, 1, 2); ok(abs(text_hz - 1000) <= 3, "PSK31 tapped 25 Hz off lands on it: %d Hz", text_hz); }
  /* typing on: hold idles, more joins, then the end */
  { cmd("sql\t0"); cmd("hz\t1000"); cmd("send\tone "); cmd("hold\t1"); static float x[48000 * 6]; int n = a->tx(x, 48000 * 6), s0 = sends;
    cmd("send\ttwo"); cmd("hold\t0"); free(wav); wav = malloc(4 * 48000 * 60); memcpy(wav, x, sizeof x); wn = n; int k; while ((k = a->tx(wav + wn, 480)) == 480) wn += k; wn += k; sending = 0; a->tx_end(FTS_DONE);
    got[0] = 0; hear(100, 0, 1, 2); ok(n == 48000 * 6 && sends == s0 && strstr(got, "one two"), "PSK31: typed on while it idled, one over: \"%s\"", got); }
  { cmd("send\t%s", "a long text that is stopped before it has gone out, all of it"); static float x[48000 * 3]; a->tx(x, 48000 * 3); cmd("stop"); int k, n = 0; float y[480]; while ((k = a->tx(y, 480)) == 480) n += k; sending = 0; a->tx_end(FTS_DONE);
    ok(n < 48000 * 1.2, "PSK31: Stop ends it in %.2f s", n / 48000.0); }
  a->close();

  a = &app_rtty;
  a->open();
  cmd("hz\t1000");
  cmd("sql\t0");
  e = run(t, 100, 0, 0);
  ok(e < 0.5, "RTTY 45, no noise: %.1f%% wrong (%.1f s)", e, wn / 48000.0);
  if (e >= 0.5) printf("[%s]\n", got);
  for (double s = 0; s >= -10; s -= 2) { e = run(t, s, 0, 0); ok(e < (s > -5 ? 2 : s > -7 ? 6 : s > -9 ? 20 : 60), "RTTY 45 at %.0f dB: %.1f%% wrong", s, e); }
  e = run(t, 12, 0.3, 0);
  ok(e < 4, "RTTY fading every 3 s: %.1f%% wrong", e);
  e = run(t, 0, 0, 15);
  ok(e < 3, "RTTY tuned 15 Hz off: %.1f%% wrong", e);
  { static const char *const m[][3] = { { "50", "170", "0" }, { "75", "170", "1" }, { "75", "850", "0" }, { "110", "450", "0" }, { "150", "850", "0" } };
    for (int i = 0; i < 5; i++) {
      cmd("set\trate\t%s", m[i][0]); cmd("set\tshift\t%s", m[i][1]); cmd("set\treverse\t%s", m[i][2]);
      e = run(t, 3, 0, 0); ok(e < 2, "RTTY %s Bd, %s Hz%s at 3 dB: %.1f%% wrong", m[i][0], m[i][1], m[i][2][0] == '1' ? " reversed" : "", e); }
    cmd("set\trate\t45.45"); cmd("set\tshift\t170"); cmd("set\treverse\t0"); }
  { cmd("hz\t1200"); cmd("set\tsnap\t1"); cmd("send\tCQ CQ DE VE7XYZ"); over(); cmd("hz\t1050"); cmd("set\tsnap\t1"); cmd("send\tCQ"); { int k; float y[480]; while ((k = a->tx(y, 480)) == 480) ; } sending = 0; a->tx_end(FTS_DONE); hear(0, 0, 0, 1);
    ok(text_hz == 1050, "RTTY: a CQ ends a tap's search, the frequency stays: %d Hz", text_hz); cmd("hz\t1000"); }
  { free(wav); wav = calloc(48000, 4); wn = 48000; for (int i = 0; i < wn; i++) wav[i] = 1e-3f; got[0] = 0; cmd("sql\t4"); hear(-30, 0, 60, 0); ok(strlen(got) < 5, "RTTY, a minute of noise through the squelch: %zu characters", strlen(got)); cmd("sql\t0"); got[0] = 0; hear(-30, 0, 60, 0); printf("     without it: %zu\n", strlen(got)); }
  { cmd("hz\t1200"); char b[4096]; snprintf(b, sizeof b, "send\t%s", fox); for (char *p = b; *p; p++) if (*p == '\n') *p = ' '; cmd("%s", b); over(); cmd("hz\t1050"); cmd("set\tsnap\t1"); other[0] = 0; hear(-3, 0, 0, 0); ok(abs(text_hz - 1200) <= 6, "RTTY Snap from 150 Hz away: %d Hz (%s)", text_hz, other); cmd("hz\t1000"); }
  a->close();

  a = &app_olivia;
  a->open();
  cmd("sql\t0");
  static const char *const m[] = { "8/250", "8/500", "16/500", "32/1000" };
  text(t, 1);
  for (int i = 0; i < 4; i++) {
    cmd("set\tmode\t%s", m[i]);
    cmd("hz\t1500");
    e = run(t, 100, 0, 0);
    ok(e < 1, "Olivia %s, no noise: %.1f%% wrong (%.1f s)", m[i], e, wn / 48000.0);
    if (e >= 1) printf("[%s] %s\n", got, state);
    double pk = 0, pw = 0;                     /* full power: the peaks where FT8's are, the average close under them */
    for (int k = 0; k < wn; k++) { pk = fmax(pk, fabsf(wav[k])); if (k > 24000 && k < wn - 24000) pw += wav[k] * wav[k]; }
    pw = 10 * log10(pw / (wn - 48000) * 2);
    ok(pk < 1.03 && pk > 0.98 && pw > -1.5, "...at full level: peak %.3f, average %.1f dB under a steady tone", pk, -pw);
    e = run(t, -10, 0, 0);
    ok(e < 3, "Olivia %s at -10 dB: %.1f%% wrong", m[i], e);
  }
  { e = run(t, -12, 0, 60); cmd("hz\t1500"); ok(e < 5, "Olivia 32/1000 60 Hz off at -12 dB: %.1f%% wrong  %s", e, state); }
  a->close();
  printf("%d of %d passed\n", pass, all);
  return pass != all;
}
