/*
 * dsc_rx.c — the DSC receiver (dsc_rx.h). Ours: OpenX6100's (dsc_decoder.c, Hany El Imam 1KO125) finds a call by reading three
 * characters without a mistake and takes its bits one by one; this one looks for the whole known start at once and reads the call as a whole:
 *
 * - The sound is mixed down and brought to 1000 samples a second; each tone is summed over one bit, for 15 offsets of 10 Hz.
 * - A call begins with 12 characters that are always the same (DX 125, RX 111 to 104). All their bits are compared with what came
 *   in, at every millisecond and offset: where they fit is a call, its timing and its frequency, at once.
 * - Every bit is weighed by how strong each of its tones is just then (they fade one at a time) and by the noise; every character is
 *   sent twice, 400 ms apart: both count together.
 * - What a call may hold is known (M.493-16's tables): digits here, a category there, an end at a few places only; and the error
 *   check says that all its characters XORed give 0. Of all calls that can be, the likeliest is taken, and how much likelier it is than all the
 *   others together says whether it's sure ("verified").
 * GPL v3 or later.
 */
#include "dsc_rx.h"

#include <complex.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

#define DEC 12                                 /* 12000 / 12 */
#define TAPS 301
#define BIT 10                                 /* samples in a bit, at 1000 */
#define OFFS 15                                /* -70 .. 70 Hz */
#define TONES (2 * OFFS)
#define RING 16384                             /* 16 s */
#define KNOWN 160                              /* the last bit of RX 104, from the first of the first DX 125 */
#define FIT 40.0f                              /* of 140: noise gives 6.8 rms; one false start in some hours of it */
#define NEAR 1600                              /* samples: a weaker fit this near is the same call's */
#define MAXQ 36                                /* pairs after the phasing, the longest call */

typedef struct { int on; long at; int off; float fit; long tried; } start;    /* at: the last sample of KNOWN's last bit */
#define STARTS 4

struct dsc_rx {
  double w, ph;
  float hist[TAPS + 256][2];
  int hn, skip;
  float complex z[RING];
  float m[OFFS][RING];                         /* a bit that ends here: 1 = Y (the lower tone), -1 = B */
  long n;                                      /* samples at 1000 a second so far */
  double t;                                    /* the time of the sample n */
  start s[STARTS];
  long dots;                                   /* the last sample that ended a run of dots */
};

static float fir[TAPS];
static float complex turn[TONES][BIT];
static signed char known[KNOWN];               /* 1, -1; 0 = the format, not known */
static float lean;                             /* their mean: a steady tone fits by that much, and is nothing */
static signed char code[128][10];
static int ready;

static double tone_hz(int k) { return k < OFFS ? -85 - 70 + 10 * k : 85 - 70 + 10 * (k - OFFS); }

static void make(void) {
  if (ready) return;
  double s = 0;
  for (int i = 0; i < TAPS; i++) {
    double t = i - (TAPS - 1) / 2.0, f = 235.0 / 12000;
    fir[i] = (float)((t == 0 ? 2 * f : sin(2 * M_PI * f * t) / (M_PI * t)) * (0.54 + 0.46 * cos(2 * M_PI * t / (TAPS - 1))));
    s += fir[i];
  }
  for (int i = 0; i < TAPS; i++) fir[i] /= (float)s;
  for (int k = 0; k < TONES; k++) for (int i = 0; i < BIT; i++) turn[k][i] = cexpf(-I * (float)(2 * M_PI * tone_hz(k) * i / 1000));
  for (int v = 0; v < 128; v++) {
    int ones = 0;
    for (int b = 0; b < 7; b++) { code[v][b] = v >> b & 1 ? 1 : -1; ones += v >> b & 1; }
    for (int b = 0; b < 3; b++) code[v][7 + b] = (7 - ones) >> (2 - b) & 1 ? 1 : -1;
  }
  for (int p = 0; p < 8; p++) {
    for (int b = 0; b < 10; b++) known[20 * p + b] = p < 6 ? code[125][b] : 0;
    for (int b = 0; b < 10; b++) known[20 * p + 10 + b] = code[111 - p][b];
  }
  for (int k = 0; k < KNOWN; k++) lean += known[k] / 140.0f;
  ready = 1;
}

