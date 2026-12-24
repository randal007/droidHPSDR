/*
 * wefax_rx.c — the chart receiver (wefax_app.h). The sound of the last minute and a half is kept, so that a chart can be taken from where it
 * began once it's known to be one, with the dial's error taken out.
 *
 * Two readings of the sound: "the ear", a plain FM discriminator, always running, finds the tones, the phasing lines and what a line's length
 * is; "the pen" makes the picture's points, once there is a picture. The pen's way for charts is Hany El Imam's (OpenX6100's "Denoise": the energy of the
 * white and of the black tone, each against its own level, then a light sharpening), which held up best in noise and in fading at every
 * strength when measured (tools/wefax). GPL v3 or later.
 */
#include <math.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#include "wefax_app.h"

#define RING (1L << 20)
#define AT(i) ((i) & (RING - 1))
#define TAPS 63
#define HALF (TAPS / 2)
#define STEP (WF_SR / 4)                       /* the ear looks every quarter second, at the last half */
#define TONE 14                                /* samples a tone's energy is taken over: 857 Hz, a null on the other tone */
#define TONE_HZ 425.0

static const wf_out *out;
static wf_set set = { 1, 1, 1, 0, 0, 0 };
static float *snd, *ear;                       /* the last RING samples: the sound; what the ear hears, -1 black .. 1 white */
static long at, born;                          /* samples ever; how many when it began to listen */
static double utc_at;                          /* the time of sample `at` */
static float lp_ear[TAPS], lp_line[TAPS], lp_weak[TAPS], lp_shade[TAPS];

static void lowpass(float *h, double cut) {
  double s = 0;
  for (int i = 0; i < TAPS; i++) {
    double q = i - HALF, w = 0.54 + 0.46 * cos(M_PI * q / HALF);
    h[i] = (float)((q != 0 ? sin(2 * M_PI * cut / WF_SR * q) / (M_PI * q) : 2 * cut / WF_SR) * w);
    s += h[i];
  }
  for (int i = 0; i < TAPS; i++) h[i] /= (float)s;
}

/* ---- the ear ---- */
typedef struct { float start, start2, stop, full, hz, mean, db; } look; /* how much of the last half second is a 300, 675, 450 Hz tone, of its poorest eighth of a second (450); the first's Hz */
#define LOOKS 256
static look looks[LOOKS];
static long nlooks;
static const look *ago(int k) { static const look none; return k < nlooks && k < LOOKS ? &looks[(nlooks - 1 - k) % LOOKS] : &none; }

static float ze[TAPS][2];
static float eo[2];
static double m2, m4;
static void hear(float x) {
  static float o120[120][2];                   /* 1900 Hz at 12 kHz: 19 turns in 120 samples */
  if (o120[0][0] == 0) for (int i = 0; i < 120; i++) { o120[i][0] = (float)cos(2 * M_PI * 19 * i / 120); o120[i][1] = (float)-sin(2 * M_PI * 19 * i / 120); }
  int k = (int)(at % TAPS), p = (int)(at % 120);
  ze[k][0] = x * o120[p][0]; ze[k][1] = x * o120[p][1];
  float a = 0, b = 0;
  for (int i = 0, j = k; i < TAPS; i++) { a += lp_ear[i] * ze[j][0]; b += lp_ear[i] * ze[j][1]; if (--j < 0) j = TAPS - 1; }
  float f = atan2f(b * eo[0] - a * eo[1], a * eo[0] + b * eo[1]) * (float)(WF_SR / (2 * M_PI) / 400);
  eo[0] = a; eo[1] = b;
  ear[AT(at)] = f > 1.75f ? 1.75f : f < -1.75f ? -1.75f : f;
  double e = (double)a * a + (double)b * b;
  m2 += e; m4 += e * e;
  snd[AT(at)] = x;
  at++;
}
/* how much of ear[a .. a + n] is a tone of hz, give or take: 0..1 */
static double tone(long a, int n, double hz, double mean, double var, double *found) {
  double best = 0;
  for (double f = hz * 0.985; f <= hz * 1.0151; f += hz * 0.005) {
    double c = cos(2 * M_PI * f / WF_SR), s = sin(2 * M_PI * f / WF_SR), u = 1, v = 0, re = 0, im = 0;
    for (int i = 0; i < n; i++) { double y = ear[AT(a + i)] - mean; re += y * u; im += y * v; double t = u * c - v * s; v = u * s + v * c; u = t; }
    double e = 2 * (re * re + im * im) / ((double)n * n);
    if (e > best) { best = e; if (found) *found = f; }
  }
  return var > 0 ? best / var : 0;
}
static void look_now(void) {
  int n = 2 * STEP;
  if (at - born < n) return;
  double m = 0, v = 0, hz = 0;
  for (int i = 0; i < n; i++) m += ear[AT(at - n + i)];
  m /= n;
  for (int i = 0; i < n; i++) { double d = ear[AT(at - n + i)] - m; v += d * d; }
  v /= n;
  look *l = &looks[nlooks++ % LOOKS];
  if (v > 0.01) {
    l->start = (float)tone(at - n, n, 300, m, v, &hz);
    l->start2 = (float)tone(at - n, n, 675, m, v, l->start > 0.2f ? NULL : &hz);
    l->stop = (float)tone(at - n, n, 450, m, v, NULL);
    l->full = 0;
    if (l->stop > 0.4f) { l->full = 1; for (int i = 0; i < 4; i++) l->full = fminf(l->full, (float)tone(at - n + i * n / 4, n / 4, 450, m, v, NULL)); }
  } else l->start = l->start2 = l->stop = l->full = 0;
  l->hz = (float)hz; l->mean = (float)m;
  double p = m2 / STEP, q = m4 / STEP, s = sqrt(fmax(0, 2 * p * p - q));       /* a steady carrier among noise, by how even its strength is */
  l->db = p > 1e-18 ? (float)fmax(-20, 10 * log10(fmax(1e-3, s / fmax(p - s, p * 1e-4))) - 2.5) : -99;
  m2 = m4 = 0;
}

