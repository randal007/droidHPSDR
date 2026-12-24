/*
 * dsc_test.c — how well the DSC receiver (android/native/apps/dsc/dsc_rx.c) hears, without a radio: made-up calls of ten kinds (dsc_sig.h)
 * through noise, fading, wrong frequencies and clocks, static, a carrier or another call beside it; and what it makes of ten
 * minutes and more of noise, Morse, RTTY, NAVTEX and speech-like sound: nothing. GPL v3 or later.
 *   dsc_test [calls in each case: 200]        exits 1 when something is worse than it should be
 */
#include "dsc_sig.h"
#include "dsc_rx.h"
#include <sys/wait.h>
#include <unistd.h>

#define FS 12000
typedef struct { int right, wrong, part, bad_part, extra; double secs; } score;
static const call *want;
static score S;
static int heard;
static void on(const dsc_heard *h, void *u) {
  (void)u;
  int same = h->n == want->n, bad = 0;
  for (int i = 0; i < h->n && i < want->n; i++) if (h->sym[i] != want->sym[i]) { same = 0; bad |= h->sym[i] >= 0; }
  if (heard++) S.extra++;
  if (h->verified) { if (same) S.right++; else S.wrong++; }
  else { S.part++; S.bad_part += bad; }
}
static void run(dsc_rx *r, float *x, int n, double t) { for (int i = 0; i + 480 <= n; i += 480) dsc_rx_feed(r, x + i, 480, t + i / 12000.0, on, NULL); }

enum { PLAIN, CRASH, CARRIER, NEXT, LATE, CLIP, LEVEL };
typedef struct { const char *name; double snr; way w; int dots, what; double a, b; int least; } cond;
static const cond C[] = {
  { "+10 dB", 10, {0}, 200, 0, 0, 0, 99 }, { "0 dB", 0, {0}, 200, 0, 0, 0, 99 }, { "-4 dB", -4, {0}, 200, 0, 0, 0, 99 }, { "-6 dB", -6, {0}, 200, 0, 0, 0, 98 }, { "-7 dB", -7, {0}, 200, 0, 0, 0, 90 },
  { "-8 dB", -8, {0}, 200, 0, 0, 0, 45 }, { "-9 dB", -9, {0}, 200, 0, 0, 0, 0 }, { "0 dB, short dots", 0, {0}, 20, 0, 0, 0, 99 }, { "-6 dB, short dots", -6, {0}, 20, 0, 0, 0, 98 },
  { "-4 dB, 10 Hz off", -4, { .off = 10 }, 200, 0, 0, 0, 98 }, { "-4 dB, 35 Hz off", -4, { .off = 35 }, 200, 0, 0, 0, 98 }, { "-4 dB, -70 Hz off", -4, { .off = -70 }, 200, 0, 0, 0, 97 },
  { "-4 dB, clock +100 ppm", -4, { .ppm = 100 }, 200, 0, 0, 0, 98 }, { "-4 dB, clock -300 ppm", -4, { .ppm = -300 }, 200, 0, 0, 0, 98 }, { "-4 dB, clock 1000 ppm", -4, { .ppm = 1000 }, 200, 0, 0, 0, 95 },
  { "fading, good, 10 dB", 10, { .doppler = .1, .delay = .5 }, 200, 0, 0, 0, 97 }, { "fading, good, 0 dB", 0, { .doppler = .1, .delay = .5 }, 200, 0, 0, 0, 70 },
  { "fading, moderate, 10 dB", 10, { .doppler = .5, .delay = 1 }, 200, 0, 0, 0, 98 }, { "fading, moderate, 0 dB", 0, { .doppler = .5, .delay = 1 }, 200, 0, 0, 0, 90 },
  { "fading, poor, 10 dB", 10, { .doppler = 1, .delay = 2 }, 200, 0, 0, 0, 98 }, { "fading, poor, 0 dB", 0, { .doppler = 1, .delay = 2 }, 200, 0, 0, 0, 90 }, { "flutter, 10 dB", 10, { .doppler = 5, .delay = 1 }, 200, 0, 0, 0, 97 },
  { "static, 2 crashes/s, 30 dB", 0, {0}, 200, CRASH, 2, 30, 90 }, { "static, 5 crashes/s, 20 dB", 0, {0}, 200, CRASH, 5, 20, 80 },
  { "carrier 20 dB up, 250 Hz off", 0, {0}, 200, CARRIER, 250, 20, 60 }, { "carrier 30 dB up, 400 Hz off", 0, {0}, 200, CARRIER, 400, 30, 95 }, { "carrier 0 dB, between them", 0, {0}, 200, CARRIER, 0, 0, 0 },
  { "carrier -6 dB, on a tone", 0, {0}, 200, CARRIER, 85, -6, 0 },
  { "the next channel 20 dB up", 0, {0}, 200, NEXT, 500, 20, 97 }, { "two calls, one after another", 0, {0}, 200, LATE, 0, 0, 97 }, { "clipped", 10, {0}, 200, CLIP, 0, 0, 97 }, { "very faint sound", 0, {0}, 200, LEVEL, 1e-6, 0, 99 }, { "very loud sound", 0, {0}, 200, LEVEL, 1e4, 0, 99 },
};
#define CASES (int)(sizeof C / sizeof *C)