dsc_rx *dsc_rx_new(double centre) {
  make();
  dsc_rx *r = calloc(1, sizeof *r);
  if (r) { r->w = 2 * M_PI * centre / 12000; dsc_rx_reset(r); }
  return r;
}
void dsc_rx_free(dsc_rx *r) { free(r); }
void dsc_rx_reset(dsc_rx *r) {
  double w = r->w;
  memset(r, 0, sizeof *r);
  r->w = w;
  r->dots = -100000;
}

/* ---- what a call may be ---- */

/* the kinds of characters */
enum { DIG, ID5 /* the last of an MMSI: its 10th digit is 0 */, CAT, TC1, TC2, NAT, FRQ /* the first of a frequency */, FR2 /* the others */, F10 /* ... in tens of Hz */,
       P55, NONE, HOUR, MINU, NXT, TEL, EOS, ECC, KINDS };
static float prior[KINDS][128];                /* ln of its likelihood, times 128 */
static int allowed(int k, int v) {
  switch (k) {
    case DIG: return v < 100;
    case ID5: return v < 100 && v % 10 == 0;
    case CAT: return v == 100 || v == 106 || v == 108 || v == 110 || v == 112;
    case TC1: return v == 100 || v == 101 || (v >= 103 && v <= 106) || v == 109 || v == 113 || v == 115 || v == 118 || v == 121 || v == 126;
    case TC2: return (v >= 100 && v <= 113) || (v >= 120 && v <= 126);
    case NAT: return v >= 100 && v <= 112;
    case FRQ: return v < 40 || v == 90 || v == 126;
    case FR2: return v < 100 || v == 126;
    case F10: return (v >= 40 && v < 43) || v == 126;
    case P55: return v == 55;
    case NONE: return v == 126;
    case HOUR: return v < 24 || v == 88;
    case MINU: return v < 60 || v == 88;
    case NXT: return v == 100 || v == 109 || v == 113 || v == 115 || v == 126;
    case TEL: return v == 105 || v == 106;
    case EOS: return v == 117 || v == 122 || v == 127;
    default: return 1;
  }
}
static const int formats[6] = { 112, 116, 120, 123, 114, 102 };

typedef struct { unsigned char k[DSC_SYMS]; int n, relay; float cost; } layout;     /* after the format */
static void more(layout *l, const char *s) {
  for (; *s; s++) {
    int k = 0;
    switch (*s) {
      case 'd': k = DIG; break; case '0': k = ID5; break; case 'c': k = CAT; break; case '1': k = TC1; break; case '2': k = TC2; break;
      case 'n': k = NAT; break; case 'F': k = FRQ; break; case 'f': k = FR2; break; case 'T': k = F10; break; case '5': k = P55; break;
      case '-': k = NONE; break; case 'h': k = HOUR; break; case 'm': k = MINU; break; case 'x': k = NXT; break; case 't': k = TEL; break;
      case 'E': k = EOS; break;
    }
    l->k[l->n++] = (unsigned char)k;
  }
}
/* which: counts the ways a call of this format can go on; 0 = no more */
static int make_layout(layout *l, int fmt, int which) {
  static const char *const body[] = { "FffFffE", "TfffTfffE", "5dddddE", "5dddddhmE", "ddddd-hmE", "ddddd-E", "---E", "FffE", "------E" };
  static const float cost[] = { 0, 3, 1.5f, 1.5f, 2.5f, 3.5f, 4, 5, 1 };
  static const char *const relay[] = { "dddd0ndddddhmxE", "-----ndddddhmxE" };
  l->n = 0;
  l->cost = 0;
  l->relay = 0;
  if (fmt == 112) { if (which) return 0; more(l, "dddd0ndddddhmxE"); return 1; }
  if (fmt != 116) more(l, fmt == 102 ? "ddddd" : "dddd0");
  more(l, "cdddd0");
  if (which < 2) { l->relay = 1; l->k[l->n++] = TC1; more(l, relay[which]); l->cost = which ? 3 : 1.5f; return 1; }
  more(l, "12");
  which -= 2;
  if (which < 9) { more(l, body[which]); l->cost = cost[which]; return 1; }
  which -= 9;
  if (fmt == 123 && which < 16) { more(l, which & 1 ? "5dddddt" : "Ffffff" "t"); l->k[l->n - 1] = TEL; for (int i = 0; i < which / 2 + 1; i++) l->k[l->n++] = DIG; l->k[l->n++] = EOS; l->cost = 3; return 1; }
  if (fmt == 123) which -= 16;
  if (which < 14) { for (int i = 0; i < which + 1; i++) l->k[l->n++] = FR2; l->k[l->n++] = EOS; l->cost = 9; return 1; }     /* something else, of any length */
  return 0;
}

