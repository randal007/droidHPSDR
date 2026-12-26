/*
 * fldigi_check.c — our Hellschreiber against fldigi's: a sender and a receiver written after fldigi 4.2.13's feld.cxx (get_font_data,
 * tx_char, send_symbol, rx, FSKH_rx: the order of the dots, the speeds, which tone is black), so that two mistakes of our own can't
 * hide each other. 8 kHz, as fldigi. Run by build.sh:
 *   fldigi_check send KIND FILE TEXT   48 kHz floats at 1500 Hz, as fldigi sends it
 *   fldigi_check draw KIND FILE TEXT   what fldigi's paper shows of a file of ours, and how many dots of TEXT are right on it
 * GPL v3 or later.
 */
#include <complex.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "hell.h"
#include "hell_fonts.h"

static const struct { const char *id; double cols, shift; } KIND[] = { { "feld", 17.5, 0 }, { "slow", 2.1875, 0 }, { "x5", 87.5, 0 }, { "x9", 157.5, 0 }, { "fm245", 17.5, 122.5 }, { "fm105", 17.5, 55 }, { "hell80", 35, 300 } };

static int columns(const char *t, int *c) {
  int n = 0;
  for (; *t; t++) {
    const hell_glyph *g = &hell_font[4][*t - 32];
    c[n++] = 0;
    if (*t == ' ') { c[n++] = 0; c[n++] = 0; c[n++] = 0; }
    for (int i = 0; i < g->n; i++) c[n++] = g->c[i];
    c[n++] = 0;
  }
  return n;
}

int main(int argc, char **argv) {
  int k = 0, c[2000];
  if (argc < 5) return 2;
  while (k < 7 && strcmp(KIND[k].id, argv[2])) k++;
  if (k == 7) return 2;
  double cols = KIND[k].cols, shift = KIND[k].shift;
  if (!strcmp(argv[1], "send")) {
    char t[400];
    snprintf(t, sizeof t, "...%s...", argv[4]);
    int n = columns(t, c);
    FILE *f = fopen(argv[3], "wb");
    double ph = 0, amp = 0, step = cols * 14 / 48000;
    for (int i = 0; i < 24000; i++) { float v = 0; fwrite(&v, 4, 1, f); }
    for (double p = 0; p < n * 14; p += step) {               /* dot after dot, a column from below */
      int d = (int)p, on = c[d / 14] >> d % 14 & 1;
      amp += (on - amp) * (cols > 40 ? 1 : 0.03);
      ph += 2 * M_PI * (1500 + (shift ? (on ? -1 : 1) * shift / 2 : 0)) / 48000;
      float v = (float)(sin(ph) * (shift ? 1 : amp));
      fwrite(&v, 4, 1, f);
    }
    for (int i = 0; i < 96000; i++) { float v = 0; fwrite(&v, 4, 1, f); }
    fclose(f);
    return 0;
  }
  static float x[48000 * 200];
  FILE *f = fopen(argv[3], "rb");
  long n = (long)fread(x, 4, sizeof x / 4, f), m = n / 6;
  fclose(f);
  /* down to 0 Hz, a moving average for its filter, then its strength or how fast it turns, a dot at a time, 28 a column */
  double complex *z = calloc((size_t)m, sizeof *z), prev = 0;
  int len = (int)(shift ? 8000 / (4 * shift) : 8000 / (cols * 14) * 0.7);
  if (len < 1) len = 1;
  for (long i = 0; i < m; i++) z[i] = x[i * 6] * cexp(-I * 2 * M_PI * 1500 * (double)i / 8000);
  static unsigned char dot[2000000];
  double peak = 0, count = 0, turn = 0;
  long nd = 0;
  for (long i = 0; i < m; i++) { double complex s = 0; for (int j = 0; j < len && j <= i; j++) s += z[i - j]; if (cabs(s) > peak) peak = cabs(s); }
  for (long i = 0; i < m; i++) {
    double complex s = 0;
    for (int j = 0; j < len && j <= i; j++) s += z[i - j];
    turn += (carg(conj(prev) * s) * 8000 / M_PI / (shift / 2 + 1e-9) - turn) / 4;                       /* phi2freq, bbfilt */
    prev = s;
    if ((count += cols * 28 / 8000) < 1) continue;
    count -= 1;
    dot[nd++] = shift ? cabs(s) > 0.2 * peak && 0.5 * (turn + 1) < 0.5 : cabs(s) > 0.5 * peak;          /* vid 1 = white */
  }
  int w = columns(argv[4], c), best = 0;
  long at = 0;
  for (long o = 0; o + w * 28 < nd; o++) { int r = 0; for (int d = 0; d < w * 28; d++) r += dot[o + d] == (c[d / 28] >> d % 28 / 2 & 1); if (r > best) { best = r; at = o; } }
  if (argc > 5) for (int r = 26; r >= 0; r -= 2) { for (int q = 0; q < w && q < 100; q++) putchar(dot[at + q * 28 + r] ? '#' : '.'); putchar('\n'); }
  printf("%.1f\n", 100.0 * best / (w * 28));
  return 0;
}
