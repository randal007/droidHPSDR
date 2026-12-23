/*
 * wspr_test.c — the WSPR app without a radio (tools/wspr/build.sh): a made-up band through apps/wspr/wspr_app.c with a clock
 * of its own (an hour takes seconds), and the beacon's rules and sound. When WSJT-X's wsprd is installed on this PC, it
 * decodes the same band and our own transmission too. GPL v3 or later.
 */
#include "wspr_app.c"

#include "radio.h"
#include "receiver.h"
#include "transmitter.h"
#include "vfo.h"
#include "wspr_encode.h"

/* ---- the radio's side ---- */
static double T = 1800000000;                  /* now; 1800000000 / 120 is a whole number */
double wspr_wall(void) { return T; }
static TRANSMITTER tx_;
TRANSMITTER *transmitter = &tx_;
_Atomic int tune;
int high_swr_seen;
atomic_int droid_drive_cap = 100;
static int on_air, refuse, mox_works = 1, limit = 120, held;
static long long freq = 14095600;
int radio_is_transmitting(void) { return on_air; }
int droid_mox_request(void *d) { on_air = d && mox_works; return 0; }
int droid_tx_operator_ptt(void) { return held; }
int droid_tx_time_limit(void) { return limit; }
int app_tx_why_not(int a, int b) { (void)a; (void)b; return refuse; }
long long app_heard_on(void) { return freq; }
int app_tap_muted(void) { return 0; }
void app_tap(int a, app_sound_fn f) { (void)a; (void)f; }
void awf_zoom(int v) { (void)v; }
void droid_log(const char *f, ...) { (void)f; }

static int good, all;
static void ck(const char *what, int ok, const char *info) {
  all++; good += !!ok;
  printf("%s %s%s%s\n", ok ? "PASS" : "FAIL", what, info && *info ? "   " : "", info ? info : "");
}

/* ---- a band ---- */
#define FS 12000
typedef struct { const char *call, *grid; int dbm; double hz, dt, snr; } stn;
static const stn BAND[] = {
  { "K1ABC", "FN42", 37, 1410.3, 0.1, -5 }, { "W9XYZ", "EN52", 23, 1432.0, -0.6, -18 }, { "G4XYZ", "IO91", 20, 1451.5, 0.3, -24 },
  { "JA1XYZ", "PM95", 33, 1463.2, 1.1, -12 }, { "ZL2ABC", "RE78", 23, 1480.9, 0.0, -26 }, { "VK3ABC", "QF22", 30, 1500.4, 2.0, -20 },
  { "DL1ABC", "JO62", 27, 1522.7, 0.2, 3 }, { "PY2ABC", "GG66", 37, 1541.0, 0.5, -22 }, { "KH6XYZ", "BL11", 10, 1558.8, -0.3, -15 },
  { "N5ABC", "EM12", 17, 1590.2, 0.1, -9 },
};
enum { NB = sizeof BAND / sizeof BAND[0] };
static float air[WSPR_SLOT * FS];
static double gauss(void) { double u = (rand() + 1.0) / (RAND_MAX + 2.0), v = rand() / (double)RAND_MAX; return sqrt(-2 * log(u)) * cos(2 * M_PI * v); }
static void make_band(int stations) {
  const double noise = 0.02;                   /* an RMS over 6 kHz: 2500 Hz of it is noise * sqrt(2500 / 6000) */
  for (int i = 0; i < WSPR_SLOT * FS; i++) air[i] = (float)(noise * gauss());
  for (int s = 0; s < stations; s++) {
    uint8_t y[162];
    if (wspr_encode(BAND[s].call, BAND[s].grid, BAND[s].dbm, y)) { ck("encode", 0, BAND[s].call); continue; }
    double a = noise * sqrt(2 * 2500.0 / 6000) * pow(10, BAND[s].snr / 20), ph = s;
    long at = lround((1 + BAND[s].dt) * FS);
    for (long n = 0; n < 162L * 8192; n++) {
      ph += 2 * M_PI * (BAND[s].hz + 12000.0 / 8192 * (y[n / 8192] - 1.5)) / FS;
      if (at + n < WSPR_SLOT * FS) air[at + n] += (float)(a * sin(ph));
    }
  }
}
static void wav(const char *name, const float *x, long n, double scale) {
  FILE *f = fopen(name, "wb");
  uint32_t b = (uint32_t)n * 2, h[11] = { 0x46464952, b + 36, 0x45564157, 0x20746d66, 16, 0x00010001, FS, FS * 2, 0x00100002, 0x61746164, b };
  fwrite(h, 4, 11, f);
  for (long i = 0; i < n; i++) { int16_t v = (int16_t)lround(x[i] * scale); fwrite(&v, 2, 1, f); }
  fclose(f);
}

