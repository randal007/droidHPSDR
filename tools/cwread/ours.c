/* ours.c — the reader under test: ours. GPL v3 or later. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cw_find.h"
#include "cw_test.h"

static void add(char *out, char *guess, int cap, const cw_letter *l, int n) {
  for (int i = 0; i < n; i++) {
    if (l[i].sure && (int)strlen(out) + 6 < cap && !(l[i].sym == ' ' && (!*out || out[strlen(out) - 1] == ' '))) strcat(out, cwr_text(l[i].sym));
    if ((int)strlen(guess) + 6 < cap && !(l[i].sym == ' ' && !*guess)) strcat(guess, cwr_text(l[i].sym));
  }
}
static struct { heard *to; int n, cap; } all;
static heard *of(int id) {
  for (int i = 0; i < all.n; i++) if (all.to[i].id == id) return &all.to[i];
  if (all.n == all.cap) return NULL;
  memset(&all.to[all.n], 0, sizeof *all.to);
  all.to[all.n].id = id;
  return &all.to[all.n++];
}
static void text(void *who, int id, const cw_letter *l, int n) {
  (void)who;
  heard *h = of(id);
  if (h) add(h->sure, h->all, sizeof h->sure, l, n);
}
int read_all(const float *x, int n, heard *to, int cap, int move_at, float by) {
  all.to = to; all.n = 0; all.cap = cap;
  cw_find *f = cwf_new(text, NULL);
  if (!f) return -1;
  int most = 0;
  for (int i = 0; i < n; i += 1200) {
    if (move_at && i / 1200 == move_at / 1200) cwf_break(f, by);
    cwf_audio(f, x + i, n - i < 1200 ? n - i : 1200);
    cwf_info l[CWF_MAX];
    int k = cwf_list(f, l);
    most = k > most ? k : most;
    for (int j = 0; j < k; j++) { heard *h = of(l[j].id); if (h) { h->hz = l[j].hz; h->db = l[j].db; if (l[j].wpm > 0) h->wpm = l[j].wpm; if (h->first == 0) h->first = i / 12000.0f; } }
  }
  cwf_break(f, 0);
  cwf_free(f);
  return all.n;
}
void read_it(const float *x, int n, float hz, char *out, char *guess, int cap) {
  cw_ear *e = cwe_new();
  cw_letter l[400];
  int k;
  *out = *guess = 0;
  if (hz == 0) {                                               /* everything in the passband */
    static heard h[200];
    int m = read_all(x, n, h, 200, 0, 0);
    if (m < 0) strcpy(out, "NO NETWORKS");
    for (int i = 0; i < m; i++) { snprintf(out + strlen(out), (size_t)cap - strlen(out), "%s ", h[i].sure); snprintf(guess + strlen(guess), (size_t)cap - strlen(guess), "%s%.0f: %s", i ? "  |  " : "", h[i].hz, h[i].all); }
    return;
  }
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
