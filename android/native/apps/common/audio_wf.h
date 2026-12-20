/*
 * audio_wf.h — the apps' audio waterfall (docs/APPS-PLAN.md): the receiver's sound at 12 kHz, 0..3000 Hz, one row
 * every 0.16 s (an FT8 symbol), 512 bins of 5.86 Hz. Shared by the apps that show the audio passband (FT8 now; JS8,
 * PSK and the rest later): an app feeds it, the screen (Direct) or the link (Remote) takes the rows.
 * GPL v3 or later.
 */
#pragma once
#include <stdint.h>

#define AWF_RATE 12000
#define AWF_BINS 512        /* 0 .. 3000 Hz */
#define AWF_HZ (AWF_RATE / 2048.0)   /* a bin */
#define AWF_KEEP 96         /* rows kept: about 15 s */

/* forget what came before (a gap, another app) */
void awf_reset(void);
/* n samples at 12 kHz; t0 = the wall-clock time (UTC seconds) of x[0] */
void awf_push(const float *x, int n, double t0);
/* The rows after `after` (0 = all kept), at most max: each AWF_BINS bytes into out (0.5 dB a step, 0 = -120 dB) and
 * its time into times (may be NULL). Returns how many; *last = the number of the newest one given (after if none). */
int awf_rows(uint64_t after, uint8_t *out, double *times, int max, uint64_t *last);
/* the newest row's number */
uint64_t awf_newest(void);
/* The rows after *last packed for a screen: each 8 bytes of time (a double, little-endian) then AWF_BINS levels.
 * Moves *last on; returns the bytes written (whole rows that fit in cap). */
#define AWF_PACKED (8 + AWF_BINS)
int awf_pack(uint64_t *last, uint8_t *out, int cap);