static score one(const cond *c, int k, int calls) {
  S = (score){ 0 };
  for (int s = 0; s < calls; s++) {
    seed(s * 7 + k * 1000);
    call q = make_call(s % 10), other = make_call(1);
    want = &q;
    heard = 0;
    bits b = code_call(&q, c->dots), o = code_call(&other, 200);
    int n = FS * 14, len;
    float *x = calloc((size_t)n, sizeof *x);
    add_noise(x, n, pow(10, -c->snr / 20));
    len = add_call(x, n, FS + urand() * 300, &b, 1000, 1, &c->w);
    double nr = pow(10, -c->snr / 20) * sqrt(6000 / 2500.0);
    if (c->what == CRASH) for (int i = 0; i < (int)(c->a * 14); i++) { int at = pick(n), m = 120 + pick(1200); for (int j = 0; j < m && at + j < n; j++) x[at + j] += (float)(gauss() * nr * pow(10, c->b / 20) * exp(-3.0 * j / m)); }
    if (c->what == CARRIER) { double p = 0; for (int i = 0; i < n; i++) { p += 2 * M_PI * (1000 + c->a) / FS; x[i] += (float)(M_SQRT2 * pow(10, c->b / 20) * sin(p)); } }
    if (c->what == NEXT) { way w = { 0 }; add_call(x, n, FS * 1.5, &o, 1000 + c->a, pow(10, c->b / 20), &w); }
    if (c->what == CLIP) for (int i = 0; i < n; i++) x[i] = x[i] > 0.5f ? 0.5f : x[i] < -0.5f ? -0.5f : x[i];
    for (int i = 0; i < n; i++) x[i] *= c->what == LEVEL ? (float)c->a : 0.1f;
    dsc_rx *r = dsc_rx_new(1000);
    run(r, x, n, 0);
    if (c->what == LATE) {                     /* straight on, another */
      q = other;
      heard = 0;
      memset(x, 0, sizeof *x * (size_t)n);
      add_noise(x, n, 1);
      way w = { 0 };
      add_call(x, n, 200, &o, 1000, 1, &w);
      (void)len;
      for (int i = 0; i < n; i++) x[i] *= 0.1f;
      run(r, x, n, 14);
    }
    dsc_rx_free(r);
    free(x);
  }
  if (c->what == LATE) S.right /= 2;
  return S;
}