/* the band from second a to second b of the slot that comes, in 20 ms blocks as the receiver gives them */
static double base;
static void next_slot(void) { base = ceil(T / WSPR_SLOT) * WSPR_SLOT; if (base < T + 1e-6) base = T; }
static void play(double a, double b) {
  for (double t = a; t < b - 1e-9; t += 0.02) {
    T = base + t + 0.02;
    sound(air + lround(t * FS), FS / 50, base + t, 0);
    if (lround(t * 50) % 5 == 4) step();
  }
}
static void quiet(double a, double b) { for (double t = a; t < b; t += 0.1) { T = base + t; step(); } }
static char *ev;                               /* what it said */
static int spots(void) { free(ev); ev = droid_wspr_take(); int n = 0; for (char *p = ev; p && *p; p = strchr(p, '\n') + 1) n += p[0] == 's'; return n; }
static int said(const char *w) { return ev && strstr(ev, w) != NULL; }
static int heard(void) { const char *p = ev ? strstr(ev, "e\t") : NULL; int h = -1; if (p) sscanf(p, "e\t%*d\t%*d\t%*d\t%*d\t%d", &h); return h; }

/* ---- the beacon ---- */
static char st[200];
static int F(int i) { char *p = st; while (i-- && p) p = strchr(p, '\t') ? strchr(p, '\t') + 1 : NULL; return p ? atoi(p) : -99; }
static void state(void) { wspr_tx_state(st, sizeof st); }
static void run(double s) { for (double e = T + s; T < e; T += 0.05) { droid_wspr_tx_poll(); } state(); }
static void to_slot(double in) { T = (floor(T / WSPR_SLOT) + 1) * WSPR_SLOT - 0.05; droid_wspr_tx_poll(); run(0.05 + in); }

