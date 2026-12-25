/*
 * ft8_tx.c — see ft8_tx.h.
 *
 * An over: MOX at the slot's start, the tones from 0.5 s (WSJT-X's), 12.64 s of them, MOX off. The amplifier has that
 * half second. (FT4: 5.04 s, FT2: 2.52 s from 0.2 s on; ft8_decode.c's table.) The sound goes in where a TCI program's does (tci_app.c droid_tci_mic: in the place of the microphone,
 * DIGU, no speech processing). What's sent can still change in the first 3 s, as WSJT-X's: the last decodes of the slot
 * before come about a second into it, and the first 1.1 s are the same in every FT8 message. FT4's first 1.6 s and FT2's
 * 0.8 s are the sync and the two calls: the same in every message to the same station. The receiver at the other
 * end corrects what's lost. The tones follow the clock, so a late start leaves out the beginning.
 *
 * A station you pick is called at once, up to 75 % into the slot, also when another over is going out (Randal, 2026-12-25; as
 * WSJT-X and OpenX6100). CQ and what the sequencer does by itself keep the 3 s: they can wait for a whole slot. Measured with
 * WSJT-X's decoder, a first call to someone who called CQ: FT8 begun at 7 s is read down to -14 dB, at 8 s mostly, at 9 s
 * seldom, at 11 s never; a report in a QSO up to 9 s. FT4: 2 s, seldom at 3.5 s, never at 4 s.
 *
 * Three threads: the decoder's and the UI's change the QSO (under lock), radio_core.c's loop keys the radio (poll), the
 * protocol's takes the samples (droid_ft8_mic, no locks).
 */
#include "ft8_tx.h"

#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "mode.h"
#include "radio.h"
#include "receiver.h"
#include "transmitter.h"
#include "vfo.h"

#include "droid_app.h"
#include "ft8_app.h"
#include "ft8_qso.h"

#define LEAD 0.15            /* s: the sound's way through WDSP to the radio (measured: tools/host-test/ft8_test.py) */
#define FIFO 0.05            /* s: and the radio's own buffer: MOX is held until the last tone is out of it */
#define LEVEL 0.95           /* just under full scale: WDSP's ALC has nothing to do, the power is TUNE's within 0.5 dB */

static pthread_mutex_t lock = PTHREAD_RECURSIVE_MUTEX_INITIALIZER_NP;   /* transmit.c may call back (droid_ft8_tx_end) */
static ftq q;                                  /* under lock, with what follows */
static int tx_hz = 1500, watchdog_min = 6;
static double touched;                         /* when the operator last asked for something, or a QSO moved on */
static double armed_at;
static long long dial;                         /* the frequency it was armed on; 0 = not taken yet */
static int stop_why, stops;
static char now_text[40];                      /* the message going out */
static int64_t over_slot, done_slot;
static int full;                               /* the phone's full auto runs, or waits for a station */
static int picked;                             /* the operator chose this station just now: its first over may start late */
static long long over_dial;                    /* where the last over went out: for the log */
static int over_hz;
static atomic_int halt_now;

static double wall(void) {
  struct timespec t;
  clock_gettime(CLOCK_REALTIME, &t);
  return t.tv_sec + t.tv_nsec * 1e-9;
}

/* ---- the sound ---- */

/* GFSK: how much a tone counts, from the symbol before it to the one after. BT 2 for FT8 (WSJT-X's gen_ft8wave), 1 for
 * FT4 and FT2 (gen_ft4wave) */
static float pulse[FT8D_MODES][3 * FT8_TX_SYM];
static pthread_once_t pulse_once = PTHREAD_ONCE_INIT;
static void make_pulse(void) {
  for (int m = 0; m < FT8D_MODES; m++) {
    const double c = M_PI * sqrt(2 / log(2)) * (m == FT8D_FT8 ? 2.0 : 1.0);
    const int sym = ft8d_modes[m].symbol;
    for (int i = 0; i < 3 * sym; i++) {
      double t = (i + 0.5) / sym - 1.5;
      pulse[m][i] = (float)(0.5 * (erf(c * (t + 0.5)) - erf(c * (t - 0.5))));
    }
  }
}

