/*
 * finder_test.c — the mode finder (apps/finder/finder.c) on made-up bands: is every signal named, and right, and is nothing named that
 * isn't there? finder_test [quick] [VOICE.f32: 48 kHz mono speech, for the voice test]. GPL v3 or later.
 */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "finder_wide.h"

extern float fnd_best[12];
static int bad, checks;
static void ck(const char *n, int ok, const char *info) { checks++; if (!ok) bad++; printf("%s %s   [%s]\n", ok ? "PASS" : "FAIL", n, info); fflush(stdout); }
static uint64_t rs = 88172645463325252ull;
static uint32_t rnd(void) { rs ^= rs << 13; rs ^= rs >> 7; rs ^= rs << 17; return (uint32_t)(rs >> 32); }
static double uni(void) { return (rnd() + 0.5) / 4294967296.0; }

static int fs = 192000;
static double hz0 = 14080000;                  /* the middle */
static float *iq;                              /* the band */
static long total;
static void band(double secs, double noise) {  /* noise 1 = RMS 1 in 2500 Hz, I and Q together */
  total = (long)(secs * fs);
  iq = realloc(iq, (size_t)total * 2 * sizeof(float));
  double g = noise * sqrt(fs / 2500.0 / 2);
  for (long i = 0; i < total; i++) { double r = sqrt(-2 * log(uni())) * g, p = 2 * M_PI * uni(); iq[2 * i] = (float)(r * cos(p)); iq[2 * i + 1] = (float)(r * sin(p)); }
}
/* a signal: its phase and level sample by sample. db: over the noise in 2500 Hz */
typedef struct { double ph, w0, a, lev, fade, fph; } osc;
static osc start(double hz, double db) { return (osc){ 2 * M_PI * uni(), 2 * M_PI * (hz - hz0) / fs, pow(10, db / 20), 0, 0, 6.28 * uni() }; }
static int fading;
static inline void put(osc *o, long i, double df, double re) {
  double g = o->a * re;
  if (fading) g *= 0.55 + 0.45 * sin(o->fph + i * 2 * M_PI * 0.17 / fs);
  o->ph += o->w0 + 2 * M_PI * df / fs;
  iq[2 * i] += (float)(g * cos(o->ph)); iq[2 * i + 1] += (float)(g * sin(o->ph));
}
static void fsk(double hz, double db, const int *tone, int n, double sym, double space, double t0) {   /* one over */
  osc o = start(hz, db);
  long a = (long)(t0 * fs);
  double f = tone[0] * space;
  long len = (long)(n * sym * fs);
  for (long i = 0; i < len; i++) { if (a + i < 0 || a + i >= total) continue; double want = tone[(int)(i / (sym * fs)) < n ? (int)(i / (sym * fs)) : n - 1] * space; f += (want - f) / (sym * fs * 0.06); put(&o, a + i, f, 1); }
}
static void ft8(double hz, double db, double t0, int js8) {
  static const int C[3][3][7] = { { { 3, 1, 4, 0, 6, 5, 2 }, { 3, 1, 4, 0, 6, 5, 2 }, { 3, 1, 4, 0, 6, 5, 2 } }, { { 4, 2, 5, 6, 1, 3, 0 }, { 4, 2, 5, 6, 1, 3, 0 }, { 4, 2, 5, 6, 1, 3, 0 } },
    { { 0, 6, 2, 3, 5, 4, 1 }, { 1, 5, 0, 2, 3, 6, 4 }, { 2, 5, 0, 6, 4, 1, 3 } } };
  static const double SY[5] = { 0.16, 0.16, 0.1, 0.05, 0.32 };
  int t[79], c = js8 < 2 ? js8 : 2;
  for (int i = 0; i < 79; i++) t[i] = (int)(rnd() % 8);
  for (int b = 0; b < 3; b++) for (int i = 0; i < 7; i++) t[36 * b + i] = C[c][b][i];
  fsk(hz, db, t, 79, SY[js8], 1 / SY[js8], t0);
}
static void ft4(double hz, double db, double t0, double sy) {
  static const int C[4][4] = { { 0, 1, 3, 2 }, { 1, 0, 2, 3 }, { 2, 3, 1, 0 }, { 3, 2, 0, 1 } };
  int t[103];
  for (int i = 0; i < 103; i++) t[i] = (int)(rnd() % 4);
  for (int b = 0; b < 4; b++) for (int i = 0; i < 4; i++) t[33 * b + i] = C[b][i];
  fsk(hz, db, t, 103, sy, 1 / sy, t0);
}
static void pskmod(double hz, double db, double baud) {       /* its text is as good as chance; every tenth second it idles */
  osc o = start(hz, db);
  double n = fs / baud, sign = 1, next = -1;
  long sym = -1; int zeros = 0;
  for (long i = 0; i < total; i++) {
    long s = (long)(i / n);
    if (s != sym) { sym = s; sign = next; int bit = (rnd() & 1) && !((long)(s / baud) % 10 == 9); if (zeros >= 2 && !((long)(s / baud) % 10 == 9)) bit = 1; zeros = bit ? 0 : zeros + 1; next = bit ? sign : -sign; }
    double t = i / n - s;
    put(&o, i, 0, sign == next ? sign : sign * cos(M_PI * t));
  }
}
static void rttymod(double hz, double db, double baud, double shift) {
  osc o = start(hz, db);
  double bit = fs / baud, f = shift / 2; int c = 0; double at = 0;
  for (long i = 0; i < total; i++) {
    if (i - at >= 7.5 * bit) { at += 7.5 * bit; c = (int)(rnd() & 31); }
    int b = (int)((i - at) / bit), mark = b == 0 ? 0 : b <= 5 ? (c >> (b - 1)) & 1 : 1;
    f += ((mark ? shift / 2 : -shift / 2) - f) / (bit * 0.04);
    put(&o, i, f, 1);
  }
}
static void cw(double hz, double db, double wpm, double sloppy) {
  static const char *M[] = { ".-", "-...", "-.-.", "-..", ".", "..-.", "--.", "....", "..", ".---", "-.-", ".-..", "--", "-.", "---", ".--.", "--.-", ".-.", "...", "-", "..-", "...-", ".--", "-..-", "-.--", "--..", ".----", "..---", "-----", "....." };
  osc o = start(hz, db);
  double dot = 1.2 / wpm * fs, lev = 0;
  long i = 0;
  while (i < total) {
    int word = 2 + (int)(rnd() % 5);
    for (int l = 0; l < word && i < total; l++) {
      for (const char *m = M[rnd() % 30]; *m && i < total; m++) {
        long on = (long)(dot * (*m == '-' ? 3 : 1) * (1 + sloppy * (uni() - .5))), off = (long)(dot * (1 + sloppy * (uni() - .5)));
        for (long k = 0; k < on + off && i < total; k++, i++) { lev += ((k < on) - lev) / (0.004 * fs); put(&o, i, 0, lev); }
      }
      for (long k = 0; k < (long)(2 * dot) && i < total; k++, i++) { lev += -lev / (0.004 * fs); put(&o, i, 0, lev); }
    }
    for (long k = 0; k < (long)(4 * dot) && i < total; k++, i++) { lev += -lev / (0.004 * fs); put(&o, i, 0, lev); }
  }
}
static void mfsk(double hz, double db, int tones, double sym, double space, int steps) {     /* hz: the middle; steps: each is that many on from the last, 2 at least */
  osc o = start(hz, db); long s = -1; int t = 0;
  for (long i = 0; i < total; i++) { long q = (long)(i / (sym * fs)); if (q != s) { s = q; t = steps ? (t + 2 + (int)(rnd() % 16)) % tones : (int)(rnd() % (unsigned)tones); } put(&o, i, (t - (tones - 1) / 2.0) * space, 1); }
}
static void hellmod(double hz, double db) {    /* letters of chance: seven columns of seven dots, the outer ones blank */
  osc o = start(hz, db); long s = -1; double lev = 0; uint32_t c = 0;
  for (long i = 0; i < total; i++) {
    long q = (long)(i * 122.5 / fs); if (q / 49 != s) { s = q / 49; c = rnd() | rnd(); }
    int col = (int)(q % 49) / 7, row = (int)(q % 7), on = col >= 1 && col <= 5 && row >= 1 && row <= 5 && (c >> ((col - 1) * 5 + row - 1) & 1);
    lev += (on - lev) / (0.0015 * fs); put(&o, i, 0, lev);
  }
}
static void carrier(double hz, double db, double am) { osc o = start(hz, db); double x = 0; for (long i = 0; i < total; i++) { x += (uni() - .5) * 0.02 - x * 0.002; put(&o, i, 0, 1 + am * x * 8); } }
static float *vo; static long vn;
static void voice(double hz, double db) {      /* speech in upper sideband on hz: a single-sideband signal by a long Hilbert filter */
  if (!vn) return;
  double p = 0; for (long i = 0; i < vn; i++) p += vo[i] * vo[i];
  double g = pow(10, db / 20) / sqrt(p / (double)vn), w = 2 * M_PI * (hz - hz0) / fs; int M = fs / 48000;
  enum { H = 255 }; float h[H]; for (int k = 0; k < H; k++) { int j = k - H / 2; h[k] = j & 1 ? (float)(2 / (M_PI * j) * (0.54 + 0.46 * cos(2 * M_PI * j / H))) : 0; }
  double r0 = 0, q0 = 0;
  for (long i = 0; i * M < total; i++) {
    long c = (i + H) % vn; double q = 0; for (int k = 0; k < H; k++) q += h[k] * vo[(c - k + H / 2 + vn) % vn];
    double r = vo[c];
    for (int j = 0; j < M && i * M + j < total; j++) { double a = (j + 1.0) / M, x = g * (r0 + (r - r0) * a), y = g * (q0 + (q - q0) * a), ph = w * (double)(i * M + j); iq[2 * (i * M + j)] += (float)(x * cos(ph) - y * sin(ph)); iq[2 * (i * M + j) + 1] += (float)(x * sin(ph) + y * cos(ph)); }
    r0 = r; q0 = q;
  }
}

