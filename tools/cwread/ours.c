/* ours.c — the reader under test: ours. GPL v3 or later. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cw_read.h"

static void add(char *out, char *guess, int cap, const cw_letter *l, int n) {
  for (int i = 0; i < n; i++) {
    if (l[i].sure && (int)strlen(out) + 6 < cap && !(l[i].sym == ' ' && (!*out || out[strlen(out) - 1] == ' '))) strcat(out, cwr_text(l[i].sym));
    if ((int)strlen(guess) + 6 < cap && !(l[i].sym == ' ' && !*guess)) strcat(guess, cwr_text(l[i].sym));
  }
}
void read_it(const float *x, int n, float hz, char *out, char *guess, int cap) {
  cw_ear *e = cwe_new();
  cw_letter l[400];
  int k;
  *out = *guess = 0;
  cw_reader *r = e ? cwr_new(e, hz > 0 ? hz : 700, 0) : NULL;
  if (!r) { strcpy(out, "NO NETWORKS"); return; }
  cwr_slow(r, getenv("CW_SLOW") != NULL);
  for (int i = 0; i < n; i += 600) {
    cwe_add(e, x + i, n - i < 600 ? n - i : 600);
    if (cwr_run(r, 0)) while ((k = cwr_take(r, l, 400))) add(out, guess, cap, l, k);
  }
  cwr_run(r, 1);
  while ((k = cwr_take(r, l, 400))) add(out, guess, cap, l, k);
  if (getenv("CW_WPM")) fprintf(stderr, "%.1f wpm at %.1f Hz\n", cwr_wpm(r), cwr_hz(r));
  cwr_free(r);
  cwe_free(e);
}