long ft8_tx_len(int mode) { return (long)ft8d_modes[mode].symbols * ft8d_modes[mode].symbol; }

double ft8_tx_sample(int mode, const uint8_t *tones, double hz, long n, double *ph) {
  pthread_once(&pulse_once, make_pulse);
  const int sym = ft8d_modes[mode].symbol, last = ft8d_modes[mode].symbols - 1;
  const long len = ft8_tx_len(mode);
  if (n < 0 || n >= len) return 0;
  const float *p = pulse[mode];
  int k = (int)(n / sym), j = (int)(n % sym);
  double tone = tones[k > 0 ? k - 1 : 0] * p[2 * sym + j] + tones[k] * p[sym + j] + tones[k < last ? k + 1 : last] * p[j];
  double s = sin(*ph);
  *ph += 2 * M_PI * (hz + 48000.0 / sym * tone) / 48000.0;
  if (*ph > 2 * M_PI) *ph -= 2 * M_PI;
  const int ramp = mode == FT8D_FT8 ? sym / 8 : sym;   /* up and down: 20 ms; FT4's and FT2's have a symbol for it */
  if (n < ramp) s *= 0.5 * (1 - cos(M_PI * n / ramp));
  if (n >= len - ramp) s *= 0.5 * (1 - cos(M_PI * (len - 1 - n) / ramp));
  return s;
}

enum { K_OFF, K_ON, K_TAIL };                  /* TAIL: MOX is on its way off: silence, never the microphone */
static atomic_int keyed;
static struct { uint8_t tones[FT8D_MAX_SYMBOLS]; double hz; int mode; } gen[2];
static atomic_int gen_now, gen_fresh;          /* which of the two; 1 = a new over */
static _Atomic double gen_t0;                  /* when its first tone starts, wall clock */

int droid_ft8_keyed(void) { return atomic_load(&keyed) != K_OFF; }   /* the tail too: who keys into it would send silence */
static int sending(void) { return atomic_load(&keyed) == K_ON; }

int droid_ft8_mic(double *sample) {
  static long n;                               /* this thread's: the sample of the over; -1 = not begun */
  static long since;
  static double ph;
  int k = atomic_load(&keyed);
  if (k == K_OFF) return 0;
  *sample = 0;
  if (k == K_TAIL || !radio_is_transmitting()) return 1;
  if (atomic_exchange(&gen_fresh, 0)) { n = -1; since = 0; ph = 0; }
  if (n < 0) {
    double t = wall() - atomic_load(&gen_t0);
    if (t < 0) return 1;
    n = (long)(t * 48000);
  }
  int g = atomic_load(&gen_now);
  if (n >= ft8_tx_len(gen[g].mode)) return 1;
  double v = ft8_tx_sample(gen[g].mode, gen[g].tones, gen[g].hz, n++, &ph) * LEVEL;
  if (since < 960) v *= 0.5 * (1 - cos(M_PI * since++ / 960));   /* a late start doesn't click */
  *sample = v;
  return 1;
}

/* the message into the half that isn't playing, then over to it */
static int gen_set(const char *text, int hz) {
  int g = 1 - atomic_load(&gen_now);
  if (!ft8d_encode(droid_ft8_mode(), text, gen[g].tones)) return 0;
  gen[g].mode = droid_ft8_mode();
  gen[g].hz = hz;
  atomic_store(&gen_now, g);
  return 1;
}

/* ---- the QSO, under lock ---- */

static void stopped(int why) {
  q.armed = 0;
  stop_why = why;
  stops++;
  droid_log("FT8 TX: stopped (%d)", why);
}

static void after(int e) {                     /* what ft8_qso.c's calls gave back */
  if (e & QE_LOG) {
    char t[96], a[8] = "", b[8] = "";
    if (q.log.have_snr) snprintf(a, sizeof a, "%+03d", q.log.snr);
    if (q.log.have_rcvd) snprintf(b, sizeof b, "%+03d", q.log.rcvd);
    snprintf(t, sizeof t, "%s|%s|%s|%s|%lld|%lld|%lld|%s", q.log.call, q.log.grid, a, b, (long long)q.log.began, (long long)q.log.ended,
             over_dial + over_hz, ft8d_modes[droid_ft8_mode()].name);
    droid_ft8_note(FT8_NOTE_QSO, (int64_t)q.log.ended, over_hz, t);
  }
  if (e & QE_STOP) stopped(q.stop == QSTOP_DONE ? FTS_DONE : FTS_NO_ANSWER);
}

