/*
 * navtex_test.c — NAVTEX without a radio: coast stations (navtex_sim.h) through noise, fading, static and neighbours into the app's
 * own receiver (apps/navtex/), with the frame (apps.c) played by this file. Characters wrong in %: edits against what was sent, a
 * character the receiver marks as lost counts too. OX=1 (build.sh): OpenX6100's receiver beside it.
 *   navtex_test [quick]           all of it
 *   navtex_test one KIND DB SEED  how one of the table's reads: the KINDth band (0..)
 *   navtex_test make OUT.f32 GAP TEXTFILE...   a band for the simulator (48 kHz floats): each file a transmission, GAP s between them
 *   navtex_test wav FILE          what's in a recording (16 bits, mono; 12, 24 or 48 kHz; the tones around 1500 Hz) GPL v3 or later.
 */
#include <stdarg.h>
#include <time.h>

#include "app_tap.h"
#include "app_tx.h"
#include "apps.h"
#include "navtex_app.h"
#include "navtex_sim.h"
#ifdef OX
#include "decoder.h"
#include "sitorb.h"
#endif

extern const droid_app app_navtex;
#define CTR NAVTEX_CENTRE

/* ---- the frame ---- */
static char out[1 << 22];                       /* its lines */
static size_t on;
static long long dial = 516500;
long long app_heard_on(void) { return dial; }
static int muted;
int app_tap_muted(void) { return muted; }
static double t_mono = 100;
double sim_mono(void) { return t_mono; }
void app_say(const char *f, ...) {
  va_list a;
  va_start(a, f);
  if (on < sizeof out - 5000) on += (size_t)vsnprintf(out + on, 4096, f, a), out[on++] = '\n', out[on] = 0;
  va_end(a);
}
static void cmd(const char *f, ...) {
  char b[200], *w[17];
  va_list v;
  va_start(v, f);
  vsnprintf(b, sizeof b, f, v);
  va_end(v);
  int n = 0;
  for (char *p = b; n < 16;) { w[n++] = p; p = strchr(p, '\t'); if (!p) break; *p++ = 0; }
  for (int i = n; i < 17; i++) w[i] = "";
  app_navtex.cmd(n, w);
}

static int pass, all;
static void ok(int good, const char *f, ...) {
  char b[600];
  va_list v;
  va_start(v, f);
  vsnprintf(b, sizeof b, f, v);
  va_end(v);
  all++;
  pass += good;
  printf("%s %s\n", good ? "ok  " : "FAIL", b);
  fflush(stdout);
}

/* ---- what came out of it ---- */
static char text[400000], sure[400000];         /* the pieces put together; a lost character is '*' */
static int tn, pieces, stations;
static double first;                            /* s after which the first station was said to be there */
static void collect(void) {
  tn = pieces = stations = 0;
  for (char *l = out; *l;) {
    char *e = strchr(l, '\n'), line[400];
    snprintf(line, sizeof line, "%.*s", (int)(e - l), l);
    if (l[0] == 't') {
      char what = 0, t[200] = "", q[200] = "";
      char *w[8] = { 0 };
      int n = 0;
      for (char *p = line; n < 8;) { w[n++] = p; p = strchr(p, '\t'); if (!p) break; *p++ = 0; }
      if (n == 8) { what = *w[5]; snprintf(t, sizeof t, "%s", w[6]); snprintf(q, sizeof q, "%s", w[7]); }
      pieces++;
      stations += what == '+';
      for (int i = 0; t[i] && tn < (int)sizeof text - 1; i++) { text[tn] = t[i] == '~' ? '\n' : q[i] == '0' ? '*' : t[i]; sure[tn++] = q[i]; }
    }
    l = e + 1;
  }
  text[tn] = sure[tn] = 0;
}
static double t_utc = 1.8e9, spent, listened;
static int seen;
static void run(float *x, int n) {              /* sound, in blocks of 20 ms, a tick every 100 ms */
  struct timespec a, b;
  clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &a);
  for (int i = 0; i < n; i += 240) {
    app_navtex.audio(x + i, n - i < 240 ? n - i : 240, t_utc, 0);
    t_utc += 0.02;
    t_mono += 0.02;
    if (i % 1200 == 0) app_navtex.tick();
    if (!seen && strstr(out, "\ns\t1\t")) { seen = 1; first = i / 12000.0; }
  }
  clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &b);
  spent += (double)(b.tv_sec - a.tv_sec) + (double)(b.tv_nsec - a.tv_nsec) * 1e-9;
  listened += n / 12000.0;
}
static void hear(void) {                        /* the band, from opening to closing */
  on = 0;
  out[0] = 0;
  seen = 0;
  first = -1;
  app_navtex.open();
  run(band, bn);
  app_navtex.close();
  collect();
}