/* OFDM: Nc carriers R Hz apart, each symbol with its last guard seconds sent first */
static void ofdmmod(double hz, double db, int nc, double R, double guard, double on, double every) {
  double T = 1 / R + guard, amp = pow(10, db / 20) / sqrt(nc), ph[100] = { 0 }; long s = -1;
  for (long i = 0; i < total; i++) {
    double t = (double)i / fs; if (every > 0 && fmod(t, every) > on) continue;
    long q = (long)(t / T); if (q != s) { s = q; for (int c = 0; c < nc; c++) ph[c] = M_PI / 2 * (rnd() & 3); }
    double u = t - q * T - guard, x = 0, y = 0;
    for (int c = 0; c < nc; c++) { double p = 2 * M_PI * (c - (nc - 1) / 2.0) * R * u + ph[c]; x += cos(p); y += sin(p); }
    double w = fmod((hz - hz0) * t, 1) * 2 * M_PI, C = cos(w), S = sin(w);
    iq[2 * i] += (float)(amp * (x * C - y * S)); iq[2 * i + 1] += (float)(amp * (x * S + y * C));
  }
}
static void hopmod(double hz, double db, double wide, double on, double every) {   /* VARA's control frames */
  osc o = start(hz, db); long s = -1; int k = 0, half = (int)(wide / 2 / 23.4375);
  for (long i = 0; i < total; i++) { double t = (double)i / fs; int up = fmod(t, every) < on; long q = (long)(fmod(t, every) * 48000 / 2048) + (long)(t / every) * 1000; if (q != s) { s = q; k = (int)(rnd() % (unsigned)(2 * half + 1)) - half; } put(&o, i, k * 23.4375, up); }
}
static const uint8_t WS[162] = { 1,1,0,0,0,0,0,0,1,0,0,0,1,1,1,0,0,0,1,0,0,1,0,1,1,1,1,0,0,0,0,0,0,0,1,0,0,1,0,1,0,0,0,0,0,0,1,0,1,1,0,0,1,1,0,1,0,0,0,1,1,0,1,0,0,0,0,1,1,0,1,0,1,0,1,0,1,0,0,1,0,0,1,0,
  1,1,0,0,0,1,1,0,1,0,1,0,0,0,1,0,0,0,0,0,1,0,0,1,0,0,1,1,1,0,1,1,0,0,1,1,0,1,0,0,0,1,1,1,0,0,0,0,0,1,0,1,0,0,1,1,0,0,0,0,0,0,0,1,1,0,1,0,1,1,0,0,0,1,1,0,0,0 };