/* The last secs of the ear, 1200 points a second: does it repeat itself after a line? *lpm its speed. How well, 0..1 (over any other time). */
static double lines_there(double secs, int want, int *lpm) {
  static float y[20 * 1200];
  int n = (int)(secs * 1200);
  if (at - born < n * 10L + 10) return 0;
  double m = 0, e = 0;
  for (int i = 0; i < n; i++) { float s = 0; for (int k = 0; k < 10; k++) s += ear[AT(at - (n - i) * 10L + k)]; y[i] = s / 10; m += y[i]; }
  m /= n;
  static float raw[20 * 1200 + 1];
  double got = 0;
  memcpy(raw, y, sizeof(float) * (size_t)n);
  for (int sharp = 0; sharp < 2 && got == 0; sharp++) {      /* as it is; or only its edges: soft greys are like their neighbours all along a line */
    for (int i = 0; i < n; i++) y[i] = sharp ? (i > 1 ? raw[i] - raw[i - 2] : 0) : raw[i] - (float)m;
    e = 0;
    for (int i = 0; i < n; i++) e += y[i] * y[i];
    e /= n;
    if (e < 0.004) return got;
    static double r[1240];
    for (int l = 120; l < 1230; l++) { double s = 0; for (int i = l; i < n; i++) s += y[i] * y[i - l]; r[l] = s / (n - l) / e; }
    static const int SPEED[] = { 240, 120, 90, 60 };
    double best = 0;
    for (int i = 0; i < 4; i++) {
      if (want ? SPEED[i] != want : SPEED[i] == 60) continue;      /* 60 only if asked for: a clock's seconds look like it */
      int l = 72000 / SPEED[i], top = l;
      for (int k = l - 2; k <= l + 2; k++) if (r[k] > r[top]) top = k;
      double other = 0;
      for (int k = 120; k < 1230; k++) { int far = k % l < l - k % l ? k % l : l - k % l; if (far > 24 && r[k] > other) other = r[k]; }
      double v = r[top] - other;
      if (r[top] > 0.12 && v > (sharp ? 0.35 : 0.45) * r[top] && v > best + 0.05) { best = v; *lpm = SPEED[i]; }     /* a line and half of one do as well: the shorter */
    }
    got = best;
  }
  return got;
}