#ifdef OX
static char ox[20000];
static int oxn;
static void ox_got(int c, int q, void *u) { (void)u; if (q != NAVTEX_Q_EVENT && c != '\r' && oxn < 19999) { ox[oxn++] = (char)c; ox[oxn] = 0; } }
static double theirs(const char *msg) {
  sitorb_t *s = sitorb_create(12000, CTR, 0);
  sitorb_set_callback(s, ox_got, NULL);
  oxn = 0;
  ox[0] = 0;
  for (int i = 0; i + 240 <= bn; i += 240) sitorb_process(s, band + i, 240);
  sitorb_destroy(s);
  int n = (int)strlen(msg), e = edits(msg, ox);
  return 100.0 * (e > n ? n : e) / n;
}
#endif

/* made up, but as they are */
static const char MSG[] = "\nZCZC HA42\n231410 UTC DEC 26\nPRINCE RUPERT COAST GUARD RADIO\nNAVWARN P1234/26\nSTRAIT OF GEORGIA. 1. CABLE OPERATIONS BY M/V PACIFIC DAWN "
  "UNTIL 28 DEC\nBOUNDED BY 49-12.5N 123-45.2W, 49-10.1N 123-40.0W AND 49-05.8N 123-52.7W.\nWIDE BERTH OF 1 NM REQUESTED.\n2. LIGHT BUOY U42 REPORTED UNLIT.\n"
  "3. CANCEL THIS MSG 290001 UTC DEC 26.\nWIND WARNING HECATE STRAIT. SOUTHEAST 40 KNOTS INCREASING TO 50 NEAR MIDNIGHT.\nSEAS 4 TO 6 METRES.\nNNNN\n";

typedef struct { const char *name; sim_tx t; double crash, car, cardb; double most[6]; } bandkind;
static const double LEVEL[6] = { 10, 3, 0, -3, -5, -8 };
/* the most that may be wrong, %, with some room over what was measured (12 tries each) */
static const bandkind BAND[] = {
  { "noise only", { 0 }, 0, 0, 0, { 0.3, 0.3, 0.3, 0.3, 0.8, 7 } },
  { "25 Hz off", { .hz = 25 }, 0, 0, 0, { 0.3, 0.3, 0.3, 0.3, 0.8, 7 } },
  { "55 Hz off", { .hz = -55 }, 0, 0, 0, { 0.3, 0.3, 0.3, 0.3, 0.8, 8 } },
  { "clock 2000 ppm off", { .ppm = 2000 }, 0, 0, 0, { 0.3, 0.3, 0.3, 0.3, 1, 10 } },
  { "clock 200 ppm off", { .ppm = 200 }, 0, 0, 0, { 0.3, 0.3, 0.3, 0.3, 1, 8 } },
  { "drifting 18 Hz a minute", { .drift = 0.3 }, 0, 0, 0, { 0.3, 0.3, 0.3, 0.3, 1, 8 } },
  { "slow fading", { .fade = 0.1 }, 0, 0, 0, { 4, 8, 14, 25, 38, 65 } },
  { "fast fading", { .fade = 1 }, 0, 0, 0, { 1, 1.5, 3, 9, 20, 45 } },
  { "each tone fading by itself", { .fade = 0.2, .sel = 0.2 }, 0, 0, 0, { 1, 1, 2, 8, 16, 45 } },
  { "static every 2 s", { 0 }, 2, 0, 0, { 1, 1, 1.5, 3, 5, 20 } },
  { "static twice a second", { 0 }, 0.5, 0, 0, { 12, 12, 17, 22, 32, 60 } },
  { "a carrier 215 Hz beside, 20 dB", { 0 }, 0, 300, 20, { 0.3, 0.3, 0.3, 3, 20, 101 } },
  { "a carrier between the tones, 0 dB", { 0 }, 0, 10, 0, { 0.3, 0.3, 0.3, 0.3, 5, 60 } },
};

