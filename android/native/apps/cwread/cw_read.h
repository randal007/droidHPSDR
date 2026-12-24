/*
 * cw_read.h — reads one Morse station: its tone followed and mixed down, two neural networks (cw_net.h) that look at it each in its
 * own way, and one text out of the two (cw_read.c). GPL v3 or later.
 */
#pragma once
#include "cw_ear.h"
#ifdef __cplusplus
extern "C" {
#endif

typedef struct cw_reader cw_reader;

typedef struct {
  char sym;                     /* ' ' A-Z 0-9 / ? . , = + and k <SK>, n <KN>, a <AS> */
  char sure;                    /* 0: only a guess: too little that both networks agree on */
} cw_letter;
const char *cwr_text(char sym);                /* "A", "=", "<SK>" */

cw_reader *cwr_new(const cw_ear *e, float hz, long from);      /* from which sample on; NULL: no networks */
void cwr_free(cw_reader *r);
/* Go on to the end of the sound, in steps of a second; 1: the text has changed. last: read right to the end now, nothing comes after. */
int cwr_run(cw_reader *r, int last);

/* What's settled since the last call (at most cap; the rest next time); and what may still change, up to about 12 s of it. */
int cwr_take(cw_reader *r, cw_letter *to, int cap);
int cwr_tail(const cw_reader *r, cw_letter *to, int cap);

void cwr_slow(cw_reader *r, int on);           /* 1: a look every 2 s instead of every second, for 2/3 of the work */

float cwr_hz(const cw_reader *r);
float cwr_wpm(const cw_reader *r);             /* 0: not known */
long cwr_last(const cw_reader *r);             /* the sample its last sure letter was at; -1: none yet */
long cwr_guess(const cw_reader *r);            /* the same, sure or not */
long cwr_read_to(const cw_reader *r);          /* ...or a sure one that only one network had */
#ifdef __cplusplus
}
#endif