static double utc0;                            /* the band's beginning, seconds of the day; 0 = not told */
static void wspr(double hz, double db) { int t[162]; for (int i = 0; i < 162; i++) t[i] = WS[i] + 2 * (int)(rnd() & 1); fsk(hz, db, t, 162, 8192 / 12000., 12000 / 8192., 1.3 - fmod(utc0, 120)); }
static void jtty(double hz, double db, double t0, int frames) { static const int S[13] = { 0, 2, 2, 3, 0, 0, 3, 2, 1, 3, 1, 2, 0 }; int t[59 * 8]; for (int i = 0; i < 59 * frames; i++) t[i] = i % 59 < 13 ? S[i % 59] : (int)(rnd() & 3); fsk(hz, db, t, 59 * frames, .032, 31.25, t0); }
/* the burst of fldigi's Olivia 8/250 (69) as its own Encode() makes it; hz: the middle */
static void rsid(double hz, double db, int id, double t0) {
  static const int SQ1[12] = { 2, 4, 8, 9, 11, 15, 7, 14, 5, 10, 13, 3 };
  int w[15] = { id >> 8, id >> 4 & 15, id & 15 };
  for (int i = 0; i < 12; i++) { for (int j = 14; j >= 0; j--) { int a = w[j], b = SQ1[i], p = 0; for (int k = 0; k < 4; k++) { if (b >> k & 1) p ^= a << k; } for (int k = 7; k > 3; k--) if (p >> k & 1) p ^= 0x19 << (k - 4); w[j] = (j ? w[j - 1] : 0) ^ p; } }
  fsk(hz - 7.5 * 11025 / 1024, db, w, 15, 1024 / 11025., 11025 / 1024., t0);
}
static void sstvmod(double hz, double db, double line, double sync) {              /* hz: the dial, upper sideband; a picture of chance */
  osc o = start(hz, db); double f = 1500, want = 1500;
  for (long i = 0; i < total; i++) { double t = fmod((double)i / fs, line); if (i % (fs / 400) == 0) want = uni() < .1 ? 1500 + 800 * uni() : want; f += ((t < sync ? 1200 : t < sync + .002 ? 1500 : want) - f) / (fs * .0003); put(&o, i, f, 1); }
}

