/*
 * wspr_app.h — the WSPR app (docs/APPS-PLAN.md): the receiver's sound decoded at the end of every two-minute slot, and a
 * beacon that sends your call in some of them (wspr_tx.c), through transmit.c. The rules are OpenX6100's (src/wspr_app.c,
 * SP2KMO); the coder and the decoder are its files (third_party/openx6100-wspr). On the phone in Direct, on the server in
 * Remote; the screen (Wspr.kt) gives commands and takes events, both as text. WSPRnet is the phone's (WsprNet.kt).
 *
 * Nothing transmits because the app opens: the beacon is off then, and only the command "tx" starts it.
 * GPL v3 or later.
 */
#pragma once
#include <stdint.h>

#define WSPR_SLOT 120               /* s; a slot starts at an even UTC minute */

/* listening on or off; the beacon is off after both, and what's being sent stops */
void droid_wspr_on(int v);
/* one command, words separated by tabs (wspr_tx.c droid_wspr_cmd) */
void droid_wspr_cmd(const char *cmd);
/* The events since the last call, one to a line, fields separated by tabs; malloc'd, NULL = none:
 *   s slot dial snr dt hz call grid dbm    a decode. slot: when it began (UTC seconds); hz: audio, the middle of the four tones
 *   e slot dial count ms heard sent        a slot has ended. heard: 1 = it was listened to and decoded; sent: 1 = we sent in it
 *   r muted heard                          muted: the AF slider is at its bottom; heard: s of this slot that weren't heard
 *   t period sending slot mw dbm why stops text   the beacon: one slot in `period` (0 = off), the slot it sends in next (or
 *                                          now), its power and what it says it is, why it stopped (app_tx.h) and how often */
char *droid_wspr_take(void);

/* the radio's side, all through apps/common/app_tx.c, as ft8_tx.h's */
void droid_wspr_tx_poll(void);
void droid_wspr_tx_end(int why);
void droid_wspr_tx_stop(void);
void droid_wspr_operator(void);
int droid_wspr_keyed(void);
int droid_wspr_mic(double *sample);

/* between wspr_app.c and wspr_tx.c */
int wspr_tx_sent_in(int64_t slot);               /* we sent in the slot that began then (some of it) */
void wspr_tx_state(char *buf, int size);         /* the t line without its t */
#define WSPR_TX_LEN (162L * 32768)               /* an over at 48 kHz: 110.6 s */
double wspr_tx_sample(const uint8_t symbols[162], double hz, long n, double *phase);
int wspr_dbm(double mw);                         /* the nearest power a message can carry */
