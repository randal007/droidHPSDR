/*
 * jtty_test.c — JTTY without a radio: what one side sends goes through noise, fading, static and other stations into the other's
 * receiver. The app's own code (apps/jtty/) around OpenX6100's engine, with the frame (apps.c) played by this file. OX=1: the engine
 * as it came, without jtty_hear.c, to compare. GPL v3 or later.
 */
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "app_tap.h"
#include "app_tx.h"
#include "apps.h"
#include "jtty_app.h"
#include "jtty_demod.h"
#include "jtty_mod.h"
#include "jtty_pack.h"
#include "jtty_rx.h"

extern const droid_app app_jtty;

/* ---- the frame ---- */

static int sending;
static char lines[1 << 20];
void app_say(const char *f, ...) {
  char b[4096];
  va_list a;
  va_start(a, f);
  vsnprintf(b, sizeof b, f, a);
  va_end(a);
  if (strlen(lines) + strlen(b) + 2 < sizeof lines) { strcat(lines, b); strcat(lines, "\n"); }
}
static double asked;
int app_send(int lo, int hi, double secs) { (void)lo; (void)hi; asked = secs; if (sending) return 0; sending = 1; return 1; }
int app_sending(void) { return sending; }
int app_on_air(void) { return sending; }
static int cut;
void app_send_cut(void) { cut = 1; }
int app_tap_muted(void) { return 0; }
static void cmd(const char *f, ...) {
  char b[2048], *w[17];
  va_list v;
  va_start(v, f);
  vsnprintf(b, sizeof b, f, v);
  va_end(v);
  int n = 0;
  for (char *p = b; n < 16;) { w[n++] = p; p = strchr(p, '\t'); if (!p) break; *p++ = 0; }
  for (int i = n; i < 17; i++) w[i] = "";
  app_jtty.cmd(n, w);
}

static int pass, all;
static void ok(int good, const char *f, ...) {
  char b[400];
  va_list v;
  va_start(v, f);
  vsnprintf(b, sizeof b, f, v);
  va_end(v);
  all++;
  pass += good;
  printf("%s %s\n", good ? "ok  " : "FAIL", b);
  fflush(stdout);
}

/* the over that was asked for, whole, at 48 kHz */
static float wav[48000 * 60];
static int wn;
static void over(void) {
  int n;
  wn = 0;
  do { n = app_jtty.tx(wav + wn, 480); wn += n; } while (n == 480 && !cut && wn < 48000 * 59);
  sending = 0;
  cut = 0;
  app_jtty.tx_end(FTS_DONE);
}

/* ---- the band ---- */

