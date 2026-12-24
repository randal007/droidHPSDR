/*
 * wefax_test.c — the chart receiver (android/native/apps/wefax/) without a radio: made-up charts (wefax_sim.h) at every speed, in
 * noise, fading, off tune, with a wrong clock, joined under way; what isn't a chart; and OpenX6100's own decoder beside it.
 *   (nothing)|quick [1..5]          the test (one of its five parts)
 *   make <out.f32> <48000|12000> [key=value ...]    a broadcast as sound (32 bit floats): h, kind, seed, lpm, ioc, snr, off, ppm, paths, doppler, start, phasing, stop, cut (s), n
 *   read <in.f32> <out dir> [shift Hz] [now]        a recording at 12 kHz: what comes out of it, as .pgm
 * GPL v3 or later.
 */
#include <time.h>

#include "decoder.h"
#include "wefax_app.h"
#include "wefax_sim.h"

bool wefax_decoder_auto_fax_confirmed(const wefax_decoder_t *);      /* not in decoder.h */

static int tests, fails;
static char I[1200];
static void ck(const char *what, int ok, const char *info) { tests++; if (!ok) fails++; printf("%s  %-44s %s\n", ok ? "PASS" : "FAIL", what, info); fflush(stdout); }
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec * 1e-6; }

static wf_chart *got[16];
static int ngot, starts, gones, metas;
static double start_at;
static long fed;
static void on_start(wf_chart *c) { (void)c; starts++; start_at = (double)fed / SR; }
static void on_row(const wf_chart *c, int r) { (void)c; (void)r; }
static void on_meta(const wf_chart *c) { (void)c; metas++; }
static void on_finish(wf_chart *c) { if (ngot < 16) got[ngot++] = c; else wf_free(c); }
static void on_gone(wf_chart *c) { gones++; wf_free(c); }
static const wf_out OUT = { on_start, on_row, on_meta, on_finish, on_gone };
static wf_set S = { 1, 1, 1, 0, 0, 0 };
static void fresh(void) {
  wf_open(&OUT);                               /* ends what was coming in */
  for (int i = 0; i < ngot; i++) wf_free(got[i]);
  ngot = 0;
  wf_setup(&S);
  starts = gones = metas = 0; fed = 0; start_at = 0;
}
static void feed(const float *x, long n) { for (long i = 0; i < n; i += 256) { int m = n - i < 256 ? (int)(n - i) : 256; wf_feed(x + i, m, 1.8e9 + (double)fed / SR); fed += m; } }

static void pgm(const char *f, const uint8_t *g, int h) { FILE *o = fopen(f, "wb"); if (!o) return; fprintf(o, "P5\n%d %d\n255\n", W, h); fwrite(g, W, (size_t)h, o); fclose(o); }