/* character v at place i of the layout: ln of its likelihood by the tables, times 128 */
static float before(const layout *l, int fmt, int i, int v) {
  int cat = fmt == 116 ? 0 : 5;
  if (l->relay && i == cat + 6) return v == 110 || v == 112 ? logf(64) : -7;
  float p = prior[l->k[i]][v];
  if (i == cat && fmt != 112) p += l->relay ? (v == 112 ? 1.5f : -5) : (v == 112 ? -5 : 0);
  return p;
}

/* ---- a call, read ---- */

static float lnI0(float x) { return x < 3.75f ? logf(1 + x * x / 4 * (1 + x * x / 16 * (1 + x * x / 36))) : x - 0.5f * logf(6.2832f * x) + 1 / (8 * x); }

/* the powers of the two tones in the bit that ends at sample e, `hz` off the middle; rest: what's left on the weaker one when the stronger
 * one's share of it (they are 1.7 turns apart in a bit, not a whole number) is taken off: noise */
static void powers(const dsc_rx *r, long e, float hz, float *y, float *b, float *rest) {
  float complex a = 0, c = 0;
  for (int i = 0; i < BIT; i++) {
    float complex z = r->z[(e - BIT + 1 + i) & (RING - 1)];
    a += z * cexpf(-I * (float)(2 * M_PI / 1000) * (hz - 85) * (float)i);
    c += z * cexpf(-I * (float)(2 * M_PI / 1000) * (hz + 85) * (float)i);
  }
  *y = crealf(a) * crealf(a) + cimagf(a) * cimagf(a);
  *b = crealf(c) * crealf(c) + cimagf(c) * cimagf(c);
  if (!rest) return;
  float complex g = 0;
  for (int i = 0; i < BIT; i++) g += cexpf(-I * (float)(2 * M_PI / 1000 * 170) * (float)i) / BIT;
  float complex d = *y > *b ? c - g * a : a - conjf(g) * c;
  *rest = (crealf(d) * crealf(d) + cimagf(d) * cimagf(d)) / 0.977f;
}

#define TOPS 14                                /* characters looked at for a place */
typedef struct { float all[128]; } char_ln;    /* ln of how likely, for each character, times 128 */

static void add_char(char_ln *c, const float *ln, int bits_in) {
  if (bits_in < 10) return;
  for (int v = 0; v < 128; v++) { float s = 0; for (int b = 0; b < 10; b++) s += code[v][b] * ln[b]; c->all[v] += 0.5f * s; }
}
static void level(char_ln *c) {                /* so that a random one gets 0 on average */
  float top = -1e30f;
  double s = 0;
  for (int v = 0; v < 128; v++) if (c->all[v] > top) top = c->all[v];
  for (int v = 0; v < 128; v++) s += exp(c->all[v] - top);
  float k = top + (float)log(s / 128);
  for (int v = 0; v < 128; v++) c->all[v] -= k;
}

#ifndef TRUST
#define TRUST 0.75f                            /* the bits' weights, a little less than they say: noise isn't as well-behaved as the formula's */
#endif
#ifndef SURE
#define SURE 7.0                               /* e^7: a thousand times likelier than all others together */
#endif
#define FLOOR 25.0                             /* ... and that much likelier than noise */

