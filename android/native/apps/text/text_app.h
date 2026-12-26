/*
 * text_app.h — the keyboard modes (docs/APPS-PLAN.md): PSK31, RTTY, Olivia and Hellschreiber share everything but their modem. What's heard
 * comes out as text, what you send goes in as text, and more can join while it's going out. The rules are OpenX6100's (its
 * PSK31, RTTY and Olivia windows, SP2KMO); macros, the QSO and the log are the phone's (Text*.kt).
 *
 * The screen's commands (words between tabs; text: \n for a new line, \\ for a backslash):
 *   hz N            the middle of the signal in the audio, Hz; hz N snap: and onto the signal near it
 *   sql N           squelch, dB over the noise; 0 = off
 *   send TEXT       transmit it, or add it to what's going out
 *   stop            what waits is dropped; the character on the air and the end of the over still go
 *   hold 0|1        you're typing while it sends: idle rather than end when the text runs out
 *   resync          the receiver starts afresh
 *   set WHAT V      the mode's own (rtty: rate shift reverse afc usos; oli: mode; hell: hell_mode.c's, and its other lines)
 * What it says back:
 *   r TEXT          received
 *   o TEXT          sent: a piece at a time, as it goes to the transmitter
 *   q WHAT          a notice: "full" (no room for the text), "snap N" (found, at N Hz), "nosnap"
 *   e WHY           an over has ended: app_tx.h's FTS_* or transmit.c's TXR_*; 20 = as it should
 *   s TX HZ LEVEL OPEN QUALITY LOCK ERROR WAITING MUTED    the state, when it's new: TX 0 no, 1 asked for, 2 on the air;
 *                   LEVEL dB over the noise; OPEN: the squelch; QUALITY 0..100; LOCK: Olivia has it, -1 = a mode without;
 *                   ERROR: Hz the signal is off the middle; WAITING: characters not sent yet; MUTED: the AF slider is at its bottom
 * GPL v3 or later.
 */
#pragma once
#include <stdint.h>

#include "digi_txq.h"

typedef struct {
  void (*open)(void);
  void (*close)(void);
  void (*tune)(int hz);                        /* start afresh here */
  void (*audio)(const float *x, int n);        /* 12 kHz; text_rx() for what it reads */
  void (*line)(const float *lin, int n, float hz0, float df);   /* one line of the spectrum over its noise, 10.8 a second; may be NULL */
  void (*tick)(void);                          /* every 100 ms; may be NULL */
  int (*set)(const char *what, const char *v); /* 1 = the receiver has to start afresh */
  int (*width)(void);                          /* Hz of the signal */
  void (*state)(int *quality, int *lock, float *error);
  void (*begin)(int hz);                       /* an over starts */
  int (*tx)(float *x, int n);                  /* apps.h's */
} text_mode;

/* for the modes, on the app's thread */
void text_rx_late(int c);                       /* the same, read after the squelch has closed */
void text_rx(int c);                           /* a character was received */
int text_tx_get(void);                         /* the next to send; -1 = none now */
extern digi_txq_t text_txq;
extern int text_hz;                            /* the middle */
void text_move(int hz);                        /* it was found to be there: the receiver isn't restarted */
int text_quiet(void);                          /* ms since you tuned or sent */
float text_window_db(void);
/* a signal near hz in the averaged spectrum (PSK31's, psk_spec.h) */
int text_snap(float hz, float range, float *found);

int text_open(void);                           /* the squelch */
extern const text_mode text_psk, text_rtty, text_olivia, text_hell;
