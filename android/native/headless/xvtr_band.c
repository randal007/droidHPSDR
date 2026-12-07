/* xvtr_band.c — see xvtr_band.h and xvtr_view.h. GPL v3 or later, like the rest of droidHPSDR. */
#include "xvtr_band.h"
#undef get_band_from_frequency

#include <stdatomic.h>

#include "discovered.h"
#include "radio.h"
#include "receiver.h"
#include "vfo.h"

#define APP_MAX 61440000LL   /* the app tunes the radio itself up to here */

/* the frequency the radio is asked for when a VFO at f is on band b */
static long long radio_hz(int b, long long f) {
  const BAND *band = band_get_band(b);
  return f - (band->frequencyLO + band->errorLO);
}

static long long radio_max(void) { return radio != NULL && radio->frequency_max > 0 ? (long long)radio->frequency_max : APP_MAX; }

/* Through a transverter the limit is the radio's own (vfo.c won't go back to a band stack entry above that). */
int droid_band_tunes(int b, long long f) {
  long long r = radio_hz(b, f), max = b >= BANDS ? radio_max() : APP_MAX;
  return r >= 0 && r <= max;
}

int droid_band_for(int v, long long f) {
  int here = vfo[v].band, b = get_band_from_frequency(f);
  if (b >= BANDS) return b;
  /* off the edge of a transverter band between the radio's own limit and the app's (6 m): not GEN either */
  if (here >= BANDS && f > radio_max() && droid_band_tunes(here, f)) return here;
  return droid_band_tunes(b, f) ? b : here;
}

/* ---- xvtr_view.h ---- */

static atomic_int began = -1;        /* the TX VFO's band when the transmission began; -1: none */
static struct _vfo then[MAX_VFOS];   /* the VFOs as they were before it moved */
static int then_tx;
static long long off_us;

void droid_tx_follow(void) {
  for (int v = 0; v < MAX_VFOS; v++) then[v] = vfo[v];
  then_tx = vfo_get_tx_vfo();
}

void droid_tx_begins(void) {
  droid_tx_follow();
  off_us = 0;
  atomic_store(&began, vfo[then_tx].band);
}

int droid_tx_past_edge(void) {
  int b = atomic_load(&began);
  const struct _vfo *t = &vfo[vfo_get_tx_vfo()];
  if (b < BANDS || t->band != b || tx_out_of_band_allowed) return 0;
  const BAND *band = band_get_band(b);
  long long f = t->ctun ? t->ctun_frequency : t->frequency;
  return f < band->frequencyMin || f > band->frequencyMax;
}

int droid_tx_moved(void) {   /* also old_protocol.c's thread */
  int b = atomic_load(&began);
  if (b < 0) return 0;
  int now = vfo[vfo_get_tx_vfo()].band;
  return now != b ? now >= BANDS || b >= BANDS : droid_tx_past_edge();
}

/* not at once: the radio goes on for its PTT hang (20 ms) and what it has buffered (40 ms, old_protocol.c) */
int droid_tx_over(void) {
  if (atomic_load(&began) < 0) return 0;
  long long t = g_get_monotonic_time();
  if (off_us == 0 || radio_ptt) off_us = t;   /* the paddle keys the radio by itself: not while it is down */
  if (t - off_us < 100000) return 0;
  atomic_store(&began, -1);
  return 1;
}

/* A packet may be put together while this changes over: on the way in both are the same, on the way out (receiving) one
 * packet may get a wrong frequency, put right by the next. */
struct _vfo *droid_vfo_view(void) { return droid_tx_moved() ? then : vfo; }
int droid_tx_vfo_view(void) { return droid_tx_moved() ? then_tx : vfo_get_tx_vfo(); }
int droid_tx_mode_view(void) { return droid_vfo_view()[droid_tx_vfo_view()].mode; }
