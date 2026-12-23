/*
 * ps_voice_test.c — "Auto att. on voice" (android/native/app/ps_voice_att.c, the real one) against WDSP's real PureSignal,
 * without a radio: a made-up voice, an amplifier that bends, the TX attenuator, and an ADC that clips and says so.
 * What it can't tell: how a real amplifier behaves. tools/ps/build.sh runs it (about a minute).
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <math.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <gtk/gtk.h>
#include "band.h"
#include "mode.h"
#include "radio.h"
#include "transmitter.h"
#include "vfo.h"
#include "wdsp.h"
#include "droid_app.h"
#include <complex.h>

/* what ps_voice_att.c calls */
enum { CH = 1 };
static TRANSMITTER tx_;
TRANSMITTER *transmitter = &tx_;
struct _vfo vfo[MAX_VFOS];
_Atomic int tune;
volatile gint hl2_adc0_ovf_events;
atomic_int droid_drive_cap = 100;
static long long now_us;
static int due_stop, want = 1, off, tap, tapped, band_att[BANDS];
static int on_air, mode = modeUSB, resets, stored, ps_mox, ps_auto = 1;
gint64 g_get_monotonic_time(void) { return now_us; }
int radio_is_transmitting(void) { return on_air; }
int vfo_get_tx_mode(void) { return mode; }
int vfo_get_tx_vfo(void) { return 0; }
void droid_ps_store_att(void) { stored = tx_.attenuation; }
void vfo_apply_ps_tx_att(void) { if (band_att[vfo[0].band]) tx_.attenuation = band_att[vfo[0].band]; }
void schedule_high_priority(void) {}
void schedule_transmit_specific(void) {}
void droid_log(const char *f, ...) { va_list a; va_start(a, f); printf("    %6.2f s  ", now_us / 1e6); vprintf(f, a); puts(""); va_end(a); }
void tx_ps_getinfo(const TRANSMITTER *t, int *i) { GetPSInfo(CH, i); }
void tx_ps_reset(const TRANSMITTER *t) { resets++; ps_auto = 0; SetPSControl(CH, 1, 0, 0, 0); }
void tx_ps_resume(const TRANSMITTER *t) { ps_auto = 1; SetPSControl(CH, 0, 0, 1, 0); }
void tx_ps_mox(const TRANSMITTER *t, int s) { ps_mox = s; SetPSMox(CH, s); }

enum { N = 512, UP = 8 };
static double rnd(void) { return rand() / (double)RAND_MAX; }
/* speech-like: a buzz through three moving formants, in syllables of 80-300 ms at uneven strength, with pauses */
static void voice(double *o, int n) {
  static double ph, env, target, f0 = 110, y[3][2], fr[3] = { 500, 1500, 2500 }; static int left;
  for (int i = 0; i < n; i++) {
    if (left-- <= 0) {
      if (target > 0 && rnd() < .55) { target = 0; left = 48 * (30 + 90 * rnd() + (rnd() < .15 ? 500 : 0)); }
      else { target = pow(10, (-14 + 14 * rnd()) / 20); left = 48 * (80 + 220 * rnd()); f0 = 95 + 50 * rnd(); fr[0] = 300 + 500 * rnd(); fr[1] = 900 + 1200 * rnd(); fr[2] = 2200 + 600 * rnd(); }
    }
    env += (target - env) * .001; ph += f0 / 48000; double s = 0;
    if (ph >= 1) { ph -= 1; s = 1; }
    s += .02 * (rnd() - .5);
    double v = 0;
    for (int k = 0; k < 3; k++) {
      double r = exp(-M_PI * (80 + 40 * k) / 48000), a = 2 * r * cos(2 * M_PI * fr[k] / 48000), z = s + a * y[k][0] - r * r * y[k][1];
      y[k][1] = y[k][0]; y[k][0] = z; v += z * (k == 0 ? .05 : k == 1 ? .1 : .1);
    }
    o[2 * i] = v * env * 3.0; o[2 * i + 1] = 0;
  }
}
/* the amplifier: gain up a little then compressing, phase turning; in and out 0..1 at drive 24 */
static double complex pa(double complex x) { double a = cabs(x); double g = (.55 + .45 * (a < .8 ? a / .8 : 1)) * (1 + .10 * a * a) / pow(1 + pow(a / .95, 6), 1 / 6.); return x * g * cexp(I * .35 * a * a); }


