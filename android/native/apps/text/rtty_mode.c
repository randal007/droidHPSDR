/*
 * rtty_mode.c — RTTY for text_app.c: 5-bit Baudot on two tones, `shift` apart, as sound.
 *
 * What's sent (the code, the phases of an over, the idle) follows OpenX6100's rtty_tx.c, and finding and following a station is its
 * rtty_afc.c as it came (both Kris SP2KMO, LGPL-2.1-or-later); the settings and the tables are its rtty.c's (Oleg Belousov R1CBU,
 * LGPL-2.1-or-later). The receiver is ours, since theirs is made of liquid-dsp's parts, which we don't have: each tone mixed down
 * and summed over one bit (the matched filter), the two compared with a threshold that follows each tone's own strength, as
 * Kok Chen W7AY describes ("Automatic Threshold Correction"), so one tone fading doesn't garble the
 * text; and each character placed where its start and stop bits fit best.
 * GPL v3 or later.
 */
#include <complex.h>
#include <ctype.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "app_tap.h"
#include "apps.h"
#include "rtty_afc.h"
#include "text_app.h"

#define FIGS 27
#define LTRS 31
#define CR 8
#define LF 2
#define SPACE 4

static const char letters[32] = { 0, 'E', '\n', 'A', ' ', 'S', 'I', 'U', 0, 'D', 'R', 'J', 'N', 'F', 'C', 'K',
                                  'T', 'Z', 'L', 'W', 'H', 'Y', 'P', 'Q', 'O', 'B', 'G', 0, 'M', 'X', 'V', 0 };
static const char figures[32] = { 0, '3', '\n', '-', ' ', 0, '8', '7', 0, '$', '4', '\'', ',', '!', ':', '(',
                                  '5', '"', ')', '2', '#', '6', '0', '1', '9', '?', '&', 0, '.', '/', ';', 0 };

static double rate = 45.45;                    /* bits a second */
static int shift = 170, reverse, afc, usos = 1;

/* ---- receive ---- */

#define DEC 6                                  /* 12000 / 6: 2000 decisions a second */
#define FS 2000.0
#define RING 1024
static double ph_m, ph_s, w_m, w_s;            /* the two mixers */
static float complex acc_m, acc_s, run_m[RING], run_s[RING];
static double sum_mr, sum_mi, sum_sr, sum_si;
static int nacc;
static unsigned pos;
static double bit;                             /* decisions in a bit */
static int len;                                /* ... whole ones, the filter's */
static float dec[RING];                        /* the decisions: over 0 = mark */
static float lev_m[RING], lev_s[RING];         /* the two tones, as strong as they were */
static unsigned wr;
static uint64_t count;
static int figs;
static int ok_frames, bad_frames;
static float fit;                              /* how well the characters fit, 0..1 */
static float afc_at;
static int snap_ticks;

static void restart(void) {
  memset(run_m, 0, sizeof run_m);
  memset(run_s, 0, sizeof run_s);
  memset(dec, 0, sizeof dec);
  acc_m = acc_s = 0;
  sum_mr = sum_mi = sum_sr = sum_si = 0;
  nacc = 0;
  pos = 0;
  count = 0;
  memset(lev_m, 0, sizeof lev_m);
  memset(lev_s, 0, sizeof lev_s);
  wr = 0;
  figs = 0;
  ok_frames = bad_frames = 0;
  fit = 0;
}

static void aim(void) {                        /* the mixers on the two tones; mark is the upper one in USB */
  double d = (reverse ? -0.5 : 0.5) * shift;
  w_m = 2 * M_PI * (text_hz + d) / 12000;
  w_s = 2 * M_PI * (text_hz - d) / 12000;
}

static void rtty_tune(int hz) {
  (void)hz;
  if (snap_ticks) snap_ticks = 16;             /* the sound begins afresh: so does the search */
  bit = FS / rate;
  len = (int)lround(bit);
  aim();
  restart();
  rtty_afc_reset();
  afc_at = 0;
}

