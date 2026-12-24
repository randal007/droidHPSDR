/*
 * dsc_rx.h — one DSC channel (ITU-R M.493 on MF and HF: 100 baud, two tones 170 Hz apart), heard in the receiver's sound. See dsc_rx.c.
 * GPL v3 or later.
 */
#pragma once
#ifdef __cplusplus
extern "C" {
#endif

#define DSC_SYMS 40

typedef struct {
  int sym[DSC_SYMS], n;                        /* the format once, the message, the end, the error check; -1 = couldn't be read */
  int verified;                                /* all of it as it was sent, error check included */
  int read;                                    /* how much of it was clear, % */
  int hz;                                      /* how far off the channel its tones were */
  int db;                                      /* its strength over the noise in 2500 Hz */
  double t0;                                   /* when it began (the first dots before it), s: feed()'s time */
} dsc_heard;

typedef struct dsc_rx dsc_rx;
dsc_rx *dsc_rx_new(double centre);             /* the middle of its two tones, Hz in the sound */
void dsc_rx_free(dsc_rx *);
void dsc_rx_reset(dsc_rx *);                   /* nothing before this counts */
/* 12 kHz; t: the time of x[0]. Each call is given once, when it's sure of it or when it's over. */
void dsc_rx_feed(dsc_rx *, const float *x, int n, double t, void (*got)(const dsc_heard *, void *), void *user);
int dsc_rx_busy(const dsc_rx *);               /* a call is coming in, or its dots */
#ifdef __cplusplus
}
#endif
