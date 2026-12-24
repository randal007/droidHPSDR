/* rec.c: the mode finder over a recording: rec FILE RATE. FILE: 32 bit floats, I first ("-": ffmpeg -i x.wav -f f32le - | rec - 192000). Every ten seconds what it found. GPL v3 or later. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "finder_wide.h"
int main(int c, char **v) { (void)c; int fs = atoi(v[2]); FILE *i = strcmp(v[1], "-") ? fopen(v[1], "rb") : stdin; finder *f = fnd_new();
  static float b[2 * 48000];
  long n = 0; int told = 0; fnd_sig l[64];
  while (fread(b, 8, (size_t)(fs / 20), i) == (size_t)(fs / 20)) { fnd_iq(f, b, fs / 20, fs, 14100000); n += fs / 20;
    while (fnd_work(f)) {}
    int t = (int)(n / fs);
    if (t % 10 == 0 && t != told) { told = t; int m = fnd_list(f, l, 64); printf("%4d s:", t); for (int k = 0; k < m; k++) printf(" %s %s %.0f-%.0f x%.2f%s;", fnd_name(l[k].mode), l[k].kind, l[k].lo - 14100000, l[k].hi - 14100000, l[k].score, l[k].said > 0 ? " said" : ""); printf("  [ws %.2f rs %.2f va %.2f r1 %.2f r2 %.2f vt %.2f ss %.2f]\n", fnd_wbest[0], fnd_wbest[1], fnd_wbest[2], fnd_wbest[3], fnd_wbest[4], fnd_wbest[5], fnd_wbest[6]); memset(fnd_wbest, 0, sizeof fnd_wbest); } }
  return 0; }