static unsigned long long rs = 1;
static double uni(void) { rs ^= rs << 13; rs ^= rs >> 7; rs ^= rs << 17; return (double)(rs >> 11) / 9007199254740992.0; }
static float gauss(void) {
  static float spare;
  static int have;
  if (have) { have = 0; return spare; }
  double u, v, s;
  do { u = 2 * uni() - 1; v = 2 * uni() - 1; s = u * u + v * v; } while (s >= 1 || s == 0);
  s = sqrt(-2 * log(s) / s);
  spare = (float)(v * s);
  have = 1;
  return (float)(u * s);
}
#define MAXS (12000 * 700)
static float band[MAXS];
static int bn;
static void noise(double secs, double sd) { bn = (int)(secs * 12000); for (int i = 0; i < bn; i++) band[i] = (float)sd * gauss(); }
/* a station: text at hz from second at, db in 2.5 kHz against noise of sd 1; drift Hz/s; fade: down and up so many times a second */
static double station(const char *text, double hz, double at, double db, double drift, double fade) {
  jtty_payload_t p[JTTY_MAX_FRAMES];
  uint8_t t[JTTY_MAX_FRAMES * JTTY_NSYM];
  int nf = jtty_pack_text(text, p, NULL, 0), i0 = (int)(at * 12000), n = nf * JTTY_NSYM * JTTY_NSPS;
  for (int i = 0; i < nf; i++) jtty_frame_tones(p[i], t + i * JTTY_NSYM);
  double a = sqrt(2 * pow(10, db / 10) * 2500 / 6000), ph = 6 * uni(), pf = 3 * uni();
  static float w[JTTY_MAX_FRAMES * JTTY_NSYM * JTTY_NSPS + 200];
  if (drift == 0) { jtty_mod_wave(t, nf * JTTY_NSYM, (float)hz, 12000, w); i0 -= JTTY_MOD_RAMP; n += 2 * JTTY_MOD_RAMP; }
  else for (int i = 0; i < n; i++) { ph += 2 * M_PI * (hz + JTTY_BAUD * t[i / JTTY_NSPS] + drift * (i - n / 2) / 12000) / 12000; w[i] = (float)sin(ph); }
  for (int i = 0; i < n; i++) if (i0 + i >= 0 && i0 + i < bn) band[i0 + i] += (float)(a * (fade > 0 ? M_SQRT2 * fabs(sin(M_PI * fade * i / 12000 + pf)) : 1)) * w[i];
  return n / 12000.0;
}
/* static: every 2.5 s a crash 30 dB over the noise, gone in a tenth of a second */
static void crashes(void) { for (int i = 0; i < bn; i++) { double p = i % 30011; band[i] *= (float)(1 + 30 * exp(-p / 400)); } }
/* carriers: one steady, one keyed that wanders about, 14 and 18 dB over the noise */
static void carriers(void) {
  double a = 0, b = 0;
  for (int i = 0; i < bn; i++) {
    a += 2 * M_PI * 1000 / 12000;
    b += 2 * M_PI * (1500 + 100 * sin(i * 1e-5)) / 12000;
    int down = (i / 900) % 3 && (i / 9000) % 2;
    band[i] += (float)(5 * sin(a) + (down ? 8 * sin(b) : 0));
  }
}

/* ---- what came out of it ---- */

typedef struct { char text[90]; double at, hz, db; int frames, gap; } heard;
static heard got[4000];
static int ngot;
static int plain;                              /* OX=1 */
static void ox(const jtty_msg_t *m, void *x) {
  (void)x;
  if (m->done && ngot < 4000) { heard *h = &got[ngot++]; snprintf(h->text, sizeof h->text, "%s", m->text); h->at = (double)m->start / 12000; h->hz = m->freq; h->db = m->snr; h->frames = m->frames; h->gap = m->gap; }
}
static double spent, worst;
static void hear(void) {
  float x[256];
  if (getenv("DUMP")) {                        /* the band as it was, 12 kHz 16 bits, for another decoder */
    static int no;
    char f[300];
    snprintf(f, sizeof f, "%s/%04d.raw", getenv("DUMP"), no++);
    FILE *o = fopen(f, "wb");
    for (int i = 0; o && i < bn; i++) { float v = band[i] * 300; short q = (short)(v > 32767 ? 32767 : v < -32768 ? -32768 : v); fwrite(&q, 2, 1, o); }
    if (o) fclose(o);
  }
  jtty_rx_t *r = NULL;
  ngot = 0;
  lines[0] = 0;
  if (plain) { r = jtty_rx_create(ox, NULL); jtty_rx_set_band(r, 200, 2675); }
  else { app_jtty.close(); app_jtty.open(); }
  clock_t c0 = clock();
  for (int i = 0; i + 256 <= bn; i += 256) {
    clock_t c = clock();
    for (int k = 0; k < 256; k++) x[k] = 0.01f * band[i + k];
    if (plain) { jtty_rx_feed(r, x, 256); jtty_rx_poll(r); }
    else app_jtty.audio(x, 256, 1000 + i / 12000.0, i == 0);
    double d = (double)(clock() - c) / CLOCKS_PER_SEC;
    if (d > worst) worst = d;
  }
  spent += (double)(clock() - c0) / CLOCKS_PER_SEC;
  if (plain) jtty_rx_destroy(r);
  for (char *l = strtok(lines, "\n"); l; l = strtok(NULL, "\n")) {
    heard h;
    int done;
    char *t = l;
    if (l[0] != 'm' || sscanf(l, "m\t%*s\t%lf\t%lf\t%lf\t%d\t%d\t%d", &h.at, &h.hz, &h.db, &h.frames, &h.gap, &done) != 6 || !done) continue;
    for (int i = 0; i < 8 && t; i++) { t = strchr(t, '\t'); if (t) t++; }
    snprintf(h.text, sizeof h.text, "%s", t ? t : "");
    h.at -= 1000;
    if (ngot < 4000) got[ngot++] = h;
  }
  lines[0] = 0;
}

