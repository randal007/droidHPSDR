/*
 * hell_mode.c — Hellschreiber (hell.h) as one of text_app.c's modes. What comes in goes out to the screen as a paper tape, column by
 * column, and what the reader makes of it beside it.
 *
 * Its own settings (set WHAT V):
 *   kind ID         hell_kinds.c's
 *   bw HZ           the receiver's filter; 0 = the kind's own
 *   rev 0|1         black and white the other way round, sent and received; the tones: upside down (a station on LSB)
 *   agc 0|1|2       how fast grey follows fading: slow .. fast
 *   trim PERCENT    their clock, if you want to set it by hand
 *   font N, wide 1..3, edge 0|1|2, dots 0|1 (three at the start and the end), idle 0|1 (dots while you type), id 0|1 (RSID first)
 *   glyph N:C,C...  the character N (14..31) is this picture: its columns in hex, bit 0 at the bottom
 *   snap 1          onto the signal near here
 *   look TEXT       what TEXT looks like in every font: "l FONT NAME COLUMNS"
 * Its own lines:
 *   m ID TWO WIDE PICTURE     the tape that follows: the column above one is TWO further on; WIDE: a column's width in samples of its
 *                             height; PICTURE: it has one row, nothing to line up
 *   b COL SENT      a new line on the paper from column COL: 1 = we send
 *   p COL PHASE SENT DATA     28 letters a column from COL on, the lowest first: A white .. Z a..z 0..9 + / black (64 greys).
 *                             The sender's column begins PHASE samples after COL's first
 *   a COL TO PHASE  the columns from COL to TO: that's where they begin, it turned out
 *   t COL,COLS,SURE,CODE;...  letters read, where they are, and how sure (0..100)
 *   k REVERSED SURE HEARD     it looks the other way round; how well it can be read; is there ink at all
 * GPL v3 or later.
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "app_tx.h"
#include "apps.h"
#include "hell.h"
#include "hell_fonts.h"
#include "text_app.h"

#define R HELL_R
#define TEXT 0.85f                             /* that strip's share of the ink everywhere, at most */

static const hell_kind *k = hell_kinds;
static int bw, rev, agc = 1, dots = 1, idle, with_id;
static double trim;
static hell_send how;

/* ---- the paper ---- */

static long col;                               /* the number of the next column */
static long phase;
static int known;                              /* the reader said where the columns begin: at BASE in column AT, and so much later with every column */
static long base, at;
static double drift;
static char data[64 * R + 1];
static int dn, dsent, breaking = 1;
static long dcol;

