/*
 * robot.c — a band that answers: linked with deskHPSDR's radio simulator (tools/ft8/build.sh --robot makes
 * build-android/ft8/robotsim, run like hpsdrsim -hermeslite2), it puts a few made-up FT8 stations into the received
 * samples and decodes what the app really transmits. K1ABC calls CQ and works whoever answers; W9ZZZ answers a CQ.
 * Both use the app's own QSO logic from the other side (ft8_qso.c). The rest only fill the band.
 * Old protocol, UDP. Run it in its own network (tools/host-test/run.sh): it answers discovery like a radio.
 * GPL v3 or later.
 */
#include <math.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include "ft8_decode.h"
#include "ft8_qso.h"

static double wall(void) { struct timespec t; clock_gettime(CLOCK_REALTIME, &t); return t.tv_sec + t.tv_nsec * 1e-9; }

typedef struct { ftq q; int hz; double db; const char *script[4]; int seq; uint8_t tones[FT8D_MAX_SYMBOLS]; volatile double t0; double ph; int64_t slot; } stn;
static stn S[] = {
  { .hz = 1200, .db = -12, .seq = 0 }, { .hz = 1850, .db = -18, .seq = 1 },
  { .hz = 640, .db = -6, .seq = 0, .script = { "CQ JA1XYZ PM95" } }, { .hz = 2210, .db = -20, .seq = 1, .script = { "CQ DX ZL2ABC RE78" } },
  { .hz = 900, .db = -14, .seq = 0, .script = { "DL1ABC G4XYZ IO91", "DL1ABC G4XYZ R-07", "DL1ABC G4XYZ 73" } },
  { .hz = 900, .db = -10, .seq = 1, .script = { "G4XYZ DL1ABC -11", "G4XYZ DL1ABC RR73", "CQ DL1ABC JO62" } },
  { .hz = 1610, .db = -3, .seq = 1, .script = { "CQ N5ABC EM12" } }, { .hz = 2480, .db = -16, .seq = 0, .script = { "CQ PY2ABC GG66" } },
};
enum { N = sizeof S / sizeof S[0] };
static int mode;                       /* ROBOT_MODE=4 or 2: FT4, FT2 */
#define M (ft8d_modes[mode])

/* what the app sends: its TX samples, 48 kHz, by the clock */
#define CAP (48000 * 15)
static float tx[CAP]; static int64_t tx_slot = -1; static long tx_n; static int was_mox; static long tx_got; static double tx_begin, tx_end;
static volatile uint32_t rx_freq = 14074000, tx_freq = 14074000; static volatile int nrx = 1, rate = 48000;

static void on_tx(const uint8_t *b) {
  static double last;
  for (int f = 0; f < 2; f++) {
    const uint8_t *p = b + 8 + f * 512;
    int c0 = p[3], a = c0 >> 1, mox = c0 & 1;
    uint32_t w = (uint32_t)p[4] << 24 | p[5] << 16 | p[6] << 8 | p[7];
    if (a == 0) { nrx = ((p[7] >> 3) & 7) + 1; rate = 48000 << (p[4] & 3); }
    if (a == 1) tx_freq = w;
    if (a == 2) rx_freq = w;
    if (mox) {
      double t = wall();
      if (!was_mox || t - last > 0.5) { tx_slot = (int64_t)floor((t + 0.5) / M.period); tx_n = lround((t - tx_slot * M.period) * 48000); tx_got = 0; tx_begin = t; }
      tx_got += 63; tx_end = t;
      last = t;
      for (int i = 0; i < 63; i++, tx_n++) {
        const uint8_t *s = p + 8 + 8 * i;
        if (tx_n >= 0 && tx_n < CAP) tx[tx_n] = (int16_t)(s[4] << 8 | s[5]) / 32768.f;
      }
    }
    was_mox = mox;
  }
}

ssize_t __real_recvfrom(int, void *, size_t, int, struct sockaddr *, socklen_t *);
ssize_t __wrap_recvfrom(int s, void *b, size_t n, int f, struct sockaddr *a, socklen_t *l) {
  ssize_t r = __real_recvfrom(s, b, n, f, a, l);
  const uint8_t *p = b;
  if (r == 1032 && p[0] == 0xEF && p[1] == 0xFE && p[2] == 1 && p[3] == 2) on_tx(p);
  return r;
}

static void add24(uint8_t *p, double v) {
  int x = (int32_t)((uint32_t)p[0] << 24 | p[1] << 16 | p[2] << 8) >> 8;
  x += (int)lrint(v * 8388607);
  p[0] = x >> 16; p[1] = x >> 8; p[2] = x;
}

