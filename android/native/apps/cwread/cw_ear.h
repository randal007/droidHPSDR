/*
 * cw_ear.h — what the CW reader keeps of the receiver's sound: the last 20 s, and how strong it is all over the passband every
 * 10 ms (cw_ear.c). Every station's reader and the station finder look at the same one. GPL v3 or later.
 */
#pragma once
#ifdef __cplusplus
extern "C" {
#endif

#define CWE_RATE 12000
#define CWE_KEEP (1 << 18)      /* samples: 21.8 s */
#define CWE_HOP 120
#define CWE_FFT 1024
#define CWE_BINHZ ((float)CWE_RATE / CWE_FFT)
#define CWE_BINS 300            /* 0 .. 3500 Hz */
#define CWE_ROWS 2000           /* 20 s */

typedef struct cw_ear {
  float x[CWE_KEEP];
  long n;                       /* samples ever */
  long rows;                    /* rows ever; row r is centred on sample r * CWE_HOP */
  float db[CWE_ROWS][CWE_BINS];
  float win[CWE_HOP * 4];
  void *fft;
} cw_ear;

cw_ear *cwe_new(void);
void cwe_free(cw_ear *e);
void cwe_reset(cw_ear *e);
void cwe_add(cw_ear *e, const float *x, int n);
/* Is what's at hz, 3 s either side of sample `at` (or the last 6 s), keyed the other way round on a tone beside it? Then it's RTTY's one tone, not Morse. */
int cwe_shift_keyed(const cw_ear *e, float hz, long at);
float cwe_nth(float *v, int n, int k);        /* the k-th smallest; v gets shuffled */
#ifdef __cplusplus
}
#endif
