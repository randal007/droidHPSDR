/*
 * cw_test.c — the CW reader without a radio: made-up Morse, machine and hand sent, through noise, fading, crashes, neighbours and
 * drift; and what it prints when there's no Morse. Built twice: with our reader, and (OX=1) with OpenX6100's, to compare.
 * dB everywhere: the key-down tone over the noise in 2.5 kHz. GPL v3 or later.
 */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#include "cw_code.h"
#include "cw_test.h"

#define RATE 12000
/* the reader under test: x, n samples at 12 kHz; the text of the station at hz (0: of all), "" = none; and with what it only guesses at */
void read_it(const float *x, int n, float hz, char *out, char *guess, int cap);

static uint64_t rs = 88172645463325252ull;
static double uni(void) { rs ^= rs << 13; rs ^= rs >> 7; rs ^= rs << 17; return (double)(rs >> 11) / 9007199254740992.0; }
static double gauss(void) { double u = uni() + 1e-300; return sqrt(-2 * log(u)) * cos(2 * M_PI * uni()); }

/* ---- what's sent ---- */

static void call(char *to) {
  static const char *P[] = {"K", "W", "N", "AA", "KB", "VE", "DL", "G", "F", "I", "EA", "SP", "OK", "JA", "SM", "UA", "PA", "ON", "HB", "OZ", "YL", "ZS", "9A", "S5", "LU", "PY", "VK"};
  char s[16];
  int n = 1 + (int)(uni() * 3);
  for (int i = 0; i < n; i++) s[i] = (char)('A' + (int)(uni() * 26));
  s[n] = 0;
  sprintf(to, "%s%d%s", P[(int)(uni() * 27)], (int)(uni() * 10), s);
}
/* words the reader's own table doesn't have in that order */
static void text(char *to, int chars) {
  static const char *W[] = {"HOW", "COPY", "TODAY", "BAND", "SEEMS", "OPEN", "LISTEN", "STATION", "REPORT", "SUMMER", "TOWER", "BEAM", "YAGI", "TUNER", "COAX", "MOUNTAIN", "RIVER", "SMALL", "VILLAGE", "WORKED", "ABOUT", "EVERY",
    "MONTH", "BATTERY", "SOLAR", "PANEL", "KITCHEN", "BUILT", "MYSELF", "HOMEBREW", "TRANSCEIVER", "FILTER", "JUST", "FINISHED", "LUNCH", "FAMILY", "VISIT", "BIKE", "TRIP", "OCEAN", "SIGNALS", "PEAKING", "UP", "TO", "S9",
    "TNX", "FER", "QSO", "UR", "RST", "NAME", "QTH", "ES", "HR", "WX", "IS", "=", "73", "ANT", "RIG", "PWR", "QRP", "TU", "OM", "GL", "?"};
  *to = 0;
  while ((int)strlen(to) < chars) {
    double u = uni();
    char w[16];
    if (u < 0.12) call(w);
    else if (u < 0.2) sprintf(w, "%d", (int)(uni() * 1000));
    else strcpy(w, W[(int)(uni() * (sizeof W / sizeof W[0]))]);
    if (*to) strcat(to, " ");
    strcat(to, w);
  }
}

