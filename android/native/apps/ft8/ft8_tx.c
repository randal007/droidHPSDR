/*
 * ft8_tx.c — see ft8_tx.h.
 *
 * An over: MOX at the slot's start, the tones from 0.5 s (WSJT-X's), 12.64 s of them, MOX off. The amplifier has that
 * half second. The sound goes in where a TCI program's does (tci_app.c droid_tci_mic: in the place of the microphone,
 * DIGU, no speech processing). What's sent can still change in the first 3 s, as WSJT-X's: the last decodes of the slot
 * before come about a second into it, and the first 1.1 s are the same in every FT8 message. The receiver at the other
 * end corrects what's lost. The tones follow the clock, so a late start leaves out the beginning.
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

#define LATE 3.0             /* s into the slot: up to here an over can start, or its message change */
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
static long long over_dial;                    /* where the last over went out: for the log */
static int over_hz;
static atomic_int halt_now;

static double wall(void) {
  struct timespec t;
  clock_gettime(CLOCK_REALTIME, &t);
  return t.tv_sec + t.tv_nsec * 1e-9;
}

/* ---- the sound ---- */

static float pulse[3 * FT8_TX_SYM];            /* GFSK, BT 2 (WSJT-X's gen_ft8wave): how much a tone counts, from the symbol before it to the one after */
static pthread_once_t pulse_once = PTHREAD_ONCE_INIT;
static void make_pulse(void) {
  const double c = M_PI * sqrt(2 / log(2)) * 2.0;
  for (int i = 0; i < 3 * FT8_TX_SYM; i++) {
    double t = (i + 0.5) / FT8_TX_SYM - 1.5;
    pulse[i] = (float)(0.5 * (erf(c * (t + 0.5)) - erf(c * (t - 0.5))));
  }
}

double ft8_tx_sample(const uint8_t tones[79], double hz, long n, double *ph) {
  pthread_once(&pulse_once, make_pulse);
  if (n < 0 || n >= FT8_TX_LEN) return 0;
  int k = (int)(n / FT8_TX_SYM), j = (int)(n % FT8_TX_SYM);
  double tone = tones[k > 0 ? k - 1 : 0] * pulse[2 * FT8_TX_SYM + j] + tones[k] * pulse[FT8_TX_SYM + j] +
                tones[k < 78 ? k + 1 : 78] * pulse[j];
  double s = sin(*ph);
  *ph += 2 * M_PI * (hz + 6.25 * tone) / 48000.0;
  if (*ph > 2 * M_PI) *ph -= 2 * M_PI;
  const int ramp = FT8_TX_SYM / 8;             /* 20 ms up and down */
  if (n < ramp) s *= 0.5 * (1 - cos(M_PI * n / ramp));
  if (n >= FT8_TX_LEN - ramp) s *= 0.5 * (1 - cos(M_PI * (FT8_TX_LEN - 1 - n) / ramp));
  return s;
}

enum { K_OFF, K_ON, K_TAIL };                  /* TAIL: MOX is on its way off: silence, never the microphone */
static atomic_int keyed;
static struct { uint8_t tones[79]; double hz; } gen[2];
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
  if (n >= FT8_TX_LEN) return 1;
  int g = atomic_load(&gen_now);
  double v = ft8_tx_sample(gen[g].tones, gen[g].hz, n++, &ph) * LEVEL;
  if (since < 960) v *= 0.5 * (1 - cos(M_PI * since++ / 960));   /* a late start doesn't click */
  *sample = v;
  return 1;
}

/* the message into the half that isn't playing, then over to it */
static int gen_set(const char *text, int hz) {
  int g = 1 - atomic_load(&gen_now);
  if (!ft8d_encode(text, gen[g].tones)) return 0;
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
    snprintf(t, sizeof t, "%s|%s|%s|%s|%lld|%lld|%lld", q.log.call, q.log.grid, a, b, (long long)q.log.began, (long long)q.log.ended,
             over_dial + over_hz);
    droid_ft8_note(FT8_NOTE_QSO, (int64_t)q.log.ended, over_hz, t);
  }
  if (e & QE_STOP) stopped(q.stop == QSTOP_DONE ? FTS_DONE : FTS_NO_ANSWER);
}

static void asked(void) {                      /* the operator wants to transmit */
  touched = armed_at = wall();
  dial = 0;
  done_slot = -1;                              /* this slot too, if it isn't too late in it */
  stop_why = 0;
  if (q.armed && !q.my[0]) stopped(FTS_NO_CALL);
}

