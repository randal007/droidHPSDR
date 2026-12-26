/*
 * hell.h — Hellschreiber for text_app.c: letters sent as pictures, a column of 14 dots at a time from the bottom up, and read by
 * eye. hell_mode.c puts the parts together (its commands and lines are at its top): hell_rx.c hears, hell_read.c reads what it can
 * for the callsigns and the log, hell_tx.c sends.
 *
 * What the kinds are: Murray Greenman ZL1BPU, "Hellschreiber Modes, Technical Specifications" (1998) and his pages on the Hell
 * modes; Con Wassilieff ZL2AFP (MSK-Hell); the speeds, shifts and which tone is black also from fldigi's feld.cxx (Dave Freese
 * W1HKJ), which most stations use. The code is ours. GPL v3 or later.
 */
#pragma once
#include <stdint.h>

#define HELL_R 28                              /* samples of a column in the received picture: two of each of the 14 dots */

typedef enum {
  HELL_AM,                                     /* carrier on: black */
  HELL_FM,                                     /* two tones: the lower is black */
  HELL_PSK,                                    /* the phase turns at every white dot */
  HELL_DUPLO,                                  /* two columns at once, on two carriers */
  HELL_SEQ,                                    /* a tone for each row, one after another */
  HELL_CHORD,                                  /* a tone for each row, all at once */
} hell_how;

typedef struct {
  const char *id;
  hell_how how;
  double cols;                                 /* columns a second (SEQ, CHORD: of the received picture) */
  int dots;                                    /* what a column is sent as: 14; PSK-Hell 105: 6; SEQ: 7 */
  double shift;                                /* Hz between the tones; SEQ, CHORD: from one row to the next */
  int bw;                                      /* the receiver's filter, Hz, unless you set another */
  int width;                                   /* Hz it takes, on the waterfall and at the band edge */
  int rsid;                                    /* fldigi's number for it, 0 = none */
  double wide;                                 /* a column on the paper, in samples of its height: 28 / 7 / 1.5 */
} hell_kind;

extern const hell_kind hell_kinds[];           /* id NULL at its end */
const hell_kind *hell_find(const char *id);
static inline int hell_picture(const hell_kind *k) { return k->how >= HELL_SEQ; }     /* read off the spectrum: one row, no reader */
static inline int hell_two(const hell_kind *k) { return k->how == HELL_DUPLO ? 2 : 1; }

/* ---- hell_rx.c: a column at a time ----
 * grey: 0 white .. 1 black; ink: how much likelier black than white (a logarithm), for the reader. The columns follow each other
 * without a gap: where the sender's begin inside ours nobody knows, so it's drawn twice, or lined up by the reader. */
typedef void (*hell_column_fn)(const float *grey, const float *ink);
void hell_rx_set(const hell_kind *k, double hz, int bw, int reverse, int agc, double trim);   /* agc 0 slow .. 2 fast; trim: their clock, % */
void hell_rx_reset(void);
void hell_rx(const float *x, int n, hell_column_fn out);     /* 12 kHz */
double hell_rx_look(void);                     /* how much more the last column looks like a signal than noise does; 1 = this kind can't tell */
int hell_rx_reversed(void);                    /* FM: mostly black, so it's likely the other way round */

/* ---- hell_read.c ---- */
typedef struct {
  int c;                                       /* ' ' .. '~', capitals only: most fonts draw small letters as capitals */
  long col;                                    /* the column it starts in */
  int cols;                                    /* its width */
  int sure;                                    /* 0..100 */
  long phase;                                  /* the sender's columns begin so many samples after ours there, counted on past a column */
  int fits;                                    /* well enough to go by its phase */
} hell_char;
int hell_read_set(const hell_kind *k);         /* 0 = this kind isn't read */
void hell_read_reset(long col);                /* the next column's number */
int hell_read(const float *ink, hell_char *out, int max);    /* a column; returns how many characters are clear now */
int hell_read_end(hell_char *out, int max);    /* what's still open */

/* ---- hell_tx.c ---- */
typedef struct {
  int font;
  int width;                                   /* 1..3: every column so many times */
  int edge;                                    /* 0 soft (4 ms), 1 medium, 2 sharp */
  int reverse;
} hell_send;
int hell_glyph_cols(int font, int c, uint16_t *cols);        /* ' ' .. '~'; up to 16 */
uint16_t hell_six(uint16_t col);               /* a column in 6 dots, as PSK-Hell 105 sends it, drawn over the 14 */
void hell_tx_begin(const hell_kind *k, const hell_send *s, double hz, int id);     /* id: its RSID first */
/* 48 kHz; next(): the next column (bit 0 at the bottom), -1 = that's all. Fewer than n = the end */
int hell_tx(float *x, int n, int (*next)(void));
