/*
 * xvtr.c — M8 step 5, transverter bands: deskHPSDR's XVTR menu (xvtr_menu.c).
 * The bands, their LO and the switching are band.c's and vfo.c's, compiled
 * unchanged; here: the page's settings, and one thing deskHPSDR doesn't do.
 * Tuned past the end of a transverter band, vfo.c changes to its "GEN" band,
 * which has no LO: the radio would be asked for the transverter's frequency
 * itself. droid_xvtr_poll() goes back to the last one the radio can tune,
 * whoever moved it (the screen, CAT, TCI, MIDI).
 *
 * Nobody has tried this with a transverter (Randal has none): simulator only,
 * tools/host-test/xvtr_test.py.
 *
 * set_band() and clear_band() are xvtr_menu.c's save_xvtr() and reset_cb():
 * Copyright (C) 2017 - John Melton G0ORX/N6LYT, 2024-2026 - Heiko Amft DL1BZ
 * (Project deskHPSDR); GPL-3.0-or-later.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <ctype.h>
#include <pthread.h>
#include <stdatomic.h>
#include <string.h>
#include <gtk/gtk.h>

#include "band.h"
#include "filter.h"
#include "mode.h"
#include "radio.h"
#include "vfo.h"

#include "droid_app.h"

#define RADIO_MAX 61440000LL   /* as everywhere in the app; radio->frequency_max is for new bands (vfo.c checks against it) */

/* ---- what the page wants: kept here until the loop thread takes it ---- */
typedef struct {
  int wanted;
  char title[7];   /* deskHPSDR's entry field: 6 */
  long long min, max, lo, error;
  int gain, disable_pa;
  double pa_cal;
} xvtr_band;
static xvtr_band wanted[XVTRS];
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;

/* any thread; an empty title removes it. 0: the radio can't tune that. */
int droid_xvtr_set(int slot, const char *title, long long min, long long max, long long lo, long long error, int gain,
                   int disable_pa, double pa_cal) {
  if (slot < 0 || slot >= XVTRS || radio == NULL || atomic_load(&droid_playback_on)) return 0;
  xvtr_band x = { .wanted = 1, .min = min, .max = max, .lo = lo, .error = error, .gain = gain, .disable_pa = disable_pa != 0,
                  .pa_cal = pa_cal < 38.8 ? 38.8 : pa_cal > 70.0 ? 70.0 : pa_cal };
  size_t n = 0;
  for (const char *c = title; *c && n < sizeof x.title - 1; c++)   /* the settings file is lines of name=value */
    if (isalnum((unsigned char)*c) || *c == ' ' || *c == '.' || *c == '-') x.title[n++] = *c;
  while (n > 0 && x.title[n - 1] == ' ') x.title[--n] = 0;
  if (n == 0 && title[0] != 0) return 0;
  if (n > 0 && (min <= 0 || max <= min || max > 1000000000000LL || llabs(error) > 1000000 || gain < -100 || gain > 100 ||
                min - (lo + error) < radio->frequency_min || max - (lo + error) > radio->frequency_max)) return 0;
  pthread_mutex_lock(&lock);
  wanted[slot] = x;
  pthread_mutex_unlock(&lock);
  return 1;
}

/* ---- loop thread ---- */

static void set_band(int b, const xvtr_band *x) {
  BAND *xvtr = band_get_band(b);
  BANDSTACK *bandstack = xvtr->bandstack;
  g_strlcpy(xvtr->title, x->title, sizeof(xvtr->title));
  xvtr->frequencyMin = x->min;
  xvtr->frequencyMax = x->max;
  xvtr->frequencyLO = x->lo;
  xvtr->errorLO = x->error;
  xvtr->gain = x->gain;
  xvtr->disablePA = x->disable_pa;
  xvtr->pa_calibration = x->pa_cal;   /* pa_menu.c has the transverter bands too; the app's PA page doesn't */
  // Initialize all bandstack entries where the frequency is not inside the
  // transverter band
  for (int s = 0; s < bandstack->entries; s++) {
    BANDSTACK_ENTRY *entry = &bandstack->entry[s];
    if (entry->frequency < xvtr->frequencyMin || entry->frequency > xvtr->frequencyMax ||
        (entry->ctun && (entry->ctun_frequency < xvtr->frequencyMin || entry->ctun_frequency > xvtr->frequencyMax))) {
      entry->frequency = xvtr->frequencyMin + ((xvtr->frequencyMax - xvtr->frequencyMin) / 2);
      entry->ctun = 0;
      entry->ctun_frequency = 0;
      entry->mode = modeUSB;
      entry->filter = filterF6;
    }
  }
}