/* reads the call that began at s with what has come in; fin: that's all of it. 1: here it is */
static int read_call(const dsc_rx *r, const start *s, int fin, dsc_heard *h) {
  static int have_prior;
  if (!have_prior) {
    for (int k = 0; k < KINDS; k++) {
      int n = 0;
      for (int v = 0; v < 128; v++) n += allowed(k, v);
      for (int v = 0; v < 128; v++) prior[k][v] = allowed(k, v) ? logf(128.0f / (float)n) : k == EOS ? -20 : k < EOS && allowed(EOS, v) ? -16 : -7;    /* an end is no other thing: else the end, its check and its two repeats look like a longer call */
    }
    have_prior = 1;
  }
  /* the offset, finer: where the tones are the strongest (the fit is as good some way off) */
  float hz = -70 + 10.0f * (float)s->off;
  {
    float a[9];
    int m = 0;
    for (int d = 0; d < 9; d++) {
      a[d] = 0;
      for (int k = 0; k < KNOWN; k++) if (known[k]) {
        float y, b;
        powers(r, s->at - (KNOWN - 1 - k) * BIT, hz + 6 * (float)(d - 4), &y, &b, NULL);
        a[d] += known[k] * (y - b);
      }
      if (a[d] > a[m]) m = d;
    }
    float q = m > 0 && m < 8 ? a[m - 1] - 2 * a[m] + a[m + 1] : 0;
    hz += 6 * ((float)(m - 4) + (q < 0 ? 0.5f * (a[m - 1] - a[m + 1]) / q : 0));
  }
  /* bits: 0 = the first of the first format character; the phasing before it helps to know the levels */
  enum { PRE = 120, ALL = PRE + 20 * MAXQ };
  static float y[ALL], b[ALL], rest[ALL], ln[ALL];
  long first = s->at - (KNOWN - 1 - PRE) * BIT;        /* the last sample of bit 0 */
  /* a sender's clock that runs off: samples in 100 bits */
  float skew = 0, most = 0;
  for (int d = -5; d <= 5; d++) {
    float sum = 0;
    for (int k = PRE; k < ALL; k++) {
      long e = first + (long)(k - PRE) * BIT + lroundf(0.25f * (float)d * (float)(k - 80) / 100);
      if (e >= r->n) break;
      sum += fabsf(r->m[s->off][e & (RING - 1)]);
    }
    if (!d) sum *= 1.02f;
    if (sum > most) { most = sum; skew = 0.25f * (float)d; }
  }
  int nb = 0;
  for (int k = 0; k < ALL; k++) {
    long e = first + (long)(k - PRE) * BIT + lroundf(skew * (float)(k - 80) / 100);
    if (e >= r->n) break;
    powers(r, e, hz, &y[k], &b[k], &rest[k]);
    nb = k + 1;
  }
  int pairs = (nb - PRE) / 20;
  if (pairs < 12) return 0;
  /* the noise: beside the tone that was sent, in the phasing; the loudest left out (a crash) */
  float off[KNOWN];
  int no = 0;
  double on = 0;
  for (int k = 0; k < KNOWN; k++) if (known[k]) { float v = rest[k]; int i = no++; while (i && off[i - 1] > v) { off[i] = off[i - 1]; i--; } off[i] = v; on += known[k] > 0 ? y[k] : b[k]; }
  double nn = 0;
  int keep = no * 85 / 100;
  for (int i = 0; i < keep; i++) nn += off[i];
  float N = (float)(nn / keep / 0.665) + 1e-20f;       /* the quieter 85 % of an exponential: 0.665 of its mean */
  on /= no;
  /* a crash is on both tones, and a bit or two long */
  static float noise[ALL];
  for (int k = 0; k < nb; k++) {
    float m = rest[k];
    if (k && rest[k - 1] > m) m = rest[k - 1];
    if (k + 1 < nb && rest[k + 1] > m) m = rest[k + 1];
    noise[k] = m * 0.6f > 2 * N ? m * 0.6f : N;
  }
  /* each tone's strength around each bit */
  static float ay[ALL], ab[ALL];
  for (int k = 0; k < nb; k++) {
    double sy = 0, wy = 0, sb = 0, wb = 0;
    for (int j = k - 16 < 0 ? 0 : k - 16; j <= k + 16 && j < nb; j++) {
      double w = exp(-(j - k) * (j - k) / 128.0) * N / noise[j];
      int is = j < KNOWN && known[j] ? known[j] > 0 : y[j] > b[j];
      if (is) { sy += w * y[j]; wy += w; } else { sb += w * b[j]; wb += w; }
    }
    float a = wy > 0.3 ? (float)(sy / wy) - N : (float)on - N, c = wb > 0.3 ? (float)(sb / wb) - N : (float)on - N;
    ay[k] = a > 0.3f * N ? a : 0.3f * N;
    ab[k] = c > 0.3f * N ? c : 0.3f * N;
  }
  for (int k = 0; k < nb; k++) {
    float n = noise[k], loud = y[k] > b[k] ? y[k] - 4 * ay[k] : b[k] - 4 * ab[k];      /* louder than the call is: that's no part of it */
    if (loud > n) n = loud;
    float v = (lnI0(2 * sqrtf(y[k] * ay[k]) / n) - ay[k] / n) - (lnI0(2 * sqrtf(b[k] * ab[k]) / n) - ab[k] / n);
    v *= TRUST;
    ln[k] = v > 9 ? 9 : v < -9 ? -9 : v;
  }
  /* the characters: q counts them as they're sent, the format twice */
  static char_ln c[MAXQ + 1], last[MAXQ + 1];
  int nq = 0;
  memset(c, 0, sizeof c);
  memset(last, 0, sizeof last);
  for (int q = 0; q < MAXQ; q++) {
    int d = PRE + 20 * q, x = PRE + 20 * (q + 2) + 10;
    if (d + 10 > nb) break;
    char_ln *to = &c[q ? q - 1 : 0];           /* c[0]: the format, from all four */
    add_char(to, ln + d, 10);
    add_char(&last[q ? q - 1 : 0], ln + d, 10);
    if (x + 10 <= nb) add_char(to, ln + x, 10);
    nq = q;
  }
  for (int i = 0; i < nq; i++) { level(&c[i]); level(&last[i]); }

  /* every layout's likeliest call, how likely (ln), and all of that layout's together */
  static struct { double one, all; unsigned char s[DSC_SYMS], n; } way[200];
  int ways = 0, top_way = -1;
  double best = -1e9;
  double loose = -1e9;                         /* the likeliest without the error check */
  layout ll = { .n = 0 };
  int lfmt = 0;
  for (int f = 0; f < 6; f++) {
    float g0 = c[0].all[formats[f]] - logf(6) + logf(128);
    layout l;
    for (int w = 0; make_layout(&l, formats[f], w); w++) {
      int e = l.n;                             /* c[e]: the end; c[e + 1]: the error check */
      if (e + 1 >= nq) {                       /* one that isn't over yet: how well it goes with what came so far */
        double a = g0 - l.cost;
        for (int i = 0; i + 1 < nq && i < e; i++) { double z = 0; for (int v = 0; v < 128; v++) z += exp(c[i + 1].all[v] + before(&l, formats[f], i, v)); a += log(z / 128); }
        if (ways < 200) { way[ways].one = -1e9; way[ways].all = a; way[ways++].n = 0; }
        continue;
      }
      static float g[DSC_SYMS][128];
      double top = g0 - l.cost;
      for (int i = 0; i <= e; i++) {           /* i = e: the error check */
        float m = -1e30f;
        for (int v = 0; v < 128; v++) {
          float p = c[i + 1].all[v] + (i == e ? logf(128) : before(&l, formats[f], i, v));
          if (i + 1 == e) for (int j = e + 2; j <= e + 3 && j < nq; j++) p += last[j].all[v];     /* the end is sent twice more */
          g[i][v] = p;
          if (p > m) m = p;
        }
        top += m;
      }
      top -= logf(128);                        /* the check is no free character */
      if (top > loose) { loose = top; ll = l; lfmt = formats[f]; }
      if (top < best - 12 || top < 0) continue;
      /* all the ways, the XOR of the characters so far; the likeliest and the sum of them */
      static double t0[128], t1[128];
      static double s0[128], s1[128];
      static unsigned char from[DSC_SYMS][128];
      for (int x = 0; x < 128; x++) { t0[x] = -1e30f; s0[x] = 0; }
      t0[formats[f]] = 0;
      s0[formats[f]] = 1;
      double lost = 0;                         /* what s0's e^ is short of */
      for (int i = 0; i < e; i++) {
        int pick[TOPS], np = 0;
        for (int v = 0; v < 128; v++) {
          int k = np < TOPS ? np++ : TOPS;
          if (k == TOPS) { if (g[i][v] <= g[i][pick[TOPS - 1]]) continue; k = TOPS - 1; }
          while (k && g[i][pick[k - 1]] < g[i][v]) { pick[k] = pick[k - 1]; k--; }
          pick[k] = v;
        }
        float m = g[i][pick[0]];
        for (int x = 0; x < 128; x++) { t1[x] = -1e30f; s1[x] = 0; }
        for (int k = 0; k < np && g[i][pick[k]] > m - 14; k++) {
          int v = pick[k];
          double p = exp(g[i][v] - m);
          for (int x = 0; x < 128; x++) {
            if (t0[x] > -1e29f && t0[x] + g[i][v] > t1[x ^ v]) { t1[x ^ v] = t0[x] + g[i][v]; from[i][x ^ v] = (unsigned char)v; }
            s1[x ^ v] += s0[x] * p;
          }
        }
        lost += m;
        memcpy(t0, t1, sizeof t0);
        memcpy(s0, s1, sizeof s0);
      }
      double m = -1e30;
      int mx = 0;
      double s = 0;
      for (int x = 0; x < 128; x++) { double v = t0[x] + g[e][x]; if (v > m) { m = v; mx = x; } s += s0[x] * exp(g[e][x] - 20); }
      double here = m + g0 - l.cost - logf(128);
      double total = log(s + 1e-300) + 20 + lost + g0 - l.cost - logf(128);
      if (ways == 200) continue;
      way[ways].one = here;
      way[ways].all = total;
      way[ways].n = (unsigned char)(e + 2);
      way[ways].s[0] = (unsigned char)formats[f];
      way[ways].s[e + 1] = (unsigned char)mx;
      for (int i = e - 1, x = mx; i >= 0; i--) { way[ways].s[i + 1] = from[i][x]; x ^= from[i][x]; }
      if (here > best) { best = here; top_way = ways; }
      ways++;
    }
  }
  /* against the one, in whatever layout it is, all others together */
  if (top_way < 0) return 0;
  double others = 0;
  int bn = way[top_way].n;
  for (int i = 0; i < ways; i++) {
    int same = way[i].n == bn && !memcmp(way[i].s, way[top_way].s, (size_t)bn);
    double o = exp(way[i].all - best) - (same ? exp(way[i].one - best) : 0);
    if (o > 0) others += o;
  }
  h->hz = (int)lroundf(hz);
  double sn = on / (N > on * 1e-4 ? N : on * 1e-4) - 1;       /* in its 100 Hz */
  h->db = (int)lround(10 * log10((sn > 0.05 ? sn : 0.05) * 100 / 2500));
  h->t0 = 0;
  int end = bn > 2 ? way[top_way].s[bn - 2] : 0;
  if (best > FLOOR && pairs >= bn + 3 && allowed(EOS, end) && others < exp(-SURE)) {      /* the error check's second copy is in */
    h->n = bn;
    h->verified = 1;
    int clear = 0;
    for (int i = 0; i < bn; i++) h->sym[i] = way[top_way].s[i];
    for (int i = 0; i < bn; i++) { float m = c[i].all[h->sym[i]]; clear += m > 4.3f; }     /* that character by itself: under 1 in 1.6 of another */
    h->read = 100 * clear / bn;
    return 1;
  }
  if (!fin || loose < FLOOR || !lfmt) return 0;
  /* not sure of all of it: the characters that are clear by themselves */
  h->verified = 0;
  h->n = ll.n + 2;
  int clear = 0;
  h->sym[0] = c[0].all[lfmt] > logf(128) - 0.12f ? lfmt : -1;
  clear += h->sym[0] >= 0;
  for (int i = 0; i <= ll.n; i++) {
    double m = -1e9, s = 0;
    int mv = 0;
    for (int v = 0; v < 128; v++) {
      double p = c[i + 1].all[v] + (i == ll.n ? 0 : before(&ll, lfmt, i, v));
      if (p > m) { m = p; mv = v; }
      s += exp(p);
    }
    h->sym[i + 1] = exp(m) / s > 0.93 ? mv : -1;
    clear += h->sym[i + 1] >= 0;
  }
  h->read = 100 * clear / h->n;
  return h->sym[0] >= 0 && h->read >= 60;
}

