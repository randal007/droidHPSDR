/*
 * hell_rx.c — see hell.h. The sound goes into a ring; for every sample of the picture (490 a second in Feld-Hell) a filter is laid
 * over it there and then, a Blackman window as long as the bandwidth asks for, so any speed works with the same few lines.
 *   AM, Duplo   how strong the carrier is, against the noise between the letters and the strongest ink of the last seconds
 *   FM          how the phase moves over a quarter turn's time: forwards one tone, backwards the other
 *   PSK         the phase against that of one dot earlier: turned is white
 *   the tones   a spectrum, a row at a time
 * GPL v3 or later.
 */
#include "hell.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#define FS 12000
#define RING 16384
#define MASK (RING - 1)
#define TAPS 4096
#define KEEP 200                               /* columns the levels are taken from, at most */

static const hell_kind *k;
static double hz, trim;
static int rev, agc;
static float ring[RING];
static long in;                                /* samples so far */
static double at;                              /* where the next sample of the picture is, on that count */
static double step;

typedef struct { int n; float c[TAPS], s[TAPS]; } filter;       /* a window times a tone: its phase turns with time, so what's compared is corrected by a constant */
static filter fa, fb;
static float rows_c[HELL_R][1024], rows_s[HELL_R][1024];         /* the tones' */
static int rows_n;
static int delay;                              /* FM, PSK */
static double dc, ds;
static double power;
static double black;                           /* FM: the share of black, slowly */
static float raw[KEEP][HELL_R];
static float col_raw[HELL_R], col_lr[HELL_R];
static int filled, cols_in;
static float hi;
static float last[8];                          /* PSK: the samples of a dot, averaged */
static int smooth, si;
static double clear;                           /* FM, PSK: how much it looks like a signal, not noise: noise's phases are any, */
static double of_noise;                        /* and this is what that comes to with this filter */
static double look, look_sum;                  /* the last column's */

static void show_noise(void);
static double window(int i, int n) { double a = 2 * M_PI * (i + 0.5) / n; return 0.42 - 0.5 * cos(a) + 0.08 * cos(2 * a); }

static void lay(filter *f, double tone, double bw) {
  int n = (int)lround(1.73 * FS / bw);         /* a Blackman window's noise bandwidth */
  if (n > TAPS) n = TAPS;
  if (n < 5) n = 5;
  double sum = 0;
  for (int i = 0; i < n; i++) sum += window(i, n);
  for (int i = 0; i < n; i++) {
    double w = window(i, n) / sum, a = 2 * M_PI * tone / FS * (i - (n - 1) / 2.0);
    f->c[i] = (float)(w * cos(a));
    f->s[i] = (float)(-w * sin(a));
  }
  f->n = n;
}
/* the filter with its middle on sample t */
static void over(const filter *f, long t, double *re, double *im) {
  float a = 0, b = 0;
  long p = t - (f->n - 1) / 2;
  for (int i = 0; i < f->n; i++) { float v = ring[(p + i) & MASK]; a += v * f->c[i]; b += v * f->s[i]; }
  *re = a; *im = b;
}

void hell_rx_reset(void) {
  memset(ring, 0, sizeof ring);
  in = 0;
  at = TAPS;
  power = 0;
  black = 0.2;
  clear = of_noise;
  look = look_sum = 0;
  filled = cols_in = 0;
  hi = 0;
}