static void clear_band(int b) {
  BAND *xvtr = band_get_band(b);
  BANDSTACK *bandstack = xvtr->bandstack;
  // If this XVTR is currently active, leave it before clearing the slot.
  // This avoids leaving a VFO on an empty transverter definition.
  for (int v = 0; v < MAX_VFOS; v++) {
    if (vfo[v].band == b) {
      vfo_band_changed(v, bandGen);
    }
  }
  xvtr->title[0] = 0;
  xvtr->frequencyMin = xvtr->frequencyMax = xvtr->frequencyLO = xvtr->errorLO = 0;
  xvtr->gain = 0;
  xvtr->disablePA = 1;
  /* droidHPSDR: also what the next transverter in this slot mustn't inherit */
  xvtr->pa_calibration = 53.0;   /* band.c's default */
  xvtr->OCrx = xvtr->OCtx = 0;
  xvtr->alexRxAntenna = 0;
  bandstack->current_entry = 0;
  for (int s = 0; s < bandstack->entries; s++) {
    BANDSTACK_ENTRY *entry = &bandstack->entry[s];
    entry->frequency = 0;
    entry->ctun = 0;
    entry->ctun_frequency = 0;
    entry->mode = modeUSB;
    entry->filter = filterF6;
    entry->deviation = 2500;
    entry->ctcss_enabled = 0;
    entry->ctcss = 0;
  }
}

/* can the radio tune f? As vfo.c vfo_adjust_band() will choose the band (with its 25 kHz margin). */
int droid_xvtr_reachable(long long f) {
  const BAND *b = band_get_band(vfo[VFO_A].band);
  if (f + 25000LL < b->frequencyMin || f - 25000LL > b->frequencyMax) b = band_get_band(get_band_from_frequency(f));
  long long r = f - (b->frequencyLO + b->errorLO);
  return r >= (b->frequencyLO == 0 ? 100000 : 0) && r <= RADIO_MAX;
}

static int vfo_ok(int v) {
  long long r = vfo[v].frequency - vfo[v].lo;
  return r >= 0 && r <= RADIO_MAX;
}

static long long good[MAX_VFOS];   /* the last frequency the radio could tune */

void droid_xvtr_poll(void) {
  if (atomic_load(&droid_playback_on) || radio == NULL) return;
  if (!radio_is_transmitting()) {
    int changed = 0;
    for (int s = 0; s < XVTRS; s++) {
      pthread_mutex_lock(&lock);
      xvtr_band x = wanted[s];
      wanted[s].wanted = 0;
      pthread_mutex_unlock(&lock);
      if (!x.wanted) continue;
      if (x.title[0]) set_band(BANDS + s, &x);
      else clear_band(BANDS + s);
      changed = 1;
    }
    if (changed) {
      vfo_xvtr_changed();
      droid_save();
    }
  }
  for (int v = 0; v < MAX_VFOS; v++) {
    if (vfo_ok(v)) {
      good[v] = vfo[v].frequency;
      continue;
    }
    droid_log("VFO %c at %.6f MHz: the radio can't tune that, back to %.6f", 'A' + v, vfo[v].frequency / 1e6, good[v] / 1e6);
    if (vfo[v].ctun) vfo_ctun_update(v, 0);
    if (good[v] > 0) vfo_set_frequency(v, good[v]);
    if (!vfo_ok(v)) vfo_set_frequency(v, 14200000LL);   /* its transverter band is gone */
  }
}

/* For the page: first line the highest frequency the radio tunes; then a line per band in use:
 * slot|title|min|max|LO|LO error|gain|disable PA|PA calibration */
void droid_xvtr_get(char *out, size_t len) {
  int n = snprintf(out, len, "%lld\n", radio != NULL ? (long long)radio->frequency_max : 0);
  for (int s = 0; s < XVTRS; s++) {
    const BAND *b = band_get_band(BANDS + s);
    if (b->title[0] == 0) continue;
    if (n < 0 || (size_t)n >= len) return;
    n += snprintf(out + n, len - n, "%d|%s|%lld|%lld|%lld|%lld|%d|%d|%.1f\n", s, b->title, b->frequencyMin, b->frequencyMax,
                  b->frequencyLO, b->errorLO, b->gain, b->disablePA, b->pa_calibration);
  }
}