static void decoded(int code) {
  if (code == LTRS) { figs = 0; return; }
  if (code == FIGS) { figs = 1; return; }
  char c = figs ? figures[code] : letters[code];
  if (c == ' ' && usos) figs = 0;              /* so one lost LTRS doesn't turn the rest of the line into figures */
  if (c) text_rx(c);
}

static float at(double k) {                    /* the decision k back from the newest */
  int i = (int)k;
  float f = (float)(k - i);
  return dec[(pos + RING - i) % RING] * (1 - f) + dec[(pos + RING - i - 1) % RING] * f;
}

/* How well a character fits whose stop bit's middle is the newest decision: start, stop and the stop before it as they should be,
 * and all bits strong; 8 = perfectly. 0 = not at all. The filter has its bit whole at the bit's end, so there each is the clearest.
 * due: one is expected here, in step with those before: then one of the three may be spoilt. */
static float frame(int due, int *code) {
  float start = -at(6 * bit), stop = at(0), before = at(7 * bit);
  *code = 0;
  if (due ? start + stop + (before > 0 ? before : 0) <= 0 : start <= 0 || stop <= 0) return 0;
  float all = start + stop + before;
  for (int b = 0; b < 5; b++) {
    float v = at((5 - b) * bit);
    if (v > 0) *code |= 1 << b;
    all += fabsf(v);
  }
  return all > 0 ? all : 0;
}

static void decide(float m, float s) {
  /* Each tone's strength around the decision five bits back: its largest from five bits before to five after, in which every
   * character has both a mark and a space. Signals fade in a second or so, and one tone at a time. */
  unsigned half = (unsigned)(5 * bit), here = (wr + RING - half) % RING;
  lev_m[wr] = m;
  lev_s[wr] = s;
  wr = (wr + 1) % RING;
  float em = 0, es = 0;
  for (unsigned i = 0, k = (here + RING - half) % RING; i <= 2 * half; i++, k = (k + 1) % RING) {
    if (lev_m[k] > em) em = lev_m[k];
    if (lev_s[k] > es) es = lev_s[k];
  }
  float v = lev_m[here] * em - lev_s[here] * es - 0.5f * (em * em - es * es);
  float norm = 0.5f * (em * em + es * es);
  pos = (pos + 1) % RING;
  dec[pos] = norm > 1e-20f ? v / norm : 0;
  count++;
  /* A character ends where it fits best: once one fits, the best within the next half bit is taken. In step means as far after the
   * last as the one before was: a stop bit of 1, 1.5 or 2, whatever the sender's is. */
  static float best;
  static int best_code, best_ago, best_whole;
  static int trust;                            /* how many in a row were where the last ones said */
  static double last, step;                    /* when the last one ended; the way between them, decisions */
  if (count < 14 * bit) { best = 0; last = 0; step = 0; trust = 0; return; }
  double since = (double)count - last;
  if (last > 0 && since < 6.75 * bit) return;  /* that one is still going */
  int code = 0, due = trust >= 2 && fabs(since - step) < 0.12 * bit;
  float f = frame(due, &code) * (due ? 1.25f : 1);
  best_ago++;
  if (f > best) { best = f; best_code = code; best_ago = 0; best_whole = at(0) > 0 && at(6 * bit) < 0; }
  if (best > 0 && best_ago > bit / 2) {
    float want = trust >= 2 ? 8 * 0.26f : 8 * 0.36f;   /* noise alone seldom gets there twice; the squelch keeps that out */
    fit += 0.15f * (best / 8 - fit);
    if (best > want) {
      double here = (double)count - best_ago, way = here - last;
      ok_frames++;
      decoded(best_code);
      int same = last > 0 && step > 0 && fabs(way - step) < 0.2 * bit;
      trust = !best_whole ? trust - 2 : same ? (trust < 6 ? trust + 1 : 6) : 0;
      if (trust < 0) trust = 0;
      step = last > 0 && way < 8.3 * bit ? (same ? step + 0.3 * (way - step) : way) : 0;
      last = here;
    } else {
      bad_frames++;
      if (since > 12 * bit) step = trust = 0;
    }
    best = 0;
  } else if (step > 0 && since > 12 * bit) step = trust = 0;
}

