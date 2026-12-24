/*
 * finder.h — the mode finder's engine (docs/ROADMAP.md, 2026-12-24): what digital modes are there in everything the radio
 * receives? It looks at the whole span slowly to see where signals are, then closely at one after the other. No radio, no
 * threads, no Android in here: finder_app.c feeds it, tools/finder tests it on made-up bands.
 *
 * What it names has passed a test that noise, voice and carriers don't: the sync tones of FT8, FT4 and JS8 in their places,
 * PSK's beat, RTTY's start and stop bits, Morse's dots and dashes,
 * Hellschreiber's lines, one tone after another on a grid for the MFSK family (MFSK, Olivia, DominoEX and THOR),
 * WSPR's sync at its time, the repeated piece of VARA's and RADE's symbols, SSTV's line sync; and the RSID burst says the name itself. GPL v3 or later.
 */
#pragma once

enum { FND_CW, FND_PSK31, FND_PSK63, FND_PSK125, FND_RTTY, FND_FT8, FND_FT4, FND_FT2, FND_JS8, FND_HELL, FND_WSPR, FND_MFSK, FND_OLIVIA, FND_DOMINO,
  FND_VARA, FND_RADE, FND_SSTV, FND_JTTY, FND_OTHER, FND_MODES };       /* OTHER: only its RSID says what it is, its name is in kind */

typedef struct {
  int mode;                /* FND_* */
  double lo, hi;           /* its edges, Hz on the air (a group's: FT8's stations together) */
  double hz;               /* where to go: the middle; of FT8, FT4, JS8 the group's lowest */
  float score;             /* how sure, over what noise makes: 1 = just enough */
  char kind[20];           /* the sort of it, or "": "8/250" of Olivia, "16" of MFSK */
  double said;             /* > 0: its RSID named it */
  double nlo, nhi, since;  /* a group: the edges since then */
  double first; int once;  /* found once only, then: not in the list yet */
  double seen;             /* seconds of signal so far when it was last heard (fnd_now()) */
} fnd_sig;

typedef struct finder finder;

finder *fnd_new(void);                                /* NULL: no memory */
void fnd_free(finder *f);
/* n samples, I and Q in turn; rate 48000..384000; hz: the frequency in the middle. Another rate or frequency starts the close look afresh,
 * what was found stays. */
void fnd_iq(finder *f, const float *iq, int n, int rate, double hz);
/* Some work, if there is any: at most one close look. 1 = there was. Called when there's time; it may take a tenth of a second. */
int fnd_work(finder *f);
void fnd_clock(finder *f, double utc);                 /* the time of the last sample, seconds: WSPR is only looked for with it */
int fnd_list(finder *f, fnd_sig *out, int max);       /* what's there, by frequency */
double fnd_now(const finder *f);
const char *fnd_name(int mode);
int fnd_sure(const fnd_sig *s);                        /* 0: something else sounds the same */