/* how like the original: correlation, best of a few points and lines to either side; from: the first line of it that should be here */
static double like(const uint8_t *g, int rows, const uint8_t *pic, int h, int from, int reach, int *dx, int *dy) {
  double best = -1;
  int bx = 0, by = 0;
  for (int pass = 0; pass < 2; pass++) for (int d = pass ? by : -3; d <= (pass ? by : 3); d++) for (int x = pass ? bx - 3 : -reach; x <= (pass ? bx + 3 : reach); x += pass ? 1 : 3) {
    double sa = 0, sb = 0, aa = 0, bb = 0, ab = 0, n = 0;
    for (int r = 6; r < rows - 6; r += pass ? 1 : reach > 60 ? 9 : 5) {
      int q = r + from + d;
      if (q < 0 || q >= h) continue;
      const uint8_t *u = g + (size_t)r * W, *v = pic + (size_t)q * W;
      for (int c = 64; c < W - 64; c += pass ? 1 : 3) { double a = u[(c + x + W) % W], b = v[c]; sa += a; sb += b; aa += a * a; bb += b * b; ab += a * b; n++; }
    }
    double c = n > 100 ? (ab - sa * sb / n) / sqrt((aa - sa * sa / n) * (bb - sb * sb / n) + 1e-9) : -1;
    if (c > best) { best = c; bx = x; by = d; }
  }
  if (dx) *dx = bx;
  if (dy) *dy = by;
  return best;
}
typedef struct { double c; int dx, dy, rows, n; const wf_chart *w; } mark;
/* c from second `cut` on, to the receiver */
static mark run_on(const cast *c, double cut) {
  long n;
  rng = 987654321;
  float *x = sound(c, 5, &n);
  long k = (long)(cut * SR);
  fresh();
  feed(x + k, n - k);
  free(x);
  mark m = { -1, 0, 0, 0, ngot, NULL };
  if (!ngot) return m;
  const wf_chart *w = got[ngot - 1];
  m.w = w; m.rows = w->rows;
  uint8_t *g = malloc((size_t)w->rows * W);
  wf_cut(w->g, w->rows, w->shift, w->slant, g);
  int from = cut > cast_pic_at(c) ? (int)((cut - cast_pic_at(c)) / cast_line(c)) : 0;
  m.c = like(g, w->rows, c->pic, c->h, from, cut > cast_pic_at(c) ? 905 : 60, &m.dx, &m.dy);
  if (getenv("KEEP")) { static int k_; char f[300]; snprintf(f, sizeof f, "%s/t%02d.pgm", getenv("KEEP"), k_++); pgm(f, g, w->rows); }
  free(g);
  return m;
}
/* OpenX6100's decoder on the same: rows it kept, and how like */
static uint8_t *xg;
static int xrows;
static wefax_decoder_t *xd;
static int xcont;
static void xrow(const uint8_t *r, unsigned w, unsigned n, void *u) { (void)n; (void)u; if ((xcont || wefax_decoder_auto_fax_confirmed(xd)) && xrows < 4000) { memcpy(xg + (size_t)xrows * W, r, w); xg[(size_t)xrows++ * W + w] = 255; } }
static int openx(const float *x, long n, int *stopped, float *slant) {      /* its dial is 400 Hz elsewhere: moved down here with a Hilbert filter */
  static float h[129];
  if (!h[65]) for (int i = 0; i < 129; i++) { int q = i - 64; h[i] = (float)(q & 1 ? 2 / (M_PI * q) * (0.54 + 0.46 * cos(M_PI * q / 64)) : 0); }
  if (!xg) xg = malloc(4000 * (size_t)W);
  xrows = 0; *stopped = 0; *slant = 0;
  xd = wefax_decoder_create();
  wefax_decoder_set_row_callback(xd, xrow, NULL);
  wefax_decoder_set_denoise(xd, true);
  wefax_decoder_set_mode(xd, xcont ? WEFAX_MODE_CONT : WEFAX_MODE_AUTO);
  for (long i = 129; i + 240 < n && !*stopped; i += 240) {
    float b[240];
    for (int k = 0; k < 240; k++) { double q = 0, p = 2 * M_PI * fmod(400.0 * (double)(i + k) / SR, 1); for (int j = 1; j < 129; j += 2) q += h[j] * x[i + k - j]; b[k] = (float)(x[i + k - 64] * cos(p) + q * sin(p)); }
    wefax_decoder_process(xd, b, 240);
    float se;
    wefax_decoder_slant_take(xd, slant, &se);
    if (!xcont && wefax_decoder_auto_stop_detected(xd)) *stopped = 1;
  }
  wefax_decoder_destroy(xd);
  return xrows;
}

static double arg(int c, char **v, const char *k, double d) { size_t n = strlen(k); for (int i = 0; i < c; i++) if (!strncmp(v[i], k, n) && v[i][n] == '=') return atof(v[i] + n + 1); return d; }

