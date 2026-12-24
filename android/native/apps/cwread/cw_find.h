/*
 * cw_find.h — finds the Morse stations in the passband, up to eight at once, and gives each a reader (cw_read.h) of its own.
 * What turns out not to be Morse is never heard of outside (cw_find.c). GPL v3 or later.
 */
#pragma once
#include "cw_read.h"
#ifdef __cplusplus
extern "C" {
#endif

#define CWF_MAX 8

typedef struct cw_find cw_find;
typedef struct {
  int id;                       /* a station keeps its number while it's silent for a while, and when the dial moves */
  int main, picked;             /* the one listened to; by hand, not by itself */
  float hz, wpm, db, idle;      /* wpm 0: not known; db: over the noise in 2.5 kHz; idle: seconds since its last sure letter, or since it was found */
} cwf_info;

/* Settled text of station id, in order. */
typedef void (*cwf_text)(void *who, int id, const cw_letter *l, int n);

cw_find *cwf_new(cwf_text text, void *who);     /* NULL: no memory, no networks */
void cwf_free(cw_find *f);
void cwf_audio(cw_find *f, const float *x, int n);
/* The sound broke off, or the dial moved and every tone is now by hz higher: what was heard is read to its end first. */
void cwf_break(cw_find *f, float by);
void cwf_forget(cw_find *f);                    /* begin again with nothing */

int cwf_pick(cw_find *f, float hz);             /* the station nearest that tone, or whatever is there; its id. 0: choose by itself */
void cwf_near(cw_find *f, float hz);            /* by itself: the one nearest this tone (the CW pitch); 0: the first one that reads */
void cwf_most(cw_find *f, int n);               /* how many at once */

int cwf_list(const cw_find *f, cwf_info *to);   /* at most CWF_MAX: those that send Morse, and the one picked */
int cwf_tail(const cw_find *f, int id, cw_letter *to, int cap);        /* what may still change of it */
#ifdef __cplusplus
}
#endif