void hell_rx_set(const hell_kind *kind, double f, int bw, int reverse, int speed, double t) {
  k = kind; hz = f; rev = reverse; agc = speed; trim = t;
  if (bw <= 0) bw = k->bw;
  double cols = k->cols * (1 + trim / 100);
  step = FS / (cols * HELL_R) * hell_two(k);
  if (k->how == HELL_DUPLO) { lay(&fa, hz - k->shift / 2, bw); lay(&fb, hz + k->shift / 2, bw); }
  else if (hell_picture(k)) {
    double tone = k->shift * k->dots * 1.28 / HELL_R;
    rows_n = (int)lround(FS / k->shift * (k->how == HELL_SEQ ? 1.6 : 1.9));
    if (rows_n > 1024) rows_n = 1024;
    double sum = 0;
    for (int i = 0; i < rows_n; i++) sum += window(i, rows_n);
    for (int r = 0; r < HELL_R; r++) for (int i = 0; i < rows_n; i++) {
      double w = window(i, rows_n) / sum, a = 2 * M_PI * (hz + (r - 13.5) * tone) / FS * i;
      rows_c[r][i] = (float)(w * cos(a));
      rows_s[r][i] = (float)(w * sin(a));
    }
    step = FS / cols;
  } else {
    lay(&fa, hz, bw);
    if (k->how == HELL_PSK) delay = (int)lround(FS / (cols * k->dots));
    smooth = k->how == HELL_PSK ? (int)lround((double)HELL_R / k->dots) : 1;
    if (k->how == HELL_FM) {                   /* a quarter turn, but no longer than a dot: two of the 14 */
      double q = FS / (2 * k->shift), dot = FS / (cols * 7);
      delay = (int)lround(q < dot ? q : dot);
    }
    dc = cos(2 * M_PI * hz / FS * delay);
    ds = sin(2 * M_PI * hz / FS * delay);
    show_noise();
  }
  filled = 0;
  look_sum = 0;
}

static int up(const void *a, const void *b) { float x = *(const float *)a, y = *(const float *)b; return (x > y) - (x < y); }

/* AM and the tones: from strength to grey, and to how likely it's ink */
static void strength(hell_column_fn out) {
  static const int LAST[3] = { 150, 50, 18 };
  static const double HOLD[3] = { 400, 140, 40 };
  static float all[KEEP * HELL_R];
  memcpy(raw[cols_in++ % KEEP], col_raw, sizeof col_raw);
  int n = cols_in < LAST[agc] ? cols_in : LAST[agc], m = 0;
  for (int i = 0; i < n; i++) for (int r = 0; r < HELL_R; r++) all[m++] = raw[(cols_in - 1 - i) % KEEP][r];
  qsort(all, (size_t)m, sizeof(float), up);
  float lo = all[m * 3 / 10], top = all[m * 95 / 100];
  double sd = lo / 0.845 + 1e-12;              /* the noise: 30 % of it is under 0.845 of this */
  hi *= (float)(1 - 1 / HOLD[agc]);
  if (top > hi) hi = top;
  double a = hi > 4.2 * sd ? hi : 4.2 * sd;    /* noise alone stays pale */
  /* for the reader the strength of the last second or so: it follows quick fading */
  float near[14 * HELL_R];
  int last_n = cols_in < 14 ? cols_in : 14;
  for (int i = 0; i < last_n; i++) memcpy(near + i * HELL_R, raw[(cols_in - 1 - i) % KEEP], sizeof raw[0]);
  qsort(near, (size_t)last_n * HELL_R, sizeof(float), up);
  double b = near[last_n * HELL_R * 93 / 100];
  if (b < 3 * sd) b = 3 * sd;
  /* what a dot tells is shared by the samples the filter lays together */
  double share = hell_picture(k) ? 0 : step / hell_two(k) / fa.n * 1.73;
  if (share > 0.6) share = 0.6;
  float grey[HELL_R], ink[HELL_R];
  for (int r = 0; r < HELL_R; r++) {
    double y = col_raw[r], g = (y - lo) / (a - lo), z = b * y / (sd * sd);
    grey[r] = g < 0 ? 0 : g > 1 ? 1 : (float)g;
    /* a carrier of that strength in this noise against the noise alone; ln I0(z) is near enough z - ln(2 pi z) / 2 */
    double l = (z > 2 ? z - 0.5 * log(2 * M_PI * z) : z * z / 4.6) - b * b / (2 * sd * sd);
    double most = 6;
    l = l > most ? most : l < -most ? -most : l;
    ink[r] = (float)(l * share);
  }
  out(grey, ink);
}

static double noise_sum;
static long noise_cols;
static void to_nothing(const float *grey, const float *ink) { (void)grey; (void)ink; noise_sum += look; noise_cols++; }

static double clamp1(double v) { return v < -1 ? -1 : v > 1 ? 1 : v; }