int main(int c, char **v) {
  if (c > 3 && !strcmp(v[1], "make")) {
    int rate = atoi(v[3]), up = rate / SR, times = (int)arg(c, v, "n", 1);
    FILE *f = fopen(v[2], "wb");
    if (!f) return 1;
    for (int t = 0; t < times; t++) {
      int h = (int)arg(c, v, "h", 600);
      uint8_t *g = chart(h, (int)arg(c, v, "kind", 0), (int)arg(c, v, "seed", 1) + t);
      cast k = { .pic = g, .h = h, .lpm = arg(c, v, "lpm", 0), .ioc = (int)arg(c, v, "ioc", 0), .snr = arg(c, v, "snr", 25), .off = arg(c, v, "off", 0), .ppm = arg(c, v, "ppm", 0), .paths = (int)arg(c, v, "paths", 1),
                 .doppler = arg(c, v, "doppler", 0.2), .start = arg(c, v, "start", 0), .phasing = arg(c, v, "phasing", 0), .stop = arg(c, v, "stop", 0), .lead = arg(c, v, "lead", 0) };
      long n;
      float *x = sound(&k, 0, &n);
      for (long i = (long)(arg(c, v, "cut", 0) * SR); i + 1 < n; i++) for (int u = 0; u < up; u++) { float s = x[i] + (x[i + 1] - x[i]) * (float)u / (float)up; fwrite(&s, 4, 1, f); }
      for (int i = 4; i < c; i++) if (!strncmp(v[i], "pic=", 4)) pgm(v[i] + 4, g, h);
      free(x); free(g);
    }
    return fclose(f);
  }
  if (c > 3 && !strcmp(v[1], "read")) {
    FILE *f = fopen(v[2], "rb");
    if (!f) return 1;
    double sh = c > 4 ? atof(v[4]) : 0;
    if (getenv("LPM")) S.lpm = atoi(getenv("LPM"));
    fresh();
    float b[256];
    size_t n;
    (void)sh;
    while ((n = fread(b, 4, 256, f)) > 0) {
      feed(b, (long)n);
      if (c > 5 && fed == 5 * 256 * 47) wf_now();
      if (getenv("LOOK") && fed % (47 * 256 * 5) == 0) { wf_state s; wf_status(&s); printf("%6.1f s: state %d tone %d %.1f dB off %.0f\n", (double)fed / SR, s.state, s.tone, s.db, s.off); }
    }
    printf("%d started, %d finished; the last began being drawn at %.1f s\n", starts, ngot, start_at);
    wf_end(1, 'k');
    for (int i = 0; i < ngot; i++) {
      const wf_chart *w = got[i];
      printf("%s: %c %d/%d, %d lines, shift %.0f, slant %.4f (sure %d), %.0f Hz off, end %c\n", w->id, w->how, w->lpm, w->ioc, w->rows, w->shift, w->slant, w->sure, w->off, w->end);
      uint8_t *g = malloc((size_t)w->rows * W);
      double sl = w->slant, se = w->shift, c0 = now(), sure = wf_straight(w->g, w->rows, 1, &sl, &se);
      printf("  afterwards: shift %.0f, slant %.4f, how sure %.2f, in %.0f ms\n", se, sl, sure, now() - c0);
      wf_cut(w->g, w->rows, se, sl, g);
      char t[600];
      snprintf(t, sizeof t, "%s/%d.pgm", v[3], i);
      pgm(t, g, w->rows);
      free(g);
    }
    return 0;
  }
  int quick = c > 1 && !strcmp(v[1], "quick"), H = quick ? 240 : 500, part = c > 2 ? atoi(v[2]) : 0;
  uint8_t *map = chart(H, 0, 1), *bare = chart(H, 1, 2), *sat = chart(H, 2, 3);
  char t[1200];

  if (part < 2) printf("how like the original, 1 = the same (OpenX6100's decoder, given the same sound)\n");
  static const double N[] = { 40, 20, 12, 8, 5, 2, 0.01 };
  if (part < 2) for (int fading = 0; fading < 2; fading++) for (int i = 0; i < 7; i++) {
    cast k = { .pic = map, .h = H, .snr = N[i], .paths = fading ? 2 : 1, .doppler = 0.3 };
    mark m = run_on(&k, 0);
    long n;
    rng = 987654321;
    float *x = sound(&k, 5, &n), sl;
    int st, xr = openx(x, n, &st, &sl);
    double xc = xr > 40 ? like(xg, xr, map, H, H - xr, 60, NULL, NULL) : -1;
    free(x);
    snprintf(I, sizeof I, "%.3f, %d of %d lines, %+d points, slant %.4f, %c%c, %.0f Hz   (%.3f, %d lines%s)", m.c, m.rows, H, m.dx, m.w ? m.w->slant : 0, m.w ? m.w->how : '-', m.w ? m.w->end : '-', m.w ? m.w->off : 0, xc, xr, st ? "" : ", no stop");
    int any = fading && N[i] < 5;              /* anything goes: only to see it */
    snprintf(t, sizeof t, "a map, %s%.0f dB%s", fading ? "fading, " : "", N[i], any ? " (not judged)" : "");
    ck(t, any || (m.n == 1 && (m.w->how == 's' || (fading && m.w->how == 'p')) && m.w->end == 't' && abs(m.rows - H) <= 6 && abs(m.dx) <= 6), I);
  }
  struct { const char *what; cast k; double cut, least; int lpm, ioc, how; } A[] = {
    { "120 lines a minute, IOC 288", { .ioc = 288 }, 0, 0.93, 120, 288, 's' },
    { "60 lines a minute", { .lpm = 60 }, 0, 0.95, 60, 576, 's' },
    { "90 lines a minute", { .lpm = 90 }, 0, 0.93, 90, 576, 's' },
    { "240 lines a minute", { .lpm = 240 }, 0, 0.8, 240, 576, 's' },
    { "240 lines a minute, IOC 288", { .lpm = 240, .ioc = 288 }, 0, 0.8, 240, 288, 's' },
    { "white phasing lines", { .white_phasing = 1 }, 0, 0.93, 120, 576, 's' },
    { "850 Hz between black and white", { .shift = 850 }, 0, 0.93, 120, 576, 's' },
    { "100 Hz off tune", { .off = 100 }, 0, 0.93, 120, 576, 's' },
    { "-150 Hz off tune, 8 dB", { .off = -150, .snr = 8 }, 0, 0.88, 120, 576, 's' },
    { "300 Hz off tune", { .off = 300 }, 0, 0.9, 120, 576, 's' },
    { "clock 100 ppm off", { .ppm = 100 }, 0, 0.93, 120, 576, 's' },
    { "clock -500 ppm off, 8 dB", { .ppm = -500, .snr = 8 }, 0, 0.88, 120, 576, 's' },
    { "clock 40 ppm off, fading, 10 dB", { .ppm = 40, .snr = 10, .paths = 2, .doppler = 0.3 }, 0, 0.5, 120, 576, 's' },
    { "slow deep fades of all of it, 15 dB", { .flat = 25, .depth = 20, .snr = 15 }, 0, 0.6, 120, 576, 's' },
    { "no start tone: by the phasing lines", { .start = -1 }, 0, 0.93, 120, 576, 'p' },
    { "tuned in during the phasing", { .snr = 15 }, 20, 0.93, 120, 576, 'p' },
    { "no phasing lines: by the start tone", { .phasing = -1 }, 0, 0.9, 120, 576, 's' },
    { "a hole of 3 s", { .hole_at = 80, .hole = 3 }, 0, 0.85, 120, 576, 's' },
  };
  if (!part || part == 2) for (size_t i = 0; i < sizeof A / sizeof *A; i++) {
    A[i].k.pic = map; A[i].k.h = H;
    if (!A[i].k.snr) A[i].k.snr = 25;
    mark m = run_on(&A[i].k, A[i].cut);
    double ppm = m.w ? m.w->slant / W * 1e6 : 0;
    snprintf(I, sizeof I, "%.3f, %d of %d lines, %+d points, %+d lines, %.1f ppm, %d/%d %c%c, %.0f Hz, %d in all", m.c, m.rows, H, m.dx, m.dy, ppm, m.w ? m.w->lpm : 0, m.w ? m.w->ioc : 0, m.w ? m.w->how : '-', m.w ? m.w->end : '-', m.w ? m.w->off : 0, m.n);
    ck(A[i].what, m.n == 1 && m.c >= A[i].least && m.w->lpm == A[i].lpm && m.w->ioc == A[i].ioc && (m.w->how == A[i].how || (A[i].k.paths && m.w->how == 'p')) && abs(m.rows - H) <= (A[i].k.phasing < 0 ? 12 : 6) && fabs(ppm - A[i].k.ppm) < 15 && (A[i].k.phasing < 0 || abs(m.dx) <= 6), I);
  }
  struct { const char *what; const uint8_t *g; cast k; double least; } J[] = {
    { "joined: a map", map, { .snr = 25 }, 0.9 }, { "joined: a map, 5 dB", map, { .snr = 5 }, 0.75 }, { "joined: a map, fading, 12 dB", map, { .snr = 12, .paths = 2, .doppler = 0.3 }, 0.45 },
    { "joined: a map, 150 Hz off tune", map, { .off = 150 }, 0.9 }, { "joined: a map, clock 200 ppm off", map, { .ppm = 200 }, 0.88 }, { "joined: a map, 60 lines, set", map, { .lpm = 60 }, 0.9 },
    { "joined: a map, 90 lines", map, { .lpm = 90 }, 0.9 }, { "joined: a map, 240 lines", map, { .lpm = 240 }, 0.75 },
    { "joined: a map without margins", bare, { .snr = 20 }, 0.75 }, { "joined: a satellite picture", sat, { .snr = 20 }, 0.85 },
  };
  if (!part || part == 3) for (size_t i = 0; i < sizeof J / sizeof *J; i++) {
    J[i].k.pic = J[i].g; J[i].k.h = H;
    if (!J[i].k.snr) J[i].k.snr = 25;
    double cut = cast_pic_at(&J[i].k) + 0.3 * H * cast_line(&J[i].k) + 0.21;
    S.lpm = J[i].k.lpm == 60 ? 60 : 0;
    mark m = run_on(&J[i].k, cut);
    S.lpm = 0;
    snprintf(I, sizeof I, "%.3f, %d of %.0f lines, %+d points, %+d lines, slant %.3f, sure %d, %d %c%c, %.0f Hz, seen after %.0f s, %d in all", m.c, m.rows, 0.7 * H, m.dx, m.dy, m.w ? m.w->slant : 0, m.w ? m.w->sure : 0, m.w ? m.w->lpm : 0, m.w ? m.w->how : '-', m.w ? m.w->end : '-', m.w ? m.w->off : 0, start_at, m.n);
    ck(J[i].what, m.n == 1 && m.c >= J[i].least - (quick && J[i].g == bare ? 0.3 : 0) && m.rows > 0.7 * H - 24 && m.rows < 0.7 * H + 4 && m.w->how == 'j' && (abs(m.dx) < 45 || J[i].g != map), I);
  }
  if (!part || part == 4) {
    uint8_t *g = malloc((size_t)W * H);
    memcpy(g, map, (size_t)W * H);
    for (int y = 80; y < 140; y++) for (int x = 200; x < 1500; x++) g[y * W + x] = x % 8 < 4 ? 0 : 255;
    cast k = { .pic = g, .h = H, .snr = 25 };
    mark m = run_on(&k, 0);
    snprintf(I, sizeof I, "%.3f, %d of %d lines, end %c", m.c, m.rows, H, m.w ? m.w->end : '-');
    long hn;
    float *hx = sound(&k, 5, &hn), hs;
    int ht, hr = openx(hx, hn, &ht, &hs);
    snprintf(I + strlen(I), sizeof I - strlen(I), "   (OpenX6100: %d lines%s)", hr, ht ? ", stopped" : "");
    free(hx);
    ck("hatching at the stop tone's pitch", m.n == 1 && m.rows == H, I);
    /* the cleaning network */
    struct { const char *what; const uint8_t *g; double snr; } C[] = { { "cleaned: a map, 5 dB", map, 5 }, { "cleaned: a map, 25 dB", map, 25 }, { "cleaned: a satellite picture, 10 dB", sat, 10 }, { "cleaned: a satellite picture, 25 dB", sat, 25 } };
    for (int i = 0; i < 4; i++) {
      k = (cast){ .pic = C[i].g, .h = H, .snr = C[i].snr };
      m = run_on(&k, 0);
      uint8_t *cl = malloc((size_t)W * (size_t)H);
      int hh = m.w && m.w->rows < H ? m.w->rows : H;
      if (m.w) wf_cut(m.w->g, hh, m.w->shift, m.w->slant, cl);
      double before = like(cl, hh, C[i].g, H, 0, 5, NULL, NULL), c0 = now();
      int bad = !m.w || wf_clean(cl, W, hh, 4);
      double took = (now() - c0) / 1000, after = like(cl, hh, C[i].g, H, 0, 5, NULL, NULL);
      snprintf(I, sizeof I, "%.3f before, %.3f after; %d lines in %.1f s on 4 threads", before, after, hh, took);
      ck(C[i].what, !bad && after > before - (i ? 0.05 : 0), I);
      free(cl);
    }
    /* two charts, the first one's stop tone and the next one's start tone lost or not */
    for (int lost = 0; lost < 2; lost++) {
      cast a = { .pic = map, .h = H, .snr = 20, .stop = lost ? -1 : 0 }, b = { .pic = bare, .h = H, .snr = 20 };
      long na, nb;
      float *x = sound(&a, 0, &na), *y = sound(&b, 5, &nb);
      fresh(); feed(x, na); feed(y, nb);
      int ok = ngot == 2 && got[0]->end == (lost ? 'n' : 't') && abs(got[1]->rows - H) < 5;
      snprintf(I, sizeof I, "%d kept: %d lines %c, %d lines %c", ngot, ngot ? got[0]->rows : 0, ngot ? got[0]->end : '-', ngot > 1 ? got[1]->rows : 0, ngot > 1 ? got[1]->end : '-');
      ck(lost ? "two charts, no stop tone between: both kept" : "two charts one after another", ok, I);
      free(x); free(y);
    }
    /* the signal goes; and by hand */
    cast c1 = { .pic = map, .h = H, .snr = 15, .stop = -1, .tail = -1 };
    long n;
    float *x = sound(&c1, 60, &n);
    fresh(); feed(x, n);
    snprintf(I, sizeof I, "%d kept, %d lines, end %c", ngot, ngot ? got[0]->rows : 0, ngot ? got[0]->end : '-');
    ck("the signal goes: ended by itself", ngot == 1 && got[0]->end == 'g' && abs(got[0]->rows - H) < 12, I);
    long half = (long)((cast_pic_at(&c1) + H * 0.25) * SR);
    fresh(); feed(x, half); wf_end(1, 'k'); feed(x + half, n - half);
    snprintf(I, sizeof I, "%d kept, %d lines, %d started", ngot, ngot ? got[0]->rows : 0, starts);
    ck("ended by hand half way: the rest isn't another", ngot == 1 && abs(got[0]->rows - H / 2) < 3 && starts == 1, I);
    fresh(); feed(x, half); wf_end(0, 'k');
    snprintf(I, sizeof I, "%d kept, %d forgotten", ngot, gones);
    ck("dropped half way", ngot == 0 && gones == 1, I);
    for (int i = 0; i < 2; i++) {                 /* in the start tone, in the phasing */
      long m = (long)((i ? 20 : 6.5) * SR);
      wf_state b, e;
      fresh(); feed(x, m); wf_status(&b); wf_end(0, 'k'); feed(x + m, n - m); wf_status(&e); int none = starts; feed(x, n);
      snprintf(I, sizeof I, "state %d, then %d started; %d kept of the next, how %c", b.state, none, ngot, ngot ? got[0]->how : '-');
      ck(i ? "not a chart, said in the phasing" : "not a chart, said in the start tone", b.state == 1 + i && !none && e.state == 0 && starts == 1 && ngot == 1 && got[0]->how == 's', I);
    }
    wf_set q = S; q.join = 0; q.start = 0;
    fresh(); wf_setup(&q); feed(x, half); int early = starts; wf_now(); feed(x + half, n - half);
    snprintf(I, sizeof I, "%d by itself; then %d kept, %d lines, how %c", early, ngot, ngot ? got[0]->rows : 0, ngot ? got[0]->how : '-');
    ck("everything by itself switched off: only by hand", early == 0 && ngot == 1 && got[0]->how == 'n' && abs(got[0]->rows - H / 2 - 24) < 14, I);
    free(x);
    float z[256];
    fresh(); wf_setup(&q);
    for (int i = 0; i < 300; i++) { for (int j = 0; j < 256; j++) z[j] = (float)(0.1 * gauss()); feed(z, 256); }
    wf_now();
    for (int i = 0; i < 1000; i++) { for (int j = 0; j < 256; j++) z[j] = (float)(0.1 * gauss()); feed(z, 256); }
    wf_state st;
    wf_status(&st);
    snprintf(I, sizeof I, "state %d, %d lines", st.state, st.c ? st.c->rows : 0);
    ck("by hand with nothing there: it draws the noise", st.state == 3 && st.c->rows > 30, I);
    free(g);
  }
  int mins = quick ? 3 : 12;
  if (!part || part == 5) for (int w = 0; w < OTHERS; w++) {
    float x[256];
    fresh();
    double t0 = now();
    for (long i = 0; i < (long)mins * 60 * SR; i += 256) { for (int k = 0; k < 256; k++) x[k] = (float)other(w, i + k); feed(x, 256); }
    wf_end(1, 'k');
    long n = 0;
    for (int i = 0; i < ngot; i++) n += got[i]->rows;
    snprintf(I, sizeof I, "%d started, %d kept with %ld lines (%c %d); %.1f ms a second of sound", starts, ngot, n, ngot ? got[0]->how : '-', ngot ? got[0]->lpm : 0, (now() - t0) / (mins * 60));
    snprintf(t, sizeof t, "%d minutes of %s", mins, OTHER[w]);
    ck(t, starts == 0, I);
  }
  free(map); free(bare); free(sat);
  printf("WeFax: %d/%d\n", tests - fails, tests);
  return fails != 0;
}