/* ---- phasing: black lines with a short white pulse (or the other way round) ---- */
#define BINS 200
typedef struct { int lpm, neg; double at, slope, se, black, white; int n; } phase;      /* at: the sample a line begins at (its pulse's end) */
static double fold(long a, long b, int lpm, phase *p) {
  double L = WF_SR * 60.0 / lpm;
  int lines = (int)((b - a) / L);
  static double s[BINS];
  static int n[BINS];
  memset(s, 0, sizeof s); memset(n, 0, sizeof n);
  double m = 0, v = 0;
  long N = (long)(lines * L);
  for (long i = 0; i < N; i += 2) { double x = ear[AT(a + i)]; int k = (int)(fmod((double)i, L) / L * BINS); s[k] += x; n[k]++; m += x; v += x * x; }
  double c = N / 2.0;
  m /= c; v = v / c - m * m;
  if (v < 0.02) return 0;
  const int w = BINS / 20;
  double best = 0;
  int bk = 0;
  for (int k = 0; k < BINS; k++) { s[k] /= n[k] ? n[k] : 1; }
  for (int k = 0; k < BINS; k++) { double t = 0; for (int i = 0; i < w; i++) t += s[(k + i) % BINS]; t = t / w - m; if (fabs(t) > fabs(best)) { best = t; bk = k; } }
  /* the rest has to be flat, but for the pulse's edges */
  double in = m + best, rest = (m * BINS - in * w) / (BINS - w), rough = 0;
  for (int k = 0; k < BINS; k++) { int d = (k - bk + BINS) % BINS; if (d >= w + 2 && d < BINS - 2) rough += (s[k] - rest) * (s[k] - rest); }
  rough /= BINS - w - 4;
  double jump = in - rest, share = jump * jump * 0.05 * 0.95 / v;
  if (fabs(jump) < 0.8 || rough > 0.02 * jump * jump + v / lines / (L / BINS) * 8) return 0;
  if (jump < 0 ? rest < -0.2 || in > 0 : rest > 0.3 || in < -0.3) return 0;
  p->lpm = lpm; p->neg = jump < 0; p->black = jump < 0 ? in : rest; p->white = jump < 0 ? rest : in;
  p->at = a + (bk + w) * L / BINS; p->n = lines; p->slope = 0;
  return share;
}
/* where a line's pulse ends, looked for around from: it fits a box of a twentieth of a line. *fit: how much it stands out, in black to white */
static double pulse(double from, double L, const phase *p, double reach, double *fit) {
  int w = (int)(L / 20), r = (int)(reach * L);
  long a = lround(from) - w - r;
  double s = 0, best = -1e9;
  int bk = 0;
  for (int i = 0; i < w; i++) s += ear[AT(a + i)];
  static double v[4000];
  int n = 2 * r + 1;
  if (n > 4000) n = 4000;
  for (int k = 0; k < n; k++) { v[k] = p->neg ? -s : s; if (v[k] > best) { best = v[k]; bk = k; } s += ear[AT(a + k + w)] - ear[AT(a + k)]; }
  /* the middle of where it is nearly as good: the top of a box over a box is a peak, a rounded one */
  double num = 0, den = 0, lim = best - 0.25 * w * (p->white - p->black) / 2;
  for (int k = 0; k < n; k++) if (v[k] > lim && abs(k - bk) < w / 2) { num += k * (v[k] - lim); den += v[k] - lim; }
  double mid = den > 0 ? num / den : bk, mean = best / w * (p->neg ? -1 : 1);
  *fit = p->neg ? (p->white - mean) / (p->white - p->black) : (mean - p->black) / (p->white - p->black);
  return a + mid + w;
}
/* a line but for its pulse: how white, 0..1 */
static double body(double begin, double L, const phase *p) {
  long a = lround(begin + 0.06 * L), b = lround(begin + 0.89 * L);
  double s = 0;
  for (long i = a; i < b; i += 2) s += ear[AT(i)];
  s /= (b - a) / 2.0;
  return (s - p->black) / (p->white - p->black);
}