/* ---- the sound ---- */

static void sample(dsc_rx *r, float complex z, void (*got)(const dsc_heard *, void *), void *user) {
  long n = r->n++;
  r->z[n & (RING - 1)] = z;
  float p[TONES];
  for (int k = 0; k < TONES; k++) {
    float re = 0, im = 0;
    for (int i = 0; i < BIT; i++) {
      float complex a = r->z[(n - BIT + 1 + i) & (RING - 1)];
      float c = crealf(turn[k][i]), s = cimagf(turn[k][i]);
      re += crealf(a) * c - cimagf(a) * s;
      im += crealf(a) * s + cimagf(a) * c;
    }
    p[k] = re * re + im * im;
  }
  for (int o = 0; o < OFFS; o++) r->m[o][n & (RING - 1)] = (p[o] - p[o + OFFS]) / (p[o] + p[o + OFFS] + 1e-20f);
  if (n < KNOWN * BIT) return;
  /* the start of a call? */
  float top = 0;
  int at = 0;
  for (int o = 0; o < OFFS; o++) {
    const float *m = r->m[o];
    float s = 0, all = 0;
    long i = n - (KNOWN - 1) * BIT;
    for (int k = 0; k < KNOWN; k++, i += BIT) if (known[k]) { float v = m[i & (RING - 1)]; s += known[k] * v; all += v; }
    s -= lean * all;
    if (s > top) { top = s; at = o; }
  }
  if (n % 20 == 0) for (int o = 0; o < OFFS; o++) {
    float s = 0;
    for (int k = 0; k < 40; k++) { float v = r->m[o][(n - k * BIT) & (RING - 1)]; s += k & 1 ? -v : v; }
    if (fabsf(s) > 22) { r->dots = n; break; }
  }
  if (top > FIT) {
    int better = 1;
    start *free_ = NULL, *same = NULL;
    for (int i = 0; i < STARTS; i++) {
      start *s = &r->s[i];
      if (s->at && n - s->at < NEAR) { if (s->fit >= top) better = 0; else same = s; }
      else if (!s->on && !free_) free_ = s;
    }
    if (better) { start *s = same ? same : free_; if (s) *s = (start){ 1, n, at, top, n }; }
  }
  for (int i = 0; i < STARTS; i++) {
    start *s = &r->s[i];
    if (!s->on || n - s->tried < 200) continue;
    s->tried = n;
    int fin = n - s->at >= (20 * (MAXQ - 2)) * BIT;
    dsc_heard h;
    if (n - s->at > 2000 && read_call(r, s, fin, &h)) {
      s->on = 0;
      h.t0 = r->t - (double)(n - s->at + (KNOWN + 20) * BIT) / 1000;
      got(&h, user);
    } else if (fin) s->on = 0;
  }
}

void dsc_rx_feed(dsc_rx *r, const float *x, int n, double t, void (*got)(const dsc_heard *, void *), void *user) {
  for (int i = 0; i < n; i++) {
    float *h = r->hist[r->hn++];
    h[0] = x[i] * (float)cos(r->ph);
    h[1] = -x[i] * (float)sin(r->ph);
    r->ph += r->w;
    if (r->ph > 2 * M_PI) r->ph -= 2 * M_PI;
    if (++r->skip >= DEC && r->hn >= TAPS) {
      r->skip = 0;
      float re = 0, im = 0;
      const float (*q)[2] = (const float (*)[2])r->hist + r->hn - TAPS;
      for (int k = 0; k < TAPS; k++) { re += fir[k] * q[k][0]; im += fir[k] * q[k][1]; }
      r->t = t + (i - TAPS / 2) / 12000.0;
      sample(r, re + I * im, got, user);
    }
    if (r->hn == TAPS + 256) { memmove(r->hist, r->hist + 256, sizeof(float) * 2 * TAPS); r->hn = TAPS; }
  }
}

int dsc_rx_busy(const dsc_rx *r) {
  for (int i = 0; i < STARTS; i++) if (r->s[i].on) return 1;
  return r->n - r->dots < 1200;
}
