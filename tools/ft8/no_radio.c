/* no_radio.c — the radio's side of ft8_tx.c doing nothing, for the tests without one (build.sh --qso, --tap). GPL v3 or later. */
#include <stdarg.h>
#include <stdio.h>
#include "mode.h"
#include "radio.h"
#include "receiver.h"
#include "transmitter.h"
#include "vfo.h"
#include "droid_app.h"
#include "js8_app.h"
#include "wspr_app.h"

RECEIVER *active_receiver;
TRANSMITTER *transmitter;
struct _vfo vfo[MAX_VFOS];
_Atomic int tune;
int high_swr_seen;
int radio_is_transmitting(void) { return 0; }
int vfo_get_tx_vfo(void) { return 0; }
int vfo_get_tx_mode(void) { return modeDIGU; }
int droid_mox_request(void *d) { (void)d; return 0; }
int droid_tx_refuse_reason(void) { return TXR_DISABLED; }
int droid_tx_operator_ptt(void) { return 0; }
__attribute__((weak)) void droid_ft8_note(int what, int64_t t, int hz, const char *s) { (void)what; (void)t; (void)hz; (void)s; }
/* no JS8 in here: app_tx.c asks it too */
void droid_js8_tx_poll(void) {}
void droid_js8_tx_end(int why) { (void)why; }
void droid_js8_tx_stop(void) {}
void droid_js8_operator(void) {}
int droid_js8_keyed(void) { return 0; }
int droid_js8_mic(double *s) { (void)s; return 0; }
/* nor WSPR, unless the test has it */
#define NO __attribute__((weak))
NO void droid_wspr_tx_poll(void) {}
NO void droid_wspr_tx_end(int why) { (void)why; }
NO void droid_wspr_tx_stop(void) {}
NO void droid_wspr_operator(void) {}
NO int droid_wspr_keyed(void) { return 0; }
NO int droid_wspr_mic(double *s) { (void)s; return 0; }
/* nor the newer apps' frame */
NO void apps_tx_poll(void) {}
NO void apps_tx_end(int why) { (void)why; }
NO void apps_tx_stop(void) {}
NO void apps_operator(void) {}
NO int apps_keyed(void) { return 0; }
NO int apps_mic(double *s) { (void)s; return 0; }
/* nor the waterfall, unless the test has it */
NO void awf_tx(const float *x, int n, double t0) { (void)x; (void)n; (void)t0; }
NO void awf_tx_end(void) {}
NO int app_tap_on(void) { return 0; }
void droid_log(const char *f, ...) { va_list a; va_start(a, f); vprintf(f, a); putchar('\n'); fflush(stdout); va_end(a); }
/* ft8_app.c has the real ones (tap_test) */
static int mode;
__attribute__((weak)) int droid_ft8_mode(void) { return mode; }
__attribute__((weak)) void droid_ft8_set_mode(int m) { mode = m; }