static double fb0, level;                      /* the feedback at full drive with TX ATT 0; how hard the amplifier is driven */
static double ideal(void) { return 20 * log10(256 / .24 * fb0 * cabs(pa(level)) / 152.293); }
static void set_drive(int d) { tx_.drive = d; level = sqrt(d / 24.0); }

struct over { double settled, clip, uncorrected; int resets; };
/* one over; at `when` seconds: the drive goes to `drive` (> 0), or `flags` overload flags that the feedback didn't cause */
static struct over talk(double secs, double when, int drive, int flags) {
  static double in[2 * N], out[2 * N], txs[2 * 1024], rxs[2 * 1024];
  static double complex last;
  struct over r = { -1 };
  int err, nn = 0, r0 = resets, info[16];
  long long t0 = now_us;
  on_air = 1;
  tx_ps_mox(&tx_, 1);
  for (long b = 0; b < secs * 48000 / N; b++) {
    double at = (now_us - t0) / 1e6, g = fb0 * pow(10, -tx_.attenuation / 20.0);
    int clipped = 0, before = tx_.attenuation;
    if (when > 0 && at > when) {
      if (drive > 0) { set_drive(drive); r.settled = -1; }
      hl2_adc0_ovf_events += flags;
      when = 0;
    }
    voice(in, N);
    fexchange0(CH, in, out, &err);
    for (int i = 0; i < N; i++) {
      double complex x = out[2 * i] + I * out[2 * i + 1];
      for (int u = 1; u <= UP; u++) {           /* the feedback stream, 384 kHz */
        double complex s = last + (x - last) * u / UP, z = pa(s * level) * g;
        double a = cabs(z);
        if (a > .29) { z *= .29 / a; clipped = 1; }
        z += 1e-5 * ((rnd() - .5) + I * (rnd() - .5));
        txs[2 * nn] = creal(s) * .2386; txs[2 * nn + 1] = cimag(s) * .2386;
        rxs[2 * nn] = creal(z); rxs[2 * nn + 1] = cimag(z);
        if (++nn == 1024) { nn = 0; pscc(CH, 1024, txs, rxs); }
      }
      last = x;
    }
    if (clipped) { hl2_adc0_ovf_events += 5; r.clip += N / 48000.; }
    GetPSInfo(CH, info);
    if (!info[14]) r.uncorrected += N / 48000.;
    if (fabs(tx_.attenuation - ideal()) > 2) r.settled = -1;
    else if (r.settled < 0) r.settled = at;
    now_us += N * 1000000LL / 48000;
    droid_ps_voice_att(want, off);
    if (tap && !ps_auto) { if (tap == 1) want = 0; else off = 1; tap = 0; tapped++; }   /* a finger on the screen in the middle of a restart */
    if (due_stop && tx_.attenuation != before) { due_stop = 0; break; }   /* PTT let go right after TX ATT stepped */
    usleep(2600);                               /* four times as fast as life; WDSP calculates in its own thread */
  }
  on_air = 0;
  tx_ps_mox(&tx_, 0);
  memset(txs, 0, sizeof txs);
  for (int i = 0; i < 20; i++) pscc(CH, 1024, txs, txs);
  for (int i = 0; i < 30; i++) { now_us += 100000; droid_ps_voice_att(want, off); }
  r.resets = resets - r0;
  printf("    settled %.1f s, clipping %.1f s, uncorrected %.1f s, %d restarts, TX ATT %d (right: %.1f)\n", r.settled, r.clip, r.uncorrected,
         r.resets, tx_.attenuation, ideal());
  return r;
}
static int bad, count;
static void check(int ok, const char *what) { count++; if (!ok) bad++; printf("%s  %s\n", ok ? "ok  " : "FAIL", what); fflush(stdout); }
static void receive(double secs) { for (int i = 0; i < secs * 10; i++) { now_us += 100000; droid_ps_voice_att(want, off); } }
static int right(void) { return fabs(tx_.attenuation - ideal()) <= 2; }

