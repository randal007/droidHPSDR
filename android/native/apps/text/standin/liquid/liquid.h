/* liquid.h — in place of liquid-dsp's: the one FFT rtty_afc.c takes from it, by kissfft (third_party/ft8-qmx). GPL v3 or later. */
#pragma once
#include <complex.h>
#include <stdlib.h>
#include "fft/kiss_fft.h"
typedef struct { kiss_fft_cfg cfg; const float complex *in; float complex *out; } *fftplan;
#define LIQUID_FFT_FORWARD 0
static inline fftplan fft_create_plan(unsigned n, float complex *in, float complex *out, int dir, int flags) {
  (void)flags;
  fftplan p = malloc(sizeof *p);
  if (p) { p->cfg = kiss_fft_alloc((int)n, dir, NULL, NULL); p->in = in; p->out = out; }
  return p;
}
static inline void fft_execute(fftplan p) { if (p->cfg) kiss_fft(p->cfg, (const kiss_fft_cpx *)p->in, (kiss_fft_cpx *)p->out); }
static inline void fft_destroy_plan(fftplan p) { free(p->cfg); free(p); }
