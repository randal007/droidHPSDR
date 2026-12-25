/*
 * ft8_tx.h — the FT8 app's transmitter: ft8_qso.c says what to send, this makes the tones and keys the radio, through
 * transmit.c like PTT: Transmit enabled, the band edges, TX inhibit, the TX timeout and, on the remote server, the
 * phone's silence all apply. Nothing goes out before the operator asks for it (CQ, a call, Enable TX).
 * The commands and the state are text, so Remote passes them on as they are (link.c ft8Cmd, ft8t). GPL v3 or later.
 */
#pragma once
#include <stdint.h>
#include "ft8_decode.h"
#include "app_tx.h"   /* why it stopped: FTS_* */

/* The operator's commands (any thread), the parts between tabs:
 *   opts <my call> <my grid, 4> <auto 0|1> <watchdog, min> <tx Hz> <CQ in: 0 = :00/:30, 1 = :15/:45> <CQ what> <RRR 0|1>
 *        [<calls without an answer until a station is given up; 0 = until the watchdog>]
 *   mode <FT8|FT4|FT2>: another one ends the QSO and what's going out
 *   cq | call <slot hhmmss> <Hz> <dB> <the message tapped> | pick <1..6> | text <free text> | on | off (this over is
 *   finished) | halt (now) | clear (nobody, nothing) |
 *   full <1 = full auto runs or waits for a station: PTT, TUNE and the radio's end count as a stop while nothing is armed too> |
 *   never <calls full auto doesn't answer, spaces between; nothing = all are answered> |
 *   keep (full auto on the phone is running: the watchdog starts afresh; it stops the transmitter if this doesn't come) */
void droid_ft8_cmd(const char *cmd);

/* What it does, one line, tabs between: armed, sending, step (QS_*), DX, DX grid, report given, report got, the next
 * message, the one going out, 1 = waiting for them to finish with someone, why it stopped (FTS_*), times it stopped,
 * seconds until the watchdog, TX slot 0|1, calling CQ */
void droid_ft8_tx_state(char *buf, int size);
/* ft8_app.c */
void droid_ft8_tx_heard(int64_t slot, int hz, int snr, const char *text);   /* each decode */
void droid_ft8_tx_ap(ft8d_opts *o);                                        /* the QSO, for the decoder's a priori */

/* the radio's side, all through app_tx.c */
void droid_ft8_tx_poll(void);            /* loop thread, every round */
void droid_ft8_tx_end(int why);          /* loop thread: disarm (transmit.c is already back in receive, or about to be) */
void droid_ft8_tx_stop(void);            /* radio_core.c's stop, back in receive */
void droid_ft8_operator(void);           /* loop thread: PTT, TUNE...: the radio is the operator's */
int droid_ft8_keyed(void);               /* an over is going out, or its MOX is on its way off */
int droid_ft8_mic(double *sample);       /* the protocol thread, each TX sample: 1 = FT8's, not the microphone's */

/* The tones as sound: sample n of an over (48 kHz, 0..ft8_tx_len()-1), phase carried in *ph. For the test too. */
#define FT8_TX_SYM 7680                  /* FT8's 0.16 s, the longest */
long ft8_tx_len(int mode);
double ft8_tx_sample(int mode, const uint8_t *tones, double hz, long n, double *ph);
