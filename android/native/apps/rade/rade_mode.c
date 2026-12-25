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
#include "store.h"
#include "store_menu.h"
#include "transmitter.h"
#include "vfo.h"

#include "droid_app.h"
#include "rade_voice.h"

#define LEVEL 0.95                             /* as the apps' */
static const int FILTER_OF[3] = { 0, 10, 6 };  /* USB-D's "FreeDV/RADEV1" 700..2300 and "1.0k" 1000..2000 (filter.c) */
static const int LOW[3] = { 0, 750, 1070 }, HIGH[3] = { 0, 2250, 1930 };   /* where its carriers are */

static int on;                                 /* the loop thread's: RV_* */
#define ENTRIES 8                              /* of a band's own list (deskHPSDR has at most 5) */
static int on_entry[BANDS + XVTRS][ENTRIES], in_memory[NUM_OF_MEMORYS];
static int own_filter = -1;                    /* USB-D's, while RADE has its */
static _Atomic float mic_gain = 1, between = 1;
static atomic_int muted, sending;              /* sending: 1 = talking, 2 = its last */

static int *entry_now(void) {                  /* the band's entry the VFO is on: how it was left */
  int b = vfo[0].band, e = vfo[0].bandstack;
  return &on_entry[b >= 0 && b < BANDS + XVTRS ? b : 0][e >= 0 && e < ENTRIES ? e : ENTRIES - 1];
}
static void own_filter_back(void) {
  if (own_filter >= 0 && own_filter < FILTERS) {
    mode_settings[modeDIGU].filter = own_filter;
    copy_mode_settings(modeDIGU);              /* LSB-D has the same settings (vfo.c) */
  }
}

static void turn_on(int v) {
  if (!on) own_filter = mode_settings[modeDIGU].filter;
  on = v;
  if (vfo[0].mode != modeDIGU) vfo_id_mode_changed(0, modeDIGU);
  vfo_id_filter_changed(0, FILTER_OF[v]);
  rv_set(v);
}

static void turn_off(int brought) {             /* brought: vfo.c has just loaded a filter that belongs there (a band's, a memory's) */
  if (!on) return;
  int keep = brought && vfo[0].filter != FILTER_OF[on];
  on = 0;
  rv_set(RV_OFF);
  droid_rade_tx_stop();
  own_filter_back();
  if (!keep && own_filter >= 0 && own_filter < FILTERS && (vfo[0].mode == modeDIGU || vfo[0].mode == modeDIGL)) vfo_id_filter_changed(0, own_filter);
  own_filter = -1;
}

int droid_rade_set_mode(int m) {
  int v = m - MODE_RADE;
  if (v != RV_V1 && v != RV_V2) {
    turn_off(0);
    *entry_now() = 0;
    return 0;
  }
  turn_on(v);
  *entry_now() = v;
  return 1;
}

static void follow(int v) {                    /* vfo.c has just brought a band's or a memory's own mode */
  if (vfo[0].mode != modeDIGU) v = 0;
  if (v) turn_on(v);
  else turn_off(1);
}
void droid_rade_band(void) { follow(*entry_now()); }
void droid_rade_memory(int store, int slot) {
  if (slot < 0 || slot >= NUM_OF_MEMORYS) return;
  if (store) in_memory[slot] = on;
  else { follow(in_memory[slot]); *entry_now() = on; }
}

/* CAT and TCI set a mode (rigctl.c's and tci.c's vfo_id_mode_changed): a program that asks for USB-D gets it, not RADE */
void droid_program_mode(int id, int mode) {
  if (id == 0 && on) droid_rade_set_mode(mode);
  vfo_id_mode_changed(id, mode);
}

/* CAT and MIDI go to a band, an entry of its list, a memory (rigctl.c's and actions.c's calls): RADE as it was left there */
void droid_program_band(int id, int b) {
  if (id == 0) droid_hold_settle();
  vfo_band_changed(id, b);
  if (id == 0) droid_rade_band();
}
void droid_program_bandstack(int b) {
  droid_hold_settle();
  vfo_bandstack_changed(b);
  droid_rade_band();
}
void droid_program_store(int slot) {
  droid_hold_settle();
  store_memory_slot(slot);
  droid_rade_memory(1, slot);
}
void droid_program_recall(int slot) {
  droid_hold_settle();
  recall_memory_slot(slot);
  droid_rade_memory(0, slot);
}

void droid_rade_poll(void) {
  if (on && vfo[0].mode != modeDIGU) { turn_off(0); *entry_now() = 0; }   /* MIDI, the other VFO */
  if (on) *entry_now() = on;                          /* tuned into another band: it stays */
  if (transmitter) {
    double g = transmitter->mic_gain + (transmitter->addgain_enable ? transmitter->addgain_gain : 0);
    atomic_store(&mic_gain, (float)pow(10, 0.05 * g));
  }
}

void droid_rade_restore(void) {
  own_filter = -1;
  GetPropI0("droid.rade.own_filter", own_filter);
  for (int i = 0; i < BANDS + XVTRS; i++) {
    for (int e = 0; e < ENTRIES; e++) {
      on_entry[i][e] = 0;
      GetPropI2("droid.rade.band.%d.%d", i, e, on_entry[i][e]);
      if (on_entry[i][e] < 0 || on_entry[i][e] > RV_V2) on_entry[i][e] = 0;
    }
  }
  for (int i = 0; i < NUM_OF_MEMORYS; i++) {
    in_memory[i] = 0;
    GetPropI1("droid.rade.memory.%d", i, in_memory[i]);
    if (in_memory[i] < 0 || in_memory[i] > RV_V2) in_memory[i] = 0;
  }
  on = 0;                                      /* not from its entry: vfo.c doesn't save which one the VFO was on, and starts on the first */
  GetPropI0("droid.rade.on", on);
  if (vfo[0].mode != modeDIGU || on < 0 || on > RV_V2) on = 0;
  *entry_now() = on;
  if (!on) own_filter_back();
  if (!on) own_filter = -1;
  rv_set(on);
}
void droid_rade_save(void) {
  int f = on ? own_filter : -1;
  SetPropI0("droid.rade.on", on);
  SetPropI0("droid.rade.own_filter", f);
  for (int i = 0; i < BANDS + XVTRS; i++) {
    for (int e = 0; e < ENTRIES; e++) if (on_entry[i][e]) SetPropI2("droid.rade.band.%d.%d", i, e, on_entry[i][e]);
  }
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
int droid_rade_on(double *low, double *high) {
  if (!on || vfo_get_tx_mode() != modeDIGU) return 0;
  *low = filters[modeDIGU][FILTER_OF[on]].low;
  *high = filters[modeDIGU][FILTER_OF[on]].high;
  return 1;
}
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
  int air = atomic_load(&sending);
  int mic = air && s.mic > 0.001f ? (int)lrintf(20 * log10f(s.mic)) : -60;
  snprintf(out, n, "%d %d %d %d %d %d %d %d %d %d %d %s", s.version, s.sync, (int)lrintf(s.snr), (int)lrintf(s.offset),
           s.mistune, s.overs, mic, air, f, atomic_load(&muted), s.calls, s.call[0] ? s.call : "-");
}