/* no words to guess from: 1 a contest, 2 groups of five */
static void dull(char *to, int chars, int kind) {
  *to = 0;
  while ((int)strlen(to) < chars) {
    char w[60], a[16];
    call(a);
    if (kind == 2) { for (int i = 0; i < 5; i++) w[i] = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"[(int)(uni() * 36)]; w[5] = 0; }
    else switch ((int)(uni() * 5)) {
      case 0: sprintf(w, "CQ TEST %s %s", a, a); break;
      case 1: sprintf(w, "%s 5NN %d", a, 1 + (int)(uni() * 40)); break;
      case 2: sprintf(w, "R 5NN %03d", (int)(uni() * 999)); break;
      case 3: sprintf(w, "TU %s", a); break;
      default: sprintf(w, "%s %s", a, a);
    }
    if (*to) strcat(to, " ");
    strcat(to, w);
  }
}

typedef struct {
  double wpm, wpm2;             /* speed; from the middle on */
  double jitter, dah, weight, gap, word, gapjit;   /* each piece's spread; dah in dits; marks longer by that part of a dit; gaps between letters and words in dits */
  double wander;                /* the speed's slow wander */
  double drift, chirp;          /* Hz a minute; Hz at each start, gone after 30 ms */
  double hz, level;             /* audio, amplitude */
  double fade, fade_hz;         /* 0 no, 1 Rayleigh; how fast */
  double start;
} sender;
static const sender MACHINE = { .wpm = 20, .dah = 3, .gap = 3, .word = 7, .hz = 700, .level = 1, .start = 1.5 };
static const sender HAND = { .wpm = 20, .jitter = 0.12, .dah = 3.3, .weight = 0.1, .gap = 3.4, .word = 8, .gapjit = 0.18, .wander = 0.08, .hz = 700, .level = 1, .start = 1.5 };

/* adds it to x (NULL: only how long, in samples) */
static int key(const sender *s, const char *t, float *x, int n) {
  double at = s->start, ph = 0;
  int len = (int)strlen(t), i = 0, end = 0;
  double fr = 1, fi = 0, fade_k = s->fade_hz > 0 ? s->fade_hz * 2 * M_PI / 200 : 0, wx = 0, amp[2] = {1, 1};
  int fpos = 0;
  static float *env;
  static int envn;
  if (n + RATE > envn) { env = realloc(env, sizeof(float) * (size_t)(envn = n + RATE)); }
  if (x) memset(env, 0, sizeof(float) * (size_t)n);
  while (t[i]) {
    double T = 1.2 / (s->wpm2 > 0 && i > len / 2 ? s->wpm2 : s->wpm);
    wx += 0.1 * gauss() - 0.05 * wx;
    T *= exp(s->wander * wx * 0.32);
#define J(sd) exp((sd) * gauss())
    if (t[i] == ' ') { at += T * (s->word - s->gap) * J(s->gapjit * 1.5); i++; continue; }
    char w[8];
    int l = 1;
    if (t[i] == '<') { l = (int)(strchr(t + i, '>') - (t + i)) + 1; }
    memcpy(w, t + i, (size_t)l); w[l] = 0;
    i += l;
    const char *c = cwc_code(w);
    if (!c) continue;
    for (; *c; c++) {
      double m = T * ((*c == '-' ? s->dah : 1) * J(s->jitter) + s->weight), g = T * fmax(0.35, J(s->jitter * 1.3) - s->weight);
      int a = (int)(at * RATE), b = (int)((at + m) * RATE);
      if (x) for (int k = a; k < b && k < n; k++) {         /* 5 ms edges, round */
        double e = 1, r = 0.005 * RATE;
        if (k - a < r) e = 0.5 - 0.5 * cos(M_PI * (k - a) / r);
        if (b - k < r) e = fmin(e, 0.5 - 0.5 * cos(M_PI * (b - k) / r));
        env[k] = (float)e;
      }
      end = b;
      at += m + g;
      if (!c[1]) at += T * s->gap * J(s->gapjit) - g;
    }
  }
  if (x) {
    double chirp = 0;
    for (int k = 0; k < n; k++) {
      if (s->fade > 0 && k >= fpos) {
        fpos += RATE / 200;
        fr += fade_k * (-fr) + sqrt(2 * fade_k) * 0.7071 * gauss(); fi += fade_k * (-fi) + sqrt(2 * fade_k) * 0.7071 * gauss();
        amp[0] = amp[1]; amp[1] = sqrt(fr * fr + fi * fi);
      }
      if (k && env[k] > 0 && env[k - 1] == 0) chirp = s->chirp;
      chirp *= exp(-1 / (0.03 * RATE));
      ph += 2 * M_PI * (s->hz + s->drift * k / RATE / 60 + chirp) / RATE;
      if (env[k] > 0) x[k] += (float)(s->level * env[k] * (s->fade > 0 ? amp[1] : 1) * sin(ph));
    }
  }
  return end;
}

/* a CW filter's shape, as the receiver's, before the reader: hz +- half, 2nd-order sections */
static void bandpass(float *x, int n, double hz, double half) {
  int L = 601;
  float *h = malloc(sizeof(float) * (size_t)L), *y = calloc((size_t)n, sizeof(float));
  for (int i = 0; i < L; i++) {
    double k = i - L / 2, fc = half / RATE;
    double v = k == 0 ? 2 * fc : sin(2 * M_PI * fc * k) / (M_PI * k);
    h[i] = (float)(v * (0.42 - 0.5 * cos(2 * M_PI * i / (L - 1)) + 0.08 * cos(4 * M_PI * i / (L - 1))) * 2 * cos(2 * M_PI * hz / RATE * k));
  }
  for (int i = L; i < n; i++) { float a = 0; for (int j = 0; j < L; j++) a += h[j] * x[i - j]; y[i] = a; }
  memcpy(x, y, sizeof(float) * (size_t)n);
  free(h);
  free(y);
}

/* ---- how well it was read ---- */

static int distance(const char *a, const char *b) {        /* letters wrong, missing, too many */
  int n = (int)strlen(b);
  int *d = malloc(sizeof(int) * (size_t)(n + 1));
  for (int j = 0; j <= n; j++) d[j] = j;
  for (int i = 1; a[i - 1]; i++) {
    int up = d[0];
    d[0] = i;
    for (int j = 1; j <= n; j++) {
      int v = up + (a[i - 1] != b[j - 1]);
      up = d[j];
      if (d[j] + 1 < v) v = d[j] + 1;
      if (d[j - 1] + 1 < v) v = d[j - 1] + 1;
      d[j] = v;
    }
  }
  int r = d[n];
  free(d);
  return r;
}
static void tight(const char *a, char *to) { for (; *a; a++) if (*a != ' ') *to++ = *a; *to = 0; }

typedef struct { const char *name; sender s; double db; double other_hz, other_db; double crash; double filter, buzz; int kind; } test;   /* kind: 0 talk, 1 contest, 2 random groups */

static int show, clean;
/* one over of that test, malloc'd; t: what was sent */
static void buzz(float *x, int n, double level);
static float *over(const test *c, int seed, char *t, int *len) {
  rs = 88172645463325252ull + 1000003ull * (uint64_t)seed;
  for (int i = 0; i < 10; i++) uni();
  if (c->kind) dull(t, 150, c->kind); else text(t, 150);
  uint64_t keep = rs;
  int n = key(&c->s, t, NULL, 0) + 4 * RATE;
  float *x = calloc((size_t)n, sizeof(float));
  rs = keep;
  key(&c->s, t, x, n);
  if (c->other_hz > 0) {
    sender o = HAND;
    char u[900];
    text(u, 700);
    o.hz = c->other_hz; o.wpm = 23; o.level = pow(10, (c->other_db) / 20); o.start = 0;
    key(&o, u, x, n);
  }
  double sd = clean ? 0 : sqrt(0.5 / pow(10, c->db / 10) * (RATE / 2) / 2500);
  double burst = 0;
  for (int i = 0; i < n; i++) {
    if (c->crash > 0 && uni() < c->crash / RATE) burst = 8 * (0.5 + uni());
    x[i] += (float)(sd * gauss() + burst * gauss());
    burst *= exp(-1 / (0.025 * RATE));
  }
  if (c->buzz > 0) buzz(x, n, c->buzz);
  if (c->filter > 0) bandpass(x, n, 700, c->filter / 2);
  for (int i = 0; i < n; i++) x[i] *= 0.05f;
  *len = n;
  return x;
}
/* percent of the letters wrong; *words: percent of the word gaps lost or made up */
static void once(const test *c, int seed, double *err, double *words) {
  char t[400], got[4000], t1[400], g1[4000], all[4000];
  int n;
  float *x = over(c, seed, t, &n);
  read_it(x, n, (float)c->s.hz, got, all, sizeof got);
  if (show) printf("  sent    %s\n  read    %s\n  guessed %s\n", t, got, all);
  tight(t, t1); tight(got, g1);
  *err = 100.0 * distance(t1, g1) / (double)strlen(t1);
  double with = distance(t, got), gaps = 0;
  for (char *p = t; *p; p++) gaps += *p == ' ';
  *words = 100.0 * fmax(0, with - distance(t1, g1)) / gaps;
  free(x);
}

#define JOBS 24
static void run(const test *c, int overs) {
  int fd[2];
  if (pipe(fd)) exit(1);
  int up = 0;
  double e = 0, w = 0, r[2];
  fflush(stdout);
  for (int i = 0; i < overs; i++) {
    if (up == JOBS) { wait(NULL); up--; }
    if (!fork()) { double q[2]; once(c, i + 1, &q[0], &q[1]); if (show) fflush(stdout); if (write(fd[1], q, sizeof q) != sizeof q) _exit(1); _exit(0); }
    up++;
  }
  while (up--) wait(NULL);
  close(fd[1]);
  int n = 0;
  while (read(fd[0], r, sizeof r) == sizeof r) { e += r[0]; w += r[1]; n++; }
  close(fd[0]);
  printf("%-46s %5.1f %% %6.1f %%%s\n", c->name, e / n, w / n, n == overs ? "" : "   CRASHED");
}

/* ---- no Morse ---- */

static int letters(const char *t) { int n = 0; for (; *t; t++) n += *t != ' '; return n; }
static void nothing(const char *name, void (*make)(float *x, int n), int minutes) {
  int fd[2], up = 0, all = 0, r, n = 0;
  if (pipe(fd)) exit(1);
  fflush(stdout);
  for (int i = 0; i < minutes / 5; i++) {
    if (up == JOBS) { wait(NULL); up--; }
    if (!fork()) {
      rs = 1234567ull + 7919ull * (uint64_t)i;
      for (int k = 0; k < 10; k++) uni();
      int m = 300 * RATE;
      float *x = calloc((size_t)m, sizeof(float));
      static char got[100000], all[100000];
      make(x, m);
      read_it(x, m, 0, got, all, sizeof got);
      if (show) { printf("  %s: %s\n", name, got); fflush(stdout); }
      int l = letters(got);
      if (write(fd[1], &l, sizeof l) != sizeof l) _exit(1);
      _exit(0);
    }
    up++;
  }
  while (up--) wait(NULL);
  close(fd[1]);
  while (read(fd[0], &r, sizeof r) == sizeof r) { all += r; n++; }
  close(fd[0]);
  printf("%-46s %5d letters in %d minutes%s\n", name, all, minutes, n == minutes / 5 ? "" : "   CRASHED");
}
static void m_noise(float *x, int n) { for (int i = 0; i < n; i++) x[i] = (float)(0.02 * gauss()); }
static void m_crash(float *x, int n) { double b = 0; for (int i = 0; i < n; i++) { if (uni() < 1.5 / RATE) b = 1 + 8 * uni(); x[i] = (float)(0.01 * gauss() * (1 + b * 2)); b *= exp(-1 / (0.03 * RATE)); } }
static void m_narrow(float *x, int n) { m_noise(x, n); bandpass(x, n, 700, 125); }
static void m_carrier(float *x, int n) {                    /* steady ones, one that wanders, one that fades */
  double p[4] = {0}, w = 0;
  for (int i = 0; i < n; i++) {
    w += 0.002 * gauss();
    p[0] += 2 * M_PI * 700 / RATE; p[1] += 2 * M_PI * (1200 + w * 10) / RATE; p[2] += 2 * M_PI * 1810 / RATE;
    x[i] = (float)(0.01 * gauss() + 0.02 * sin(p[0]) + 0.02 * sin(p[1]) + 0.02 * sin(p[2]) * (0.5 + 0.5 * sin(2 * M_PI * 0.3 * i / RATE)));
  }
}
static void m_ft8(float *x, int n) {                        /* 20 stations, 8 tones 6.25 Hz apart, 0.16 s each, 12.6 of every 15 s */
  m_noise(x, n);
  for (int s = 0; s < 20; s++) {
    double f = 250 + 2500 * uni(), a = 0.02 * pow(10, (uni() * 30 - 15) / 20), p = 0, tone = 0;
    int odd = uni() < 0.5;
    for (int i = 0; i < n; i++) {
      double t = fmod((double)i / RATE, 30) - (odd ? 15 : 0) - 0.5;
      int k = i % (int)(0.16 * RATE) == 0;
      if (k) tone = (int)(uni() * 8);
      if (t < 0 || t > 12.64) continue;
      p += 2 * M_PI * (f + 6.25 * tone) / RATE;
      x[i] += (float)(a * sin(p));
    }
  }
}
static void m_rtty(float *x, int n) {                       /* two of them, 45 baud, 170 Hz; and PSK31, idling now and then */
  m_noise(x, n);
  for (int s = 0; s < 2; s++) { double p = 0, f = 0, b = 700 + 900 * s; for (int i = 0; i < n; i++) { if (i % 267 == 0) f = uni() < 0.5 ? 0 : 170; p += 2 * M_PI * (b + f) / RATE; x[i] += (float)(0.03 * sin(p)); } }
  double s0 = 1, s1 = 1;
  for (int i = 0; i < n; i++) { int k = i % 384; if (!k) { s0 = s1; if (uni() < 0.5 || (i / RATE) % 20 < 5) s1 = -s1; } double w = 0.5 - 0.5 * cos(M_PI * k / 384); x[i] += (float)(0.03 * (s0 * (1 - w) + s1 * w) * sin(2 * M_PI * 1300 * i / RATE)); }
}
static const char *speech_file;
static void m_speech(float *x, int n) {                     /* made up: harmonics of a gliding pitch in syllables; or a file (12 kHz float) */
  if (speech_file) {
    FILE *f = fopen(speech_file, "rb");
    fseek(f, 0, SEEK_END);
    long l = ftell(f) / 4;
    if (l > n) l = l - n < 1 ? 0 : (long)(uni() * (double)(l - n)); else l = 0;
    fseek(f, l * 4, SEEK_SET);
    int g = 0;
    while (g < n) { int r = (int)fread(x + g, 4, (size_t)(n - g), f); if (r <= 0) { fseek(f, 0, SEEK_SET); if (++l > 1 << 30) break; } g += r > 0 ? r : 0; }
    fclose(f);
    return;
  }
  m_noise(x, n);
  double p = 0, e = 0, want = 0, f0 = 120, to = 120, fm = 700, fmt = 700;
  int left = 0;
  for (int i = 0; i < n; i++) {
    if (left-- <= 0) { left = (int)((0.06 + 0.25 * uni()) * RATE); want = uni() < 0.35 ? 0 : 0.3 + uni(); to = 90 + 90 * uni(); fmt = 350 + 1900 * uni(); }
    e += (want - e) / (0.012 * RATE); f0 += (to - f0) / (0.08 * RATE); fm += (fmt - fm) / (0.04 * RATE);
    p += 2 * M_PI * f0 / RATE;
    double v = 0;
    for (int h = 3; h * f0 < 2800; h++) { double o = (h * f0 - fm) / 350; v += sin(h * p) / (1 + o * o); }
    x[i] += (float)(0.06 * e * v);
  }
}
static void m_tune(float *x, int n) {                       /* somebody tuning up, and a wobbling whistle switched by hand */
  m_noise(x, n);
  double p = 0, a = 0, w = 0;
  int left = 0, on = 0;
  for (int i = 0; i < n; i++) {
    if (left-- <= 0) { on = !on; left = (int)((on ? 0.3 + 4 * uni() * uni() : 0.2 + 5 * uni() * uni()) * RATE); }
    a += ((on ? 1 : 0) - a) / (0.004 * RATE);
    w += 0.01 * gauss() - w * 1e-5;
    p += 2 * M_PI * (900 + w) / RATE;
    x[i] += (float)(0.05 * a * sin(p));
  }
}

/* mains buzz: the 120 Hz harmonics, on and off 4.7 times a second together, each with a level of its own; over it a weaker steady comb */
static void buzz(float *x, int n, double level) {
  double a[26], p[26], e = 0, f = 120 + 0.05 * gauss();
  for (int h = 1; h < 26; h++) { a[h] = level * pow(10, 4 * gauss() / 20); p[h] = 2 * M_PI * uni(); }
  for (int i = 0; i < n; i++) {
    double on = fmod(i * 4.7 / RATE, 1) < 0.5 ? 1 : 0.06, v = 0;
    e += (on - e) / (0.002 * RATE);
    if (i % 1200 == 0) for (int h = 1; h < 26; h++) a[h] *= pow(10, (0.15 * gauss() - 0.01 * 20 * log10(a[h] / level)) / 20);
    for (int h = 1; h < 26; h++) { p[h] += 2 * M_PI * f * h / RATE; if (p[h] > 2 * M_PI) p[h] -= 2 * M_PI; v += a[h] * sin(p[h]); }
    x[i] += (float)(e * v);
  }
}
static void m_buzz(float *x, int n) { m_noise(x, n); buzz(x, n, 0.02); }

#ifndef THEIRS
/* ---- several at once ---- */

typedef struct { const char *name; int n; double low, high, apart, db0, db1, filter, move; int ft8; } crowd;
typedef struct { double letters, wrong, lost, ghosts, found; } score;
static score crowded(const crowd *c, int seed) {
  rs = 88172645463325252ull + 1000003ull * (uint64_t)(seed + 500);
  for (int i = 0; i < 10; i++) uni();
  int n = 100 * RATE, m = 0;
  float *x = calloc((size_t)n, sizeof(float));
  if (c->ft8) m_ft8(x, n); else m_noise(x, n);
  static char t[8][1000];
  sender s[8];
  double db[8];
  for (int k = 0; k < c->n; k++) {
    int near;
    s[k] = uni() < 0.5 ? MACHINE : HAND;
    do { s[k].hz = c->low + (c->high - c->low) * uni(); near = 0; for (int j = 0; j < k; j++) near |= fabs(s[j].hz - s[k].hz) < c->apart; } while (near);
    s[k].wpm = 14 + 18 * uni();
    s[k].start = 1 + 30 * uni() * (k > 0);
    db[k] = c->db0 + (c->db1 - c->db0) * uni();
    s[k].level = 0.02 * sqrt(2.0 * 2500 / (RATE / 2) * pow(10, db[k] / 10));
    text(t[k], 200 + (int)(150 * uni()));
    while (key(&s[k], t[k], NULL, 0) > n - RATE) *strrchr(t[k], ' ') = 0;
    int to = c->move > 0 ? n / 2 : n;
    if (c->move > 0) {                                         /* the first half on one tone, the second on another */
      float *y = calloc((size_t)n, sizeof(float));
      uint64_t keep = rs;
      key(&s[k], t[k], y, n);
      for (int i = 0; i < to; i++) x[i] += y[i];
      memset(y, 0, sizeof(float) * (size_t)n);
      rs = keep;
      s[k].hz += c->move;
      key(&s[k], t[k], y, n);
      for (int i = to; i < n; i++) x[i] += y[i];
      free(y);
    } else key(&s[k], t[k], x, n);
  }
  if (c->filter > 0) bandpass(x, n, 700, c->filter / 2);
  static heard h[200];
  int got = read_all(x, n, h, 200, c->move > 0 ? n / 2 : 0, (float)c->move);
  score r = {0};
  int used[200] = {0};
  for (int k = 0; k < c->n; k++) {
    static char g[8000], a[1000], b[8000];
    *g = 0;
    double first = 0;
    for (int i = 0; i < got; i++) if (fabs(h[i].hz - s[k].hz) < 28) { used[i] = 1; strcat(g, h[i].all); if (!m++ || !first) first = h[i].first; }
    tight(t[k], a); tight(g, b);
    int d = distance(a, b);
    r.letters += (double)strlen(a); r.wrong += *b ? d : 0; r.lost += *b ? 0 : (double)strlen(a); r.found += *b != 0;
    if (show) printf("  %4.0f Hz %3.0f dB %2.0f wpm  %s\n   heard from %3.0f s         %s\n", s[k].hz, db[k], s[k].wpm, t[k], first, g);
  }
  for (int i = 0; i < got; i++) if (!used[i]) { r.ghosts++; if (show) printf("  nobody there: %.0f Hz: %s\n", h[i].hz, h[i].all); }
  free(x);
  return r;
}
static const char *only;
static int list, gen;
static void crowds(const crowd *c, int overs) {
  if (list || gen >= 0 || (only && !strstr(c->name, only))) return;
  int fd[2], up = 0, n = 0;
  if (pipe(fd)) exit(1);
  score a = {0}, r;
  fflush(stdout);
  for (int i = 0; i < overs; i++) {
    if (up == JOBS) { wait(NULL); up--; }
    if (!fork()) { r = crowded(c, i + 1); fflush(stdout); _exit(write(fd[1], &r, sizeof r) != sizeof r); }
    up++;
  }
  while (up--) wait(NULL);
  close(fd[1]);
  while (read(fd[0], &r, sizeof r) == sizeof r) { a.letters += r.letters; a.wrong += r.wrong; a.lost += r.lost; a.ghosts += r.ghosts; a.found += r.found; n++; }
  close(fd[0]);
  printf("%-46s %5.1f %% wrong, %.0f of %d found, %.0f where nobody is%s\n", c->name, 100 * a.wrong / (a.letters - a.lost + 1e-9), a.found, n * c->n, a.ghosts, n == overs ? "" : "   CRASHED");
}
#endif

static int overs = 24, minutes = 30, list, gen = -1, seed, nrow;
static const char *only;
static void out(const float *x, int n) { fwrite(x, sizeof(float), (size_t)n, stdout); }
static void row(const test *c) {
  int k = nrow++;
  if (list) printf("%d\t%g\t%s\n", k, c->s.hz, c->name);
  else if (gen == k) { char t[400]; int n; float *x = over(c, seed, t, &n); fprintf(stderr, "%s\n", t); out(x, n); }
  else if (gen < 0 && (!only || strstr(c->name, only))) run(c, overs);
}
static void none(const char *name, void (*make)(float *x, int n)) {
  int k = nrow++;
  if (list) printf("%d\t0\t%s\n", k, name);
  else if (gen == k) { rs = 1234567ull + 7919ull * (uint64_t)seed; for (int i = 0; i < 10; i++) uni(); int n = 300 * RATE; float *x = calloc((size_t)n, sizeof(float)); make(x, n); out(x, n); }
  else if (gen < 0 && (!only || strstr(name, only))) nothing(name, make, minutes);
}
/* a pipe: 12 kHz floats in; the text out, a tab, and the text with the guesses */
static void reads(float hz) {
  int n = 0, cap = 1 << 20, r;
  float *x = malloc(sizeof(float) * (size_t)cap);
  while ((r = (int)fread(x + n, sizeof(float), (size_t)(cap - n), stdin)) > 0) if ((n += r) == cap) x = realloc(x, sizeof(float) * (size_t)(cap *= 2));
  static char got[200000], all[200000];
  read_it(x, n, hz, got, all, sizeof got);
  printf("%s\t%s\n", got, all);
  free(x);
}

/* -l: the tests' numbers, tones and names; -g N SEED: that test's audio to stdout (floats, 12 kHz), what was sent to stderr (-c before it: without the noise); -f HZ: reads such audio */
int main(int argc, char **argv) {
  for (int i = 1; i < argc; i++) {
    if (!strcmp(argv[i], "-v")) show = 1;
    else if (!strcmp(argv[i], "quick")) { overs = 6; minutes = 10; }
    else if (!strcmp(argv[i], "-n")) overs = atoi(argv[++i]);
    else if (!strcmp(argv[i], "-l")) list = 1;
    else if (!strcmp(argv[i], "-c")) clean = 1;
    else if (!strcmp(argv[i], "-g")) { gen = atoi(argv[++i]); seed = atoi(argv[++i]); }
    else if (!strcmp(argv[i], "-f")) { reads((float)atof(argv[++i])); return 0; }
    else if (!strcmp(argv[i], "-s")) speech_file = argv[++i];
    else only = argv[i];
  }
#define ROW(nm, who, ...) do { test c = { .name = nm, .s = who, .db = 10 }; __VA_ARGS__; row(&c); } while (0)
#define T(nm, ...) ROW(nm, MACHINE, __VA_ARGS__)
#define H(nm, ...) ROW(nm, HAND, __VA_ARGS__)
  if (!list && gen < 0) printf("%-46s letters   word gaps wrong (%d overs of 150 letters each)\n", "", overs);
  T("machine 20 wpm +10 dB");
  T("machine 20 wpm 0 dB", c.db = 0);
  T("machine 20 wpm -4 dB", c.db = -4);
  T("machine 20 wpm -6 dB", c.db = -6);
  T("machine 20 wpm -8 dB", c.db = -8);
  T("machine 20 wpm -10 dB", c.db = -10);
  T("machine 20 wpm -12 dB", c.db = -12);
  T("machine 20 wpm -14 dB", c.db = -14);
  T("machine 10 wpm 0 dB", c.s.wpm = 10, c.db = 0);
  T("machine 10 wpm -10 dB", c.s.wpm = 10, c.db = -10);
  T("machine 30 wpm 0 dB", c.s.wpm = 30, c.db = 0);
  T("machine 30 wpm -6 dB", c.s.wpm = 30, c.db = -6);
  T("machine 8 wpm +5 dB", c.s.wpm = 8, c.db = 5);
  H("hand 8 wpm +5 dB", c.s.wpm = 8, c.db = 5);
  T("machine 45 wpm +10 dB", c.s.wpm = 45);
  T("machine 45 wpm 0 dB", c.s.wpm = 45, c.db = 0);
  T("weight: 25 % heavy", c.s.weight = 0.25);
  T("weight: 25 % light", c.s.weight = -0.25);
  T("Farnsworth: letters 20, gaps x2, +5 dB", c.s.gap = 6, c.s.word = 14, c.db = 5);
  T("Farnsworth: letters 25, gaps x3, +5 dB", c.s.wpm = 25, c.s.gap = 9, c.s.word = 21, c.db = 5);
  T("speed 18, then 28 wpm, +5 dB", c.s.wpm = 18, c.s.wpm2 = 28, c.db = 5);
  T("speed 30, then 16 wpm, +5 dB", c.s.wpm = 30, c.s.wpm2 = 16, c.db = 5);
  H("hand 20 wpm +10 dB");
  H("hand 20 wpm 0 dB", c.db = 0);
  H("hand 20 wpm -6 dB", c.db = -6);
  H("hand 20 wpm -10 dB", c.db = -10);
  H("hand 14 wpm +10 dB", c.s.wpm = 14);
  H("hand 28 wpm 0 dB", c.s.wpm = 28, c.db = 0);
  H("hand 35 wpm +5 dB", c.s.wpm = 35, c.db = 5);
  T("contest, machine 32 wpm 0 dB", c.kind = 1, c.s.wpm = 32, c.db = 0);
  T("contest, machine 32 wpm -8 dB", c.kind = 1, c.s.wpm = 32, c.db = -8);
  H("contest, hand 26 wpm +5 dB", c.kind = 1, c.s.wpm = 26, c.db = 5);
  T("random groups, machine 20 wpm 0 dB", c.kind = 2, c.db = 0);
  T("random groups, machine 20 wpm -8 dB", c.kind = 2, c.db = -8);
  H("random groups, hand 20 wpm +5 dB", c.kind = 2, c.db = 5);
  H("hand 28 wpm +10 dB", c.s.wpm = 28);
  H("sloppy hand 18 wpm +10 dB", c.s.wpm = 18, c.s.jitter = 0.2, c.s.gapjit = 0.25);
  H("straight key, long dahs, +10 dB", c.s.wpm = 16, c.s.dah = 4, c.s.jitter = 0.15);
  H("bug, dahs by hand, tight letters, +10 dB", c.s.wpm = 24, c.s.dah = 3.6, c.s.gap = 2.6, c.s.word = 6, c.s.jitter = 0.08);
  T("fading 0.1 Hz, mean 0 dB", c.s.fade = 1, c.s.fade_hz = 0.1, c.db = 0);
  T("fading 0.5 Hz, mean 0 dB", c.s.fade = 1, c.s.fade_hz = 0.5, c.db = 0);
  H("hand, fading 0.3 Hz, mean +5 dB", c.s.fade = 1, c.s.fade_hz = 0.3, c.db = 5);
  T("crashes, 1 a second, 0 dB", c.crash = 1, c.db = 0);
  H("hand, crashes, 2 a second, +5 dB", c.crash = 2, c.db = 5);
  T("another 100 Hz up, as strong, 0 dB", c.other_hz = 800, c.other_db = 0, c.db = 0);
  T("another 100 Hz up, 10 dB stronger, 0 dB", c.other_hz = 800, c.other_db = 10, c.db = 0);
  T("another 200 Hz up, 20 dB stronger, 0 dB", c.other_hz = 900, c.other_db = 20, c.db = 0);
  T("another 60 Hz up, as strong, 0 dB", c.other_hz = 760, c.other_db = 0, c.db = 0);
  T("drift 30 Hz a minute, 0 dB", c.s.drift = 30, c.db = 0);
  T("drift 100 Hz a minute, 0 dB", c.s.drift = 100, c.db = 0);
  T("chirp 40 Hz, +5 dB", c.s.chirp = 40, c.db = 5);
  T("machine 25 wpm, flutter 5 Hz, mean +5 dB", c.s.wpm = 25, c.s.fade = 1, c.s.fade_hz = 5, c.db = 5);
  H("on the air: hand 22, fading, crashes, neighbour, +5 dB", c.s.wpm = 22, c.s.fade = 1, c.s.fade_hz = 0.2, c.crash = 0.5, c.other_hz = 850, c.other_db = 3, c.db = 5);
  H("on the air: the same, weaker, 0 dB", c.s.wpm = 22, c.s.fade = 1, c.s.fade_hz = 0.2, c.crash = 0.5, c.other_hz = 850, c.other_db = 3, c.db = 0);
  T("through a 500 Hz filter, -6 dB", c.filter = 500, c.db = -6);
  T("through a 250 Hz filter, -6 dB", c.filter = 250, c.db = -6);
  T("through a 100 Hz filter, -6 dB", c.filter = 100, c.db = -6);
#define F(nm, f) none(nm, f)
#ifndef THEIRS
#define C(nm, ...) do { crowd c = { .name = nm, .n = 6, .low = 300, .high = 2700, .apart = 120, .db0 = -5, .db1 = 15 }; __VA_ARGS__; crowds(&c, overs); } while (0)
  C("several: six, 120 Hz apart or more, -5..15 dB", c.n = 6);
  C("several: eight, 60 Hz apart or more, 0..15 dB", c.n = 8, c.apart = 60, c.db0 = 0);
  C("several: four within 400 Hz, 0..10 dB", c.n = 4, c.low = 500, c.high = 900, c.apart = 70, c.db0 = 0, c.db1 = 10);
  C("several: two, one 30..40 dB up", c.n = 2, c.db0 = 5, c.db1 = 40);
  C("several: one in a 250 Hz filter, -5..15 dB", c.n = 1, c.low = 640, c.high = 760, c.filter = 250);
  C("several: one in a 100 Hz filter, -5..15 dB", c.n = 1, c.low = 680, c.high = 720, c.filter = 100);
  C("several: three, the dial moves 300 Hz", c.n = 3, c.high = 2300, c.move = 300);
  C("several: two among 20 FT8 stations, 5..15 dB", c.n = 2, c.db0 = 5, c.ft8 = 1);
#endif
  F("nothing: noise", m_noise);
  F("nothing: noise, 250 Hz filter", m_narrow);
  F("nothing: static crashes", m_crash);
  F("nothing: carriers", m_carrier);
  F("nothing: FT8, 20 stations", m_ft8);
  F("nothing: RTTY and PSK31", m_rtty);
  F("nothing: speech", m_speech);
  F("nothing: a carrier switched on and off", m_tune);
  F("nothing: pulsing mains buzz", m_buzz);
  H("hand 20 wpm +10 dB, through the buzz, tone between two lines", c.buzz = 0.4);
  H("hand 20 wpm +10 dB, through the buzz, tone on a line", c.buzz = 0.4, c.s.hz = 720);
  return 0;
}
