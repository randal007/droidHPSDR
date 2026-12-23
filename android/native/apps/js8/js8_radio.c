/*
 * js8_radio.c — see js8_radio.h. GPL v3 or later.
 */
#include "js8_radio.h"

#include "radio.h"
#include "receiver.h"
#include "transmitter.h"

#include "droid_app.h"

int js8_radio_sending(void) { return radio_is_transmitting(); }
int js8_radio_operator(void) { return droid_tx_operator_ptt() || tune; }
void js8_radio_mox(int on) { droid_mox_request(GINT_TO_POINTER(on)); }
double js8_radio_swr(void) { return transmitter && transmitter->fwd > 0.5 ? transmitter->swr : 1.0; }
int js8_radio_high_swr(void) { return high_swr_seen && transmitter && transmitter->swr_protection; }
int js8_radio_link_quiet(void) { return TXR_LINK; }
void js8_log(const char *line) { droid_log("JS8: %s", line); }
