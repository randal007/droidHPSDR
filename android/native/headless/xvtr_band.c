/* xvtr_band.c — see xvtr_band.h. GPL v3 or later, like the rest of droidHPSDR. */
#include "xvtr_band.h"
#undef get_band_from_frequency

#include "receiver.h"
#include "vfo.h"

int droid_band_for(int v, long long f) {
  int b = get_band_from_frequency(f);
  const BAND *band = band_get_band(b);
  long long r = f - (band->frequencyLO + band->errorLO);
  return r >= 0 && r <= 61440000LL ? b : vfo[v].band;
}