/* ---- the pen ---- */
static struct {
  wf_chart *c;
  double pos, L;                               /* the next point begins at this sample; samples a point */
  long j;                                      /* the next sample for the pen */
  float grey[4096 * 4];                        /* what it made of them, by sample; a ring */
  double lw, lb, off, ph;
  float last[2];
  int next_meta;
  long lost, began;                            /* looks without a sign of it; the sample it began at */
  double se, db;                               /* of the slant; the signal lately */
} pen;
#define GREYS (4096 * 4)
#define AHEAD (HALF + TONE)
static void ink(long to) {                     /* greys up to sample `to` */
  int sh = set.shades;
  const float *h = sh ? lp_shade : pen.db < 6 ? lp_weak : lp_line;
  static float z[1024 + TONE][2];
  static const double decay = 1 - 1 / (0.3 * WF_SR);
  while (pen.j < to) {
    int n = (int)(to - pen.j > 1024 ? 1024 : to - pen.j), m = sh ? n : n + TONE;
    /* the sound down to 0 Hz, once for all the filter's taps */
    static float bb[1024 + TONE + TAPS][2];
    double f = (1900 + pen.off) / WF_SR, p0 = fmod(f * (double)(pen.j - HALF - (sh ? 0 : TONE / 2)), 1);
    long a = pen.j - HALF - (sh ? 0 : TONE / 2);
    for (int i = 0; i < m + TAPS - 1; i++) { double p = 2 * M_PI * fmod(p0 + f * i, 1); float x = a + i >= 0 && a + i > at - RING ? snd[AT(a + i)] : 0; bb[i][0] = x * (float)cos(p); bb[i][1] = -x * (float)sin(p); }
    for (int i = 0; i < m; i++) { float u = 0, v = 0; for (int k = 0; k < TAPS; k++) { u += h[k] * bb[i + k][0]; v += h[k] * bb[i + k][1]; } z[i][0] = u; z[i][1] = v; }
    if (sh) for (int i = 0; i < n; i++) {
      float d = atan2f(z[i][1] * pen.last[0] - z[i][0] * pen.last[1], z[i][0] * pen.last[0] + z[i][1] * pen.last[1]) * (float)(WF_SR / (2 * M_PI) / 400);
      pen.last[0] = z[i][0]; pen.last[1] = z[i][1];
      pen.grey[(pen.j + i) % GREYS] = d > 1.5f ? 1.5f : d < -1.5f ? -1.5f : d;
    } else for (int i = 0; i < n; i++) {
      static float w[TONE][2];
      if (w[0][0] == 0) for (int k = 0; k < TONE; k++) { double p = 2 * M_PI * TONE_HZ * k / WF_SR; w[k][0] = (float)cos(p); w[k][1] = (float)sin(p); }
      float wr = 0, wi = 0, br = 0, bi = 0;
      for (int k = 0; k < TONE; k++) {
        float a1 = z[i + k][0], b1 = z[i + k][1], c = w[k][0], s = w[k][1];
        wr += a1 * c + b1 * s; wi += b1 * c - a1 * s; br += a1 * c - b1 * s; bi += b1 * c + a1 * s;
      }
      double ew = wr * wr + wi * wi, eb = br * br + bi * bi;
      pen.lw = fmax(pen.lw * decay, ew); pen.lb = fmax(pen.lb * decay, eb);
      if (pen.lb > 6 * pen.lw) pen.lb = 6 * pen.lw;
      if (pen.lw > 6 * pen.lb) pen.lw = 6 * pen.lb;
      double q = ew / (pen.lw + 1e-20), r = eb / (pen.lb + 1e-20);
      pen.grey[(pen.j + i) % GREYS] = (float)(q + r > 1e-9 ? 2 * q / (q + r) - 1 : 0);
    }
    pen.j += n;
  }
}

