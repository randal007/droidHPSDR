/*
 * app_tx.c — see app_tx.h. GPL v3 or later.
 */
#include "app_tx.h"

#include <stdlib.h>

#include "mode.h"
#include "radio.h"
#include "receiver.h"
#include "transmitter.h"
#include "vfo.h"

#include "apps.h"
#include "droid_app.h"
#include "ft8_tx.h"
#include "js8_app.h"
#include "wspr_app.h"

void app_tx_poll(void) { droid_ft8_tx_poll(); droid_js8_tx_poll(); droid_wspr_tx_poll(); apps_tx_poll(); }
void app_tx_end(int why) { droid_ft8_tx_end(why); droid_js8_tx_end(why); droid_wspr_tx_end(why); apps_tx_end(why); }
void app_tx_stop(void) { droid_ft8_tx_stop(); droid_js8_tx_stop(); droid_wspr_tx_stop(); apps_tx_stop(); }
void app_tx_operator(void) { droid_ft8_operator(); droid_js8_operator(); droid_wspr_operator(); apps_operator(); }
int app_tx_keyed(void) { return droid_ft8_keyed() || droid_js8_keyed() || droid_wspr_keyed() || apps_keyed(); }
int app_tx_mic(double *sample) { return droid_ft8_mic(sample) || droid_js8_mic(sample) || droid_wspr_mic(sample) || apps_mic(sample); }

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