static double cpu, slowest;
static int run(fnd_sig *l, int max, finder *f) {              /* the band through the finder, a tenth of a second at a time */
  int n = fs / 10, own = !f;
  if (own) f = fnd_new();
  if (utc0 > 0) fnd_clock(f, utc0);
  memset(fnd_best, 0, sizeof(float) * 12);
  cpu = slowest = 0;
  for (long i = 0; i + n <= total; i += n) {
    struct timespec a, b;
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &a);
    fnd_iq(f, iq + 2 * i, n, fs, hz0);
    for (int k = 0; k < 40 && fnd_work(f); k++) {}
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &b);
    double t = (double)(b.tv_sec - a.tv_sec) + (b.tv_nsec - a.tv_nsec) * 1e-9;
    cpu += t; if (t > slowest) slowest = t;
  }
  int got = fnd_list(f, l, max);
  if (own) fnd_free(f);
  return got;
}
static char txt[8192];
static const char *say(const fnd_sig *l, int n) { txt[0] = 0; for (int i = 0; i < n && strlen(txt) < 7900; i++) sprintf(txt + strlen(txt), "%s%s%s%s %.0f x%.1f", i ? ", " : "", fnd_name(l[i].mode), l[i].kind[0] ? " " : "", l[i].kind, l[i].hz - hz0, l[i].score); sprintf(txt + strlen(txt), "; %.1f %% of a core", 100 * cpu / ((double)total / fs)); return txt; }
static int has(const fnd_sig *l, int n, int mode, double hz, double tol) { for (int i = 0; i < n; i++) if (l[i].mode == mode && fabs(l[i].hz - hz) <= tol) return 1; return 0; }