static double rows_secs(int rows) { return rows * 60.0 / pen.c->lpm; }
static void meta(int sure, double shift, double slant) { pen.c->sure = sure; pen.c->shift = shift; pen.c->slant = slant; out->meta(pen.c); }
/* what the picture itself says about its lines */
static void straighten(void) {
  wf_chart *c = pen.c;
  double s = c->slant, sh = c->shift, near = c->sure == 2 ? c->slant : 0;
  /* both clocks are good to some millionths as a rule; a sender whose isn't shows it by a frame, clearly: a meridian isn't one */
  double sure = wf_lean(c->g, c->rows, near, c->sure == 2 ? fmin(0.1, 4 * pen.se + 0.004) : 0.06, &s);
  if (c->sure != 2) { double w = 0, v = wf_lean(c->g, c->rows, 0, 0.6, &w); if (v >= 0.9 && v > sure + 0.3) { sure = v; s = w; } }
  if (sure < 0.5) s = near;
  if (c->sure == 2) { if (sure >= 0.5 && fabs(s - c->slant) > 0.0005) meta(2, c->shift, s); return; }
  double seam = wf_seam(c->g, c->rows, s, &sh);
  if (seam <= 0) sh = c->shift;
  if (fabs(s - c->slant) > 0.0005 || fabs(sh - c->shift) >= 2 || (seam >= 0.5) != (c->sure == 1)) meta(seam >= 0.5, sh, s);
}
/* the dial may be moved during a chart: where is white now? */
static void retune(long a, long b, int all) {
  int h[80] = { 0 };
  for (long i = a; i < b; i += 3) { int k = (int)floor((ear[AT(i)] + 1.6) * 25); if (k >= 0 && k < 80) h[k]++; }
  double now = pen.off / 400, best = 0, sum = 0;
  int top = 0;
  for (int k = 1; k < 79; k++) { double v = h[k - 1] + 2 * h[k] + h[k + 1], w = (k + 0.5) / 25 - 1.6; if (fabs(w - 1.03 - now) < (all ? 0.5 : 0.12) && v > best) { best = v; top = k; } }
  for (int k = 0; k < 80; k++) sum += h[k];
  if (!top || best / 4 < 0.12 * sum) return;     /* no white to speak of */
  double num = 0, den = 0;
  for (int k = top - 2; k <= top + 2; k++) if (k >= 0 && k < 80) { num += h[k] * ((k + 0.5) / 25 - 1.6); den += h[k]; }
  double off = (num / den - 1.03) * 400;       /* 1.03: between 800 and 850 Hz from black to white */
  if (all || fabs(off - pen.off) > 20) pen.off = pen.c->off = off;
}

/* ---- the chart ---- */
enum { LISTEN, START, PHASE, CHART };
static int state, tone_hz;
static long tone_from, tone_to, hold;          /* a start tone; until this sample no chart is taken by its lines */
static int gone_by;                            /* looks without lines, since then */
static int not_this;                           /* what's on the air was ended by hand: not taken up again before it ends */
static int not_tone;                           /* the start tone too: 0, or the looks it must be gone for */
static phase ph;
static int tracking, good, bad;
static double track_at, pts[400][2];
static int npts;
static double tone_off = 999;
static float tone_best;

static void begin(int how, double from, int lpm, int ioc, double off, double slant, double se, int sure) {
  wf_chart *c = calloc(1, sizeof *c);
  uint8_t *g = c ? malloc((size_t)WF_ROWS * WF_W) : NULL;
  if (!g) { free(c); state = LISTEN; return; }
  c->g = g;
  c->utc = utc_at - (at - from) / WF_SR;
  static long id;
  long now = (long)c->utc;
  id = now > id ? now : id + 1;
  char t[16];
  int n = 0;
  for (long v = id; v && n < 12; v /= 36) t[n++] = "0123456789abcdefghijklmnopqrstuvwxyz"[v % 36];
  for (int i = 0; i < n; i++) c->id[i] = t[n - 1 - i];
  c->how = how; c->lpm = lpm; c->ioc = set.ioc ? set.ioc : ioc; c->slant = slant; c->sure = sure; c->off = off;
  memset(&pen, 0, sizeof pen);
  from = fmax(from, born + 300.0);
  pen.c = c; pen.L = WF_SR * 60.0 / lpm / WF_W; pen.pos = from; pen.off = off; pen.se = se; pen.next_meta = sure == 2 ? 160 : 40; pen.began = (long)from;
  pen.j = (long)from - 256;
  state = CHART;
  tone_hz = 0;
  out->start(c);
  out->meta(c);
}
static void end(int why, long last) {          /* last: what came after this sample isn't the chart's */
  wf_chart *c = pen.c;
  if (!c) return;
  c->rows = (int)fmax(0, fmin(c->rows, floor((last - pen.began) / (WF_W * pen.L) + 0.4)));
  c->end = why;
  if (rows_secs(c->rows) >= 8 && c->rows >= 16) { straighten(); pen.c = NULL; out->finish(c); }
  else { pen.c = NULL; out->gone(c); }
  state = LISTEN;
  hold = at + 12L * WF_SR;
}
static void draw(void) {
  wf_chart *c = pen.c;
  while (c && pen.pos + (WF_W + 4) * pen.L + AHEAD < at) {
    double d = 0;
    for (int i = 0; i < 16; i++) d += fmax(-5, ago(i)->db) / 16;
    pen.db = d;
    long to = (long)(pen.pos + (WF_W + 4) * pen.L) + 1;
    ink(to);
    float v[WF_W + 4];
    for (int i = 0; i < WF_W + 4; i++) {
      double a = pen.pos + (i - 2) * pen.L, b = a + pen.L, s = 0;
      for (long k = (long)floor(a); k < b; k++) s += pen.grey[(k + GREYS) % GREYS] * (fmin(b, k + 1.0) - fmax(a, (double)k));
      v[i] = (float)(s / pen.L);
    }
    uint8_t *g = c->g + (size_t)c->rows * WF_W;
    float sharp = (float)(0.7 * fmax(0, fmin(1, (pen.db - 2) / 10)));      /* sharpening a weak one only sharpens the noise */
    for (int i = 0; i < WF_W; i++) {
      float s = v[i + 2];
      if (!set.shades) s += sharp * (s - (v[i] + v[i + 1] + v[i + 2] + v[i + 3] + v[i + 4]) / 5);
      s = (s + 1) * 127.5f;
      g[i] = (uint8_t)(s < 0 ? 0 : s > 255 ? 255 : s + 0.5f);
    }
    pen.pos += WF_W * pen.L;
    out->row(c, c->rows++);
    if (c->rows % 16 == 0) retune(at - 10L * WF_SR, at, 0);
    if (c->rows >= pen.next_meta) { pen.next_meta = c->rows * 2; straighten(); }
    if (c->rows >= WF_ROWS) { end('f', at); return; }
  }
}