static void asked(void) {                      /* the operator wants to transmit */
  touched = armed_at = wall();
  dial = 0;
  picked = 0;
  done_slot = -1;                              /* this slot too, if it isn't too late in it */
  stop_why = 0;
  if (q.armed && !q.my[0]) stopped(FTS_NO_CALL);
}

void droid_ft8_cmd(const char *cmd) {
  char b[1100], *f[10] = { 0 };
  int n = 0;
  snprintf(b, sizeof b, "%s", cmd);
  for (char *p = b; n < 10; n++) {
    f[n] = p;
    p = strchr(p, '\t');
    if (!p) { n++; break; }
    *p++ = 0;
  }
  for (int i = n; i < 10; i++) f[i] = "";
  int64_t now = (int64_t)wall();
  pthread_mutex_lock(&lock);
  if (!strcmp(f[0], "opts") && n < 9) {
    droid_log("FT8 TX: settings not whole, not taken");   /* a missing number would be a 0: another frequency */
  } else if (!strcmp(f[0], "opts")) {
    if (strcmp(q.my, f[1])) ftq_clear(&q);
    snprintf(q.my, sizeof q.my, "%.12s", f[1]);
    snprintf(q.mygrid, sizeof q.mygrid, "%.4s", f[2]);
    q.autoseq = atoi(f[3]);
    watchdog_min = atoi(f[4]) < 1 ? 1 : atoi(f[4]) > 60 ? 60 : atoi(f[4]);
    int hz = atoi(f[5]);
    tx_hz = hz < 100 ? 100 : hz > 3000 ? 3000 : hz;
    q.cq_seq = atoi(f[6]) & 1;
    if (q.step == QS_CQ) q.tx_seq = q.cq_seq;
    snprintf(q.cq_mod, sizeof q.cq_mod, "%.4s", f[7]);
    q.rrr = atoi(f[8]);
    q.max_calls = atoi(f[9]);
  } else if (!strcmp(f[0], "mode")) {
    for (int m = 0; m < FT8D_MODES; m++)
      if (!strcmp(f[1], ft8d_modes[m].name) && m != droid_ft8_mode()) {
        if (q.armed) stopped(FTS_MOVED);
        ftq_clear(&q);
        atomic_store(&halt_now, 1);              /* what's going out is the old mode's */
        done_slot = over_slot = -1;
        q.period = ft8d_modes[m].period;
        droid_ft8_set_mode(m);
        droid_log("FT8 app: %s", ft8d_modes[m].name);
      }
  } else if (!strcmp(f[0], "cq")) {
    ftq_cq(&q, now);
    asked();
  } else if (!strcmp(f[0], "call")) {
    /* the slot it was heard in: hhmmss, today's or yesterday's; only its half of the minute counts */
    int s = atoi(f[1]) % 100;
    if (ftq_call(&q, s, atoi(f[2]), atoi(f[3]), f[4], now)) { asked(); picked = q.armed; }
  } else if (!strcmp(f[0], "pick")) {
    if (ftq_pick(&q, atoi(f[1]))) touched = wall();
  } else if (!strcmp(f[0], "text")) {
    if (f[1][0]) { ftq_free_text(&q, f[1]); touched = wall(); }
  } else if (!strcmp(f[0], "on")) {
    q.armed = q.step != QS_NONE;
    if (q.armed) { q.closing = 0; asked(); }
  } else if (!strcmp(f[0], "full")) {
    full = atoi(f[1]);
  } else if (!strcmp(f[0], "never")) {
    snprintf(q.never, sizeof q.never, "%s", f[1]);
  } else if (!strcmp(f[0], "keep")) {          /* full auto runs, within the time the operator gave it (Ft8Full.kt): no watchdog meanwhile */
    if (q.armed) touched = wall();
  } else if (!strcmp(f[0], "off")) {
    q.armed = 0;
  } else if (!strcmp(f[0], "halt")) {
    q.armed = 0;
    atomic_store(&halt_now, 1);
  } else if (!strcmp(f[0], "clear")) {
    ftq_clear(&q);
    atomic_store(&halt_now, 1);
  }
  pthread_mutex_unlock(&lock);
}

