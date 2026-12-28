/*
 * sstv_app.h — SSTV, pictures by sound (docs/APPS-PLAN.md): OpenX6100's app (Hany El Imam's decoder, third_party/openx6100-sstv, its
 * dialog's rules) for the phone. It listens by itself: a picture starts at its header (VIS), or, when that was missed, once its
 * line syncs have been found, and comes line by line; at its end it's decoded once more as a whole (slant, colour) and cleaned.
 * GPL v3 or later.
 *
 * The screen's commands (words separated by tabs):
 *   all                          say it all again: a screen that has just connected ("p" with its lines, "h" for the finished ones)
 *   get <id>                     a finished picture's lines again (the last KEPT are kept)
 *   set restart|join|clean <n>   a new header during a picture starts afresh (1); pictures already under way (1); cleaning 0 no, 1 classic, 2 neural
 *   now <mode|auto>              a picture is on the air now: find it, or take it as this mode
 *   keep / drop                  end the one coming in: decode what's here / forget it
 *   up <key> <mode> <crc>        a picture to send starts coming (RGB, the mode's size) ...
 *   ur <key> <row> <base64>      ... its rows, any number in one ...
 *   go <key> <text>              ... all there and right (after "a" has said so): transmit it, then text as MMSSTV's FSK ID (empty: none)
 *   halt                         stop sending
 * What it says:
 *   s  <state> <mode> <permille> <work> <permille> <tx> <permille> <muted> <Hz off> <ppm> <syncs %>     state: 0 listening, 1 receiving, 2 looking
 *      for a picture (now); work: 0 no, 1 decoding, 2 cleaning; tx: 0 no, 1 asked for, 2 on the air
 *   p  <id> <mode> <w> <h> <how> <UTC> a picture has started; how: v its header, j joined under way. id: also in what follows
 *   l  <id> <row> <base64>        a line of it (RGB)
 *   f  <id> <mode> <w> <h> <how> <UTC> <kind> <crc> <Hz>    it's finished, kind r as received, c cleaned; Hz: the dial when it began; its lines follow ...
 *   g  <id> <kind> <row> <base64>    ... and the last one completes it
 *   x  <id>                       nothing came of it
 *   i  <id> <call>                who sent it (its FSK ID)
 *   h  <id> <cleaned>             a finished one is still here (after "all"); cleaned 1: there's a cleaned one of it too
 *   u  <name>                     a mode that isn't received has been heard
 *   n  <what> <mode> <mode>       a note: none (no picture found), nosync (not found as this mode), looks (like another mode)
 *   a  <key> <rows>               so many lines of the picture to send are here
 *   q  <why>                      not sent: lines (some are missing)
 *   e  <why>                      the end of sending: app_tx.h's FTS_*, transmit.c's TXR_*
 */
#pragma once
#include <stdint.h>

#include "decoder.h"
#include "linesync.h"
#include "preview.h"
#include "sstv_dnn.h"

#define SR SSTV_SAMPLE_RATE

/* ---- the modes (sstv_modes in sstv_tx.c) ---- */
typedef struct { sstv_mode_t mode; const char *key, *name; int w, h, vis; double head, line; /* s: before the first line's sync (VIS and Scottie's first), a line */ } sstv_kind;
extern const sstv_kind sstv_modes[];           /* mode 0 at its end */
const sstv_kind *sstv_kind_of(sstv_mode_t m);  /* never NULL: the end one, with its key "" */
const sstv_kind *sstv_kind_by(const char *key);
double sstv_seconds(const sstv_kind *k, const char *id);   /* all of an over */

/* ---- sending (sstv_tx.c) ---- */
int sstv_tx_make(const sstv_kind *k, const uint8_t *rgb, const char *id, int rate);   /* 0: no memory */
int sstv_tx_next(float *x, int n);             /* fewer than n: that was all */

/* ---- receiving (sstv_rx.c); all on one thread but the finishing ---- */
typedef struct {
  char id[16];                                 /* when it started: seconds, base 36, and a count */
  double utc;
  long long hz;                                /* the dial when it began (sstv_app.c) */
  const sstv_kind *kind;
  int joined, forced;
  int rows;                                    /* lines that came in; a joined one is only as high */
  uint8_t *raw, *clean;                        /* w x rows (joined) or w x h; clean NULL: it was clean */
  double off, ppm;
  sstv_mode_t looks;                           /* forced: what it looks like */
  int nosync;
} sstv_pic;

typedef struct {
  void (*start)(const sstv_pic *p);            /* kind, id, utc, joined */
  void (*row)(const sstv_pic *p, int row, const uint8_t *rgb);
  void (*gone)(const sstv_pic *p);             /* dropped, or replaced by a new header */
  void (*finish)(sstv_pic *p, float *x, long n);   /* the sound of it all: to sstv_finish(); both are its to free */
  void (*unsupported)(const char *name);
  void (*nothing)(void);                       /* "now": no picture found in 10 s */
  void (*who)(const char *id, const char *call);
} sstv_out;

void sstv_rx_open(const sstv_out *o);
void sstv_rx_close(void);
void sstv_rx_reset(void);                      /* the sound has stopped: nothing from before */
void sstv_rx_feed(const float *x, int n, double utc);
void sstv_rx_set(int restart, int join);
void sstv_rx_now(sstv_mode_t m);               /* UNKNOWN: find it */
void sstv_rx_end(int keep);                    /* the one coming in: keep what's here (if an eighth of it came), or not */
#define SSTV_KEEP_ASKED 3                      /* sstv_rx_end: the user's Keep, kept from 4 rows on */
typedef struct { int state; const sstv_kind *kind; double part, off, ppm, syncs; const sstv_pic *pic; } sstv_rx_state;
void sstv_rx_status(sstv_rx_state *s);

/* The whole picture, from its sound (sstv_work.c; a thread of its own). 0: nothing in it. clean: 0 no, 1 classic, 2 neural. */
void sstv_edge(sstv_mode_t m, uint8_t *row);     /* the green right edge of the two Robots, live and whole */
int sstv_finish(sstv_pic *p, const float *x, long n, int clean, void (*step)(int work));
void sstv_free(sstv_pic *p);
/* x moved down by hz; out n long; from and to may not be the same */
void sstv_shift(const float *x, long n, double hz, float *out);
/* how far the line syncs are from 1200 Hz: around x[first + k * period], len s long; 999: can't tell */
double sstv_sync_off(const float *x, long n, double first, double period, double len);