static void paper(void) {
  if (!dn) return;
  data[dn] = 0;
  app_say("p\t%ld\t%ld\t%d\t%s", dcol, dsent ? 0 : phase, dsent, data);
  dn = 0;
}
static void onto(const float *grey, int sent) {
  static const char L[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  if (breaking || sent != dsent) { paper(); app_say("b\t%ld\t%d", col, sent); breaking = 0; dsent = sent; }
  if (!dn) dcol = col;
  for (int i = 0; i < R; i++) { int v = (int)(grey[i] * 63 + 0.5f); data[dn++] = L[v < 0 ? 0 : v > 63 ? 63 : v]; }
  col++;
  if (dn >= 64 * R) paper();
}

/* ---- where the sender's columns begin, before anything could be read: under the letters is a strip without ink ---- */

static float strip[R];
static int strips;
static void fold(const float *grey) {
  if (hell_picture(k)) return;
  float sum = 0, low = 1e9f, high = 0;
  int low_at = 0;
  for (int i = 0; i < R; i++) { strip[i] = strip[i] * 0.95f + grey[i]; sum += strip[i]; }
  if (known || ++strips < 25) return;
  for (int i = 0; i < R; i++) {
    float v = 0;
    for (int j = -3; j <= 3; j++) v += strip[(i + j + R) % R];
    if (v < low) { low = v; low_at = i; }
    if (v > high) high = v;
  }
  if (high < 2.2f * low + 0.02f * sum) return;
  long p = low_at;                             /* the middle of the strip is the lowest row of the 14 */
  p += (phase - p + (phase >= p ? R / 2 : -R / 2)) / R * R;
  if (labs(p - phase) >= 3) { paper(); app_say("a\t%ld\t%ld\t%ld", col - 25 > 0 ? col - 25 : 0, col, p); phase = p; }
}

/* ---- what's read ---- */

static int read_on = 1, reads, sure;
static float heard;
static float look[64];                         /* the last columns: signal or noise */
static int signal_at(long c) {
  float most = -1;
  for (int o = -20; o <= 0; o += 10) {         /* 21 columns, the letter somewhere among them: an over's first and last count too */
    float s = 0;
    int m = 0;
    for (long q = c + o; q <= c + o + 20; q++) if (q >= 0 && q < col && q > col - 60) { s += look[q & 63]; m++; }
    if (m > 12 && s / (float)m > most) most = s / (float)m;
  }
  return most > (k->dots == 6 ? 0.075f : k->how == HELL_PSK ? 0.047f : 0.04f);
}
/* text has a strip without ink under it; a carrier and CW don't */
static float greys[64][R];
static int text_at(long c) {
  for (int o = -20; o <= 0; o += 10) {
    float s[R] = { 0 }, sum = 0, low = 1e9f;
    int m = 0;
    for (long q = c + o; q <= c + o + 20; q++) if (q >= 0 && q < col && q > col - 60) { m++; for (int r = 0; r < R; r++) { s[r] += greys[q & 63][r]; sum += greys[q & 63][r]; } }
    if (m < 5) continue;
    for (int r = 0; r < R; r++) { float v = 0; for (int j = 0; j < 5; j++) v += s[(r + j) % R]; if (v < low) low = v; }
    if (low / 5 < TEXT * sum / R) return 1;
  }
  return 0;
}
static int late, owed;                         /* read after the squelch closed; a letter is out and no space after it yet */
static long owed_at;
static int widest;                             /* of this word's letters */
static void letters(hell_char *c, int n) {
  static int was_sure;
  int kept = 0;
  for (int i = 0; i < n; i++) {                /* one that can't be read counts only beside one that can */
    if (c[i].c != ' ' && (!signal_at(c[i].col) || !text_at(c[i].col))) { was_sure = 0; continue; }
    int good = c[i].sure >= 50;
    if (c[i].c == ' ' ? !owed : !good && !was_sure) continue;
    if (c[i].c != ' ') { was_sure = good; owed_at = c[i].col + c[i].cols; if (!owed || c[i].cols > widest) widest = c[i].cols; }
    owed = c[i].c != ' ';
    c[kept++] = c[i];
  }
  if (!(n = kept)) return;
  char b[1024];
  int m = 0;
  for (int i = 0; i < n && m < (int)sizeof b - 48; i++) {
    m += snprintf(b + m, sizeof b - (size_t)m, "%s%ld,%d,%d,%d", i ? ";" : "", c[i].col, c[i].cols, c[i].sure, c[i].c);
    (late ? text_rx_late : text_rx)(c[i].sure >= 50 ? c[i].c : '*');
    if (c[i].c != ' ') sure += (c[i].sure - sure) / 4;
  }
  app_say("t\t%s", b);
  /* where their columns begin, letter by letter, and from there on as their clock runs */
  for (int i = 0; i < n; i++) if (c[i].fits) {
    if (known && c[i].col - at > 4 && c[i].col - at < 60) drift += 0.15 * ((double)(c[i].phase - base) / (double)(c[i].col - at) - drift);
    if (!known) drift = 0;
    if (drift > 0.3 || drift < -0.3) drift = 0;
    known = 1;
    base = c[i].phase;
    at = c[i].col;
    paper();
    long to = i + 1 < n ? c[i + 1].col - 1 : col;
    for (long q = at - 1; q < to; q += 6) app_say("a\t%ld\t%ld\t%ld", q < 0 ? 0 : q, q + 6 < to ? q + 6 : to, base + lround(drift * (double)(q + 3 - at)));
  }
}

/* a word is over when so much blank paper has followed */
static void word_over(int after) {
  if (owed && col - owed_at > after) letters(&(hell_char){ ' ', owed_at, 5, 100, 0, 0 }, 1);
}

static int deaf;                               /* our own over is still coming out of the receiver */
static void take(const float *grey, const float *ink, float signal) {
  if (breaking && reads) { hell_read_reset(col); owed = 0; }
  if (known) { long p = base + lround(drift * (double)(col - at)); if (p != phase) { paper(); phase = p; } }
  memcpy(greys[col & 63], grey, sizeof greys[0]);
  look[col & 63] = signal;
  onto(grey, 0);
  fold(grey);
  if (!reads || !read_on) return;
  hell_char c[24];
  letters(c, hell_read(ink, c, 24));
  word_over(20 + (widest > 8 ? widest : 8));   /* the next letter as wide as the widest, and what the reader waits */
}
/* The squelch goes by the strength of a moment, but a pause between two words is seconds in a slow kind: it holds for HANG columns.
 * And it opens late, by a line or three of the spectrum: the last 0.35 s before it aren't lost (an even number of columns, for Duplo's pairs). */
#define HANG 10
#define PRE 64
static struct { float grey[R], ink[R], look; } pre[PRE];
static int keep_back(void) { int n = (int)(k->cols * 0.35 / 2 + 1) * 2; return n < 4 ? 4 : n > PRE ? PRE : n; }
static int npre, hang;
static void column(const float *grey, const float *ink) {
  int n = 0;
  if (deaf) return;
  for (int i = 0; i < R; i++) n += grey[i] > 0.6f;
  heard += 0.04f * ((float)n / R - heard);
  if (text_open()) hang = keep_back() > HANG ? keep_back() : HANG;
  else if (hang) hang--;
  late = !text_open();
  if (hang) {
    for (int i = 0; i < npre; i++) take(pre[i].grey, pre[i].ink, pre[i].look);
    npre = 0;
    take(grey, ink, (float)hell_rx_look());
  } else {
    if (!breaking && reads && read_on) {       /* what was still open comes out now */
      hell_char c[24];
      letters(c, hell_read_end(c, 24));
      word_over(-100);
    }
    breaking = 1;
    if (npre >= keep_back()) memmove(pre, pre + 1, sizeof pre[0] * (size_t)(--npre));
    memcpy(pre[npre].grey, grey, sizeof pre[0].grey);
    memcpy(pre[npre].ink, ink, sizeof pre[0].ink);
    pre[npre++].look = (float)hell_rx_look();
  }
  late = 0;
}

static void start(void) {
  paper();
  hell_rx_set(k, text_hz, bw, rev, agc, trim);
  hell_rx_reset();
  reads = hell_read_set(k);
  hell_read_reset(col);
  memset(strip, 0, sizeof strip);
  strips = 0;
  known = sure = owed = npre = hang = 0;
  drift = 0;
  heard = 0;
  phase = phase % R;
}

/* ---- onto the signal near here ---- */

#define BINS 1024
static float avg[BINS];
static int lines, snap, nbin;
static float bin0, bind;
static float power(float lo, float hi) {
  float s = 0;
  for (int i = 0; i < nbin; i++) { float f = bin0 + (float)i * bind; if (f >= lo && f < hi) s += avg[i]; }
  return s;
}
static void hell_line(const float *l, int n, float hz0, float df) {
  if (n > BINS) n = BINS;
  nbin = n; bin0 = hz0; bind = df;
  for (int i = 0; i < n; i++) avg[i] = lines ? avg[i] + 0.06f * (l[i] - avg[i]) : l[i];
  lines++;
  if (!snap || --snap) return;
  float w = (float)k->width, best = -1, all = 0;
  int at = 0, range = w < 150 ? 120 : (int)(w * 0.7f);
  for (int d = -range; d <= range; d += 2) {
    float c = (float)(text_hz + d), v = 0, h = (float)k->shift / 2;
    if (k->how == HELL_FM) v = sqrtf(power(c - h * 1.35f, c - h * 0.65f) * power(c + h * 0.65f, c + h * 1.35f));                     /* two tones */
    else if (k->how == HELL_PSK) for (float o = 3; o < w / 2; o += 6) v += sqrtf(power(c - o - 3, c - o + 3) * power(c + o - 3, c + o + 3));       /* both sides alike */
    else v = power(c - w / 2, c + w / 2) - 0.5f * (power(c - w, c - w / 2) + power(c + w / 2, c + w));                            /* where most fits in */
    all += fabsf(v);
    if (v > best) { best = v; at = text_hz + d; }
  }
  /* keyed: its carrier is the strongest line there */
  if (k->how == HELL_AM) {
    float top = 0, sum = 0, m = 0;
    for (int i = 0; i < n; i++) { float f = bin0 + (float)i * bind; if (fabsf(f - (float)at) < w / 2 && avg[i] > top) { top = avg[i]; m = f; } }
    float mid = 0;
    for (int i = 0; i < n; i++) { float f = bin0 + (float)i * bind; if (fabsf(f - m) < 3 * bind) { mid += f * avg[i]; sum += avg[i]; } }
    if (sum > 0) at = (int)lroundf(mid / sum);
  }
  /* two tones far apart: white is on most of the time, a line of its own */
  if (k->how == HELL_FM && k->shift > 80) {
    float h = (float)k->shift / 2, top = 0, m = 0, side = 0, mid = 0, sum = 0;
    for (int s = -1; s <= 1; s += 2) for (int i = 0; i < n; i++) { float f = bin0 + (float)i * bind; if (fabsf(f - (float)at - (float)s * h) < 24 && avg[i] > top) { top = avg[i]; m = f; side = (float)s; } }
    for (int i = 0; i < n; i++) { float f = bin0 + (float)i * bind; if (fabsf(f - m) < 1.6f * bind) { mid += f * avg[i]; sum += avg[i]; } }
    if (sum > 0) at = (int)lroundf(mid / sum - side * h);
  }
  float floor = power(at - 1.6f * w, at - 0.8f * w) + power(at + 0.8f * w, at + 1.6f * w), in = power(at - w / 2, at + w / 2);
  if (in < 0.7f * floor || all <= 0) { app_say("q\tnosnap"); return; }
  text_move(at);
  app_say("q\tsnap\t%d", text_hz);
  start();
  breaking = 1;
}

/* ---- the mode ---- */

static void say_kind(void) { app_say("m\t%s\t%d\t%.3f\t%d", k->id, hell_two(k), k->wide, hell_picture(k)); }
static void hell_open(void) { col = phase = 0; dn = 0; breaking = 1; dsent = 0; lines = snap = 0; deaf = 0; say_kind(); start(); }
static void hell_close(void) { dn = 0; }
static void hell_tune(int hz) { (void)hz; lines = 0; if (snap) snap = 16; breaking = 1; start(); }
static void hell_audio(const float *x, int n) { hell_rx(x, n, column); }
static int hell_width(void) { return k->width; }
static void hell_state(int *quality, int *lock, float *error) { (void)error; *quality = sure; *lock = reads ? sure >= 60 && heard > 0.03f : -1; }

static void hell_tick(void) {
  static char last[40];
  char b[40];
  if (deaf) deaf--;
  paper();
  if (heard < 0.02f) sure = sure * 15 / 16;
  snprintf(b, sizeof b, "k\t%d\t%d\t%d", hell_rx_reversed(), sure / 5 * 5, heard > 0.03f);
  if (strcmp(b, last)) { app_say("%s", b); memcpy(last, b, sizeof b); }
}

static struct { uint8_t n; uint16_t c[64]; } drawn[32];

static int hell_set(const char *what, const char *v) {
  int n = atoi(v);
#define IS(W) !strcmp(what, W)
  if (IS("kind")) { const hell_kind *f = hell_find(v); if (!f || f == k) return 0; k = f; bw = 0; say_kind(); return 1; }
  if (IS("bw")) { bw = n < 0 ? 0 : n > 3000 ? 3000 : n; return 1; }
  if (IS("rev")) { rev = how.reverse = n != 0; return 1; }
  if (IS("agc")) { agc = n < 0 ? 0 : n > 2 ? 2 : n; hell_rx_set(k, text_hz, bw, rev, agc, trim); return 0; }
  if (IS("trim")) { double t = atof(v); trim = t < -5 ? -5 : t > 5 ? 5 : t; return 1; }
  if (IS("read")) { read_on = n != 0; known = 0; hell_read_reset(col); return 0; }
  if (IS("font")) how.font = n < 0 || n >= HELL_FONTS ? 0 : n;
  if (IS("wide")) how.width = n < 1 ? 1 : n > 3 ? 3 : n;
  if (IS("edge")) how.edge = n < 0 ? 0 : n > 2 ? 2 : n;
  if (IS("dots")) dots = n != 0;
  if (IS("idle")) idle = n != 0;
  if (IS("id")) with_id = n != 0;
  if (IS("snap")) { snap = !n ? 0 : lines >= 16 ? 1 : 16 - lines; return 0; }
  if (IS("glyph")) {
    const char *p = strchr(v, ':');
    if (n < 14 || n > 31 || !p) return 0;
    drawn[n].n = 0;
    while (p && *++p && drawn[n].n < 64) { drawn[n].c[drawn[n].n++] = (uint16_t)(strtol(p, NULL, 16) & 0x3fff); p = strchr(p, ','); }
  }
  if (IS("look")) for (int f = 0; f < HELL_FONTS; f++) {
    char b[3000];
    int m = 0;
    for (const char *p = v; *p && m < (int)sizeof b - 100; p++) {
      uint16_t c[16];
      int g = hell_glyph_cols(f, *p, c);
      if (*p == ' ') m += snprintf(b + m, sizeof b - (size_t)m, "0,0,0,");
      for (int i = 0; i < g; i++) m += snprintf(b + m, sizeof b - (size_t)m, "%x,", c[i]);
      m += snprintf(b + m, sizeof b - (size_t)m, "0,0,");
    }
    app_say("l\t%d\t%s\t%s", f, hell_font_name[f], b);
  }
  return 0;
}

/* ---- what goes out: characters into columns ---- */

static uint16_t line[256];
static int ln, lat, stage;                     /* 0 the first dots, 1 the text, 2 the last dots, 3 over */
static void put(uint16_t c, int times) { while (times-- && ln < 256) line[ln++] = c; }
static void character(int c) {
  uint16_t g[16];
  put(0, 1);
  if (c == ' ') { put(0, 4); return; }         /* fldigi's spaces: a blank column on either side, a space is five */
  if (c < 32) for (int i = 0; i < drawn[c].n; i++) put(drawn[c].c[i], 1);
  else {
    int font = k->dots == 6 ? 0 : how.font, n = hell_glyph_cols(font, c, g);
    for (int i = 0; i < n; i++) put(k->dots == 6 ? hell_six(g[i]) : g[i], how.width);
  }
  put(0, 1);
}

static int fill(void) {                        /* some more columns; 0 = that was all */
  int c;
  ln = lat = 0;
  if (stage == 0) { stage = 1; put(0, 2); if (dots) for (int i = 0; i < 3; i++) character('.'); put(0, 1); return 1; }
  if (stage == 1) {
    while ((c = text_tx_get()) >= 0) {
      if (c == '\r') continue;
      character(c == '\n' ? ' ' : c > 126 ? '?' : c);
      return 1;
    }
    if (digi_txq_held(&text_txq)) { if (idle) character('.'); else put(0, 2); return 1; }
    stage = 2;
    if (dots) for (int i = 0; i < 3; i++) character('.');
    put(0, 3);
    return 1;
  }
  if (stage == 2 && !digi_txq_close_if_empty(&text_txq)) { stage = 1; return fill(); }
  stage = 3;
  return 0;
}
static int next(void) {
  if (lat == ln && (stage == 3 || !fill())) return -1;
  int c = line[lat++];
  float grey[R];
  for (int r = 0; r < R; r++) grey[r] = (float)(c >> r / 2 & 1);
  if (!hell_picture(k)) onto(grey, 1);
  else for (int i = 0; i < 2; i++) onto(grey, 1);
  return c;
}
static void hell_begin(int hz) {
  paper();
  ln = lat = stage = 0;
  breaking = 1;
  if (how.width < 1) how.width = 1;
  hell_tx_begin(k, &how, hz, with_id);
}
static int hell_send_some(float *x, int n) {
  int m = hell_tx(x, n, next);
  static int wait;
  if (++wait >= 10 || m < n) { paper(); wait = 0; }
  if (m < n) { breaking = 1; deaf = 6; }
  return m;
}

const text_mode text_hell = { hell_open, hell_close, hell_tune, hell_audio, hell_line, hell_tick, hell_set, hell_width, hell_state, hell_begin, hell_send_some };