static sim_tx make(const bandkind *b, double db) {
  sim_tx t = b->t;
  t.hz += CTR;
  t.at = 3 + uni();
  t.db = db;
  noise(85, 1);
  station(MSG, t);
  if (b->crash > 0) crashes(b->crash);
  if (b->cardb || b->car) carrier(CTR + b->car, b->cardb);
  return t;
}
static void levels(int tries) {
  puts("Characters wrong or lost, %, at so many dB in 2.5 kHz"
#ifdef OX
       "; behind the stroke OpenX6100's receiver"
#endif
       );
  printf("%-36s", "");
  for (int l = 0; l < 6; l++) printf("%12.0f", LEVEL[l]);
  puts("");
  long letters = 0, sworn = 0, sworn_wrong = 0;
  double lock[6] = { 0 };
  for (size_t k = 0; k < sizeof BAND / sizeof *BAND; k++) {
    const bandkind *b = &BAND[k];
    double e[6];
    int bad = 0;
    printf("%-36s", b->name);
    for (int l = 0; l < 6; l++) {
      double sum = 0, o = 0;
      for (int i = 0; i < tries; i++) {
        seed(i * 100 + l);
        sim_tx t = make(b, LEVEL[l]);
        hear();
        int n = (int)strlen(MSG), d = edits(MSG, text);
        sum += 100.0 * (d > n ? n : d) / n;
        if (!k) lock[l] = fmax(lock[l], first < 0 ? 99 : first - t.at);
#ifdef OX
        o += theirs(MSG);
#endif
        /* in noise alone and in fast fading: is "sure" really that? where nothing is missing or too many: one of each and all between is beside itself */
        int beside = 0;
        for (int c = 0; c < n && tn == n; c++) beside += text[c] != MSG[c];
        if ((k == 0 || k == 7) && tn == n && beside <= 2 * d) for (int c = 0; c < n; c++) { letters++; if (sure[c] >= '4') { sworn++; sworn_wrong += text[c] != MSG[c]; } }
      }
      e[l] = sum / tries;
#ifdef OX
      printf("%6.1f/%5.1f", e[l], o / tries);
#else
      (void)o;
      printf("%12.1f", e[l]);
#endif
      bad += e[l] > b->most[l];
      fflush(stdout);
    }
    puts("");
    ok(!bad, "%s", b->name);
  }
  ok(sworn > letters / 2 && sworn_wrong * 25 < sworn, "said to be right (95 %% or better): %ld of %ld characters, %.2f %% of them wrong", sworn, letters, 100.0 * sworn_wrong / (sworn + 1));
  ok(lock[0] < 3 && lock[3] < 4 && lock[5] < 12, "the longest it took to find a station: %.1f s at 10 dB, %.1f at -3, %.1f at -8", lock[0], lock[3], lock[5]);
}

