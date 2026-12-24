/*
 * rade_voice.h: RADE, FreeDV's digital voice (V1 and V2), as sound in and sound out at 48 kHz; nothing of the radio in it
 * (that's rade_mode.c). The modem and the voice coder are freedv/rade_c's (android/deps/build-rade.sh); they run in a
 * thread of their own, the calls below only move samples. GPL v3 or later.
 */
#pragma once
#ifdef __cplusplus
extern "C" {
#endif

enum { RV_OFF = 0, RV_V1 = 1, RV_V2 = 2 };

void rv_set(int version);            /* RV_*; any thread */
int rv_get(void);
void rv_call(const char *text);      /* sent along in V2, up to 32 letters; "" = none */

/* Receive: n samples of the receiver's sound go in, the voice comes out over them; between overs what comes out is the
 * receiver's own sound times `between` (0..1). One thread at a time. */
void rv_rx(const float *in, float *out, int n, float between);
void rv_rx_gap(void);                /* the receiver's sound stopped (we transmitted): start afresh at the next */

/* Transmit: one microphone sample in, one sample of the signal out (its peak is 1). The protocol's thread. */
float rv_tx(float mic);
void rv_tx_end(void);                /* the over is over: what's been said still goes out, then the closing frame. Any thread */
int rv_tx_done(void);                /* 1 = all of it has been handed out */
void rv_tx_stop(void);               /* the transmitter is off (also when it wasn't asked nicely). Any thread */
int rv_tx_on(void);

typedef struct {
  int version, sync;                 /* sync: hearing a RADE station */
  float snr, offset;                 /* dB in 3 kHz; Hz it's off (both only with sync) */
  int mistune;                       /* V2: +1 = the station is too high to decode, tune up; -1 = tune down */
  int overs;                         /* closing frames heard */
  float mic;                         /* the loudest of the microphone since the last call, 0..1 and over (cut off) */
  char call[36];                     /* the last one received, "" = none */
  int calls;                         /* counts them */
} rv_state;
void rv_get_state(rv_state *s);
#ifdef __cplusplus
}
#endif