int main(void) {
  char info[200];
  setvbuf(stdout, NULL, _IOLBF, 0);
  /* the decoder, through the app */
  make_band(NB);
  atomic_store(&on, 1); atomic_store(&opened, 1); now_opened = 1;
  next_slot(); play(0, 120); int n = spots();
  int right = 0;
  for (int s = 0; s < NB; s++) {
    double want = BAND[s].hz; int hit = 0;
    for (char *p = ev; p && *p; p = strchr(p, '\n') + 1) {
      long long sl, d; int snr, dbm; float dt, hz; char c[16], g[8];
      if (sscanf(p, "s\t%lld\t%lld\t%d\t%f\t%f\t%15s\t%7s\t%d", &sl, &d, &snr, &dt, &hz, c, g, &dbm) != 8 || strcmp(c, BAND[s].call)) continue;
      if (getenv("V")) printf("  %s: %d dB %.1f s %.1f Hz, was %.0f dB %.1f s %.1f Hz\n", c, snr, dt, hz, BAND[s].snr, BAND[s].dt, want);
      hit = sl == (long long)base && d == freq && !strcmp(g, BAND[s].grid) && dbm == BAND[s].dbm && fabs(hz - want) < 0.8 && fabs(dt - BAND[s].dt) < 0.25 && fabs(snr - BAND[s].snr) <= 2;
      if (!hit) printf("  %s: %d dB %.1f s %.1f Hz, was %.0f dB %.1f s %.1f Hz\n", c, snr, dt, hz, BAND[s].snr, BAND[s].dt, want);
    }
    right += hit;
  }
  snprintf(info, sizeof info, "%d decoded, %d of %d right", n, right, NB);
  ck("a band of ten stations, -26 dB to +3: all of them, nothing else, right in every way", n == NB && right == NB, info);
  ck("...and the slot's end is said", heard() == 1, strstr(ev, "e\t"));
  next_slot(); play(9, 120); n = spots(); snprintf(info, sizeof info, "%d", n); ck("opened 9 s into a slot: that one is decoded too", n >= NB - 2 && heard() == 1, info);
  next_slot(); quiet(0, 20); play(20, 120); n = spots(); ck("...20 s into it: not", n == 0 && heard() == 0, NULL);
  next_slot(); play(0, 40); play(45, 120); n = spots(); snprintf(info, sizeof info, "%d", n); ck("5 s without sound in the middle: what's after it still fits", n >= NB - 2 && heard() == 1, info);
  next_slot(); play(0, 60); freq = 7038600; play(60, 120); n = spots(); ck("another band after a minute: nothing from that slot", n == 0 && heard() == 0, NULL);
  next_slot(); play(0, 120); n = spots(); ck("...the next one is that band's", n == NB && said("\t7038600\t"), NULL);
  freq = 14095600;
  next_slot(); play(0, 50); T -= 400; base = T; for (int i = 0; i < 20; i++) { T += 0.1; step(); } spots(); next_slot(); play(0, 120); n = spots(); ck("the clock set back 7 minutes: goes on from there", n == NB, NULL);

  /* empty noise, 20 slots: no made-up stations */
  n = 0;
  for (int k = 0; k < 20; k++) { make_band(0); next_slot(); play(0, 120); n += spots(); }
  snprintf(info, sizeof info, "%d in 20 slots", n); ck("noise alone decodes to nothing", n == 0, info);

  /* the beacon */
  tx_.drive = 100;
  droid_wspr_cmd("set\tVE7XYZ\tCN89\t1500\t200\t-1"); state();
  ck("opened: off, 200 mW is 23 dBm", F(0) == 0 && F(1) == 0 && F(3) == 200 && F(4) == 23, st);
  to_slot(5); ck("...and it stays off the air", !on_air, NULL);
  droid_wspr_cmd("tx\t1"); run(2); ck("every slot: not in the middle of this one", !on_air && F(0) == 1, st);
  to_slot(0.2); int a = on_air; run(0.3); ck("on the air 0.3 s into the next", !a && on_air && F(1) == 1 && !strcmp(strrchr(st, '\t') + 1, "VE7XYZ CN89 23"), st);
  T += 110; run(1.0); a = on_air; run(1.0); ck("...until 111.8 s", a && !on_air, NULL);
  ck("...that slot isn't decoded", wspr_tx_sent_in((int64_t)floor(T / 120) * 120), NULL);
  to_slot(1); a = on_air; droid_wspr_cmd("tx\t0"); run(0.2); ck("off: stops at once", a && !on_air && F(0) == 0, st);
  struct { const char *what; int *v; int bad, good, why; } W[] = { { "Transmit is off", &refuse, TXR_DISABLED, 0, TXR_DISABLED }, { "a TX timeout of 60 s", &limit, 60, 120, FTS_TIME } };
  for (int i = 0; i < 2; i++) {
    *W[i].v = W[i].bad; droid_wspr_cmd("tx\t3"); run(1.5);
    snprintf(info, sizeof info, "%s: says so at once, and is off", W[i].what); ck(info, F(0) == 0 && F(5) == W[i].why, st);
    *W[i].v = W[i].good;
  }
  droid_wspr_cmd("tx\t1"); refuse = FTS_BUSY; to_slot(5); ck("something else on the air: this slot is left out, the beacon goes on", !on_air && F(0) == 1 && F(5) == FTS_BUSY, st); refuse = 0;
  to_slot(1); ck("...and sends in the next", on_air && F(5) == 0, st);
  freq += 1000; run(0.2); ck("the frequency moves: stops, off", !on_air && F(0) == 0 && F(5) == FTS_MOVED, st); freq -= 1000;
  droid_wspr_cmd("tx\t1"); to_slot(1); tx_.fwd = 1; tx_.swr = 5; run(1); ck("SWR 5: stops, off", !on_air && F(0) == 0 && F(5) == FTS_SWR, st); tx_.swr = 1;
  droid_wspr_cmd("tx\t1"); to_slot(1); held = 1; droid_wspr_operator(); state(); ck("PTT: it's the operator's", !droid_wspr_keyed() && F(0) == 0 && F(5) == FTS_OPERATOR, st); held = 0; on_air = 0;
  droid_wspr_cmd("tx\t1"); to_slot(1); droid_wspr_on(0); atomic_store(&on, 0); run(0.2); ck("closed: stops, off", !on_air && F(0) == 0, st);
  droid_wspr_cmd("set\tVE7XYZ/P\tCN89\t1500\t200\t-1"); droid_wspr_cmd("tx\t1"); state(); ck("a call with /P: can't", F(0) == 0 && F(5) == FTS_MESSAGE, st);
  droid_wspr_cmd("set\t\tCN89\t1500\t200\t-1"); droid_wspr_cmd("tx\t1"); state(); ck("no call: can't", F(0) == 0 && F(5) == FTS_NO_CALL, st);
  tx_.drive = 10; droid_wspr_cmd("set\tVE7XYZ\tCN89\t1500\t2000\t-1"); state(); ck("2 W asked, the drive gives 0.5: says 27 dBm", F(3) == 500 && F(4) == 27, st);
  droid_wspr_cmd("set\tVE7XYZ\tCN89\t1500\t200\t50"); state(); ck("with an amplifier: says what you say", F(4) == 50, st);
  tx_.drive = 0; droid_wspr_cmd("tx\t1"); run(1.5); ck("the drive at 0: says so, and is off", !on_air && F(0) == 0 && F(5) == FTS_DRIVE, st);
  tx_.drive = 100; droid_wspr_cmd("tx\t1"); to_slot(1); int up = on_air; tx_.drive = 0; run(0.3); ck("...and moved to 0 while it sends: stops, off", up && !on_air && F(0) == 0 && F(5) == FTS_DRIVE, st);
  tx_.drive = 100; droid_wspr_cmd("set\tVE7XYZ\tCN89\t1500\t200\t-1");

  /* one in five, a day long: once in every five, any of them, never the same row of minutes */
  int in[5] = { 0 }, total = 0, gap_ = 0, longest = 0;
  droid_wspr_cmd("tx\t5"); T = (floor(T / 120) + 1) * 120 - 0.5; run(0.45);
  int64_t s0 = (int64_t)floor(T / 120) + 1;
  for (int k = 0; k < 720; k++) {
    to_slot(1);
    if (on_air) { in[((int64_t)floor(T / 120) - s0) % 5]++; total++; if (gap_ > longest) longest = gap_; gap_ = 0; T += 111; run(0.5); } else gap_++;
  }
  snprintf(info, sizeof info, "%d overs: %d %d %d %d %d, longest wait %d slots", total, in[0], in[1], in[2], in[3], in[4], longest);
  ck("one slot in five for a day: 144 overs, spread, at most 8 slots between two", total >= 143 && total <= 145 && longest <= 8 && in[0] && in[1] && in[2] && in[3] && in[4], info);
  droid_wspr_cmd("tx\t0"); run(0.2);

  /* the sound of an over, as the receiver would get it back */
  uint8_t y[162]; wspr_encode("VE7XYZ", "CN89", 23, y);
  double ph = 0, sum = 0;
  memset(air, 0, sizeof air);
  for (long i = 0; i < WSPR_TX_LEN; i++) { sum += wspr_tx_sample(y, 1487, i, &ph); if (i % 4 == 3) { air[FS + i / 4] = (float)(sum / 4); sum = 0; } }
  for (int i = 0; i < WSPR_SLOT * FS; i++) air[i] += (float)(0.5 * gauss());
  wav("own.wav", air, WSPR_SLOT * FS, 5000);
  atomic_store(&on, 1); slot = -1; next_slot(); play(0, 120); n = spots();
  ck("our own transmission decodes", n == 1 && said("\tVE7XYZ\tCN89\t23\n") && (said("\t1487.") || said("\t1486.")), ev);
  srand(7); make_band(NB); wav("band.wav", air, WSPR_SLOT * FS, 20000);
  next_slot(); play(0, 120); n = spots(); printf("ours, band.wav: %d\n%s", n, ev);
  printf("WSPR: %d/%d\n", good, all);
  return good != all;
}
