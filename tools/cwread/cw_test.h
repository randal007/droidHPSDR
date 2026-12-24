/* cw_test.h — what cw_test.c wants of the reader under test. GPL v3 or later. */
#pragma once
typedef struct { int id; float hz, wpm, db, first; char sure[6000], all[6000]; } heard;     /* one station; first: when it was listed, s */
/* everything in the passband; the dial moves at that sample (0: no), all tones by Hz higher. How many stations it spoke of; -1: no networks */
int read_all(const float *x, int n, heard *to, int cap, int move_at, float by);