/* n of the last k looks */
static int count(int k, size_t field, float lim) { int n = 0; for (int i = 0; i < k; i++) n += *(const float *)((const char *)ago(i) + field) >= lim; return n; }
#define COUNT(k, f, lim) count(k, offsetof(look, f), lim)

static int start_tone(void) {                  /* over two seconds of it, on one note */
  for (int two = 0; two < 2; two++) {
    float sum = 0;
    int n = two ? COUNT(10, start2, 0.08f) : COUNT(10, start, 0.08f);
    for (int i = 0; i < 10; i++) sum += two ? ago(i)->start2 : ago(i)->start;
    if (n < 6 || sum < 1.2f) continue;
    float lo = 1e9f, hi = 0;
    for (int i = 0; i < 10; i++) if ((two ? ago(i)->start2 : ago(i)->start) >= 0.08f) { lo = fminf(lo, ago(i)->hz); hi = fmaxf(hi, ago(i)->hz); }
    if (hi - lo > (two ? 7 : 4)) continue;
    return two ? 675 : 300;
  }
  return 0;
}

static void track_line(void) {                 /* the lines after the first ones of the phasing, until there's something else */
  double L = WF_SR * 60.0 / ph.lpm;
  while (track_at + 1.1 * L < at) {
    double fit, e = pulse(track_at + L, L, &ph, npts ? 0.012 : 0.03, &fit), b = body(track_at, L, &ph);
    int ok = fit > 0.45 && (ph.neg ? b > 0.6 : b < 0.4);
    if (ok) {
      bad = 0; good++;
      if (npts < 400) { pts[npts][0] = good; pts[npts][1] = e - (ph.at + good * L); npts++; }
      double d = e - (track_at + L);
      track_at += L + fmax(-0.002 * L, fmin(0.002 * L, 0.2 * d));
    } else { bad++; good++; track_at += L; }
    if (bad >= 3 || good * L > 100.0 * WF_SR) break;
  }
  if (bad < 3) return;
  tracking = 0;
  /* a straight line through where the pulses were, without those that are far off */
  double a = 0, b = 0, se = 1;
  char use[400];
  memset(use, 1, sizeof use);
  int n = 0;
  for (int it = 0; it < 5; it++) {
    double sx = 0, sy = 0, xx = 0, xy = 0, rr = 0;
    n = 0;
    for (int i = 0; i < npts; i++) if (use[i]) { sx += pts[i][0]; sy += pts[i][1]; n++; }
    if (n < 6) break;
    sx /= n; sy /= n;
    for (int i = 0; i < npts; i++) if (use[i]) { xx += (pts[i][0] - sx) * (pts[i][0] - sx); xy += (pts[i][0] - sx) * (pts[i][1] - sy); }
    b = xy / xx; a = sy - b * sx;
    for (int i = 0; i < npts; i++) if (use[i]) { double r = pts[i][1] - a - b * pts[i][0]; rr += r * r; }
    double sd = sqrt(rr / (n > 2 ? n - 2 : 1));
    se = sd / sqrt(xx);
    int out_ = 0;
    for (int i = 0; i < npts; i++) { int u = fabs(pts[i][1] - a - b * pts[i][0]) < fmax(2.5 * sd, 1); out_ += u != use[i]; use[i] = (char)u; }
    if (!out_) break;
  }
  if (n < 6) { state = LISTEN; return; }
  double px = L / WF_W, slant = b / px, trust = 0.03 * 0.03 / (0.03 * 0.03 + se / px * se / px);
  int first = good - bad;                  /* the first line that wasn't one of them */
  double from = ph.at + first * L + a + b * first - HALF, off = 400 * (ph.black + ph.white) / 2;
  if (fabs(off) > 350) off = 0;
  begin(tone_from ? 's' : 'p', from, ph.lpm, tone_from ? (tone_off < 990 && tone_hz == 675 ? 288 : 576) : 576, off, slant * trust, se / px, 2);
}

