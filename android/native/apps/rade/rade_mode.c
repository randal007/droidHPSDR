/*
 * rade_mode.c: see rade_mode.h. GPL v3 or later.
 *
 * The way in, without a change in src/: receiver.c's fexchange0() (WDSP: the receiver's sound comes out) and
 * transmitter.c's tci_get_next_mic_sample() are renamed for those files (CMakeLists.txt) to droid_rx_exchange() here and
 * tci_app.c's droid_tci_mic(), which asks droid_rade_mic().
 *  - USB-D: deskHPSDR keeps noise reduction and the noise gate out of it; transmit.c the rest of the speech processing.
 *    The microphone's gain is put on here: in USB-D deskHPSDR has none.
 *  - RADE's filter is USB-D's while it's on; USB-D's own comes back afterwards, also after a restart.
 *  - No VOX: once keyed it would hear the signal, which never pauses.
 */
#include "rade_mode.h"

#include <math.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <gtk/gtk.h>
#include <wdsp.h>

#include "band.h"
#include "filter.h"
#include "mode.h"
#include "property.h"
#include "radio.h"
#include "receiver.h"
#include "store_menu.h"
#include "transmitter.h"
#include "vfo.h"

#include "droid_app.h"
#include "rade_voice.h"

#define LEVEL 0.95                             /* as the apps' */
static const int FILTER_OF[3] = { 0, 10, 6 };  /* USB-D's "FreeDV/RADEV1" 700..2300 and "1.0k" 1000..2000 (filter.c) */
static const int LOW[3] = { 0, 750, 1070 }, HIGH[3] = { 0, 2250, 1930 };   /* where its carriers are */

static int on;                                 /* the loop thread's: RV_* */
static int on_band[BANDS + XVTRS], in_memory[NUM_OF_MEMORYS];
static int own_filter = -1;                    /* USB-D's, while RADE has its */
static _Atomic float mic_gain = 1, between = 1;
static atomic_int muted, sending;              /* sending: 1 = talking, 2 = its last */

static int band_now(void) { int b = vfo[0].band; return b >= 0 && b < BANDS + XVTRS ? b : 0; }

static void turn_on(int v) {
  if (!on) own_filter = mode_settings[modeDIGU].filter;
  on = v;
  if (vfo[0].mode != modeDIGU) vfo_id_mode_changed(0, modeDIGU);
  vfo_id_filter_changed(0, FILTER_OF[v]);
  rv_set(v);
}

static void turn_off(void) {
  if (!on) return;
  on = 0;
  rv_set(RV_OFF);
  droid_rade_tx_stop();
  if (own_filter >= 0 && own_filter < FILTERS) {
    mode_settings[modeDIGU].filter = own_filter;
    if (vfo[0].mode == modeDIGU) vfo_id_filter_changed(0, own_filter);
  }
  own_filter = -1;
}

int droid_rade_set_mode(int m) {
  int v = m - MODE_RADE;
  if (v != RV_V1 && v != RV_V2) {
    turn_off();
    on_band[band_now()] = 0;
    return 0;
  }
  turn_on(v);
  on_band[band_now()] = v;
  return 1;
}

static void follow(int v) {                    /* vfo.c has just brought a band's or a memory's own mode */
  if (vfo[0].mode != modeDIGU) v = 0;
  if (v) turn_on(v);
  else turn_off();
}
void droid_rade_band(void) { follow(on_band[band_now()]); }
void droid_rade_memory(int store, int slot) {
  if (slot < 0 || slot >= NUM_OF_MEMORYS) return;
  if (store) in_memory[slot] = on;
  else { follow(in_memory[slot]); on_band[band_now()] = on; }
}

void droid_rade_poll(void) {
  if (on && vfo[0].mode != modeDIGU) turn_off();      /* CAT, TCI, MIDI, the other VFO */
  if (on) on_band[band_now()] = on;                   /* tuned into another band: it stays */
  if (transmitter) {
    double g = transmitter->mic_gain + (transmitter->addgain_enable ? transmitter->addgain_gain : 0);
    atomic_store(&mic_gain, (float)pow(10, 0.05 * g));
  }
}