void droid_ft8_tx_heard(int64_t slot, int hz, int snr, const char *text) {
  pthread_mutex_lock(&lock);
  int e = ftq_rx(&q, slot, hz, snr, text, (int64_t)wall());
  if (e & QE_PROGRESS) touched = wall();       /* a QSO that moves on isn't an unattended transmitter */
  after(e);
  pthread_mutex_unlock(&lock);
}

void droid_ft8_tx_ap(ft8d_opts *o) {
  static const int P[] = { [QS_NONE] = 0, [QS_CALL] = 1, [QS_REPORT] = 2, [QS_RREPORT] = 3, [QS_RR73] = 4, [QS_73] = 5, [QS_CQ] = 0, [QS_TEXT] = 0 };
  pthread_mutex_lock(&lock);
  o->tx_hz = tx_hz;
  if (q.dx.call[0]) {
    snprintf(o->hiscall, sizeof o->hiscall, "%s", q.dx.call);
    snprintf(o->hisgrid, sizeof o->hisgrid, "%.4s", q.dx.grid);
    o->progress = P[q.step];
    if (q.dx_hz >= o->fmin && q.dx_hz <= o->fmax) o->rx_hz = q.dx_hz;
  }
  pthread_mutex_unlock(&lock);
}

void droid_ft8_tx_state(char *buf, int size) {
  char next[40], a[8] = "", b[8] = "";
  double t = wall();
  pthread_mutex_lock(&lock);
  ftq_next(&q, next, !q.armed);                /* armed and nothing: waiting for them */
  if (q.dx.have_snr) snprintf(a, sizeof a, "%+03d", q.dx.snr);
  if (q.dx.have_rcvd) snprintf(b, sizeof b, "%+03d", q.dx.rcvd);
  int left = q.armed ? (int)(touched + watchdog_min * 60 - t) : 0;
  snprintf(buf, (size_t)size, "%d\t%d\t%d\t%s\t%s\t%s\t%s\t%s\t%s\t%d\t%d\t%d\t%d\t%d\t%d", q.armed, sending(), q.step, q.dx.call,
           q.dx.grid, a, b, next, sending() ? now_text : "", q.hold, stop_why, stops, left > 0 ? left : 0, q.tx_seq, q.run);
  pthread_mutex_unlock(&lock);
}

/* ---- keying: radio_core.c's loop thread ---- */

static void unkey(void) {                      /* the over has ended, or is cut short */
  if (atomic_load(&keyed) != K_ON) return;
  if (droid_tx_operator_ptt() || tune) { atomic_store(&keyed, K_OFF); return; }   /* the operator has it now */
  droid_mox_request(GINT_TO_POINTER(0));       /* first: from here transmitter.c takes no new sample */
  atomic_store(&keyed, K_TAIL);
}

void droid_ft8_tx_end(int why) {
  pthread_mutex_lock(&lock);
  /* full auto between two contacts: nothing is armed, but it's over just the same (once: a PTT held comes here every round) */
  if (q.armed || atomic_load(&keyed) == K_ON || full) stopped(why);
  full = 0;
  pthread_mutex_unlock(&lock);
  if (atomic_load(&keyed) == K_ON) atomic_store(&keyed, K_TAIL);
}

void droid_ft8_tx_stop(void) {
  droid_ft8_tx_end(FTS_ENDED);
  atomic_store(&keyed, K_OFF);
}

void droid_ft8_operator(void) {
  droid_ft8_tx_end(FTS_OPERATOR);
  atomic_store(&keyed, K_OFF);                 /* the microphone is theirs */
}

