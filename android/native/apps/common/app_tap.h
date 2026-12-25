/*
 * app_tap.h — the receiver's sound for the apps (docs/APPS-PLAN.md): 12 kHz, mono, the AF volume taken out, with the
 * wall-clock time. One app listens at a time or several; the shared audio waterfall (audio_wf.h) gets it too.
 * GPL v3 or later.
 */
#pragma once

/* n samples at 12 kHz; t0 = the wall time (UTC seconds, smoothed) of x[0]; fresh = the clock started afresh here (the
 * app was switched on, or the sound had stopped). Called from the receiver's thread: don't block. */
typedef void (*app_sound_fn)(const float *x, int n, double t0, int fresh);

enum { TAP_FT8, TAP_JS8, TAP_WSPR, TAP_FRAME /* apps.c: the app that is open */, TAP_APPS };
/* fn: from the next block; NULL: no more, and none is still running when this returns */
void app_tap(int app, app_sound_fn fn);
/* the AF slider is at its bottom (-39.5 dB and under): the receiver gives silence, nothing to decode */
int app_tap_muted(void);
/* an app listens: its waterfall is wanted */
int app_tap_on(void);

/* receiver.c's TCI hand-off, renamed to these in receiver.c only (CMakeLists.txt): TCI still gets every block */
int droid_rx_tap_on(void);
struct _receiver;
void droid_rx_tap(struct _receiver *rx, const float *samples, unsigned frames);