/* ---- what isn't DSC ---- */
static void fsk(float *x, int n, double centre, double shift, double baud, double amp) {
  double ph = 0, t = 0;
  int bit = 0;
  for (int i = 0; i < n; i++) {
    t += baud / FS;
    if (t >= 1) { t -= 1; bit = pick(2); }
    ph += 2 * M_PI * (centre + (bit ? -shift : shift) / 2) / FS;
    x[i] += (float)(amp * M_SQRT2 * sin(ph));
  }
}
static void morse(float *x, int n, double hz, double wpm, double amp) {
  int dit = (int)(1.2 / wpm * FS), i = 0;
  double e = 0;
  while (i < n) {
    int on_ = pick(2) ? dit : 3 * dit, off = pick(4) ? dit : pick(3) ? 3 * dit : 7 * dit;
    for (int j = 0; j < on_ + off && i < n; j++, i++) { e += ((j < on_) - e) * 0.02; x[i] += (float)(amp * M_SQRT2 * e * sin(2 * M_PI * hz * i / FS)); }
  }
}
static void talk(float *x, int n, double amp) {                /* buzz through three moving resonances, in syllables */
  double y[3][2] = { { 0 } }, f[3] = { 500, 1500, 2500 }, p = 0, f0 = 120, e = 0, on_ = 1;
  for (int i = 0; i < n; i++) {
    if (i % 1500 == 0) { f[0] = 250 + 600 * urand(); f[1] = 800 + 1400 * urand(); f[2] = 2200 + 800 * urand(); f0 = 90 + 120 * urand(); on_ = pick(4) ? 1 : 0; }
    p += f0 / FS;
    double in = on_ && p >= 1 ? 20 : 0.1 * gauss() * on_, s = 0;
    if (p >= 1) p -= 1;
    e += (on_ - e) * 0.002;
    for (int k = 0; k < 3; k++) { double r = 0.985, v = in + 2 * r * cos(2 * M_PI * f[k] / FS) * y[k][0] - r * r * y[k][1]; y[k][1] = y[k][0]; y[k][0] = v; s += v; }
    x[i] += (float)(amp * 0.05 * e * s);
  }
}
static const struct { const char *name; int what; double mins; } F[] = { { "noise", 0, 240 }, { "RTTY 45, 170 Hz", 1, 40 }, { "NAVTEX and the like, 100 baud 170 Hz", 2, 60 }, { "Morse on it", 3, 40 }, { "Morse, both tones", 4, 40 }, { "speech-like", 5, 60 }, { "a carrier", 6, 30 }, { "dots only", 7, 20 }, { "static", 8, 40 } };
#define FALSES (int)(sizeof F / sizeof *F)
static score quiet(int k) {
  static const call none = { .n = 0 };
  want = &none;
  S = (score){ 0 };
  dsc_rx *r = dsc_rx_new(1000);
  int n = FS * 60, busy = 0;
  float *x = malloc(sizeof *x * (size_t)n);
  for (int m = 0; m < F[k].mins; m++) {
    seed(9000 + 500 * k + m);
    heard = 0;
    memset(x, 0, sizeof *x * (size_t)n);
    add_noise(x, n, F[k].what ? 0.1 : 1);
    double a = 1;
    switch (F[k].what) {
      case 1: fsk(x, n, 1000 + 40 * (urand() - .5), 170, 45.45, a); break;
      case 2: fsk(x, n, 1000 + 40 * (urand() - .5), 170, 100, a); break;
      case 3: morse(x, n, 915 + pick(171), 12 + pick(25), a); break;
      case 4: morse(x, n, 915, 50, a); morse(x, n, 1085, 48, a); break;
      case 5: talk(x, n, a); break;
      case 6: for (int i = 0; i < n; i++) x[i] += (float)(1.4 * sin(2 * M_PI * (900 + 10 * (m % 20)) * i / FS)); break;
      case 7: { double p = 0; for (int i = 0; i < n; i++) { p += 2 * M_PI * (1000 + (i / 120 & 1 ? 85 : -85)) / FS; x[i] += (float)(1.4 * sin(p)); } break; }
      case 8: for (int i = 0; i < 600; i++) { int at = pick(n), l = 100 + pick(3000); for (int j = 0; j < l && at + j < n; j++) x[at + j] += (float)(gauss() * 10 * exp(-3.0 * j / l)); } break;
    }
    for (int i = 0; i + 480 <= n; i += 480) { dsc_rx_feed(r, x + i, 480, m * 60 + i / 12000.0, on, NULL); busy += dsc_rx_busy(r); }
  }
  dsc_rx_free(r);
  free(x);
  S.secs = busy * 0.04;
  return S;
}

