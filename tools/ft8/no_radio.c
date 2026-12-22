/* no_radio.c — the radio's side of ft8_tx.c doing nothing, for the tests without one (build.sh --qso, --tap). GPL v3 or later. */
#include <stdarg.h>
#include <stdio.h>
#include "mode.h"
#include "radio.h"
#include "receiver.h"
#include "transmitter.h"
#include "vfo.h"
#include "droid_app.h"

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
void droid_log(const char *f, ...) { va_list a; va_start(a, f); vprintf(f, a); putchar('\n'); fflush(stdout); va_end(a); }
