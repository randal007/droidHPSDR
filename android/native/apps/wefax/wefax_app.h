/*
 * wefax_app.h — WeFax, weather charts by radio (docs/APPS-PLAN.md): what OpenX6100's app does (Hany El Imam's, third_party/
 * openx6100-wefax), for the phone, with a receiver of our own (wefax_rx.c) that also takes other speeds, charts under way, a dial
 * that is off, and whose lines can be shifted and straightened afterwards without loss. It only listens. GPL v3 or later.
 *
 * A chart is one long row of points, cut into lines of WF_W: line r of the picture is WF_W points from
 *     r * WF_W + shift + slant * r
 * on (white where there's nothing). So shift (where a line begins, points) and slant (how much further right each line is, points) are only two
 * numbers beside it, and the phone may change them whenever it likes. IOC 288: each line is two high.
 *
 * The screen's commands (words separated by tabs):
 *   all                          say it all again: a screen that has just connected ("p", "k" for the finished ones, no lines)
 *   get <id> <row>               its lines from this one on: the one coming in, or a finished one (the last KEPT are kept)
 *   set start|stop|join <0|1>    by the start tone and the phasing lines; by the stop tone; charts already under way
 *   set lpm <0|60|90|120|240>    0: by itself
 *   set ioc <0|288|576>          0: by the start tone
 *   set shades <0|1>             0: for lines and writing, steadier in fading; 1: true greys (satellite pictures)
 *   now                          a chart is on the air now: take it from here
 *   keep / drop                  end the one coming in: keep it / forget it
 * What it says:
 *   s  <state> <dB> <Hz off> <tone> <muted>     state: 0 listening, 1 a start tone, 2 phasing, 3 receiving; dB in 2500 Hz, -99 none; Hz off: the
 *                                 signal against the dial, 999 not known; tone: 300, 675, 450 or 0
 *   p  <id> <lpm> <ioc> <how> <UTC> <Hz>    a chart has started; how: s start tone and phasing, p phasing only, j joined under way, n taken by
 *                                 hand; Hz: the dial then. Also in what follows:
 *   m  <id> <lpm> <ioc> <shift> <slant> <sure>    where its lines begin and how they lean; sure: 0 a guess, 1 seen in the picture, 2 by the phasing lines
 *   l  <id> <row> <base64>        a line of it, WF_W greys, 0 black
 *   k  <id> <lpm> <ioc> <how> <UTC> <Hz> <rows> <shift> <slant> <sure> <end>     it's finished; end: t stop tone, n a new one began, g the signal has gone,
 *                                 f as long as they get, q no more sound, k by hand
 *   x  <id>                       nothing came of it
 */
#pragma once
#include <stdint.h>

#define WF_SR 12000
#define WF_W 1810              /* points in a line: IOC 576 is pi * 576 */
#define WF_ROWS 4000

typedef struct {
  char id[16];                                 /* when it started: seconds, base 36 */
  double utc;
  long long hz;
  int how, end;                                /* 's' 'p' 'j' 'n'; 't' 'n' 'g' 'f' 'q' 'k' */
  int lpm, ioc, rows, sure;
  double shift, slant, off;
  uint8_t *g;                                  /* WF_ROWS lines */
} wf_chart;

typedef struct {
  void (*start)(wf_chart *c);
  void (*row)(const wf_chart *c, int row);
  void (*meta)(const wf_chart *c);
  void (*finish)(wf_chart *c);                 /* its to free: wf_free() */
  void (*gone)(wf_chart *c);
} wf_out;

/* ---- the receiver (wefax_rx.c), all on one thread ---- */
typedef struct { int start, stop, join, lpm, ioc, shades; } wf_set;
typedef struct { int state, tone; double db, off; const wf_chart *c; } wf_state;
void wf_open(const wf_out *o);
void wf_close(void);
void wf_setup(const wf_set *s);
void wf_reset(void);                           /* the sound has stopped: what comes next has nothing to do with what was */
void wf_feed(const float *x, int n, double utc);
void wf_skip(double secs);                     /* a hole of this length in the sound: the lines stay in step */
void wf_dial(double hz);                       /* the dial has gone up by this much */
void wf_now(void);
void wf_end(int keep, int why);
void wf_status(wf_state *s);
void wf_free(wf_chart *c);

/* ---- the picture (wefax_image.c); also used by the phone on charts it has kept ---- */
/* How the lines lean, looked for within +-range of near (points a line): what is upright in the picture. Returns how sure, 0..1. */
double wf_lean(const uint8_t *g, int rows, double near, double range, double *slant);
/* Where they begin: the widest blank strip from top to bottom, or the break. Returns how sure. */
double wf_seam(const uint8_t *g, int rows, double slant, double *shift);
/* The picture cut out: rows x WF_W */
void wf_cut(const uint8_t *g, int rows, double shift, double slant, uint8_t *out);
/* both, looking further and further; 0: nothing that stands upright, slant left as it was. asked: you'll look at it: one long line is enough,
 * which may be a meridian */
double wf_straight(const uint8_t *g, int rows, int asked, double *slant, double *shift);
/* OpenX6100's cleaning network over a cut picture, in place. 0: done. wf_clean_part: 0..1000; wf_clean_stop(): from another thread */
int wf_clean(uint8_t *g, int w, int h, int threads);
int wf_clean_part(void);
void wf_clean_stop(void);