/* make FILE SECONDS AT:HZ:AMP:sym,sym,... ...: calls as a band for tools/apps/band.c, 48 kHz float (the error check is worked out here) */
static int make(int argc, char **argv) {
  int n = atoi(argv[3]) * 12000;
  float *x = calloc((size_t)n + 1, sizeof *x);
  way w = { 0 };
  for (int i = 4; i < argc; i++) {
    double at, hz, amp;
    int k = 0;
    call c = { .n = 0 };
    if (sscanf(argv[i], "%lf:%lf:%lf:%n", &at, &hz, &amp, &k) < 3 || !k) return 1;
    int end = 0;
    for (char *p = argv[i] + k, *e; *p && c.n < 37; p = *e ? e + 1 : e) { end = (int)strtol(p, &e, 10); if (e == p) return 1; if (*e) put_(&c, end); }
    end_(&c, end);
    bits b = code_call(&c, 200);
    add_call(x, n, at * 12000, &b, hz, amp, &w);
  }
  FILE *f = fopen(argv[2], "wb");
  if (!f) return 1;
  for (int i = 0; i < n; i++) for (int k = 0; k < 4; k++) { float v = x[i] + (x[i + 1] - x[i]) * (float)k / 4; fwrite(&v, 4, 1, f); }
  free(x);
  return fclose(f) != 0;
}

int main(int argc, char **argv) {
  if (argc > 4 && !strcmp(argv[1], "make")) return make(argc, argv);
  int calls = argc > 1 ? atoi(argv[1]) : 200, bad = 0, all = CASES + FALSES, next = 0;
  int (*pipes)[2] = calloc((size_t)all, sizeof *pipes);
  long cpus = sysconf(_SC_NPROCESSORS_ONLN), run_ = 0;
  for (; next < all; next++) {
    if (pipe(pipes[next])) return 1;
    if (run_ >= cpus) { wait(NULL); run_--; }
    if (!fork()) { score s = next < CASES ? one(&C[next], next, calls) : quiet(next - CASES); if (write(pipes[next][1], &s, sizeof s)) {} _exit(0); }
    run_++;
  }
  printf("%d calls each; dB: in 2500 Hz\n%-32s %7s %6s %18s\n", calls, "", "right", "wrong", "in part (mistaken)");
  for (int i = 0; i < all; i++) {
    score s = { 0 };
    if (read(pipes[i][0], &s, sizeof s) != sizeof s) return 1;
    if (i < CASES) {
      int pc = 100 * s.right / calls, no = pc < C[i].least || s.wrong > 1 + calls / 300;
      printf("%-32s %6d%% %6d %10d (%d)%s%s\n", C[i].name, pc, s.wrong, s.part, s.bad_part, s.extra ? "  twice!" : "", no ? "  WORSE THAN IT SHOULD BE" : "");
      bad |= no;
    } else {
      int no = s.right + s.wrong > 0 || s.part > 1;
      printf("%-38s %3.0f min: %d calls, %d in part; busy %.0f s%s\n", F[i - CASES].name, F[i - CASES].mins, s.right + s.wrong, s.part, s.secs, no ? "  WORSE THAN IT SHOULD BE" : "");
      bad |= no;
    }
  }
  free(pipes);
  return bad;
}
