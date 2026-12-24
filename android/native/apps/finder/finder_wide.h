/* finder_wide.h: the close look's part for the modes as wide as a voice, and for the RSID burst. Inside of finder.c only. GPL v3 or later. */
#pragma once
#include "finder.h"
#include "fft/kiss_fft.h"
typedef kiss_fft_cpx cpx;

int fnd_inside(const finder *f, double hz);    /* in a group (FT8, FT4, FT2, JS8, WSPR): no other mode is looked for there */
const char *fnd_vara(double wide);              /* its kind */
void fnd_found(finder *f, int mode, const char *kind, double lo, double hi, double hz, float score);
/* y: n samples at 6000 a second, clean to 1650 Hz to each side of hz; utc: when the last one was heard, seconds, 0 = not known */
void fnd_wspr(finder *f, const cpx *y, int n, double hz, double utc);
void fnd_rsid(finder *f, const cpx *y, int n, double hz);
void fnd_hopping(finder *f, const cpx *y, int n, double hz, double cell);       /* VARA's control frames, weak ones too */
/* x: n samples at 12000 a second, clean to 3300 Hz: VARA, RADE, SSTV with their middle in the cell, cell Hz wide */
void fnd_voicewide(finder *f, const cpx *x, int n, double hz, double cell);
/* finder.c's: Olivia 1000 Hz wide or more; b: only it, at 6000 a second */
void fnd_olivia(finder *f, const cpx *b, int n, double hz, double wide);
#define XRATE 12000
extern float fnd_wbest[8];                     /* the test's: WSPR, RSID, VARA's data, RADE V1, V2, VARA's tones, SSTV */
