/*
 * xvtr.c — M8 step 5, transverter bands: deskHPSDR's XVTR menu (xvtr_menu.c).
 * The bands, their LO and the switching are band.c's and vfo.c's, compiled
 * unchanged; here: the page's settings, and two things deskHPSDR doesn't do.
 * Tuned to another band by its frequency, vfo.c keeps the drive level worked
 * out with the old band's PA calibration: on a transverter band that could be
 * 14 dB too much. And tuned past the end of a transverter band, vfo.c would
 * change to its "GEN" band, with no LO and the HF power: headless/xvtr_band.h
 * keeps the band, so past the end it only receives (above what the radio tunes
 * itself; below that, GEN is right). What the radio can't tune
 * at all goes back to where it was, whoever sent it (CAT, TCI, MIDI, a memory).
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
#include "receiver.h"
#include "sliders.h"
#include "tci.h"
#include "transmitter.h"
#include "vfo.h"
#include "xvtr_band.h"
#undef get_band_from_frequency

#include "droid_app.h"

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
  BANDSETTINGS *bs = band_get_settings(b);
  if (xvtr->title[0] == 0 && bs != NULL) bs->tx_drive = bs->tune_drive = 1;   /* droidHPSDR: a new one starts low, with the
                                                                               * drive kept per band (the default): band.c
                                                                               * would take that of the band in use */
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
  xvtr->alexRxAntenna = xvtr->alexTxAntenna = xvtr->alexAttenuation = 0;
  BANDSETTINGS *bs = band_get_settings(b);
  if (bs != NULL) {
    bs->tx_drive = bs->tune_drive = 0;
    bs->ps_tx_att = PS_TX_ATT_UNSET;
  }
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

/* the band VFO A will be on at f, as vfo.c vfo_adjust_band() chooses it (with its 25 kHz margin) */
static int band_at(long long f) {
  int b = vfo[VFO_A].band;
  const BAND *band = band_get_band(b);
  return f + 25000LL < band->frequencyMin || f - 25000LL > band->frequencyMax ? droid_band_for(VFO_A, f) : b;
}

int droid_xvtr_reachable(long long f) {
  int b = band_at(f);
  return (b >= BANDS || f >= 100000) && droid_band_tunes(b, f);
}

static int vfo_ok(int v) {
  if (vfo[v].band >= BANDS && band_get_band(vfo[v].band)->title[0] == 0) return 0;   /* a memory of a transverter that was removed */
  long long f = vfo[v].ctun ? vfo[v].ctun_frequency : vfo[v].frequency, lo = band_get_band(vfo[v].band)->frequencyLO + band_get_band(vfo[v].band)->errorLO;
  return vfo[v].lo == lo && droid_band_tunes(vfo[v].band, f);
}

/* The drive for the TX VFO's band: its own with the drive kept per band (vfo.c's way changes it for either VFO, and before
 * the VFO is there), and the level for its PA calibration. Every round, and as the radio goes to transmit. */
void droid_xvtr_drive(int now) {
  static int band_then = -1, told_drive = -1, told_tune = -1;
  if (!can_transmit || transmitter == NULL || droid_tx_moved()) return;   /* moved: once the transmission is over */
  int b = vfo[vfo_get_tx_vfo()].band, first = band_then < 0, changed = b != band_then;
  BANDSETTINGS *bs = band_get_settings(b);
  int per_band = transmitter->drive_per_band && bs != NULL;
  if (changed || now) {
    if (per_band) {
      /* a 0 % set here, or kept over a restart, stays: the band keeps a 1 for it (transmit.c kept()) */
      int zero = !changed || first;
      if (changed && bs->tx_drive > 0 && bs->tx_drive <= 100 && !(zero && transmitter->drive == 0)) set_drive(bs->tx_drive);
      if (bs->tune_drive > 0 && bs->tune_drive <= 100 && !transmitter->tune_drive_reset_on_band_change &&
          !(zero && transmitter->tune_drive == 0)) transmitter->tune_drive = bs->tune_drive;
    }
    band_then = b;
    radio_calc_drive_level();
  } else if (per_band) {   /* a TCI program's 0 too */
    if (bs->tx_drive < 1) bs->tx_drive = MAX(1, transmitter->drive);
    if (bs->tune_drive < 1) bs->tune_drive = MAX(1, transmitter->tune_drive);
  }
  /* TCI programs show it, whoever changed it */
  if (transmitter->drive != told_drive) {
    told_drive = transmitter->drive;
    tci_drive_changed();
  }
  if (transmitter->tune_drive != told_tune) {
    told_tune = transmitter->tune_drive;
    tci_tune_drive_changed();
  }
}

/* Back to receive until PTT is let go; speech that is ending already (PTT was let go) just ends now. */
static void end_tx(int why) {
  if (mox && !radio_get_mox()) radio_set_mox_immediate(0);
  else droid_tx_off_hold(why);
}

static struct _vfo good[MAX_VFOS];   /* as they were when the radio could tune them */
static int have_good[MAX_VFOS];

static void check_vfos(void) {
  for (int v = 0; v < MAX_VFOS; v++) {
    if (vfo_ok(v)) {
      good[v] = vfo[v];
      if (v == VFO_A && droid_holding()) {   /* the VFO without what tuning does underneath */
        good[v].frequency = vfo[v].ctun_frequency;
        good[v].ctun = 0;
        good[v].offset = vfo[v].rit_enabled ? vfo[v].rit : 0;
      }
      have_good[v] = 1;
      continue;
    }
    droid_log("VFO %c at %.6f MHz: the radio can't tune that, back to where it was", 'A' + v, (vfo[v].ctun ? vfo[v].ctun_frequency : vfo[v].frequency) / 1e6);
    int mode = vfo[v].mode, tx = radio_is_transmitting() && v == vfo_get_tx_vfo();
    if (have_good[v]) {
      vfo[v] = good[v];
      if (v < receivers && vfo[v].mode != mode) vfo_apply_mode_settings(receiver[v]);
      vfo[v] = good[v];   /* its filter and step, not the mode's */
    }
    if (!vfo_ok(v)) {
      vfo[v].band = band20;
      vfo[v].frequency = 14200000LL;
      vfo[v].lo = vfo[v].offset = 0;
      vfo[v].ctun = 0;
    }
    vfo_vfos_changed();
    if (tx) end_tx(TXR_MOVED);
  }
  droid_xvtr_drive(0);
  /* tuned out of a transverter band (or into one) while transmitting: the radio doesn't know yet (headless/xvtr_view.h) */
  if (!radio_is_transmitting()) {
    if (!droid_tx_moved()) droid_tx_follow();
    if (droid_tx_over()) {   /* what waited for that */
      droid_xvtr_drive(1);
      radio_set_alex_antennas();
    }
  } else if (droid_tx_moved()) {
    end_tx(droid_tx_past_edge() ? TXR_BAND : TXR_MOVED);
  } else {
    droid_tx_follow();
    if (vfo[vfo_get_tx_vfo()].band >= BANDS && !droid_in_band()) end_tx(TXR_BAND);   /* its sideband is past the edge */
  }
}

/* loop thread: after anything that may have tuned */
void droid_xvtr_check(void) {
  if (!atomic_load(&droid_playback_on) && radio != NULL) check_vfos();
}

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
      droid_xvtr_drive(1);
      droid_save();
    }
  }
  check_vfos();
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