/* ---- what isn't one ---- */
static double tone_p;
static void put_tone(int i, double hz, double a) { band[i] += (float)(a * sin(tone_p += 2 * M_PI * hz / SIM_RATE)); }
static void morse(double hz, double wpm) {      /* made-up letters */
  int dit = (int)(1.2 / wpm * SIM_RATE);
  for (int i = 0; i < bn;) {
    int k = 1 + (int)(uni() * 4);
    while (k-- && i < bn) { int n = uni() < 0.5 ? dit : 3 * dit; for (; n-- && i < bn; i++) put_tone(i, hz, 4); i += dit; }
    i += dit * (uni() < 0.2 ? 6 : 2);
  }
}
static void rtty(double hz, double shift, double baud, int idle) { /* 5 bits, a stop bit and a half; idle: letters shift over and over */
  double t = 0;
  for (int i = 0; i < bn;) {
    int c = idle ? 31 : (int)(uni() * 32);
    for (int b = 0; b < 7 && i < bn; b++) { double hi = b == 0 ? 0 : b == 6 ? 1 : (c >> (b - 1)) & 1; for (t += SIM_RATE / baud * (b == 6 ? 1.5 : 1); i < t && i < bn; i++) put_tone(i, hz + (hi ? shift / 2 : -shift / 2), 4); }
  }
}
static void psk(double hz, double baud) { double s = 1; for (int i = 0, n = 0; i < bn; i++) { if (i >= n) { n += (int)(SIM_RATE / baud); if (uni() < 0.5) s = -s; } put_tone(i, hz, 3 * s); } }
static void speech(void) {                      /* a voice's buzz through three wandering resonances, in syllables */
  double y[3][2] = { { 0 } }, f[3] = { 500, 1500, 2500 }, p = 0, amp = 0, pitch = 120;
  for (int i = 0; i < bn; i++) {
    if (i % 1800 == 0) { f[0] = 300 + 500 * uni(); f[1] = 900 + 1300 * uni(); f[2] = 2200 + 600 * uni(); pitch = 90 + 80 * uni(); amp = uni() < 0.25 ? 0 : 1 + 3 * uni(); }
    p += pitch / SIM_RATE;
    double x = p >= 1 ? (p -= 1, 12) : 0.3 * gauss(), o = 0;
    for (int k = 0; k < 3; k++) { double r = 0.985, v = x + 2 * r * cos(2 * M_PI * f[k] / SIM_RATE) * y[k][0] - r * r * y[k][1]; y[k][1] = y[k][0]; y[k][0] = v; o += v * (k ? 0.5 : 1); }
    band[i] += (float)(amp * o * 0.3);
  }
}
/* SITOR-A, a ship calling (three characters, 210 ms, then as long nothing), and the same 100 baud keying without the code */
static void arq(void) { for (int i = 0; i < bn; i++) { int s = (i / (SIM_RATE / 100)) % 45; static int w[21]; if (i % (SIM_RATE * 45 / 100) == 0 && uni() < 0.3) for (int k = 0; k < 3; k++) { const char *c = SIM_CODE[(int)(uni() * 26)]; for (int b = 0; b < 7; b++) w[k * 7 + b] = c[b] == 'B'; } if (s < 21) put_tone(i, CTR + (w[s] ? 85 : -85), 4); } }
static void bits100(void) { static int b; for (int i = 0; i < bn; i++) { if (i % (SIM_RATE / 100) == 0) b = uni() < 0.5; put_tone(i, CTR + (b ? 85 : -85), 4); } }

static void nothing(double minutes) {
  static const char *N[] = { "noise", "noise with static", "Morse on a tone, 20 wpm", "Morse on a tone, 35 wpm", "RTTY 45.45 baud, 170 Hz, on its tones", "RTTY 50 baud idling", "RTTY 75 baud, 170 Hz",
                             "PSK31", "PSK 100 baud", "a voice", "carriers on both tones", "SITOR-A, a ship calling", "100 baud, no code" };
  for (int k = 0; k < 13; k++) {
    seed(900 + k);
    noise(minutes * 60 * (k == 0 ? 2 : 1), 1);
    switch (k) {
      case 1: crashes(1); break;
      case 2: morse(CTR + 85, 20); break;
      case 3: morse(CTR - 85, 35); break;
      case 4: rtty(CTR, 170, 45.45, 0); break;
      case 5: rtty(CTR, 170, 50, 1); break;
      case 6: rtty(CTR, 170, 75, 0); break;
      case 7: psk(CTR + 40, 31.25); break;
      case 8: psk(CTR, 100); break;
      case 9: speech(); break;
      case 10: carrier(CTR + 85, 10); carrier(CTR - 85, 8); break;
      case 11: arq(); break;
      case 12: bits100(); break;
    }
    hear();
    double near = 0;
    for (char *l = out; (l = strstr(l, "\ns\t")); l++) { int a, b, c, d; if (sscanf(l, "\ns\t%d\t%d\t%d\t%d", &a, &b, &c, &d) == 4) near = fmax(near, d); }
    ok(!tn && !stations, "%s, %.0f minutes: %d characters, %d stations; the nearest it came: %.0f %%", N[k], bn / 12000.0 / 60, tn, stations, near);
    if (tn) printf("     %.200s\n", text);
  }
}