void droid_rade_restore(void) {
  own_filter = -1;
  GetPropI0("droid.rade.own_filter", own_filter);
  for (int i = 0; i < BANDS + XVTRS; i++) {
    on_band[i] = 0;
    GetPropI1("droid.rade.band.%d", i, on_band[i]);
    if (on_band[i] < 0 || on_band[i] > RV_V2) on_band[i] = 0;
  }
  for (int i = 0; i < NUM_OF_MEMORYS; i++) {
    in_memory[i] = 0;
    GetPropI1("droid.rade.memory.%d", i, in_memory[i]);
    if (in_memory[i] < 0 || in_memory[i] > RV_V2) in_memory[i] = 0;
  }
  on = vfo[0].mode == modeDIGU ? on_band[band_now()] : 0;
  if (!on && own_filter >= 0 && own_filter < FILTERS) mode_settings[modeDIGU].filter = own_filter;
  if (!on) own_filter = -1;
  rv_set(on);
}
void droid_rade_save(void) {
  int f = on ? own_filter : -1;
  SetPropI0("droid.rade.own_filter", f);
  for (int i = 0; i < BANDS + XVTRS; i++) if (on_band[i]) SetPropI1("droid.rade.band.%d", i, on_band[i]);
  for (int i = 0; i < NUM_OF_MEMORYS; i++) if (in_memory[i]) SetPropI1("droid.rade.memory.%d", i, in_memory[i]);
}

/* ---- receive: the receiver's thread, after WDSP ---- */
void droid_rx_exchange(int id, double *in, double *out, int *error) {
  fexchange0(id, in, out, error);
  RECEIVER *rx = active_receiver;
  if (!rv_get() || rx == NULL || rx->id != id || vfo[id].mode != modeDIGU || radio_is_transmitting()) return;
  /* the AF volume (WDSP's) out for the modem, and on again for the voice; its bottom is silence (app_tap.c) */
  if (rx->volume <= -39.5) {
    if (!atomic_exchange(&muted, 1)) rv_rx_gap();
    return;
  }
  atomic_store(&muted, 0);
  float vol = rx->volume > 0 ? 1.0f : (float)pow(10.0, 0.05 * rx->volume);
  float x[512], y[512], b = atomic_load(&between);
  for (int at = 0; at < rx->output_samples;) {
    int n = rx->output_samples - at;
    if (n > 512) n = 512;
    double *o = out + 2 * at;
    for (int i = 0; i < n; i++) x[i] = (float)(0.5 * (o[2 * i] + o[2 * i + 1])) / vol;
    rv_rx(x, y, n, b);
    for (int i = 0; i < n; i++) o[2 * i] = o[2 * i + 1] = y[i] * vol;
    at += n;
  }
}

/* ---- transmit ---- */
int droid_rade_on(void) { return on && vfo_get_tx_mode() == modeDIGU; }
int droid_rade_mic(double *sample) {
  if (!rv_get() || vfo_get_tx_mode() != modeDIGU) return 0;
  if (!radio_is_transmitting() || tune || transmitter->twotone || transmitter->noise) {
    if (rv_tx_on()) rv_tx_stop();
    atomic_store(&sending, 0);
    *sample = 0;                               /* VOX hears nothing */
    return 1;
  }
  if (!atomic_load(&sending)) atomic_store(&sending, 1);
  *sample = LEVEL * rv_tx((float)*sample * atomic_load(&mic_gain));
  return 1;
}
int droid_rade_tx_end(void) {
  if (!rv_get() || !rv_tx_on()) return 0;
  atomic_store(&sending, 2);
  rv_tx_end();
  return 1;
}
int droid_rade_sent(void) { return rv_tx_done(); }
void droid_rade_tx_stop(void) { rv_tx_stop(); atomic_store(&sending, 0); }

/* ---- the phone ---- */
void droid_rade_cmd(const char *c) {
  if (!strncmp(c, "call", 4)) rv_call(c[4] == ' ' ? c + 5 : "");
  else if (!strncmp(c, "between ", 8)) {
    float v = strtof(c + 8, NULL);
    atomic_store(&between, v >= 0 && v <= 1 ? v : 1);
  }
}

void droid_rade_state(char *out, size_t n) {
  rv_state s;
  rv_get_state(&s);
  if (!s.version) { snprintf(out, n, "0"); return; }
  int f = 0;
  const RECEIVER *rx = receiver[0];
  if (rx && (rx->filter_low > LOW[s.version] || rx->filter_high < HIGH[s.version])) f |= 1;
  if (transmitter && (transmitter->filter_low > LOW[s.version] || transmitter->filter_high < HIGH[s.version])) f |= 2;
  int air = atomic_load(&sending);
  int mic = air && s.mic > 0.001f ? (int)lrintf(20 * log10f(s.mic)) : -60;
  snprintf(out, n, "%d %d %d %d %d %d %d %d %d %d %d %s", s.version, s.sync, (int)lrintf(s.snr), (int)lrintf(s.offset),
           s.mistune, s.overs, mic, air, f, atomic_load(&muted), s.calls, s.call[0] ? s.call : "-");
}