/* n messages, each in noise of its own: how many came whole */
enum { STATIC = 1, CARRIERS = 2 };
static double off_db, off_hz, off_at;
static int others;
static int many(const char *text, int n, double hz, double db, double drift, double fade, int what) {
  int good = 0;
  off_db = off_hz = off_at = others = 0;
  for (int i = 0; i < n; i++) {
    rs = 88172645463325252ull + (unsigned long long)i * 7919 + (unsigned long long)((db + 40) * 10) * 104729;
    double at = 2 + uni();
    noise(at + 7 + 2 * strlen(text) / 5.0, 1);
    if (what & STATIC) crashes();
    if (what & CARRIERS) carriers();
    station(text, hz, at, db, drift, fade);
    hear();
    int w = -1;
    for (int k = 0; k < ngot; k++) if (!strcmp(got[k].text, text)) w = k; else others++;
    if (w >= 0) { good++; off_db += got[w].db - db; off_hz += got[w].hz - hz; off_at += got[w].at - at; }
  }
  if (good) { off_db /= good; off_hz /= good; off_at /= good; }
  return good;
}

int main(int argc, char **argv) {
  static const char over2[] = "K1ABC 599 012";
  int quick = argc > 1 && !strcmp(argv[1], "quick");
  int n = quick ? 20 : 100, k;
  plain = getenv("OX") != NULL;
  if (argc > 4 && !strcmp(argv[1], "make")) {  /* make FILE HZ TEXT [HZ TEXT]...: one after another, 48 kHz floats, for tools/apps/band.c */
    FILE *f = fopen(argv[2], "wb");
    if (!f) return 1;
    app_jtty.open();
    for (int i = 3; i + 1 < argc; i += 2) { static float q[48000]; cmd("send\t1\t%s\t%s", argv[i], argv[i + 1]); over(); fwrite(wav, 4, (size_t)wn, f); fwrite(q, 4, 48000, f); }
    fclose(f);
    return 0;
  }
  if (argc > 2 && !strcmp(argv[1], "read")) {  /* read FILE: what's in one, hz and text */
    FILE *f = fopen(argv[2], "rb");
    if (!f) return 1;
    static float x[48000 * 60];
    size_t n = fread(x, 4, 48000 * 60, f);
    fclose(f);
    noise((double)n / 48000 + 5, 1e-4);
    for (size_t i = 24; i + 24 < n; i += 4) { float v = 0; for (int k = -24; k <= 24; k++) v += x[i + (size_t)k] * (k ? sinf((float)M_PI * k / 4) / ((float)M_PI * k) : 0.25f) * (0.54f + 0.46f * cosf((float)M_PI * k / 24)); band[i / 4 + 12000] += v; }
    hear();
    for (int i = 0; i < ngot; i++) printf("%.0f\t%.3f\t%s\n", got[i].hz, got[i].at - 1, got[i].text);
    return 0;
  }

  app_jtty.open();
  /* what goes out */
  {
    uint8_t t[JTTY_MAX_FRAMES * JTTY_NSYM];
    jtty_payload_t p[JTTY_MAX_FRAMES];
    int nf = jtty_pack_text(over2, p, NULL, 0), n = jtty_mod_length(nf * JTTY_NSYM) * 4;
    for (int i = 0; i < nf; i++) jtty_frame_tones(p[i], t + i * JTTY_NSYM);
    float *a = malloc(sizeof(float) * (size_t)n), far_ = 0, top = 0;
    jtty_mod_wave(t, nf * JTTY_NSYM, 1500, 48000, a);
    cmd("send\tx\t1500\t%s", over2);
    over();
    int lead = wn - n;
    for (int i = 0; i < n && lead >= 0; i++) { float d = fabsf(wav[lead + i] - a[i]); if (d > far_) far_ = d; if (fabsf(a[i]) > top) top = fabsf(a[i]); }
    ok(nf == 3 && lead == 9120 && far_ < 0.01f, "the sound is OpenX6100's own waveform: %.4f off at most, %.2f s", far_, wn / 48000.0);
    ok(asked > wn / 48000.0 && asked < wn / 48000.0 + 0.3, "the length it asks for: %.2f s", asked);
    free(a);
  }
  {
    static const char *const want[] = { "CQ VE7XYZ CQ", "K1ABC 599 007", "K1ABC TU CQ VE7XYZ CQ", "VE7XYZ", "K1ABC", "TU NOW K1ABC 599 007", "K1ABC AGN?", "599 007" };
    int good = 0;
    for (int k = 1; k <= 8; k++) {
      lines[0] = 0;
      cmd("key\tT%d\t%d\t1400\tVE7XYZ\tK1ABC\t7", k, k);
      over();
      noise(wn / 48000.0 + 4, 1);
      for (int i = 0; i + 4 < wn; i += 4) band[i / 4 + 12000] += 0.5f * wav[i];
      char b[60];
      snprintf(b, sizeof b, "t\tT%d\td\t", k);
      int said = strstr(lines, b) != NULL && strstr(lines, "e\t20") != NULL;
      hear();
      if (said && ngot == 1 && !strcmp(got[0].text, want[k - 1])) good++; else printf("     F%d: %d [%s]\n", k, said, ngot ? got[0].text : "");
    }
    ok(good == 8, "F1 to F8 sent and read: %d of 8", good);
  }
  lines[0] = 0;
  cmd("key\tA\t1\t1400\tVE7XYZ/P\tK1ABC\t7"); cmd("key\tB\t2\t1400\tVE7XYZ\t\t7"); cmd("send\tC\t1400\t   ");
  ok(!sending && strstr(lines, "t\tA\tc") && strstr(lines, "t\tB\tc") && strstr(lines, "t\tC\te"), "a call that isn't a plain one, none, no text: refused, nothing sent");
  lines[0] = 0;
  for (int i = 0; i < 9; i++) cmd("send\tQ%d\t1500\tNR %d", i, i);
  over();
  ok(strstr(lines, "t\tQ8\tf") && strstr(lines, "t\tQ7\td") && !sending, "eight wait at most, and go out in one over: %.1f s", wn / 48000.0);
  { noise(wn / 48000.0 + 4, 1); for (int i = 0; i + 4 < wn; i += 4) band[i / 4 + 12000] += 0.5f * wav[i]; hear(); ok(ngot == 8 && !strcmp(got[7].text, "NR 7"), "...all read: %d", ngot); }
  lines[0] = 0;
  cmd("send\tA\t1500\tONE"); cmd("send\tB\t2000\tTWO");
  over();
  { int first = wn; ok(sending && strstr(lines, "t\tA\td") && !strstr(lines, "t\tB\ta"), "another frequency: an over of its own (%.1f s)", first / 48000.0); over(); ok(!sending && strstr(lines, "t\tB\td"), "...which goes too"); }
  lines[0] = 0;
  cmd("send\tA\t1500\tTHIS IS A LONG ONE THAT IS STOPPED"); cmd("send\tB\t1500\tTHIS WAITS");
  wn = 0;
  for (int i = 0; i < 300; i++) wn += app_jtty.tx(wav, 480);
  cmd("stop");
  cmd("send\tC\t1500\tAFTER IT");
  sending = 0; cut = 0;
  app_jtty.tx_end(FTS_DONE);
  ok(strstr(lines, "t\tA\tx") && strstr(lines, "t\tB\tn") && sending, "Stop: that one stopped, the next not sent, one asked for since goes");
  over();
  ok(strstr(lines, "t\tC\td") != NULL, "...and is sent");
  lines[0] = 0;
  cmd("send\tA\t1500\tNOT NOW"); sending = 0; app_jtty.tx_end(FTS_MODE);
  ok(strstr(lines, "e\t23") && !sending, "refused by the radio: %s", strchr(lines, 'e'));

  {                                            /* the dial moves in the middle of a message, and a dropout */
    float x[256];
    int good = 0;
    for (int way = 0; way < 2; way++) {
      noise(16, 1);
      station("W2XX N0DX 599 018", 1500, 1, 0, 0, 0);
      app_jtty.close(); app_jtty.open();
      lines[0] = 0;
      for (int i = 0; i + 256 <= bn; i += 256) {
        int now = i / 256 == 220;              /* 4.7 s */
        if (now && way == 0) cmd("forget\t7079000");
        for (int k = 0; k < 256; k++) x[k] = 0.01f * (now || i / 256 > 220 ? gauss() : band[i + k]);
        app_jtty.audio(x, 256, 1000 + i / 12000.0, i == 0 || (now && way == 1));
      }
      char *end = NULL, *f = strstr(lines, "f\t7079000\n");
      double at = 0;
      int fr, gap, done, n = 0, first = 1;
      for (char *l = lines; *l; l = strchr(l, '\n') + 1) if (*l == 'm') { end = l; n++; if (sscanf(l, "m\t%*s\t%lf\t%*f\t%*f\t%d\t%d\t%d", &at, &fr, &gap, &done) != 4 || fabs(at - 1001) > 0.1) first = 0; }
      if (end && first && n > 1 && gap == 1 && done == 1 && (way || (f && f > end))) good++; else printf("%s", lines);
    }
    ok(good == 2, "the dial moves in the middle of a message, a dropout: it ends there, as not whole: %d of 2", good);
  }
  if (argc > 1 && !strcmp(argv[1], "crowd")) goto crowd;
  /* what comes in */
  if (plain) printf("     (OX: the engine as it came)\n");
  static const struct { double db; int need; } lev[] = { { -8, 99 }, { -10, 99 }, { -12, 98 }, { -13, 80 }, { -14, 30 }, { -15, 0 } };
  for (int i = 0; i < 6; i++) { k = many(over2, n, 1500, lev[i].db, 0, 0, 0); ok(k * 100 >= lev[i].need * n, "%.0f dB: %d of %d whole, %d not; %+.1f dB, %+.1f Hz, %+.3f s", lev[i].db, k, n, others, off_db, off_hz, off_at); }
  k = many("HELLO JOHN THIS IS A LONG FREE TEXT TO SEE WHAT COMES OUT AT THE OTHER END 73 K", n / 2, 1507.8, -11, 0, 0, 0); ok(k * 100 >= 95 * (n / 2), "80 characters at -11 dB: %d of %d", k, n / 2);
  { static const double hz[] = { 205, 1503.9, 2670 }; for (int i = 0; i < 3; i++) { k = many(over2, n / 2, hz[i], -11, 0, 0, 0); ok(k * 100 >= 95 * (n / 2), "at %.1f Hz, -11 dB: %d of %d", hz[i], k, n / 2); } }
  { static const double d[] = { 1, 2, 3, 5 }; for (int i = 0; i < 4; i++) { k = many(over2, n / 2, 1500, -8, d[i], 0, 0); ok(i > 2 || k * 100 >= (i == 2 ? 80 : 95) * (n / 2), "drifting %.0f Hz a second, -8 dB: %d of %d", d[i], k, n / 2); } }
  { static const double d[] = { 3, 1, 0.3, 0.1 }; for (int i = 0; i < 4; i++) { k = many(over2, n / 2, 1500, -4, 0, d[i], 0); ok(i > 1 || k * 100 >= 95 * (n / 2), "gone and back %.1f times a second, -4 dB on average: %d of %d", d[i], k, n / 2); } }
  { static const double d[] = { -4, -8, -10 }; for (int i = 0; i < 3; i++) { k = many(over2, n / 2, 1500, d[i], 0, 0, STATIC); ok(plain || i > 1 || k * 100 >= 95 * (n / 2), "static crashes, %.0f dB: %d of %d, %d not", d[i], k, n / 2, others); } }
  k = many(over2, n / 2, 2000, -8, 0, 0, CARRIERS); ok(plain || k * 100 >= 95 * (n / 2), "carriers beside it, one keyed, -8 dB: %d of %d, %d not", k, n / 2, others);
crowd:
  /* a crowded band: 10 stations over each other in time, 130 Hz apart, 25 dB between the strongest and the weakest */
  {
    int good = 0, sent = 0, no = 0;
    for (int r = 0; r < (quick ? 3 : 12); r++) {
      char t[10][30];
      rs = 777 + (unsigned)r * 1000003;
      noise(16, 1);
      for (int i = 0; i < 10; i++) { snprintf(t[i], 30, "W%dXY%c 599 %03d", i, 'A' + r, r * 10 + i + 1); station(t[i], 300 + i * 230, 1 + 8 * uni(), -8 + 25 * uni(), 0, 0); }
      hear();
      for (int i = 0; i < 10; i++) { sent++; for (int j = 0; j < ngot; j++) if (!strcmp(got[j].text, t[i])) { good++; break; } }
      for (int j = 0; j < ngot; j++) { int y = 0; for (int i = 0; i < 10; i++) y |= !strcmp(got[j].text, t[i]); no += !y; if (!y && getenv("SHOW")) printf("     %.0f Hz %.1f dB [%s]\n", got[j].hz, got[j].db, got[j].text); }
    }
    ok(good * 100 >= (quick ? 85 : 95) * sent, "ten stations at once, -8 to 17 dB: %d of %d whole, %d not", good, sent, no);
  }
  /* one strong station, and what its splatter is taken for */
  {
    int made = 0, good = 0;
    for (int i = 0; i < n / 2; i++) {
      rs = 31337 + (unsigned)i * 65537;
      noise(12, 1);
      station("W9XYZ TU NOW K1ABC 599 012", 500 + 1800 * uni(), 1.5, 15 + 30 * uni(), 0, 0);
      hear();
      for (int j = 0; j < ngot; j++) { if (!strcmp(got[j].text, "W9XYZ TU NOW K1ABC 599 012")) good++; else { made++; if (getenv("SHOW")) printf("     %.0f Hz %.1f dB [%s]\n", got[j].hz, got[j].db, got[j].text); } }
    }
    ok(good == n / 2 && made == 0, "one strong station, 15 to 45 dB: %d of %d, and %d made up beside it", good, n / 2, made);
  }
  if (argc > 1 && !strcmp(argv[1], "crowd")) return 0;
  /* nobody there: what does it make up? */
  spent = worst = 0;
  double min = quick ? 10 : 120;
  for (int w = 0; w < 3; w++) {
    int made = 0;
    for (int m = 0; m * 10 < min; m++) { rs = 4242 + (unsigned)m * 65537 + (unsigned)w * 99991; noise(600, 1); if (w & STATIC) crashes(); if (w & CARRIERS) carriers(); hear(); made += ngot; if (getenv("SHOW")) for (int i = 0; i < ngot; i++) printf("     %.0f Hz %.1f dB [%s]\n", got[i].hz, got[i].db, got[i].text); }
    ok(plain || made <= min / 60 + 0.5, "%s, %.0f minutes with nobody there: %d messages made up", w == 0 ? "noise" : w == 1 ? "static" : "carriers", min, made);
  }
  printf("     %.1f%% of one core, %.0f ms at most at a time\n", 100 * spent / (3 * min * 60), 1000 * worst);
  printf("%d of %d passed\n", pass, all);
  return pass != all;
}