int main(int c, char **v) {
  int quick = c > 1 && !strcmp(v[1], "quick");
  for (int i = 1; i < c; i++) if (strstr(v[i], ".f32")) { FILE *f = fopen(v[i], "rb"); if (f) { fseek(f, 0, SEEK_END); vn = ftell(f) / 4; rewind(f); vo = malloc((size_t)vn * 4); vn = (long)fread(vo, 4, (size_t)vn, f); fclose(f); } }
  static fnd_sig l[256]; int n;

  if (getenv("MAKE")) {                        /* a minute of band for the radio simulator (tools/apps/band.c, APPIQ) */
    band(60, 1);
    for (int s = -1; s < 5; s++) { static const double F[] = { 410, 760, 1200, 1333, 1890, 2210, 2660 }; for (int i = 0; i < 7; i++) if ((i + s) & 1) ft8(14074000 + F[i], 2 - 2 * i % 9, .5 + 15 * s, 0); }
    for (int s = -1; s < 5; s++) { ft8(14078900, 0, .5 + 15 * s, 1); if (s & 1) ft8(14079700, -4, .5 + 15 * s, 1); }
    pskmod(14070950, 8, 31.25); pskmod(14072400, 10, 62.5); mfsk(14071900 - 400, 10, 8, .032, 31.25, 0);
    rttymod(14084300, 12, 45.45, 170); rttymod(14086730, 10, 45.45, 170);
    mfsk(14090200, 10, 16, 1 / 15.625, 15.625, 0); hellmod(14092800, 14);
    cw(14040400, 8, 18, .1); cw(14041530, 12, 28, .2); cw(14043000, 20, 35, .1); cw(14062000, 10, 22, .1);
    ofdmmod(14101500, 12, 14, 62.5, .004, 0, 0); sstvmod(14106000, 15, .42822, .009); hopmod(14113500, 10, 500, .8, 3);
    for (int i = 0; i < 6; i++) jtty(14088500, 4, 1 + 10 * i, 3);
    for (int i = 0; i < 3; i++) rsid(14097500, 6, 143, 5 + 20 * i);
    FILE *o = fopen(getenv("MAKE"), "wb");
    int ok = o && fwrite(iq, 8, (size_t)total, o) == (size_t)total;
    if (o) fclose(o);
    return !ok;
  }

  /* ONLY=k: just the k-th mode at every strength; REST=1: all but those (build.sh runs them side by side) */
  int only = getenv("ONLY") ? atoi(getenv("ONLY")) : getenv("REST") ? 99 : -1;
  if (only >= 0 && only < 99) goto modes;
  band(40, 1);                                 /* a busy band, everything well heard */
  static const double F8[] = { 410, 760, 1200, 1333, 1890, 2210, 2660 };
  for (int s = -1; s < 3; s++) for (int i = 0; i < 7; i++) if ((i + s) & 1) ft8(14074000 + F8[i], -4 - 2 * i % 9, 7.3 + 15 * s, 0);
  for (int s = -1; s < 3; s++) { ft8(14078900, 0, 7.5 + 15 * s, 1); if (s & 1) ft8(14079700, -6, 7.5 + 15 * s, 1); }
  for (int s = -1; s < 6; s++) { ft4(14060700, 0, 3.1 + 7.5 * s, .048); if (s & 1) ft4(14061500, -4, 3.1 + 7.5 * s, .048); }
  pskmod(14070350, 5, 31.25); pskmod(14071100, 0, 31.25); pskmod(14072010, 8, 62.5); pskmod(14072900, 10, 125);
  rttymod(14085300, 10, 45.45, 170); rttymod(14087730, 5, 45.45, 170); rttymod(14092000, 10, 50, 450);
  cw(14020400, 5, 18, .1); cw(14021530, 12, 28, .2); cw(14023000, 20, 35, .1); cw(14025777, 0, 22, .1);
  n = run(l, 256, NULL);
  static const struct { int m; double hz, tol; } W[] = { { FND_FT8, 14074410, 10 }, { FND_JS8, 14078900, 10 }, { FND_FT4, 14060700, 10 }, { FND_PSK31, 14070350, 3 }, { FND_PSK31, 14071100, 3 }, { FND_PSK63, 14072010, 4 }, { FND_PSK125, 14072900, 6 },
    { FND_RTTY, 14085300, 8 }, { FND_RTTY, 14087730, 8 }, { FND_RTTY, 14092000, 10 }, { FND_CW, 14020400, 4 }, { FND_CW, 14021530, 4 }, { FND_CW, 14023000, 4 }, { FND_CW, 14025777, 4 } };
  int right; char miss[256] = "";
  right = 0;
  for (int i = 0; i < 14; i++) if (has(l, n, W[i].m, W[i].hz, W[i].tol)) right++; else sprintf(miss + strlen(miss), " %s@%.0f", fnd_name(W[i].m), W[i].hz - hz0);
  ck("a busy band: all 14 named, where they are", right == 14, miss[0] ? miss : "14");
  ck("...and nothing else", n == 14, say(l, n));

modes:;
  static const char *K[] = { "CW 22 wpm", "PSK31", "PSK63", "PSK125", "RTTY", "FT8", "FT4", "JS8", "JS8 fast", "JS8 turbo", "FT2", "Hell", "MFSK16", "MFSK8", "Olivia 8/250", "Olivia 4/250", "DominoEX11", "DominoEX22", "Olivia 32/1000", "Olivia 16/1000", "Olivia 64/2000",
    "VARA 2300", "VARA 500", "VARA 2300 control", "VARA 500 control", "RADE V1", "RADE V2", "SSTV Scottie 1", "SSTV Martin 1", "SSTV Robot 36", "SSTV PD120", "JTTY", "WSPR", "RSID" };
  static const int KM[] = { FND_CW, FND_PSK31, FND_PSK63, FND_PSK125, FND_RTTY, FND_FT8, FND_FT4, FND_JS8, FND_JS8, FND_JS8, FND_FT2, FND_HELL, FND_MFSK, FND_MFSK, FND_OLIVIA, FND_OLIVIA, FND_DOMINO, FND_DOMINO, FND_OLIVIA, FND_OLIVIA, FND_OLIVIA,
    FND_VARA, FND_VARA, FND_VARA, FND_VARA, FND_RADE, FND_RADE, FND_SSTV, FND_SSTV, FND_SSTV, FND_SSTV, FND_JTTY, FND_WSPR, FND_OTHER };
  static const int NEED[] = { -3, -7, -4, -1, -3, -15, -11, -15, -13, -10, -8, 3, -4, -6, -3, -1, -5, -2, 0, -1, 3, 0, -3, 5, 0, 0, 0, 6, 6, 6, 6, -8, -20, -8 };       /* dB: from here on half of them at least */
  fs = 48000;
  for (int k = 0; k < 34; k++) if (only < 0 || only == k) for (int fa = 0; fa < 2; fa++) {
    char s[200] = ""; int ok = 1;
    for (int d = -6; d <= 6; d += 3) {
      char oops[40] = ""; int db = NEED[k] + d, got = 0, wrong = 0, runs = quick ? 1 : 3;
      for (int r = 0; r < runs; r++) {
        fading = 0; band(KM[k] == FND_DOMINO ? 64 : 32, 1); fading = fa;       /* DominoEX is looked at twice */
        double at[4];
        for (int i = 0; i < 4; i++) {
          double hz = at[i] = 14064000 + i * 9000 + 2000 * uni();
          switch (k) { case 0: cw(hz, db, 22, .15); break; case 1: pskmod(hz, db, 31.25); break; case 2: pskmod(hz, db, 62.5); break; case 3: pskmod(hz, db, 125); break; case 4: rttymod(hz, db, 45.45, 170); break;
            case 5: ft8(hz, db, 1.5, 0); ft8(hz, db, 16.5, 0); break; case 6: for (int q = 0; q < 4; q++) ft4(hz, db, 1 + 7.5 * q, .048); break; case 7: ft8(hz, db, 1.5, 1); ft8(hz, db, 16.5, 1); break;
            case 8: for (int q = 0; q < 3; q++) ft8(hz, db, 1 + 10 * q, 2); break; case 9: for (int q = 0; q < 5; q++) ft8(hz, db, 1 + 6 * q, 3); break; case 10: for (int q = 0; q < 8; q++) ft4(hz, db, 1 + 3.75 * q, .024); break; case 11: hellmod(hz, db); break;
            case 12: mfsk(hz, db, 16, .064, 15.625, 0); break; case 13: mfsk(hz, db, 32, .128, 7.8125, 0); break; case 14: mfsk(hz, db, 8, .032, 31.25, 0); break; case 15: mfsk(hz, db, 4, .016, 62.5, 0); break;
            case 20: mfsk(hz, db, 64, .032, 31.25, 0); break; case 21: ofdmmod(hz, db, 49, 46.875, .128 / 48, 3, 4.5); break; case 22: ofdmmod(hz, db, 11, 46.875, .128 / 48, 3, 4.5); break;
            case 23: hopmod(hz, db, 2300, .8, 5); break; case 24: hopmod(hz, db, 500, .8, 3); break; case 25: ofdmmod(hz, db, 30, 50, .004, 0, 0); break; case 26: ofdmmod(hz, db, 14, 62.5, .004, 0, 0); break;
            case 27: sstvmod(hz, db, .42822, .009); break; case 28: sstvmod(hz, db, .446446, .004862); break; case 29: sstvmod(hz, db, .15, .009); break; case 30: sstvmod(hz, db, .50848, .02); break;
            case 31: jtty(hz, db, 2 + 4 * i, 3); jtty(hz, db, 14 + 4 * i, 2); break; case 32: utc0 = 86400 + 30 + 60 * r; wspr(hz, db); break; case 33: rsid(hz, db, 143, 3 + 6 * i); break;
            case 18: mfsk(hz, db, 32, .032, 31.25, 0); break; case 19: mfsk(hz, db, 16, .016, 62.5, 0); break;
            case 16: mfsk(hz, db, 18, 1 / 10.766, 10.766, 1); break; default: mfsk(hz, db, 18, 1 / 21.533, 21.533, 1); }
        }
        n = run(l, 256, NULL);
        for (int i = 0; i < 4; i++) got += has(l, n, KM[k], at[i], KM[k] == FND_VARA ? 500 : KM[k] == FND_RADE || KM[k] == FND_SSTV ? 60 : 12);
        const char *sort = KM[k] == FND_OLIVIA && k != 20 ? strrchr(K[k], ' ') + 1 : "";
        for (int i = 0; i < n; i++) if (l[i].mode != KM[k] || (*sort && strcmp(sort, l[i].kind))) { wrong++; snprintf(oops, sizeof oops, " %s%s", fnd_name(l[i].mode), l[i].kind); }
      }
      fading = 0; utc0 = 0;
      sprintf(s + strlen(s), "%s%d dB: %d %%%s", d > -6 ? ", " : "", db, got * 25 / runs, wrong ? oops : "");
      if ((d >= (fa ? 3 : 0) && got * 25 / runs < (fa ? 25 : 50)) || wrong) ok = 0;
    }
    char name[80]; snprintf(name, sizeof name, "%s%s", K[k], fa ? ", fading" : "");
    ck(name, ok, s);
  }

  if (only >= 0 && only < 99) return bad != 0;
  fs = 192000;
  band(quick ? 60 : 600, 1);
  n = run(l, 256, NULL);
  char b[300]; snprintf(b, sizeof b, "; highest: FT8 %.2f FT4 %.2f JS8 %.2f %.2f %.2f (%.0f), FT2 %.2f, RTTY %.2f, PSK %.2f, Hell %.2f, tones %.2f", fnd_best[0], fnd_best[1], fnd_best[3], fnd_best[4], fnd_best[5], 0.0, fnd_best[2], fnd_best[7], fnd_best[8], fnd_best[9], fnd_best[10]);
  say(l, n); strcat(txt, b);
  ck("only noise: nothing", n == 0, txt);
  band(60, 1);
  for (int i = 0; i < 12; i++) carrier(14001000 + 3170 * i, 5 + 3 * i, i & 1 ? 0.5 : 0);
  mfsk(14059000, 10, 2, 0.01, 170, 0); mfsk(14062000, 10, 4, 0.1, 50, 0); mfsk(14065000, 10, 16, 0.02, 200, 0);
  n = run(l, 256, NULL);
  ck("carriers, AM, other tones: nothing", n == 0, say(l, n));
  if (vn) { band(120, 1); for (int i = 0; i < 12; i++) voice(14090000 + 4000 * i, 10 + 2 * i); n = run(l, 256, NULL); snprintf(b, sizeof b, "; highest: FT8 %.2f FT4 %.2f JS8 %.2f %.2f %.2f (%.0f), FT2 %.2f, RTTY %.2f, PSK %.2f, Hell %.2f, tones %.2f", fnd_best[0], fnd_best[1], fnd_best[3], fnd_best[4], fnd_best[5], 0.0, fnd_best[2], fnd_best[7], fnd_best[8], fnd_best[9], fnd_best[10]); say(l, n); strcat(txt, b); ck("voice: nothing", n == 0, txt); }
  band(60, 1); for (int i = 0; i < 3; i++) hopmod(14071000 + 750 * i, 5, 460, .8, 3 + i); hopmod(14080000 - 900, 5, 460, .8, 4); hopmod(14080000 + 700, 5, 460, .8, 5); hopmod(14095000, 8, 2200, .8, 4);
  n = run(l, 256, NULL); right = 0; for (int i = 0; i < 3; i++) right += has(l, n, FND_VARA, 14071000 + 750 * i, 60); right += has(l, n, FND_VARA, 14079100, 60) + has(l, n, FND_VARA, 14080700, 60) + has(l, n, FND_VARA, 14095000, 200);
  ck("VARA links side by side: each for itself", right == 6 && n == 6, say(l, n));
  { finder *q = fnd_new(); int ok; char b0[120]; band(3, 1); fnd_iq(q, iq, (int)total, fs, hz0);
    fnd_found(q, FND_VARA, "", 14080000, 14082000, 0, 1); fnd_found(q, FND_VARA, "", 14080020, 14080480, 0, 1); n = fnd_list(q, l, 9); ok = n == 1 && !strcmp(l[0].kind, "2300");
    fnd_found(q, FND_VARA, "", 14080770, 14081230, 0, 1); n = fnd_list(q, l, 9); ok = ok && n == 2 && !strcmp(l[0].kind, "500"); fnd_found(q, FND_VARA, "", 14080000, 14082000, 0, 1); n = fnd_list(q, l, 9); ok = ok && n == 2;
    fnd_found(q, FND_VARA, "", 14090000, 14090600, 0, 1); fnd_found(q, FND_VARA, "", 14089900, 14092000, 0, 1); n = fnd_list(q, l, 9); ok = ok && n == 3 && !strcmp(l[2].kind, "2300");
    fnd_found(q, FND_VARA, "", 14091950, 14094200, 0, 1); n = fnd_list(q, l, 9); ok = ok && n == 4; fnd_found(q, FND_VARA, "", 14089900, 14092000, 0, 1); n = fnd_list(q, l, 9); ok = ok && n == 4; snprintf(b0, sizeof b0, "%d", n);
    ck("VARA, wide taken for thin and thin for wide: put right by the next look", ok, b0); fnd_free(q); }
  band(60, 1); for (int i = 0; i < 45; i++) { double hz = 14074200 + 2700 * uni(), db = -12 + 22 * uni(); for (int q = i & 1; q < 4; q += 2) ft8(hz, db, .5 + 15 * q, 0); } for (int i = 0; i < 30; i++) { double hz = 14080200 + 2500 * uni(), db = -8 + 18 * uni(); for (int q = i & 1; q < 8; q += 2) ft4(hz, db, .5 + 7.5 * q, .048); }
  n = run(l, 256, NULL); ck("a crowded FT8 and FT4 segment: that and nothing else", n == 2 && has(l, n, FND_FT8, l[0].hz, 1) && has(l, n, FND_FT4, l[1].hz, 1), say(l, n));
  band(60, 1); pskmod(14070950, 8, 31.25); pskmod(14071060, 8, 31.25); rsid(14070950, 14, 1, 20);
  n = run(l, 256, NULL); ck("an RSID beside a neighbour: both stay", n == 2 && has(l, n, FND_PSK31, 14070950, 8) && has(l, n, FND_PSK31, 14071060, 4), say(l, n));
  fs = 384000; band(30, 1); for (int i = 0; i < 40; i++) pskmod(13905000 + 8600 * i, 5, 31.25); n = run(l, 256, NULL); right = 0; for (int i = 0; i < 40; i++) right += has(l, n, FND_PSK31, 13905000 + 8600 * i, 3);
  snprintf(b, sizeof b, "%d of 40, %d named; %.1f %% of a core, %.0f ms at once", right, n, 100 * cpu / 30, slowest * 1000);
  ck("384 kHz with 40 signals", right >= 38 && n == right, b);
  printf("FINDER: %d/%d\n", checks - bad, checks);
  return bad != 0;
}