void droid_ft8_tx_poll(void) {
  int k = atomic_load(&keyed);
  if (k == K_TAIL && !radio_is_transmitting()) { atomic_store(&keyed, K_OFF); k = K_OFF; }
  if (atomic_exchange(&halt_now, 0) && k == K_ON) { unkey(); return; }
  pthread_mutex_lock(&lock);
  const ft8d_mode *M = &ft8d_modes[droid_ft8_mode()];
  const double t = wall();
  const int64_t slot = (int64_t)floor(t / M->period);
  const double in = t - slot * M->period, late = picked ? M->pick_late : M->late;
  char text[40];
  if (q.armed && t - touched > watchdog_min * 60) stopped(FTS_WATCHDOG);   /* an over that's going out is finished */
  if (q.armed && !dial && t - armed_at > 0.3) dial = app_heard_on();   /* what tuned it a moment before has come through by then */
  if (dial && (q.armed || k == K_ON) && llabs(app_heard_on() - dial) > 20) {
    ftq_clear(&q);
    stopped(FTS_MOVED);
    if (k == K_ON) unkey();
  } else if (k == K_ON) {
    if (!radio_is_transmitting()) {            /* something else ended it */
      stopped(FTS_ENDED);
      atomic_store(&keyed, K_OFF);
    } else if (high_swr_seen && transmitter->swr_protection) {   /* the drive is at 0 now: no use going on */
      stopped(FTS_SWR);
      unkey();
    } else if (t >= atomic_load(&gen_t0) + ft8_tx_len(droid_ft8_mode()) / 48000.0 + LEAD + FIFO) {
      unkey();
      after(ftq_sent(&q, (int64_t)t));
    } else if ((q.over_step == QS_RR73 || q.over_step == QS_73) && strcmp(q.over.call, q.dx.call)) {
      /* CQ or someone else was picked while the last QSO's end goes out: that's finished first, and logged (ftq_sent) */
    } else if (q.armed && (int)(slot & 1) != q.tx_seq) {
      unkey();                                 /* someone else was picked, who sends in this half */
    } else if (slot == over_slot && in < late && q.armed) {
      picked = 0;
      /* the last decodes of the slot before may have changed the message */
      if (!ftq_next(&q, text, 0)) unkey();     /* or ended the QSO */
      else if (strcmp(text, now_text)) {
        if (gen_set(text, tx_hz)) {
          snprintf(now_text, sizeof now_text, "%s", text);
          ftq_begin(&q);
          over_hz = tx_hz;
          droid_ft8_note(FT8_NOTE_SENT, (int64_t)(over_slot * M->period), tx_hz, text);
        } else {
          stopped(FTS_MESSAGE);
          unkey();
        }
      }
    }
  } else if (k == K_OFF && q.armed && dial && (int)(slot & 1) == q.tx_seq && slot != done_slot) {
    if (in >= late) {
      done_slot = slot;
      after(ftq_idle(&q));
    } else if (ftq_next(&q, text, 0)) {
      int why = app_tx_why_not(tx_hz, tx_hz + M->width);
      if (why == FTS_BUSY || why == TXR_LINK) {
        /* something else is on the air, or the phone was quiet for a moment: try on until it's too late for this slot */
        stop_why = why;
      } else if (why) {
        stopped(why);
      } else if (!gen_set(text, tx_hz)) {
        stopped(FTS_MESSAGE);
      } else {
        stop_why = 0;
        picked = 0;
        done_slot = over_slot = slot;
        ftq_begin(&q);
        over_dial = dial;
        over_hz = tx_hz;
        snprintf(now_text, sizeof now_text, "%s", text);
        atomic_store(&gen_t0, slot * M->period + M->start - LEAD);
        atomic_store(&gen_fresh, 1);
        atomic_store(&keyed, K_ON);            /* before MOX: not one sample of the microphone */
        droid_mox_request(GINT_TO_POINTER(1));
        if (!radio_is_transmitting()) {
          atomic_store(&keyed, K_OFF);
          stopped(FTS_ENDED);
        } else {
          droid_ft8_note(FT8_NOTE_SENT, (int64_t)(slot * M->period), tx_hz, text);
          droid_log("%s TX %+.2f s: %s, %d Hz", M->name, in, text, tx_hz);
        }
      }
    }
  }
  pthread_mutex_unlock(&lock);
}