static void rtty_audio(const float *x, int n) {
  rtty_afc_feed(x, (size_t)n);
  for (int i = 0; i < n; i++) {
    ph_m += w_m;
    ph_s += w_s;
    if (ph_m > M_PI) ph_m -= 2 * M_PI;
    if (ph_s > M_PI) ph_s -= 2 * M_PI;
    acc_m += x[i] * cexpf(-I * (float)ph_m);
    acc_s += x[i] * cexpf(-I * (float)ph_s);
    if (++nacc < DEC) continue;
    nacc = 0;
    static unsigned r;
    r = (r + 1) % RING;
    unsigned o = (r + RING - (unsigned)len) % RING;
    sum_mr += crealf(acc_m) - crealf(run_m[o]);
    sum_mi += cimagf(acc_m) - cimagf(run_m[o]);
    sum_sr += crealf(acc_s) - crealf(run_s[o]);
    sum_si += cimagf(acc_s) - cimagf(run_s[o]);
    run_m[r] = acc_m;
    run_s[r] = acc_s;
    acc_m = acc_s = 0;
    decide((float)hypot(sum_mr, sum_mi), (float)hypot(sum_sr, sum_si));
  }
}

/* the tones' middle near here, by the averaged spectrum */
static int find(float range, float *hz) {
  return rtty_afc_find((float)text_hz, (float)shift, range, 300, 2700, 100, 2900, hz);
}

static void rtty_tick(void) {
  float hz;
  if (snap_ticks && --snap_ticks == 0) {
    if (find(RTTY_AFC_SNAP_HZ, &hz)) { text_move((int)lroundf(hz)); aim(); restart(); app_say("q\tsnap\t%d", text_hz); }
    else app_say("q\tnosnap");
    afc_at = rtty_afc_seconds();
    return;
  }
  float now = rtty_afc_seconds();
  if (now - afc_at < 1) return;
  int good = ok_frames >= 3 && ok_frames >= 3 * bad_frames;     /* only a station that's being read is followed */
  afc_at = now;
  ok_frames = bad_frames = 0;
  if (afc && good && !snap_ticks && find(RTTY_AFC_TRACK_HZ, &hz) && fabsf(hz - text_hz) > 4) { text_move((int)lroundf(hz)); aim(); }
}

static int rtty_set(const char *what, const char *v) {
  if (!strcmp(what, "snap")) { rtty_afc_reset(); afc_at = 0; snap_ticks = atoi(v) ? 16 : 0; return 0; }   /* 1.6 s of fresh sound; 0: never mind */
  double n = atof(v);
  if (!strcmp(what, "rate")) rate = n < 40 ? 45.45 : n > 150 ? 150 : n;
  else if (!strcmp(what, "shift")) shift = n < 50 ? 170 : n > 1000 ? 1000 : (int)n;
  else if (!strcmp(what, "reverse")) reverse = n != 0;
  else {
    if (!strcmp(what, "afc")) afc = n != 0;
    else if (!strcmp(what, "usos")) usos = n != 0;
    return 0;
  }
  return 1;
}

static void rtty_open(void) { snap_ticks = 0; rtty_afc_init(12000); }
static void rtty_close(void) { rtty_afc_free(); }
static int rtty_width(void) { return shift + (int)lround(rate * 1.5); }
static void rtty_state(int *quality, int *lock, float *error) { (void)lock; (void)error; *quality = (int)(100 * (fit > 1 ? 1 : fit < 0 ? 0 : fit)); }

/* ---- transmit ---- */

