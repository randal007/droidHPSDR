/* xvtr_band.c — see xvtr_band.h. GPL v3 or later, like the rest of droidHPSDR. */
#include "xvtr_band.h"
#undef get_band_from_frequency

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

atomic_int droid_tx_began = -1;

int droid_tx_moved(void) {
  int began = atomic_load(&droid_tx_began), now = vfo[vfo_get_tx_vfo()].band;
  return began >= 0 && now != began && (now >= BANDS || began >= BANDS);
}

int droid_pa_now(void) { return pa_enabled && !droid_tx_moved(); }   /* old_protocol.c's thread */