/* ---- the app ---- */
static int count(const char *s, const char *f) { int n = 0; for (; (s = strstr(s, f)); s++) n++; return n; }
static void no_sound(void) {                    /* the AF goes all the way down in the middle, and comes back */
  seed(3);
  noise(30, 1);
  station(MSG, (sim_tx){ .hz = CTR, .at = 1, .db = 10 });
  app_navtex.open();
  on = 0; out[0] = 0;
  run(band, 12000 * 20);
  collect();
  ok(!strstr(out, "\t-\t") && pieces > 3, "a station, coming in");
  on = 0; out[0] = 0;
  muted = 1;
  for (int i = 0; i < 300; i++) { t_mono += 0.1; app_navtex.tick(); }
  const char *l = strrchr(out, 's');
  int st = -1, m = 0;
  if (l) sscanf(l, "s\t%d\t%*d\t%*d\t%*d\t%d", &st, &m);
  ok(count(out, "s\t") >= 55 && count(out, "s\t") <= 62 && !st && m, "no sound: it still says how it stands, %d times in 30 s, no station, AF down", count(out, "s\t"));
  collect();
  ok(count(out, "\t-\t") == 1 && pieces >= 1, "...and the station has ended, what was held is said");
  muted = 0;
  on = 0; out[0] = 0;
  t_utc += 30;
  noise(60, 1);
  station("\nZCZC DE01\nSECOND\nNNNN\n", (sim_tx){ .hz = CTR, .at = 1, .db = 10 });
  run(band, bn);
  collect();
  ok(strstr(text, "ZCZC DE01\nSECOND\nNNNN") != NULL, "...and when it's back, the next one is read");
  app_navtex.close();
}
static void long_strong(void) {                 /* hours beside a strong station, then a weak one: its sums mustn't run out of digits */
  seed(4);
  app_navtex.open();
  noise(60, 1);
  carrier(CTR + 85, 55);
  for (int i = 0; i < 30; i++) run(band, bn);
  noise(110, 1);
  station(MSG, (sim_tx){ .hz = CTR, .at = 20, .db = -3 });
  on = 0; out[0] = 0;
  run(band, bn);
  collect();
  app_navtex.close();
  int d = edits(MSG, text), db = 99, hz = 99, a, b;
  for (char *l = out; *l; l = strchr(l, '\n') + 1) if (sscanf(l, "s\t1\t%d\t%d", &a, &b) == 2) { db = a; hz = b; }
  ok(d <= 8 && abs(db + 3) <= 4 && abs(hz) <= 8, "a station at -3 dB after half an hour of a carrier 58 dB stronger: %d edits, it says %d dB, %d Hz", d, db, hz);
}
static void off_tune(void) {                    /* where it says a station is */
  for (int k = 0; k < 9; k++) {
    static const int HZ[9] = { 0, 0, 0, 25, 25, -40, -40, 55, 55 }, DB[9] = { 25, 10, -5, 25, -3, 20, 0, 20, 0 };
    int db = 0, hz = 0, st = 0, s, d, h;
    seed(k);
    noise(60, 1);
    station(MSG, (sim_tx){ .hz = CTR + HZ[k], .at = 2, .db = DB[k] });
    app_navtex.open();
    on = 0; out[0] = 0;
    run(band, 12000 * 25);
    for (char *l = out; *l; l = strchr(l, '\n') + 1) if (sscanf(l, "s\t%d\t%d\t%d", &s, &d, &h) == 3) { st = s; db = d; hz = h; }
    app_navtex.close();
    ok(st && abs(hz - HZ[k]) <= 8 && (DB[k] > 12 || abs(db - DB[k]) <= 3), "a station %d Hz off at %d dB: it says %d Hz, %d dB", HZ[k], DB[k], hz, db);
  }
}
static void app(void) {
  static char A[] = "\nZCZC DE01\n231430 UTC DEC 26\nWEATHER DIXON ENTRANCE. WIND SOUTHEAST 25 TO 35 KNOTS.\nNNNN\n", B[] = "\nZCZC DA17\n230830 UTC DEC 26\nTRIPLE ISLAND LIGHT UNRELIABLE.\nNNNN\n";
  char both[800];
  seed(5);
  noise(70, 1);
  double len = station(A, (sim_tx){ .hz = CTR, .at = 2, .db = 6 });
  station(B, (sim_tx){ .hz = CTR + 12, .at = 2 + len + 4, .db = 0, .ppm = 40 });
  hear();
  snprintf(both, sizeof both, "%s%s", A, B);
  ok(edits(both, text) == 0 && stations == 2, "two transmissions, one after the other, 12 Hz apart: %d edits, %d stations", edits(both, text), stations);
  long long run_id = 0, no = 0, ms = 0, hz = 0, prev = -1, bad = 0;
  double at = 0;
  for (char *l = out; *l; l = strchr(l, '\n') + 1) if (sscanf(l, "t\t%llx\t%lld\t%lld\t%lld", &run_id, &no, &ms, &hz) == 4) { if (prev >= 0 && no != prev + 1) bad++; prev = no; bad += hz != dial + CTR; if (!at) at = (double)ms / 1000; }
  ok(!bad && prev > 0, "the pieces are numbered one after the other, with the frequency (%lld)", hz);
  ok(fabs(at - (t_utc - 70 + 2)) < 1.5, "the first one is from when it was sent: %.1f s beside", at - (t_utc - 70 + 2));
  /* closed; a screen comes back */
  app_navtex.open();
  on = 0; out[0] = 0;
  cmd("all\t%llx\t%lld", run_id, prev - 1);
  ok(count(out, "t\t") == 2 && count(out, "n\t") == 1, "a screen that comes back gets the pieces it hasn't had: %d", count(out, "t\t"));
  on = 0; out[0] = 0;
  cmd("all");
  collect();
  ok(strstr(text, "DIXON ENTRANCE") && strstr(text, "TRIPLE ISLAND"), "one that has none gets them all, also from before it was closed (%d pieces)", pieces);
  on = 0; out[0] = 0;
  cmd("all\t1234\t5"); cmd("all\t%llx\t-7", run_id); cmd("all\t%llx\t99999999", run_id); cmd("all\tzz\tzz"); cmd("nonsense"); cmd("%s", "");
  ok(count(out, "n\t") == 4, "nonsense does no harm");
  /* the dial is turned in the middle */
  on = 0; out[0] = 0;
  noise(60, 1);
  station(A, (sim_tx){ .hz = CTR, .at = 1, .db = 6 });
  run(band, 12000 * 14);
  dial = 488500;
  noise(60, 1);
  station(B, (sim_tx){ .hz = CTR, .at = 1, .db = 6 });
  run(band, bn);
  collect();
  ok(strstr(text, "ZCZC DE01") && !strstr(text, "KNOTS") && strstr(text, "TRIPLE ISLAND LIGHT"), "the dial turned in the middle: the rest of the old station isn't there, the new one is");
  app_navtex.close();
  dial = 516500;
}

