/*
 * dsc_app.c — the DSC app in the frame of apps.c (dsc_app.h: its commands and lines). A receiver (dsc_rx.c) for each channel that's in
 * the 3 kHz; what a call says is worked out by the screen's side (DscText.kt). GPL v3 or later.
 */
#include "dsc_app.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "app_tap.h"
#include "app_tx.h"
#include "dsc_rx.h"

#define CHANS 128
#define ON 8
#define LOW 300                                /* in the sound: the filter's 0 to 3000 Hz, with room for the tones */
#define HIGH 2700

static int chan[CHANS], chans;
static struct { int hz; dsc_rx *rx; } on[ON];
static int ons;
static long long dial;
static char said[256];                         /* the last status */
static int quiet;                              /* ticks since it was said */

static void clear(void) {
  for (int i = 0; i < ons; i++) dsc_rx_free(on[i].rx);
  ons = 0;
}

/* the dial moved, or the channels changed */
static void set_up(void) {
  clear();
  for (int i = 0; i < chans && ons < ON; i++) {
    long long f = chan[i] - dial;
    int have = 0;
    for (int k = 0; k < ons; k++) have |= abs(on[k].hz - chan[i]) < 100;
    if (f < LOW || f > HIGH || have || !(on[ons].rx = dsc_rx_new((double)f))) continue;
    on[ons++].hz = chan[i];
  }
}

static void open_(void) { chans = 0; dial = 0; said[0] = 0; quiet = 0; clear(); }

static void cmd(int n, char **w) {
  if (n < 2 || strcmp(w[0], "chan")) return;
  chans = 0;
  for (char *p = w[1]; *p && chans < CHANS; p += *p == ',') {
    char *e;
    long f = strtol(p, &e, 10);
    if (e == p) break;
    p = e;
    if (f > 100000 && f < 30000000) chan[chans++] = (int)f;
  }
  set_up();
}

static void got(const dsc_heard *h, void *user) {
  char t[DSC_SYMS * 5];
  int k = 0;
  t[0] = 0;
  for (int i = 0; i < h->n; i++) k += h->sym[i] < 0 ? snprintf(t + k, sizeof t - (size_t)k, i ? ",-" : "-") : snprintf(t + k, sizeof t - (size_t)k, i ? ",%d" : "%d", h->sym[i]);
  app_say("call\t%lld\t%d\t%d\t%d\t%d\t%d\t%s", (long long)llround(h->t0 * 1000), *(const int *)user, h->hz, h->db, h->verified, h->read, t);
}

static void audio(const float *x, int n, double t0, int fresh) {
  long long d = app_heard_on();
  if (d != dial) { dial = d; set_up(); }
  if (fresh) for (int i = 0; i < ons; i++) dsc_rx_reset(on[i].rx);
  for (int i = 0; i < ons; i++) dsc_rx_feed(on[i].rx, x, n, t0, got, &on[i].hz);
}

static void tick(void) {
  char t[256];
  int busy = 0;
  for (int i = 0; i < ons && !busy; i++) if (dsc_rx_busy(on[i].rx)) busy = on[i].hz;
  int k = snprintf(t, sizeof t, "s\t%d\t%d\t%lld\t", busy, app_tap_muted(), dial);
  for (int i = 0; i < ons; i++) k += snprintf(t + k, sizeof t - (size_t)k, i ? ",%d" : "%d", on[i].hz);
  if (++quiet < 20 && !strcmp(t, said)) return;
  quiet = 0;
  strcpy(said, t);
  app_say("%s", t);
}

const droid_app app_dsc = { .id = "dsc", .open = open_, .close = clear, .cmd = cmd, .audio = audio, .tick = tick };