void droid_ft8_cmd(const char *cmd) {
  char b[256], *f[10] = { 0 };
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
  } else if (!strcmp(f[0], "cq")) {
    ftq_cq(&q, now);
    asked();
  } else if (!strcmp(f[0], "call")) {
    /* the slot it was heard in: hhmmss, today's or yesterday's; only its half of the minute counts */
    int s = atoi(f[1]) % 100;
    if (ftq_call(&q, s, atoi(f[2]), atoi(f[3]), f[4], now)) asked();
  } else if (!strcmp(f[0], "pick")) {
    if (ftq_pick(&q, atoi(f[1]))) touched = wall();
  } else if (!strcmp(f[0], "text")) {
    if (f[1][0]) { ftq_free_text(&q, f[1]); touched = wall(); }
  } else if (!strcmp(f[0], "on")) {
    q.armed = q.step != QS_NONE;
    if (q.armed) { q.closing = 0; asked(); }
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

static long long heard_on(void) {              /* the dial as it's heard */
  if (!active_receiver) return 0;
  const struct _vfo *v = &vfo[active_receiver->id];
  return (v->ctun ? v->ctun_frequency : v->frequency) + (v->rit_enabled ? v->rit : 0);
}
static long long sent_on(void) {               /* ... and as it's sent */
  const struct _vfo *v = &vfo[vfo_get_tx_vfo()];
  return (v->ctun ? v->ctun_frequency : v->frequency) + (v->xit_enabled ? v->xit : 0);
}

/* why an over can't go out now; 0 = it can */
static int why_not(void) {
  int r = droid_tx_refuse_reason();
  if (r) return r;
  if (radio_is_transmitting()) return FTS_BUSY;
  if (vfo_get_tx_mode() != modeDIGU || !active_receiver || vfo[active_receiver->id].mode != modeDIGU) return FTS_MODE;
  if (llabs(heard_on() - sent_on()) > 2) return FTS_SPLIT;
  if (tx_hz < transmitter->filter_low || tx_hz + 50 > transmitter->filter_high) return FTS_FILTER;
  return 0;
}

static void unkey(void) {                      /* the over has ended, or is cut short */
  if (atomic_load(&keyed) != K_ON) return;
  if (droid_tx_operator_ptt() || tune) { atomic_store(&keyed, K_OFF); return; }   /* the operator has it now */
  droid_mox_request(GINT_TO_POINTER(0));       /* first: from here transmitter.c takes no new sample */
  atomic_store(&keyed, K_TAIL);
}

void droid_ft8_tx_end(int why) {
  pthread_mutex_lock(&lock);
  if (q.armed || atomic_load(&keyed) == K_ON) stopped(why);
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
  double t = wall();
  int64_t slot = (int64_t)floor(t / 15.0);
  double in = t - slot * 15.0;
  pthread_mutex_lock(&lock);
  char text[40];
  if (q.armed && t - touched > watchdog_min * 60) stopped(FTS_WATCHDOG);   /* an over that's going out is finished */
  if (q.armed && !dial && t - armed_at > 0.3) dial = heard_on();   /* what tuned it a moment before has come through by then */
  if (dial && (q.armed || k == K_ON) && llabs(heard_on() - dial) > 20) {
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
    } else if (t >= atomic_load(&gen_t0) + FT8_TX_LEN / 48000.0 + LEAD + FIFO) {
      unkey();
      after(ftq_sent(&q, (int64_t)t));
    } else if ((q.over_step == QS_RR73 || q.over_step == QS_73) && strcmp(q.over.call, q.dx.call)) {
      /* CQ or someone else was picked while the last QSO's end goes out: that's finished first, and logged (ftq_sent) */
    } else if (q.armed && (int)(slot & 1) != q.tx_seq) {
      unkey();                                 /* someone else was picked, who sends in this half */
    } else if (slot == over_slot && in < LATE && q.armed) {
      /* the last decodes of the slot before may have changed the message */
      if (!ftq_next(&q, text, 0)) unkey();     /* or ended the QSO */
      else if (strcmp(text, now_text)) {
        if (gen_set(text, tx_hz)) {
          snprintf(now_text, sizeof now_text, "%s", text);
          ftq_begin(&q);
          over_hz = tx_hz;
          droid_ft8_note(FT8_NOTE_SENT, over_slot * 15, tx_hz, text);
        } else {
          stopped(FTS_MESSAGE);
          unkey();
        }
      }
    }
  } else if (k == K_OFF && q.armed && dial && (int)(slot & 1) == q.tx_seq && slot != done_slot) {
    if (in >= LATE) {
      done_slot = slot;
      after(ftq_idle(&q));
    } else if (ftq_next(&q, text, 0)) {
      int why = why_not();
      if (why == FTS_BUSY || why == TXR_LINK) {
        /* something else is on the air, or the phone was quiet for a moment: try on until it's too late for this slot */
        stop_why = why;
      } else if (why) {
        stopped(why);
      } else if (!gen_set(text, tx_hz)) {
        stopped(FTS_MESSAGE);
      } else {
        stop_why = 0;
        done_slot = over_slot = slot;
        ftq_begin(&q);
        over_dial = dial;
        over_hz = tx_hz;
        snprintf(now_text, sizeof now_text, "%s", text);
        atomic_store(&gen_t0, slot * 15.0 + 0.5 - LEAD);
        atomic_store(&gen_fresh, 1);
        atomic_store(&keyed, K_ON);            /* before MOX: not one sample of the microphone */
        droid_mox_request(GINT_TO_POINTER(1));
        if (!radio_is_transmitting()) {
          atomic_store(&keyed, K_OFF);
          stopped(FTS_ENDED);
        } else {
          droid_ft8_note(FT8_NOTE_SENT, slot * 15, tx_hz, text);
          droid_log("FT8 TX %+.2f s: %s, %d Hz", in, text, tx_hz);
        }
      }
    }
  }
  pthread_mutex_unlock(&lock);
}