static int find_phasing(double secs, double least) {
  static const int SPEED[] = { 120, 60, 90, 240 };
  phase best = { 0 }, p;
  double top = 0;
  for (int i = 0; i < 4; i++) {
    if (set.lpm && SPEED[i] != set.lpm) continue;
    double s = secs * SPEED[i] / 60 < 7 ? 0 : fold(at - (long)(secs * WF_SR), at, SPEED[i], &p);
    if (s > top) { top = s; best = p; }
  }
  if (top < least) return 0;
  ph = best;
  return 1;
}
static void track(void) { tracking = 1; good = bad = npts = 0; track_at = ph.at; }

static void listen_(void) {                    /* every quarter second */
  int t = set.start && state != START ? start_tone() : 0;
  if (not_tone) { not_tone = t ? 8 : not_tone - 1; t = 0; gone_by = 0; }
  if (t) {
    long from = at - (long)(2.5 * WF_SR);
    if (state == CHART) end('n', from);
    state = START; tone_hz = t; tone_from = from; tone_to = 0; tracking = 0; not_this = 0;
    tone_best = 0;
    return;
  }
  if (state == START) {
    float v = tone_hz == 675 ? ago(0)->start2 : ago(0)->start, w = tone_hz == 675 ? ago(1)->start2 : ago(1)->start;
    if (v > tone_best) { tone_best = v; tone_off = 400 * ago(0)->mean; }
    if (v < 0.05f && w < 0.05f) { state = PHASE; tone_to = at - 2 * STEP; }
    else if (at - tone_from > 60L * WF_SR) { state = LISTEN; tone_from = 0; not_tone = 8; }     /* no start tone, that */
    return;
  }
  /* hatching of 8 points on a chart is 450 Hz too, but doesn't fill whole lines: only a weak signal's tone may be a poor one */
  float db = 0;
  for (int i = 0; i < 10; i++) db += ago(i)->db / 10;
  int stop = (COUNT(10, full, 0.35f) >= 3 && (COUNT(6, stop, 0.55f) >= 5 || COUNT(20, stop, 0.45f) >= 8)) || (db < 8 && COUNT(10, stop, 0.15f) >= 7);
  if (stop) not_this = 0;
  if (state == PHASE) {
    double since = (at - tone_to) / (double)WF_SR;
    if (tracking) return;
    if (since >= 4 && nlooks % 2 == 0 && find_phasing(fmin(since - 0.3, 10), 0.12)) { track(); return; }
    int lpm = 120;
    if (since >= 14 && nlooks % 4 == 0 && lines_there(12, set.lpm, &lpm) > 0.1) {      /* no phasing: from the tone's end on */
      begin('s', (double)tone_to, lpm, tone_hz == 675 ? 288 : 576, fabs(tone_off) < 300 ? tone_off : 0, 0, 1, 0);
      return;
    }
    if (since > 60 || stop) { state = LISTEN; tone_from = 0; tone_hz = 0; }
    return;
  }
  if (state == LISTEN) {
    if (tracking || at < hold || nlooks % 4) return;
    if (set.join && !not_this && find_phasing(8, 0.15)) { tone_from = 0; track(); state = PHASE; tone_to = at; return; }
    int lpm = 120;
    static int twice;
    if (nlooks % 8) return;
    int there = lines_there(12, set.lpm, &lpm) > 0.12;
    twice = there ? twice + 1 : 0;
    if (there) gone_by = 0; else if (++gone_by > 6) not_this = 0;
    if (set.join && !not_this && twice >= 2) {
      twice = 0;
      begin('j', at - 14.0 * WF_SR, lpm, 576, 0, 0, 1, 0);
      retune(at - 12L * WF_SR, at, 1);
      pen.j = (long)pen.pos - 256;
    }
    return;
  }
  /* a chart is coming in */
  if (set.stop && stop) {
    int k = 0;
    while (k < 40 && ago(k)->stop >= 0.1f) k++;
    int j = k;                                 /* its first look may have been a poor one */
    while (j < k + 4 && ago(j)->stop < 0.1f) j++;
    if (j < k + 4) while (j < 40 && ago(j)->stop >= 0.1f) k = ++j;
    end('t', at - (long)((k * 0.25 - 0.05) * WF_SR));
    return;
  }
  if (nlooks % 4 == 0) {
    int lpm = 0;
    double l = lines_there(8, pen.c->lpm, &lpm);
    if (l > 0.05 || COUNT(4, db, 3.f) >= 3) pen.lost = at;
    if (!pen.lost) pen.lost = at;
    if (at - pen.lost > 30L * WF_SR) end('g', pen.lost);
  }
}

