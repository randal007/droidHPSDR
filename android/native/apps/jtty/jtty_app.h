/*
 * jtty_app.h — JTTY (docs/APPS-PLAN.md): WSJT-X 3.2's mode for contest exchanges. Whole messages of 1.9 s frames that start at any
 * time, many stations at once in the 3 kHz. The coder and receiver are OpenX6100's (third_party/openx6100-jtty, SP2KMO), untouched;
 * jtty_hear.c is ours in front of and behind them; the sending queue is its jtty_tx.c for apps.h's frame. Who's who, the
 * function keys' order, the contest number and the log are the phone's (Jtty*.kt).
 *
 * The screen's commands (words between tabs). TAG: the screen's own name for a message, given back in the t lines:
 *   key TAG N HZ MY HIS NR   function key 1..8, WSJT-X's (jtty_pack.h), HZ: where its lowest tone goes
 *   send TAG HZ TEXT         any text: capitals, 80 characters
 *   stop                     back to receive now, and nothing more of what waits
 *   forget DIAL              the dial has moved: what's half received ends there (m lines: DONE and GAP), then comes f DIAL
 * What it says back:
 *   m ID TIME HZ DB FRAMES GAP DONE TEXT   a message as it stands, again with every frame: TIME: UTC of its start; HZ: its lowest tone;
 *                            DB: over the noise in 2.5 kHz; GAP: a frame in it wasn't read; DONE: that's all of it
 *   t TAG STATE HZ FRAME FRAMES TEXT   one of ours, TEXT: as they'll read it. STATE: w waits, a on the air (FRAME of FRAMES), d gone out,
 *                            x stopped in it, n not sent, and refused: c a callsign it needs isn't a plain one, f too many wait, e nothing to send
 *   f DIAL                   from here on, HZ in the m lines is from this dial
 *   e WHY                    back in receive: app_tx.h's FTS_* or transmit.c's TXR_*; 20 = as it should
 *   s TX MUTED               when it's new: TX 0 no, 1 asked for, 2 on the air; MUTED: the AF slider is at its bottom
 * GPL v3 or later.
 */
#pragma once
#include <stdint.h>

#include "jtty_proto.h"

/* jtty_hear.c. Static crashes taken out of the sound: 12 kHz in, as many out, 256 samples (21 ms) late */
#define JTTY_HEAR_LATE 256
void jtty_hear_level(const float *x, float *y, int n);
void jtty_hear_fresh(void);
extern int jtty_hear_refused;                  /* frames the second look threw out, since the start */

/* the waveform, a piece at a time: 48 kHz, peak 1; the same as jtty_mod.c's, without a buffer for the whole message */
typedef struct { const uint8_t *tones; int nsym, at; double f0, phase; } jtty_wave;
void jtty_wave_begin(jtty_wave *w, const uint8_t *tones, int nsym, double f0);
int jtty_wave_more(jtty_wave *w, float *x, int n);   /* fewer than n: that's its end */