int main(int c, char **v) {
  if (c > 4 && !strcmp(v[1], "make")) {
    FILE *f = fopen(v[2], "wb");
    double gap = atof(v[3]);
    if (!f) return 1;
    for (int i = 4; i < c; i++) {
      static char t[20000];
      FILE *g = fopen(v[i], "r");
      if (!g) return 1;
      t[fread(t, 1, sizeof t - 1, g)] = 0;
      fclose(g);
      noise(SIM_MAX / SIM_RATE, 0);
      double end = station(t, (sim_tx){ .hz = CTR, .at = 0.5, .amp = 0.5 }) + 0.5 + gap;
      for (int k = 0; k < (int)(end * SIM_RATE) && k + 1 < bn; k++) for (int j = 0; j < 4; j++) { float y = band[k] + (band[k + 1] - band[k]) * (float)j / 4; fwrite(&y, 4, 1, f); }
      printf("%s: %.0f s\n", v[i], end);
    }
    return fclose(f);
  }
  if (c > 2 && !strcmp(v[1], "wav")) {
    FILE *f = fopen(v[2], "rb");
    unsigned char h[44];
    if (!f || fread(h, 1, 44, f) != 44) return 1;
    int d = (h[24] | h[25] << 8 | h[26] << 16) / 12000;
    int16_t s;
    if (d < 1) return 1;
    bn = 0;
    for (int k = 0; bn < SIM_MAX && fread(&s, 2, 1, f) == 1; k++) { if (k % d == 0) band[bn] = 0; band[bn] += s / 32768.f / (float)d; if (k % d == d - 1) bn++; }
    hear();
    puts(text);
    return 0;
  }
  if (c > 1 && !strcmp(v[1], "off")) { off_tune(); no_sound(); long_strong(); return pass != all; }
  if (c > 4 && !strcmp(v[1], "one")) {          /* one KIND(0..) DB SEED: how that one reads */
    seed(atoi(v[4]));
    make(&BAND[atoi(v[2]) % 13], atof(v[3]));
    hear();
    printf("%s[%d edits, %d stations, %d pieces]\n", text, edits(MSG, text), stations, pieces);
    return 0;
  }
  int quick = c > 1 && !strcmp(v[1], "quick");
  app();
  off_tune();
  no_sound();
  long_strong();
  nothing(quick ? 1 : 10);
  levels(quick ? 2 : 12);
  printf("%d of %d; %.1f %% of one of this PC's cores\n", pass, all, 100 * spent / listened);
  return pass != all;
}
