/*
 * olivia_level.h — Olivia at full power. Its tones overlap (three or four at any moment), so as it's made the peaks reach -2.4 dB and
 * the average is 6.1 dB under FT8's: 10 W where FT8 gives 40. The transmitter's ALC only ever turns down (MaxGain 0 dB,
 * transmitter.c), nothing there makes up for it. Here the peaks are limited and what that puts beside the signal is filtered off again.
 * 8 kHz, for one thread. GPL v3 or later.
 */
#pragma once
int olivia_level_begin(double hz, double width);   /* the middle, all tones; 0 = no memory */
void olivia_level_end(void);
int olivia_level_delay(void);                  /* samples it comes out later */
void olivia_level(float *x, int n);            /* in place; the envelope never over 1 */
