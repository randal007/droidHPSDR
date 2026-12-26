/*
 * hell_test.c — Hellschreiber without a radio (apps/text/hell*.c): what one side sends goes through noise into the other's
 * receiver; the letters read wrong are counted, and the paper can be looked at. The frame (apps.c) is played by this file.
 *   hell_test                          all checks
 *   hell_test one KIND dB [WHAT V]...  one over; hell.pgm is the paper, as in fldigi (twice, one above the other) and lined up
 *   hell_test curve                    every kind against noise
 *   hell_test noise KIND SECONDS       only noise: letters read (none is right)
 *   hell_test snap KIND dB HZ          where Snap ends, from HZ beside it
 *   hell_test make KIND FILE HZ TEXT [WHAT V]...    an over, 48 kHz floats;  read KIND FILE HZ [WHAT V]...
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
#include "hell.h"
#include "text_app.h"

extern const droid_app app_hell;
static const droid_app *const a = &app_hell;

static int sending, reversed;
static char got[1 << 16], sent[1 << 16], other[1 << 16];
#define PAPER 500000
static unsigned char px[PAPER][28];
static long ph[PAPER], cols;
static unsigned char ours[PAPER];
static int two = 1, picture;
static double wide;
static void app(char *to, const char *s) {
  size_t n = strlen(to);
  for (; *s && n < 65000; s++) { if (*s == '\\' && s[1] == 'n') { to[n++] = ' '; s++; } else to[n++] = *s; }
  to[n] = 0;
}
static void line(const char *b) {
  if (getenv("LINES_T") && (*b == 't' || *b == 'a' || *b == 'b')) puts(b);
  if (!strncmp(b, "r\t", 2)) app(got, b + 2);
  else if (!strncmp(b, "o\t", 2)) app(sent, b + 2);
  else if (!strncmp(b, "m\t", 2)) { char id[20]; sscanf(b, "m\t%19s\t%d\t%lf\t%d", id, &two, &wide, &picture); }
  else if (!strncmp(b, "k\t", 2)) reversed = b[2] == '1';
  else if (!strncmp(b, "p\t", 2)) {
    long c, p; int s, at;
    sscanf(b, "p\t%ld\t%ld\t%d\t%n", &c, &p, &s, &at);
    for (const char *d = b + at; *d; d += 28, c++) if (c < PAPER) {
      for (int i = 0; i < 28; i++) { int v = d[i]; px[c][i] = (unsigned char)(v >= 'A' && v <= 'Z' ? v - 'A' : v >= 'a' && v <= 'z' ? v - 'a' + 26 : v >= '0' && v <= '9' ? v - '0' + 52 : v == '+' ? 62 : 63); }
      ph[c] = p; ours[c] = (unsigned char)s; cols = c + 1;
    }
  } else if (!strncmp(b, "a\t", 2)) { long c, d, p; sscanf(b, "a\t%ld\t%ld\t%ld", &c, &d, &p); for (; c < d && c < PAPER; c++) ph[c] = p; }
  else if (!strncmp(b, "q\t", 2) || !strncmp(b, "e\t", 2)) { app(other, b); app(other, "|"); }
}
void app_say(const char *f, ...) {
  static char b[8192];
  va_list v;
  va_start(v, f);
  int n = vsnprintf(b, 4096, f, v);
  va_end(v);
  if (n >= 4096) { printf("FAIL a line of %d is longer than app_say takes\n", n); exit(1); }
  line(b);
}
int app_send(int lo, int hi, double secs) { (void)lo; (void)hi; (void)secs; sending = 1; return 1; }
int app_sending(void) { return sending; }
int app_on_air(void) { return sending; }
void app_send_cut(void) {}
int app_tap_muted(void) { return 0; }

static void cmd(const char *f, ...) {
  static char b[4096];
  char *w[17];
  va_list v;
  va_start(v, f);
  vsnprintf(b, sizeof b, f, v);
  va_end(v);
  int n = 0;
  for (char *p = b; n < 16;) { w[n++] = p; p = strchr(p, '\t'); if (!p) break; *p++ = 0; }
  for (int i = n; i < 17; i++) w[i] = "";
  a->cmd(n, w);
}

static float *wav;
static long wn;
static void over(void) {
  free(wav);
  wav = malloc(sizeof(float) * 48000 * 1800);
  wn = 0;
  int n;
  do { n = a->tx(wav + wn, 480); wn += n; } while (n == 480 && wn < 48000L * 1799);
  sending = 0;
  a->tx_end(FTS_DONE);
}
static double gauss(void) {
  double u = (rand() + 1.0) / (RAND_MAX + 2.0), v = (rand() + 1.0) / (RAND_MAX + 2.0);
  return sqrt(-2 * log(u)) * cos(2 * M_PI * v);
}
static double clock_off;                       /* their clock, % */
static double fade, qrm;                       /* fades a second; a carrier 150 Hz up, of this strength */
/* snr: the peak's power (key down) against the noise in 2.5 kHz */
static void hear(double snr, double before, double after) {
  static float h[97];
  static int have;
  if (!have) {
    double s = 0;
    for (int i = 0; i < 97; i++) { double t = (i - 48) / 4.0; h[i] = (float)((t == 0 ? 1 : sin(M_PI * t * 0.9) / (M_PI * t * 0.9)) * (0.54 + 0.46 * cos(M_PI * (i - 48) / 48))); s += h[i]; }
    for (int i = 0; i < 97; i++) h[i] /= (float)s;
    have = 1;
  }
  double sd = snr > 90 ? 1e-6 : sqrt(0.48 / pow(10, snr / 10) * 6000 / 2500), rate = 4 * (1 + clock_off / 100);
  long total = (long)((before + after) * 12000 + (double)wn / rate), off = (long)(before * 12000);
  float x[256];
  int tick = 0;
  for (long q = 0; q < total; q += 256) {
    for (int i = 0; i < 256; i++) {
      double c = (double)(q + i - off) * rate, v = 0;
      long c0 = (long)floor(c);
      float fr = (float)(c - (double)c0);
      if (c > -48 && c < (double)wn + 48) for (int j = 0; j < 97; j++) { long p = c0 + j - 48; if (p >= 0 && p < wn - 1) v += h[j] * (wav[p] * (1 - fr) + wav[p + 1] * fr); }
      double g = fade > 0 ? 0.55 + 0.45 * sin(2 * M_PI * fade * (double)(q + i) / 12000.0) : 1;
      x[i] = (float)(0.1 * (v * g + sd * gauss() + qrm * sin(2 * M_PI * (text_hz + 150) * (double)(q + i) / 12000.0)));
    }
    a->audio(x, 256, 0, q == 0);
    tick += 256;
    if (tick >= 1200) { tick -= 1200; a->tick(); }
  }
}
static int distance(const char *s, const char *t) {
  int n = (int)strlen(s), m = (int)strlen(t), *d = calloc((size_t)m + 1, sizeof(int));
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

static double wait_more;                       /* seconds later: their columns begin elsewhere in ours */
static const char fox[] = "CQ CQ CQ DE K1ABC K1ABC K1ABC PSE K THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG 0123456789 W9XYZ DE K1ABC UR RST 599 599 NAME JOHN QTH BOSTON, MA";
static double run(const char *t, double snr, int off) {        /* wrong characters, % */
  got[0] = sent[0] = 0;
  cmd("send\t%s", t);
  over();
  if (off) cmd("hz\t%d", text_hz + off);
  got[0] = 0;
  hear(snr, 2.3 + wait_more, 2);
  if (off) cmd("hz\t%d", text_hz - off);
  return 100.0 * distance(t, got) / (double)strlen(t);
}

/* the paper from column `from`: above, twice as fldigi has it; below, lined up */
static void draw(const char *file, long from) {
  int sx = (int)lround(wide * 1.5), sy = 2, per = 1500 / sx, w = per * sx, lines = (int)((cols - from + per - 1) / per);
  if (lines > 14) lines = 14;
  int one = 28 * sy, lh = one * 3 + 14, hh = lines * lh;
  unsigned char *im = malloc((size_t)w * (size_t)hh);
  memset(im, 235, (size_t)w * (size_t)hh);
  for (int l = 0; l < lines; l++) for (int c = 0; c < per; c++) {
    long q = from + (long)l * per + c;
    for (int r = 0; r < 28 * 3; r++) {
      int v;
      if (r < 56) { long g = q + (r >= 28 ? two : 0); v = g < cols ? px[g][r % 28] : 0; }
      else {
        long p = ph[q < cols ? q : cols - 1] + r - 56, g = q + (p >= 0 ? p / 28 : -((27 - p) / 28)) * two;
        int i = (int)(((p % 28) + 28) % 28);
        v = g >= 0 && g < cols && q < cols ? px[g][i] : 0;
      }
      for (int y = 0; y < sy; y++) for (int x = 0; x < sx; x++)
        im[(l * lh + (r < 56 ? 55 - r : 56 + 5 + 83 - r - 28 + 28) * 1 * sy - (r < 56 ? 0 : 0) + y) * w % (w * hh) + c * sx + x] = (unsigned char)(255 - v * 4);
    }
  }
  FILE *f = fopen(file, "wb");
  fprintf(f, "P5\n%d %d\n255\n", w, hh);
  fwrite(im, 1, (size_t)w * (size_t)hh, f);
  fclose(f);
  free(im);
}

/* a contact for pictures: what the paper holds, as a script (mock-ups) */
static void scene(const char *file) {
  char b[400];
  cmd("set\tkind\tfeld"); cmd("hz\t1000");
  static const char *const say[] = { "CQ CQ CQ de K1ABC K1ABC K1ABC pse k", "K1ABC de VE7XYZ VE7XYZ kn", "VE7XYZ de K1ABC tnx for the call ur rst 579 579 name John qth Boston, MA hw cpy? kn",
    "K1ABC de VE7XYZ ur rst 599 599 name Bob qth Nelson BC FHC# 1234 btu K1ABC de VE7XYZ kn", "VE7XYZ de K1ABC fb Bob tnx fer nice qso 73 73 sk" };
  fade = 0.07;
  for (int i = 0; i < 5; i++) {
    int me = i % 2;
    cmd("set\tfont\t%d", me ? 0 : 4);
    if (me) { snprintf(b, sizeof b, "send\t%s", say[i]); cmd("%s", b); over(); }
    else { long from = cols; cmd("send\t%s", say[i]); over(); for (; from < cols; from++) ours[from] = 2; hear(i == 2 ? 5 : 9, 0.6, 0.6); }
  }
  FILE *f = fopen(file, "w");
  fprintf(f, "window.HELL={wide:%.3f,cols:[", wide);
  for (long c = 0; c < cols; c++) if (ours[c] != 2) {   /* 2: the other station's over on its way out, not on our paper */ fprintf(f, "[%ld,%d,\"", ph[c], ours[c]); for (int r = 0; r < 28; r++) fprintf(f, "%02x", px[c][r]); fprintf(f, "\"],"); }
  fprintf(f, "]};\n");
  fclose(f);
  printf("%ld columns\n[%s]\n", cols, got);
}

static void silence(void) { free(wav); wav = calloc(48000, 4); wn = 48000; }

int main(int argc, char **argv) {
  srand(7);
  a->open();
  cmd("sql\t0");
  cmd("set\tfont\t4");
  if (argc > 3 && !strcmp(argv[1], "one")) {
    cmd("set\tkind\t%s", argv[2]);
    for (int i = 4; i + 1 < argc; i += 2) {
      if (!strcmp(argv[i], "clock")) clock_off = atof(argv[i + 1]);
      else if (!strcmp(argv[i], "fade")) fade = atof(argv[i + 1]);
      else if (!strcmp(argv[i], "qrm")) qrm = atof(argv[i + 1]);
      else cmd("set\t%s\t%s", argv[i], argv[i + 1]);
    }
    cmd("hz\t1500");
    long from = cols;
    double e = run(fox, atof(argv[3]), 0);
    (void)from;
    for (from = 0; from < cols && ours[from]; from++) {}
    while (from < cols && ours[from]) from++;
    draw("hell.pgm", from);
    printf("%.1f%% wrong, %.1f s, %ld columns\n%s\n%s\n", e, (double)wn / 48000, cols, got, other);
    return 0;
  }
  if (argc > 2 && !strcmp(argv[1], "scene")) { scene(argv[2]); return 0; }
  if (argc > 3 && !strcmp(argv[1], "noise")) {
    cmd("set\tkind\t%s", argv[2]);
    cmd("hz\t1500");
    silence();
    hear(0, atof(argv[3]), 0);
    printf("%s, %s s of noise: %zu letters [%s]\n", argv[2], argv[3], strlen(got), got);
    draw("hell.pgm", 0);
    return 0;
  }
  if (argc > 4 && (!strcmp(argv[1], "make") || !strcmp(argv[1], "read"))) {
    int mk = argv[1][0] == 'm';
    cmd("set\tkind\t%s", argv[2]);
    for (int o = mk ? 6 : 5; o + 1 < argc; o += 2) cmd("set\t%s\t%s", argv[o], argv[o + 1]);
    cmd("hz\t%s", argv[4]);
    FILE *f = fopen(argv[3], mk ? "wb" : "rb");
    if (!f) return 1;
    if (mk) { cmd("send\t%s", argv[5]); over(); fwrite(wav, 4, (size_t)wn, f); static float q[48000]; fwrite(q, 4, 48000, f); }
    else { wav = malloc(4 * 48000 * 600); wn = (long)fread(wav, 4, 48000 * 600, f); hear(60, 2, 2); fputs(got, stdout); draw("hell.pgm", 0); }
    fclose(f);
    return 0;
  }
  if (argc > 1 && !strcmp(argv[1], "curve")) {
    for (const hell_kind *k = hell_kinds; k->id; k++) if (!hell_picture(k) && (argc < 3 || strstr(argv[2], k->id))) {
      printf("%-9s", k->id);
      cmd("set\tkind\t%s", k->id);
      cmd("hz\t1500");
      for (int s = 9; s >= -15; s -= 3) { double e = 0; for (int i = 0; i < 4; i++) e += run(fox, s, 0) / 4; printf(" %3d dB %4.1f%%", s, e); }
      printf("\n");
      fflush(stdout);
    }
    return 0;
  }
  if (argc > 4 && !strcmp(argv[1], "snap")) {          /* snap KIND dB HZ: from HZ beside it, 40 times */
    cmd("set\tkind\t%s", argv[2]);
    for (int i = 0; i < 40; i++) { cmd("hz\t1500"); cmd("send\t%.*s", 40 + i, fox); over(); cmd("hz\t%d", 1500 + atoi(argv[4])); cmd("set\tsnap\t1"); hear(atof(argv[3]), -2 - i * 0.05, -0.6 * (double)wn / 48000); printf("%d ", text_hz - 1500); }
    printf("\n");
    return 0;
  }
  if (argc > 1 && !strcmp(argv[1], "junk")) goto junk;
  /* every kind there and back, and the picture kinds at least on their way */
  for (const hell_kind *k = hell_kinds; k->id; k++) {
    cmd("set\tkind\t%s", k->id);
    cmd("hz\t1500");
    if (hell_picture(k)) { long c0 = cols; got[0] = 0; run("K1ABC TEST", 20, 0); ok(cols > c0 + 40 && !got[0], "%s: %ld columns of paper, nothing read", k->id, cols - c0); continue; }
    double e = run(fox, 60, 0);
    ok(e < 0.8 && !strcmp(sent, fox), "%s without noise: %.1f%% wrong, and what went out is said (%.0f s)", k->id, e, (double)wn / 48000);
  }
  static const struct { const char *id; double snr, most; } weak[] = { { "feld", -2, 5 }, { "slow", -6, 3 }, { "fm105", -6, 4 }, { "fm245", -6, 4 }, { "psk105", -6, 5 }, { "psk245", -3, 5 }, { "msk31", -9, 3 }, { "msk63", -9, 5 }, { "duplo", 6, 3 }, { "press", 3, 3 }, { "hell80", 0, 3 }, { "x5", 6, 3 }, { "x9", 9, 3 } };
  for (unsigned i = 0; i < sizeof weak / sizeof *weak; i++) {
    cmd("set\tkind\t%s", weak[i].id);
    double e = run(fox, weak[i].snr, 0);
    ok(e < weak[i].most, "%s at %.0f dB: %.1f%% wrong", weak[i].id, weak[i].snr, e);
  }
  static const char *const usual[] = { "feld", "fm105", "fm245", "psk105", "psk245" };
  for (int i = 0; i < 5; i++) {
    cmd("set\tkind\t%s", usual[i]);
    double e;
    clock_off = 0.3; e = run(fox, 10, 0); ok(e < 3, "%s, their clock 0.3 %% off: %.1f%% wrong", usual[i], e);
    clock_off = -0.3; e = run(fox, 10, 0); ok(e < 3, "%s, 0.3 %% the other way: %.1f%% wrong", usual[i], e); clock_off = 0;
    e = run(fox, 10, 10); ok(e < 3, "%s tuned 10 Hz off: %.1f%% wrong", usual[i], e);
    fade = 0.2; e = run(fox, 15, 0); ok(e < (i ? 6 : 25), "%s fading 20 dB every 5 s: %.1f%% wrong", usual[i], e); fade = 0;
    qrm = 0.5; e = run(fox, 15, 0); ok(e < (i == 2 || i == 4 ? 101 : 6), "%s with a carrier 150 Hz above: %.1f%% wrong", usual[i], e); qrm = 0;
    for (int f = 0; f < 15; f += 7) { cmd("set\tfont\t%d", f); cmd("set\twide\t%d", f == 7 ? 2 : 1); e = run(fox, 15, 0); ok(e < 6, "%s, font %d%s: %.1f%% wrong", usual[i], f, f == 7 ? ", double width" : "", e); }
    cmd("set\tfont\t4"); cmd("set\twide\t1");
  }
  /* the other way round: sent so, and noticed */
  cmd("set\tkind\tfm105"); cmd("set\trev\t1");
  { double e = run(fox, 15, 0); ok(e < 1, "fm105 reversed at both ends: %.1f%% wrong", e); }
  { cmd("send\t%s", fox); over(); cmd("set\trev\t0"); hear(15, 1, 0); ok(reversed, "fm105 reversed at one end: it's noticed"); }
  cmd("set\tkind\tpsk105"); cmd("set\trev\t1");
  { double e = run(fox, 15, 0); ok(e < 1, "psk105 reversed at both ends: %.1f%% wrong", e); }
  { cmd("send\t%s", fox); over(); cmd("set\trev\t0"); got[0] = 0; hear(15, 1, 0); double e = 100.0 * distance(fox, got) / (double)strlen(fox); ok(e > 50, "psk105 reversed at one end can't be read: %.1f%% wrong", e); }
  /* wherever their columns begin in ours */
  static const char *const starts[] = { "duplo", "duplo490", "feld", "fm105" };
  for (int i = 0; i < 4; i++) for (int j = 1; j < 4; j++) {
    cmd("set\tkind\t%s", starts[i]);
    wait_more = j * hell_two(hell_find(starts[i])) / hell_find(starts[i])->cols / 4;
    double e = run(fox, 15, 0); ok(e < 2, "%s, their columns beginning %d/4 into ours: %.1f%% wrong", starts[i], j, e);
  }
  wait_more = 0;
  /* the squelch closes right after the call */
  static const char *const last[] = { "feld", "msk31", "slow", "duplo", "press", "x5", "x9" };
  for (int i = 0; i < 7; i++) {
    cmd("set\tkind\t%s", last[i]); cmd("set\tdots\t0"); cmd("sql\t4"); cmd("send\tCQ DE K1ABC"); over(); got[0] = 0; hear(15, 2, 9);
    ok(strstr(got, "CQ DE K1ABC ") != NULL, "%s with the squelch on, the end isn't lost: \"%s\"", last[i], got); cmd("sql\t0"); cmd("set\tdots\t1");
  }
  /* only noise, only a carrier, only CW: nothing to read */
junk:
  if (argc > 2) goto typed;
  for (int i = 0; i < 5; i++) {
    cmd("set\tkind\t%s", usual[i]);
    silence(); got[0] = 0; hear(0, 300, 0); ok(strlen(got) < 12, "%s, five minutes of noise: %zu letters [%s]", usual[i], strlen(got), got);
    for (int w = 0; w < 3; w++) {
      static const char *const what[] = { "a carrier", "CW", "a carrier 40 Hz up" };
      free(wav); wn = 48000L * 60; wav = malloc(sizeof(float) * (size_t)wn);
      static const char morse[] = "10111010001110101110100011101011101110100010111010001110100000";
      for (long j = 0; j < wn; j++) wav[j] = (float)((w != 1 || morse[j / 2880 % 62] == '1') * sin(2 * M_PI * (1500 + (w == 2 ? 40 : 0)) * (double)j / 48000));
      got[0] = 0; hear(10, 1, 1); ok(strlen(got) < 15, "%s, a minute of %s: %zu letters [%.60s]", usual[i], what[w], strlen(got), got);
    }
  }
  /* a tap beside it */
  for (int i = 0; i < 4; i++) {
    cmd("set\tkind\t%s", usual[i]);
    cmd("hz\t1500"); cmd("send\t%s", fox); over(); cmd("hz\t1545"); other[0] = 0; cmd("set\tsnap\t1"); hear(8, -2, -40);
    ok(abs(text_hz - 1500) <= 12, "%s, Snap from 45 Hz above: %d Hz (%s)", usual[i], text_hz, other); cmd("hz\t1500");
  }
  /* typed on while it idles; Stop */
typed:
  cmd("set\tkind\tfeld");
  { cmd("send\tONE "); cmd("hold\t1"); static float x[48000 * 8]; a->tx(x, 48000 * 8); cmd("send\tTWO"); cmd("hold\t0"); free(wav); wav = malloc(4 * 48000 * 60); memcpy(wav, x, sizeof x); wn = 48000 * 8; int n; while ((n = a->tx(wav + wn, 480)) == 480) wn += n; sending = 0; a->tx_end(FTS_DONE);
    got[0] = 0; hear(40, 1, 2); ok(strstr(got, "ONE TWO") != NULL, "typed on while it idled, one over: \"%s\"", got); }
  { cmd("send\ta long text that is stopped before it has gone out, all of it"); static float x[48000 * 3]; a->tx(x, 48000 * 3); cmd("stop"); int n = 0, m; float y[480]; while ((m = a->tx(y, 480)) == 480 && n < 48000 * 30) n += m; sending = 0; a->tx_end(FTS_DONE);
    ok(n < 48000 * 2.5, "Stop ends it in %.2f s", n / 48000.0); }
  /* a letter of the phone's own drawing; every font's look */
  { cmd("set\tglyph\t14:ff,81,81,ff"); long c0 = cols; cmd("send\tA\016B"); over(); int hit = 0; for (long c = c0; c + 3 < cols; c++) hit += px[c][0] == 63 && px[c][15] == 63 && px[c][16] == 0 && px[c + 1][4] == 0 && px[c + 1][14] == 63 && px[c + 3][8] == 63; ok(hit == 1, "a drawn sign goes out as it is (%d)", hit); ok(strstr(sent, "A\016B") != NULL, "...and is said"); }
  printf("%d of %d passed\n", pass, all);
  return pass != all;
}
