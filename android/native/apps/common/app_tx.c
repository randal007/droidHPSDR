/*
 * app_tx.c — see app_tx.h. GPL v3 or later.
 */
#include "app_tx.h"

#include <math.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <time.h>

#include "mode.h"
#include "radio.h"
#include "receiver.h"
#include "transmitter.h"
#include "vfo.h"

#include "app_tap.h"
#include "apps.h"
#include "audio_wf.h"
#include "droid_app.h"
#include "ft8_tx.h"
#include "js8_app.h"
#include "wspr_app.h"
#include "../winlink/wl_radio.h"

/* ---- what goes out, in the apps' waterfall too (Randal, 2026-12-24: it stood still while transmitting) ----
 * The protocol's thread takes the sound of an over sample by sample (48 kHz): every fourth, after a low-pass, goes into a ring;
 * the loop's thread draws it. */
#define RING 16384                             /* 12 kHz: 1.4 s */
static float ring[RING];
static atomic_uint put, got;
static void show(double s) {
  static double a, b;                          /* two poles at 3.8 kHz: the sounds end at 3 kHz, there's nothing up there to fold down */
  static int k;
  a += 0.4 * (s - a); b += 0.4 * (a - b);
  if (++k < 4) return;
  k = 0;
  unsigned p = atomic_load_explicit(&put, memory_order_relaxed);
  if (p - atomic_load(&got) >= RING) return;
  ring[p % RING] = (float)b;
  atomic_store(&put, p + 1);
}
static void show_poll(void) {
  static double t, last;                       /* the time of the next sample; when the last ones came */
  static int on;
  struct timespec ts;
  clock_gettime(CLOCK_REALTIME, &ts);
  double now = (double)ts.tv_sec + (double)ts.tv_nsec * 1e-9;
  float x[1024];
  unsigned g = atomic_load(&got);
  int n = 0;
  while (n < 1024 && g != atomic_load(&put)) x[n++] = ring[g++ % RING];
  atomic_store(&got, g);
  if (n) {
    double t0 = now - n / 12000.0;
    if (!on || fabs(t0 - t) > 0.5) t = t0;     /* the samples' own clock from there on: the rounds jitter */
    if (app_tap_on()) awf_tx(x, n, t);
    t += n / 12000.0;
    last = now;
    on = 1;
  } else if (on && fabs(now - last) > 0.15) {
    on = 0;
    awf_tx_end();
  }
}

void app_tx_poll(void) { show_poll(); droid_ft8_tx_poll(); droid_js8_tx_poll(); droid_wspr_tx_poll(); apps_tx_poll(); droid_wl_tx_poll(); }
void app_tx_end(int why) { droid_ft8_tx_end(why); droid_js8_tx_end(why); droid_wspr_tx_end(why); apps_tx_end(why); droid_wl_tx_end(why); }
void app_tx_stop(void) { droid_ft8_tx_stop(); droid_js8_tx_stop(); droid_wspr_tx_stop(); apps_tx_stop(); droid_wl_tx_stop(); }
void app_tx_operator(void) { droid_ft8_operator(); droid_js8_operator(); droid_wspr_operator(); apps_operator(); droid_wl_operator(); }
int app_tx_keyed(void) { return droid_ft8_keyed() || droid_js8_keyed() || droid_wspr_keyed() || apps_keyed() || droid_wl_keyed(); }
int app_tx_which(void) { return droid_ft8_keyed() ? APP_FT8 : droid_js8_keyed() ? APP_JS8 : droid_wspr_keyed() ? APP_WSPR : apps_keyed() ? apps_which() : droid_wl_keyed() ? wl_for_packets() ? APP_APRS : APP_WINLINK : 0; }
int app_tx_mic(double *sample) {
  if (!droid_wl_mic(sample) && !droid_ft8_mic(sample) && !droid_js8_mic(sample) && !droid_wspr_mic(sample) && !apps_mic(sample)) return 0;
  show(*sample);
  return 1;
}

long long app_heard_on(void) {
  if (!active_receiver) return 0;
  const struct _vfo *v = &vfo[active_receiver->id];
  return (v->ctun ? v->ctun_frequency : v->frequency) + (v->rit_enabled ? v->rit : 0);
}
static long long sent_on(void) {               /* ... and as it's sent */
  const struct _vfo *v = &vfo[vfo_get_tx_vfo()];
  return (v->ctun ? v->ctun_frequency : v->frequency) + (v->xit_enabled ? v->xit : 0);
}

int app_tx_why_not(int low_hz, int high_hz) { return app_tx_why_not_in(low_hz, high_hz, 0); }
int app_tx_why_not_in(int low_hz, int high_hz, int lsb) {
  int r = droid_tx_refuse_reason();
  if (r) return r;
  if (radio_is_transmitting()) return FTS_BUSY;
  int m = vfo_get_tx_mode();
  if ((m != modeDIGU && !(lsb && m == modeDIGL)) || !active_receiver || vfo[active_receiver->id].mode != m) return FTS_MODE;
  if (llabs(app_heard_on() - sent_on()) > 2) return FTS_SPLIT;
  if (m == modeDIGL) { int l = low_hz; low_hz = -high_hz; high_hz = -l; }     /* its filter's edges are below the dial */
  if (low_hz < transmitter->filter_low || high_hz > transmitter->filter_high) return FTS_FILTER;
  return 0;
}