/* ---- from outside ---- */
void wf_setup(const wf_set *s) { set = *s; }
void wf_reset(void) {
  if (pen.c) end('q', at);
  state = LISTEN; tracking = 0; tone_from = 0; tone_hz = 0; nlooks = 0; born = at; hold = 0; not_this = not_tone = 0;
  memset(ze, 0, sizeof ze);
  if (ear) { memset(ear, 0, sizeof(float) * RING); memset(snd, 0, sizeof(float) * RING); }
}
void wf_open(const wf_out *o) {
  out = o;
  if (!snd) snd = calloc(RING, sizeof(float));
  if (!ear) ear = calloc(RING, sizeof(float));
  lowpass(lp_ear, 700); lowpass(lp_line, 850); lowpass(lp_weak, 600); lowpass(lp_shade, 650);
  wf_reset();
}
void wf_close(void) { if (pen.c) end('k', at); free(snd); free(ear); snd = ear = NULL; state = LISTEN; }
void wf_feed(const float *x, int n, double utc) {
  if (!snd) return;
  for (int i = 0; i < n; i++) {
    hear(x[i]);
    if (at % STEP) continue;
    utc_at = utc + (double)(i + 1) / WF_SR;
    look_now();
    listen_();
    if (state == PHASE && tracking) track_line();
    if (state == CHART) draw();
  }
}
void wf_skip(double secs) { static const float zero[256]; for (long m = lround(secs * WF_SR); m > 0; m -= 256) wf_feed(zero, m < 256 ? (int)m : 256, utc_at); }
void wf_dial(double hz) { if (pen.c) { pen.off -= hz; pen.c->off = pen.off; } }
void wf_now(void) {
  if (state == CHART || !snd) return;
  int lpm = set.lpm ? set.lpm : 120, there = lines_there(12, set.lpm, &lpm) > 0;
  begin('n', at - (there ? 12.0 : 0.5) * WF_SR, lpm, 576, 0, 0, 1, 0);
  if (state == CHART && there) { retune(at - 12L * WF_SR, at, 1); pen.j = (long)pen.pos - 256; }
}
void wf_end(int keep, int why) {
  if (state == LISTEN) return;
  if (state != CHART) { state = LISTEN; tracking = 0; tone_from = 0; tone_hz = 0; not_tone = 8; }
  else if (keep) end(why, at);
  else { wf_chart *c = pen.c; pen.c = NULL; state = LISTEN; out->gone(c); }
  not_this = 1; gone_by = 0; hold = at + 2L * WF_SR;
}
void wf_free(wf_chart *c) { if (c) { free(c->g); free(c); } }
void wf_status(wf_state *s) {
  const look *l = ago(0);
  s->state = state;
  s->c = pen.c;
  s->tone = state == START ? tone_hz : l->start > 0.4f ? 300 : l->start2 > 0.4f ? 675 : l->stop > 0.4f ? 450 : 0;
  double d = 0;
  int n = 0;
  for (int i = 0; i < 6; i++) if (ago(i)->db > -90) { d += ago(i)->db; n++; }
  s->db = n ? d / n : -99;
  s->off = state == CHART ? (pen.c->sure == 2 || pen.off != 0 ? pen.off : 999) : state == PHASE && tracking ? 200 * (ph.black + ph.white) : state != LISTEN ? tone_off : 999;
}
