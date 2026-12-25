/*
 * audio_wf.h — the apps' audio waterfall (docs/APPS-PLAN.md): the receiver's sound at 12 kHz, 0..3000 Hz, one row
 * every 80 ms, 512 bins of 5.86 Hz; or, zoomed in, the 375 Hz around 1500 Hz in 512 bins of 0.73 Hz (WSPR). Shared by the
 * apps that show the audio passband (FT8, JS8, WSPR; PSK and the rest later): app_tap.c feeds it, the screen (Direct) or the link (Remote) takes the rows.
 * GPL v3 or later.
 */
#pragma once
#include <stdint.h>

#define AWF_RATE 12000
#define AWF_BINS 512        /* 0 .. 3000 Hz */
#define AWF_HZ (AWF_RATE / 2048.0)   /* a bin */
#define AWF_KEEP 200        /* rows kept: 16 s */

/* forget what came before (a gap, another app) */
void awf_reset(void);
/* from the next row on: 1 = the narrow ones, 1312.5 .. 1687.5 Hz; 0 = 0 .. 3000 Hz. A narrow row says so: its time is negative */
void awf_zoom(int v);
#define AWF_ZOOM_LOW 1312.5
/* n samples at 12 kHz; t0 = the wall-clock time (UTC seconds) of x[0] */
void awf_push(const float *x, int n, double t0);
/* The rows after `after` (0 = all kept), at most max: each AWF_BINS bytes into out (0.5 dB a step, 0 = -120 dB) and
 * its time into times (may be NULL). Returns how many; *last = the number of the newest one given (after if none). */
int awf_rows(uint64_t after, uint8_t *out, double *times, int max, uint64_t *last);
/* The app's own transmission (app_tx.c), in place of the receiver's sound until awf_tx_end(): its rows look like a strong
 * station's, 40 dB over the noise heard before, which is all that's behind them. */
void awf_tx(const float *x, int n, double t0);
void awf_tx_end(void);
/* the newest row's number */
uint64_t awf_newest(void);
/* The rows after *last packed for a screen: each 8 bytes of time (a double, little-endian) then AWF_BINS levels.
 * Moves *last on; returns the bytes written (whole rows that fit in cap). */
#define AWF_PACKED (8 + AWF_BINS)
int awf_pack(uint64_t *last, uint8_t *out, int cap);