int main(void) {
  if (!freopen("/dev/null", "w", stderr)) return 1;
  srand(1);
  now_us = 100000000;
  WDSPwisdom("./");
  OpenChannel(CH, N, 2048, 48000, 96000, 48000, 1, 1, .01, .025, 0, .01, 1);
  SetTXABandpassWindow(CH, 1); SetTXABandpassRun(CH, 1); SetTXAMode(CH, 1); SetTXABandpassFreqs(CH, 150, 2850);
  SetTXAALCAttack(CH, 1); SetTXAALCDecay(CH, 10); SetTXAALCMaxGain(CH, 0); SetTXAALCSt(CH, 1);
  SetTXAPanelRun(CH, 1); SetTXAPanelSelect(CH, 2); SetTXAPanelGain1(CH, 4.0);
  SetPSFeedbackRate(CH, 384000); SetPSHWPeak(CH, .24); SetPSMoxDelay(CH, .2); SetPSDeadlockMinFrac(CH, .02);
  SetPSTXDelay(CH, 0); SetPSLoopDelay(CH, 0); SetPSRunCal(CH, 1);
  tx_ps_resume(&tx_);
  tx_.puresignal = tx_.auto_on = 1;
  vfo[0].band = band20;
  level = fb0 = 1;
  fb0 = pow(10, -8 / 20.) * 152.293 / (256 / .24 * cabs(pa(1)));   /* as on 20 m with the amplifier: TX ATT -8 at drive 24 */

  set_drive(24); tx_.attenuation = -17;
  struct over r = talk(20, 0, 0, 0);
  check(right() && r.settled < 4 && r.clip < 2, "a first over 9 dB too strong: right within 4 s");
  int att = tx_.attenuation;
  r = talk(15, 0, 0, 0);
  check(tx_.attenuation == att && r.resets == 0, "the next over: TX ATT stays, no restart");
  r = talk(15, 5, 0, 1);
  check(tx_.attenuation == att && r.resets == 0 && r.uncorrected == 0, "one stray overload flag: ignored");
  now_us += 70000000;
  r = talk(20, 5, 0, 5);
  check(tx_.attenuation - att <= 3 && tx_.attenuation >= att, "overloads at the right level: 3 dB at most");
  now_us += 70000000;

  tx_.twotone = 1; set_drive(5); tx_.attenuation = (int)lround(ideal());   /* as after a Two Tone at drive 5 */
  receive(1);
  tx_.twotone = 0;
  receive(1);
  int low = tx_.attenuation;
  set_drive(24);
  receive(1);
  check(right() && tx_.attenuation > low && stored == tx_.attenuation, "drive 5 -> 24 in receive: TX ATT follows, and is saved");
  r = talk(25, 0, 0, 0);
  check(right() && r.clip == 0 && r.uncorrected == 0 && r.resets == 0, "then talking: no clipping, never without correction");
  r = talk(20, 5, 10, 0);
  check(right() && r.uncorrected == 0 && r.resets == 0 && ps_mox == 0, "drive 24 -> 10 while talking: correction kept");
  att = tx_.attenuation;

  tune = 1; set_drive(24); receive(1);
  check(tx_.attenuation == att, "in TUNE: not touched");
  tune = 0; receive(1);
  check(right(), "after TUNE: the drive moved meanwhile, TX ATT follows");
  att = tx_.attenuation;
  set_drive(0); receive(1); set_drive(24); receive(1);
  check(tx_.attenuation == att, "drive to 0 and back: the same TX ATT");
  atomic_store(&droid_drive_cap, 24); tx_.drive = 60; receive(1);
  check(tx_.attenuation == att, "a drive above the server's highest: counts as the highest");
  atomic_store(&droid_drive_cap, 100); set_drive(24); receive(1);
  vfo[0].band = band40; tx_.attenuation = 3; receive(1); set_drive(12); receive(1);
  check(tx_.attenuation == 0, "another band: its own TX ATT, 3 dB less at half the drive");
  vfo[0].band = band20; tx_.attenuation = att; receive(1);
  check(right() && tx_.attenuation < att, "back on the first band: follows the drive that moved meanwhile");

  att = tx_.attenuation; tx_.auto_on = 0; hl2_adc0_ovf_events += 50; set_drive(40); receive(1);
  check(tx_.attenuation == att, "Auto att. off: nothing");
  tx_.auto_on = 1; mode = modeCWU; on_air = 1; receive(2);
  check(tx_.attenuation == att, "keyed in CW: nothing");
  on_air = 0; mode = modeUSB; receive(1);

  /* A<>B: the other band's TX ATT is still set, its own is saved */
  band_att[band40] = 3; tx_.attenuation = -8; set_drive(24); receive(1);
  vfo[0].band = band40; receive(1); set_drive(12); receive(1);
  check(tx_.attenuation == 0, "A<>B, then the drive: from the new band's own TX ATT");
  vfo[0].band = band20; set_drive(24); tx_.attenuation = -8; receive(1);

  /* flags without end that TX ATT doesn't cure */
  talk(8, 0, 0, 0);
  long long until = now_us + 60000000; int start = tx_.attenuation;
  while (now_us < until) talk(4, 1, 0, 4);
  check(tx_.attenuation <= start + 6, "overload flags without end: TX ATT doesn't climb away");

  /* the option switched off in the middle of a restart; the OFF button there */
  now_us += 70000000;
  tx_.attenuation = -17; receive(1);
  tap = 1;
  talk(5, 0, 0, 0);
  want = 1;
  check(tapped == 1 && ps_auto, "switched to 'Calibrating only' in the middle of a restart: PureSignal goes on");

  tx_.attenuation = -17; receive(1);
  tap = 2;
  talk(5, 0, 0, 0);
  check(tapped == 2 && !ps_auto, "OFF in the middle of a restart: PureSignal stays off");
  off = 0;
  tx_ps_resume(&tx_);

  /* a restart due when the over ends, then another band and "Calibrating only": the wrong curve still goes */
  int due = 0, done = 0, late = 0;
  for (int k = 0; k < 10; k++) {
    want = 1; tx_.attenuation = -17; receive(1); tx_.attenuation = -17;
    due_stop = 1;
    int r0 = resets;
    talk(5, 0, 0, 0);
    if (due_stop) { due_stop = 0; continue; }
    if (resets == r0) {
      due++;
      int full = tx_.attenuation;
      set_drive(12); receive(1);
      if (full - tx_.attenuation < 2 || full - tx_.attenuation > 4) late++;   /* half the power: 3 dB less */
      set_drive(24); receive(1);
      want = 0;
      talk(1, 0, 0, 0);
      if (resets == r0 + 1 && ps_auto) done++;
      want = 1;
    }
  }
  check(due > 0 && done == due, "a restart due when the over ends: done in the next one, whatever was switched");
  check(late == 0, "...and meanwhile TX ATT follows the drive");

  /* A<>B with PureSignal off, then on */
  vfo[0].band = band20; tx_.attenuation = -8; receive(1);
  tx_.puresignal = 0; vfo[0].band = band40; receive(1);
  tx_.puresignal = 1; receive(1);
  check(tx_.attenuation == 3, "A<>B with PureSignal off, then on: the new band's own TX ATT");
  vfo[0].band = band20; tx_.attenuation = -8; band_att[band20] = -8; receive(1); band_att[band20] = 0;

  /* an over that ends between any two steps: never left with PS stopped */
  int stopped = 0;
  for (int k = 0; k < 12; k++) {
    set_drive(24); tx_.attenuation = -17; receive(1);
    tx_.attenuation = -17;
    talk(.8 + k * .05, 0, 0, 0);
    if (!ps_auto) stopped++;
  }
  check(stopped == 0, "short overs that end in the middle of a restart: PureSignal goes on");
  printf("%d of %d passed\n", count - bad, count);
  fflush(stdout);
  _exit(bad != 0);
}