static enum { P_PRE, P_TEXT, P_TAIL, P_FADE, P_END } phase;
static unsigned char half[4096];               /* half bits: 1 = mark */
static int nhalf, hi, tx_figs;
static long sample, to, from;
static double edge, carrier, f_mark, f_space, f_now;

static void push(int v, int n) { while (n-- && nhalf < (int)sizeof half) half[nhalf++] = (unsigned char)v; }
static void send_code(int c) {                 /* a start bit, 5 of data, a stop bit and a half */
  push(0, 2);
  for (int b = 0; b < 5; b++) push((c >> b) & 1, 2);
  push(1, 3);
}
static int find_code(const char *t, char c) { for (int i = 0; i < 32; i++) if (t[i] && t[i] == c) return i; return -1; }
static void send_char(int ch) {
  char c = (char)toupper(ch);
  if (c == '\r') return;
  if (c == '\n') { send_code(CR); send_code(LF); return; }
  int k = c == ' ' ? -1 : find_code(letters, c);
  if (k >= 0) { if (tx_figs) send_code(LTRS); tx_figs = 0; send_code(k); return; }
  k = c == ' ' ? -1 : find_code(figures, c);
  if (k >= 0) { if (!tx_figs) send_code(FIGS); tx_figs = 1; send_code(k); return; }
  tx_figs = 0;                                 /* a space, or what Baudot hasn't got: receivers go back to letters at one */
  send_code(SPACE);
}

static int more(void) {
  nhalf = hi = 0;
  int c;
  switch (phase) {
    case P_PRE:                                /* 0.3 s of mark, and LTRS twice: receivers find their feet */
      phase = P_TEXT;
      tx_figs = 0;
      push(1, (int)lround(0.3 * rate * 2));
      send_code(LTRS);
      send_code(LTRS);
      return 1;
    case P_TEXT:
      while (!nhalf && (c = text_tx_get()) >= 0) send_char(c);
      if (nhalf) return 1;
      if (digi_txq_held(&text_txq)) { tx_figs = 0; send_code(LTRS); return 1; }
      phase = P_TAIL;
      push(1, (int)lround(0.1 * rate * 2) + 1);
      return 1;
    case P_TAIL:
      if (digi_txq_close_if_empty(&text_txq)) { phase = P_FADE; push(1, 1); return 1; }
      phase = P_TEXT;
      send_code(tx_figs ? FIGS : LTRS);
      return 1;
    default:
      phase = P_END;
      return 0;
  }
}

static void rtty_begin(int hz) {
  double d = (reverse ? -0.5 : 0.5) * shift;
  f_mark = f_now = hz + d;
  f_space = hz - d;
  phase = P_PRE;
  nhalf = hi = 0;
  sample = to = from = 0;
  edge = carrier = 0;
}

static int rtty_tx(float *x, int n) {
  int i = 0;
  while (i < n && phase != P_END) {
    if (sample == to) {
      if (hi == nhalf && !more()) break;
      hi++;
      from = to;
      edge += 48000 / (rate * 2);
      to = lround(edge);
    }
    /* from tone to tone in about 2 ms, not at once: the signal stays narrower, and reads the same */
    f_now += ((half[hi - 1] ? f_mark : f_space) - f_now) * 0.03;
    carrier += 2 * M_PI * f_now / 48000;
    if (carrier > 2 * M_PI) carrier -= 2 * M_PI;
    float env = sample < 240 ? 0.5f - 0.5f * (float)cos(M_PI * (double)sample / 240) : 1;
    if (phase == P_FADE) env = 0.5f + 0.5f * (float)cos(M_PI * (double)(sample - from) / (double)(to - from));
    x[i++] = env * (float)sin(carrier);
    sample++;
  }
  return i;
}

const text_mode text_rtty = { rtty_open, rtty_close, rtty_tune, rtty_audio, NULL, rtty_tick, rtty_set, rtty_width, rtty_state, rtty_begin, rtty_tx };