static void sample(hell_column_fn out) {
  static float other[HELL_R];
  long t = lround(at);
  if (hell_picture(k)) {
    for (int r = 0; r < HELL_R; r++) {
      float a = 0, b = 0;
      for (int i = 0; i < rows_n; i++) { float v = ring[(t - rows_n / 2 + i) & MASK]; a += v * rows_c[r][i]; b += v * rows_s[r][i]; }
      col_raw[rev ? HELL_R - 1 - r : r] = sqrtf(a * a + b * b);
    }
    strength(out);
    return;
  }
  double re, im;
  over(&fa, t, &re, &im);
  if (k->how == HELL_AM || k->how == HELL_DUPLO) {
    col_raw[filled] = (float)sqrt(re * re + im * im);
    if (k->how == HELL_DUPLO) { over(&fb, t, &re, &im); other[filled] = (float)sqrt(re * re + im * im); }
    if (++filled < HELL_R) return;
    filled = 0;
    if (k->how == HELL_DUPLO && rev) { float s[HELL_R]; memcpy(s, col_raw, sizeof s); memcpy(col_raw, other, sizeof s); memcpy(other, s, sizeof s); }
    strength(out);
    if (k->how == HELL_DUPLO) { memcpy(col_raw, other, sizeof other); strength(out); }
    return;
  }
  /* FM, PSK: now against a moment ago; the filter's tone has turned by delay in between */
  double r2, i2;
  over(&fa, t - delay, &r2, &i2);
  double c = re * r2 + im * i2, s = im * r2 - re * i2;
  double x = c * dc + s * ds, y = s * dc - c * ds;
  double p = sqrt((re * re + im * im) * (r2 * r2 + i2 * i2));
  power += (p - power) / (HELL_R * 1.5);
  double v = (k->how == HELL_PSK ? x : -y) / (0.6 * power + 0.4 * p + 1e-20);
  if (rev) v = -v;
  if (smooth > 1) {                            /* it goes through nothing at every white dot: a dot's worth together */
    last[si++ % smooth] = (float)v;
    v = 0;
    for (int i = 0; i < smooth; i++) v += last[i] / smooth;
    v *= 1.35;
  }
  v = clamp1(v);
  if (k->how == HELL_FM) black += ((v > 0) - black) / (HELL_R * 60);
  clear += (fabs(v) - clear) / (HELL_R * 12);
  look_sum += fabs(v) / HELL_R;
  double pale = (clear - of_noise) / 0.12;     /* noise alone stays pale */
  col_raw[filled] = (float)((0.5 + 0.5 * v) * (pale < 0.25 ? 0.25 : pale > 1 ? 1 : pale));
  double share = step / fa.n * 1.73;
  col_lr[filled] = (float)(4 * v * (share > 0.6 ? 0.6 : share));
  if (++filled < HELL_R) return;
  filled = 0;
  look = look_sum;
  look_sum = 0;
  out(col_raw, col_lr);
}

void hell_rx(const float *x, int n, hell_column_fn out) {
  int half = hell_picture(k) ? rows_n / 2 + 1 : fa.n / 2 + 1;
  for (int i = 0; i < n; i++) {
    ring[in++ & MASK] = x[i];
    while (at + half < in) { sample(out); at += step; }
  }
}

/* what noise alone looks like through this filter: it's shown some */
static void show_noise(void) {
  static const hell_kind *was;
  static double step_was;
  static int n_was;
  if (was == k && n_was == fa.n && fabs(step_was - step) < step * 0.02) return;
  was = k; n_was = fa.n; step_was = step;
  hell_rx_reset();
  noise_sum = noise_cols = 0;
  uint32_t r = 1;
  float x[256];
  while (noise_cols < 400) {
    for (int i = 0; i < 256; i++) { x[i] = 0; for (int j = 0; j < 4; j++) { r = r * 1664525u + 1013904223u; x[i] += (float)(r >> 8) / 16777216.0f - 0.5f; } }
    hell_rx(x, 256, to_nothing);
  }
  of_noise = noise_sum / (double)noise_cols;
  hell_rx_reset();
}

double hell_rx_look(void) { return !k || (k->how != HELL_FM && k->how != HELL_PSK) ? 1 : look - of_noise; }
int hell_rx_reversed(void) { return k && k->how == HELL_FM && black > 0.62; }
