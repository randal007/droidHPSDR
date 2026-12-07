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

/* Through a transverter the limit is the radio's own (vfo.c won't go back to a band stack entry above that). */
int droid_band_tunes(int b, long long f) {
  long long r = radio_hz(b, f), max = b >= BANDS && radio != NULL && radio->frequency_max > 0 ? (long long)radio->frequency_max : APP_MAX;
  return r >= 0 && r <= max;
}

int droid_band_for(int v, long long f) {
  int here = vfo[v].band, b = get_band_from_frequency(f);
  if (b >= BANDS) return b;
  if (here >= BANDS && droid_band_tunes(here, f)) {
    /* off the edge of a transverter band below the radio's own limit (6 m): not GEN either, unless it's well away */
    const BAND *x = band_get_band(here);
    int near_it = f > x->frequencyMin - 5000000LL && f < x->frequencyMax + 5000000LL;
    if (near_it && (b == bandGen || b == bandWWV || b == bandAIR)) return here;
  }
  return droid_band_tunes(b, f) ? b : here;
}
