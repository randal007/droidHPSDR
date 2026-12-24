/*
 * wefax_app.c — see wefax_app.h: the commands and lines, the charts kept for a screen that connects again. Everything runs on the app's thread
 * (apps.h); nothing is ever sent. GPL v3 or later.
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "app_tap.h"
#include "app_tx.h"
#include "apps.h"
#include "wefax_app.h"

#define KEPT 4                                 /* finished charts, the newest last */
#define LINES 8                                /* asked for again, every 100 ms: a whole chart at once would hold up the link */

static double mono(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }

static void enc64(const uint8_t *p, int n, char *o) {
  static const char B64[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  for (; n > 0; p += 3, n -= 3) {
    unsigned v = (unsigned)p[0] << 16 | (n > 1 ? p[1] : 0) << 8 | (n > 2 ? p[2] : 0);
    *o++ = B64[v >> 18]; *o++ = B64[v >> 12 & 63]; *o++ = n > 1 ? B64[v >> 6 & 63] : '='; *o++ = n > 2 ? B64[v & 63] : '=';
  }
  *o = 0;
}

static wf_set set = { 1, 1, 1, 0, 0, 0 };
static const wf_chart *cur;
static wf_chart *kept[KEPT];
static struct { char id[16]; int row, to; } ask;       /* lines asked for again; to: -1 all there are */

static void say_p(const wf_chart *c) { app_say("p\t%s\t%d\t%d\t%c\t%.0f\t%lld", c->id, c->lpm, c->ioc, c->how, c->utc, c->hz); }
static void say_m(const wf_chart *c) { app_say("m\t%s\t%d\t%d\t%.1f\t%.5f\t%d", c->id, c->lpm, c->ioc, c->shift, c->slant, c->sure); }
static void say_l(const wf_chart *c, int row) { char b[(WF_W + 2) / 3 * 4 + 1]; enc64(c->g + (size_t)row * WF_W, WF_W, b); app_say("l\t%s\t%d\t%s", c->id, row, b); }
static void say_k(const wf_chart *c) {
  app_say("k\t%s\t%d\t%d\t%c\t%.0f\t%lld\t%d\t%.1f\t%.5f\t%d\t%c", c->id, c->lpm, c->ioc, c->how, c->utc, c->hz, c->rows, c->shift, c->slant, c->sure, c->end);
}

static void start(wf_chart *c) { cur = c; c->hz = app_heard_on(); say_p(c); }
static void row(const wf_chart *c, int r) { say_l(c, r); }
static void finish(wf_chart *c) {
  cur = NULL;
  uint8_t *g = realloc(c->g, (size_t)c->rows * WF_W);
  if (g) c->g = g;
  wf_free(kept[0]);
  memmove(kept, kept + 1, sizeof kept - sizeof kept[0]);
  kept[KEPT - 1] = c;
  say_k(c);
}
static void gone(wf_chart *c) { cur = NULL; app_say("x\t%s", c->id); wf_free(c); }
static const wf_out OUT = { start, row, say_m, finish, gone };

static const wf_chart *by_id(const char *id) {
  if (cur && !strcmp(cur->id, id)) return cur;
  for (int i = 0; i < KEPT; i++) if (kept[i] && !strcmp(kept[i]->id, id)) return kept[i];
  return NULL;
}
static void send_lines(void) {
  if (!*ask.id) return;
  const wf_chart *c = by_id(ask.id);
  int to = !c ? 0 : ask.to < 0 || ask.to > c->rows ? c->rows : ask.to;
  for (int i = 0; i < LINES && ask.row < to; i++) say_l(c, ask.row++);
  if (ask.row >= to) *ask.id = 0;
}

static char last[80];
static void status(void) {
  wf_state s;
  wf_status(&s);
  char b[80];
  snprintf(b, sizeof b, "s\t%d\t%.0f\t%.0f\t%d\t%d", s.state, s.db, s.off > 900 ? 999 : 5 * round(s.off / 5), s.tone, app_tap_muted());
  if (strcmp(b, last)) { strcpy(last, b); app_say("%s", b); }
}

static double sound_at, t_end;                 /* the last block; the time of its end */
static long long dial;
static void tick(void) {
  static int n;
  if (cur && mono() - sound_at > 15) wf_reset();       /* the radio was stopped, or the AF turned all the way down */
  long long hz = app_heard_on();
  if (hz != dial) {                            /* a touch on the dial: the same chart, its tones elsewhere; further: another station */
    if (llabs(hz - dial) <= 600) wf_dial((double)(hz - dial)); else wf_reset();
    dial = hz;
  }
  send_lines();
  if (++n % 4 == 0) status();
}
static void audio(const float *x, int n, double t0, int fresh) {
  if (fresh) {                                 /* a hole: a short one in a chart is filled, so its lines stay where they are */
    double gap = t0 - t_end;
    if (cur && gap > 0 && gap < 15) wf_skip(gap); else if (!cur || gap >= 15 || gap < -0.5) wf_reset();
  }
  sound_at = mono();
  t_end = t0 + (double)n / WF_SR;
  wf_feed(x, n, t0);
}

static void cmd(int n, char **w) {
  (void)n;
  const char *c = w[0];
  if (!strcmp(c, "all")) {
    *last = 0;
    *ask.id = 0;
    for (int i = 0; i < KEPT; i++) if (kept[i]) say_k(kept[i]);
    if (cur) { say_p(cur); say_m(cur); }
  } else if (!strcmp(c, "get")) {
    const wf_chart *p = by_id(w[1]);
    if (!p) { app_say("x\t%s", w[1]); return; }
    snprintf(ask.id, sizeof ask.id, "%s", p->id);
    ask.row = atoi(w[2]) < 0 ? 0 : atoi(w[2]);
    ask.to = p == cur ? p->rows : -1;          /* the later ones of the one coming in come by themselves */
  } else if (!strcmp(c, "set")) {
    int v = atoi(w[2]);
    if (!strcmp(w[1], "start")) set.start = v != 0;
    else if (!strcmp(w[1], "stop")) set.stop = v != 0;
    else if (!strcmp(w[1], "join")) set.join = v != 0;
    else if (!strcmp(w[1], "shades")) set.shades = v != 0;
    else if (!strcmp(w[1], "lpm")) set.lpm = v == 60 || v == 90 || v == 120 || v == 240 ? v : 0;
    else if (!strcmp(w[1], "ioc")) set.ioc = v == 288 || v == 576 ? v : 0;
    wf_setup(&set);
  } else if (!strcmp(c, "now")) wf_now();
  else if (!strcmp(c, "keep")) wf_end(1, 'k');
  else if (!strcmp(c, "drop")) wf_end(0, 'k');
}

static void open_(void) { *last = 0; *ask.id = 0; dial = app_heard_on(); wf_open(&OUT); wf_setup(&set); }
static void close_(void) { wf_close(); }       /* what came in so far waits for the next time */

const droid_app app_wefax = { .id = "wefax", .open = open_, .close = close_, .cmd = cmd, .audio = audio, .tick = tick };