ssize_t __real_sendto(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
ssize_t __wrap_sendto(int s, const void *b, size_t n, int f, const struct sockaddr *a, socklen_t l) {
  static double t;   /* the samples' own clock, near the wall's */
  uint8_t *p = (uint8_t *)b;
  if (n != 1032 || p[0] != 0xEF || p[1] != 0xFE || p[3] != 6) return __real_sendto(s, b, n, f, a, l);
  if (fabs(wall() - t) > 0.1) t = wall();
  /* a matched antenna: the simulator's reverse power (status 2) reads as SWR 7 */
  for (int fr = 0; fr < 2; fr++) { uint8_t *c = p + 8 + 512 * fr + 3; if ((c[0] & 0xF8) == 0x10) { int v = (c[1] << 8 | c[2]) / 8; c[1] = v >> 8; c[2] = v; } }
  int sz = 6 * nrx + 2;
  for (int fr = 0; fr < 2; fr++) for (int i = 0; i < 504 / sz; i++) {
    double si = 0, sq = 0;
    for (int k = 0; k < N; k++) {
      double at = t - S[k].t0;
      if (S[k].t0 == 0 || at < 0 || at >= M.symbols * M.symbol / 48000.0) continue;
      S[k].ph += 2 * M_PI * ((double)tx_freq - rx_freq + S[k].hz + 48000.0 / M.symbol * S[k].tones[(int)(at * 48000 / M.symbol)]) / rate;
      double g = 2e-5 * pow(10, S[k].db / 20);
      si += g * cos(S[k].ph); sq += g * sin(S[k].ph);
    }
    uint8_t *q = p + 8 + 512 * fr + 8 + i * sz;
    double no = 2e-6 * sqrt(rate / 48000.0);   /* some noise of its own */
    add24(q, sq + no * (rand() / (double)RAND_MAX - .5)); add24(q + 3, si + no * (rand() / (double)RAND_MAX - .5));   /* HPSDR's order: Q, I */
    t += 1.0 / rate;
  }
  return __real_sendto(s, b, n, f, a, l);
}

static char heard[64]; static float heard_hz;
static void got(void *c, const ft8d_msg *m) { (void)c; snprintf(heard, sizeof heard, "%s", m->text); heard_hz = m->freq; }

static void *band(void *arg) {
  (void)arg;
  static const char *CALL[2][2] = { { "K1ABC", "FN42" }, { "W9ZZZ", "EN52" } };
  for (int i = 0; i < 2; i++) { snprintf(S[i].q.my, 13, "%s", CALL[i][0]); snprintf(S[i].q.mygrid, 5, "%s", CALL[i][1]); S[i].q.autoseq = 1; }
  const char *e = getenv("ROBOT_MODE");
  mode = e && *e == '4' ? FT8D_FT4 : e && *e == '2' ? FT8D_FT2 : FT8D_FT8;
  for (int i = 0; i < 2; i++) S[i].q.period = M.period;
  int64_t done = -1;
  for (;;) {
    nanosleep(&(struct timespec){ .tv_nsec = 20000000 }, NULL);
    double t = wall();
    int64_t slot = (int64_t)floor(t / M.period);
    double in = t - slot * M.period;
    const int64_t sec = (int64_t)(slot * M.period);
    if (in > M.need / (double)FT8D_RATE - 0.2 && done != slot) {   /* what did the app send? */
      done = slot;
      static int16_t w[FT8D_SLOT_SAMPLES];
      double pk = 0;
      if (tx_slot == slot) for (int i = 0; i < CAP; i++) if (fabsf(tx[i]) > pk) pk = fabsf(tx[i]);
      if (pk > 1e-4) {
        for (int i = 0; i < M.samples; i++) w[i] = (int16_t)((tx[4 * i] + tx[4 * i + 1] + tx[4 * i + 2] + tx[4 * i + 3]) / 4 / pk * 2000 + rand() % 200 - 100);
        memset(tx, 0, sizeof tx);
        heard[0] = 0;
        ft8d_opts o; ft8d_opts_default(&o); o.fmax = 3000; o.ap = 0; o.mode = mode;
        ft8d_decode_slot(w, M.samples, &o, got, NULL);
        printf("ROBOT heard \"%s\" at %.0f Hz (%.2f s of samples in %.2f s)\n", heard, heard_hz, tx_got / 48000.0, tx_end - tx_begin);
        if (!heard[0]) { FILE *o = fopen("notheard.s16", "wb"); if (o) { fwrite(w, 2, M.samples, o); fclose(o); } }
        fflush(stdout);
        ftq_msg m;
        if (heard[0] && ftq_parse(heard, "", &m)) {
          if (!strncmp(heard, "CQ ", 3) && S[1].q.step == QS_NONE) ftq_call(&S[1].q, sec, (int)heard_hz, -9, heard, (int64_t)t);
          for (int k = 0; k < 2; k++) if (ftq_rx(&S[k].q, sec, (int)heard_hz, -9 - k, heard, (int64_t)t) & QE_LOG) { printf("ROBOT %s logged %s\n", S[k].q.my, S[k].q.log.call); fflush(stdout); }
        }
      }
    }
    if (in < M.late * 0.6) for (int k = 0; k < N; k++) {
      if (S[k].slot == slot) continue;
      S[k].slot = slot;
      char m[40];
      int go = 0;
      if (k < 2) {
        if (k == 0 && !S[0].q.armed) { S[0].q.cq_seq = 0; ftq_cq(&S[0].q, (int64_t)t); }
        if (k == 1 && !S[1].q.armed) ftq_clear(&S[1].q);
        if (S[k].q.armed && S[k].q.tx_seq == (slot & 1)) {
          go = ftq_next(&S[k].q, m, 0);
          if (go) ftq_begin(&S[k].q); else ftq_idle(&S[k].q);
        }
      } else if (S[k].seq == (slot & 1)) {
        int c = 0; while (c < 4 && S[k].script[c]) c++;
        snprintf(m, sizeof m, "%s", S[k].script[slot / 2 % c]); go = 1;
      }
      if (go && ft8d_encode(mode, m, S[k].tones)) {
        S[k].t0 = slot * M.period + M.start;
        if (k < 2) { printf("ROBOT %s sends \"%s\"\n", S[k].q.my, m); if (ftq_sent(&S[k].q, (int64_t)t) & QE_LOG) printf("ROBOT %s logged %s\n", S[k].q.my, S[k].q.log.call); fflush(stdout); }
      }
    }
  }
  return NULL;
}
__attribute__((constructor)) static void begin(void) { pthread_t th; pthread_create(&th, NULL, band, NULL); }
