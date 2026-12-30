/*
 * wl_radio.c: see wl_radio.h.
 *
 * Its clock: old_protocol.c takes one microphone sample for every 1/48000 s, transmitting or not. droid_wl_mic() gets them all,
 * so there the modem is asked for its next sound, and there the receiver's silence while transmitting is filled in: the modem
 * tells the time by the number of samples it has got.
 * Threads: the modem's (key), radio_core.c's loop (poll: it alone switches the transmitter), the protocol's (iq, mic).
 * GPL v3 or later.
 */
#include "wl_radio.h"

#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "radio.h"
#include "receiver.h"
#include "transmitter.h"
#include "mode.h"
#include "vfo.h"

#include "ext.h"
#include "app_tx.h"
#include "bridge/droid_verity.h"
#include "droid_app.h"

#define BLOCK 64
#define AMP 0.95                               /* the peaks */
#define OUT_LATE 0.15                          /* s from the modem to the air: WDSP and the radio's own buffer (measured: tools/host-test/winlink_test.py) */
#define KEY_EARLY 0.04                         /* s: the loop's next round, the receiver off, the relays */
#define KEY_LATE 0.025                         /* s after the last sound has gone out */
#define MAX_KEY 20.0                           /* s: its longest over is 7.4 */
#define MAX_KEY_PACKET 40.0                    /* the longest packet, 256 letters: 32 s */
#define GAIN 100.0f                            /* the radio's numbers are small; the modem takes anything under -85 dBFS for silence */
#define SWR_MAX 3.0
#define SWR_FOR 0.5

static double mono(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec + t.tv_nsec * 1e-9;
}

static pthread_mutex_t life = PTHREAD_MUTEX_INITIALIZER;   /* the modem is there while it's held; with it the counters below */
static dv *modem;
static atomic_int running, may, trouble, told, width, packets;
static atomic_uint overs;   /* told: why it was stopped has been asked for; trying again meanwhile is no news */
static long clock_n, fed_n, lag;               /* 48 kHz samples: passed, given to the modem; how far that is behind */
static int have_lag, last_n;

/* ---- hearing ---- */

#define NEAR 801                               /* 48 kHz: 8 ms late, edges 300 Hz wide */
#define FAR_MOST (24 * 8 + 1)                  /* to 48 kHz first, from up to 384 */
static float far_h[FAR_MOST], far_i[2 * FAR_MOST], far_q[2 * FAR_MOST];
static float near_c[NEAR], near_s[NEAR], near_i[2 * NEAR], near_q[2 * NEAR];
static int far_n, far_p, far_k, far_d, near_p, near_w;
static double turn;

static double blackman(int k, int half) { return 0.42 + 0.5 * cos(M_PI * k / (half + 1.0)) + 0.08 * cos(2 * M_PI * k / (half + 1.0)); }
static double sinc(double f, int k) { return k ? sin(2 * M_PI * f * k) / (M_PI * k) : 2 * f; }

static void filters(int d, int w) {
  if (d != far_d) {
    far_d = d;
    far_n = d > 1 ? 24 * d + 1 : 1;
    for (int i = 0; i < far_n; i++) far_h[i] = d > 1 ? (float)(sinc(10000.0 / 48000 / d, i - far_n / 2) * blackman(i - far_n / 2, far_n / 2)) : 1;
    memset(far_i, 0, sizeof far_i); memset(far_q, 0, sizeof far_q);
    far_p = far_k = 0;
  }
  if (w != near_w) {                           /* USB: what's above the dial only, 1500 Hz in the middle */
    near_w = w;
    double half = w / 2.0 + 50;
    for (int i = 0; i < NEAR; i++) {
      int k = i - NEAR / 2;
      double h = sinc(half / 48000, k) * blackman(k, NEAR / 2) * 2;
      near_c[i] = (float)(h * cos(2 * M_PI * 1500 * k / 48000));
      near_s[i] = (float)(h * sin(2 * M_PI * 1500 * k / 48000));
    }
  }
}

static void feed(const float *x, int n) {      /* under life */
  dv_feed(modem, x, (size_t)n);
  fed_n += n;
}

void droid_wl_iq(struct _receiver *rx, const double *iq, unsigned frames, double hz) {
  if (!atomic_load(&running) || ((RECEIVER *)rx) != active_receiver) return;
  int d = ((RECEIVER *)rx)->sample_rate / 48000;
  if (d < 1 || d > 8) return;
  filters(d, atomic_load(&width));
  double step = 2 * M_PI * (hz - (double)app_heard_on()) / (48000.0 * d);
  static float out[4096];
  int n = 0;
  for (unsigned i = 0; i < frames; i++) {
    double c = cos(turn), s = sin(turn), I = iq[2 * i + 1], Q = iq[2 * i];   /* HPSDR's order: Q first */
    turn = fmod(turn + step, 2 * M_PI);
    far_i[far_p] = far_i[far_p + far_n] = (float)(I * c - Q * s);
    far_q[far_p] = far_q[far_p + far_n] = (float)(I * s + Q * c);
    far_p = (far_p + 1) % far_n;
    if (++far_k < d) continue;
    far_k = 0;
    float a = 0, b = 0;
    const float *xi = far_i + far_p, *xq = far_q + far_p;
    for (int k = 0; k < far_n; k++) { a += far_h[k] * xi[k]; b += far_h[k] * xq[k]; }
    near_i[near_p] = near_i[near_p + NEAR] = a;
    near_q[near_p] = near_q[near_p + NEAR] = b;
    near_p = (near_p + 1) % NEAR;
    xi = near_i + near_p; xq = near_q + near_p;
    float y = 0;
    for (int k = 0; k < NEAR; k++) y += near_c[k] * xi[k] + near_s[k] * xq[k];   /* the oldest first: the turn is the other way round */
    if (n < 4096) out[n++] = y * GAIN;
  }
  if (!n) return;
  pthread_mutex_lock(&life);
  if (modem) {
    static long long at;
    static int again;
    long long here = app_heard_on();
    /* 20 m's quiet isn't 40 m's: every sound there was "a signal". Again after 0.3 s: the radio and the filters are behind the dial */
    if (llabs(here - at) > 200) { at = here; again = 14400; dv_retuned(modem, 0); }
    else if (again > 0 && (again -= n) <= 0) dv_retuned(modem, 1);
    feed(out, n);
    long l = clock_n - fed_n;
    if (!have_lag || labs(l - lag) > 4800) lag = l;            /* the first, or a jump */
    else lag += (l - lag) / 16;
    have_lag = 1;
    last_n = n;
  }
  pthread_mutex_unlock(&life);
}

/* ---- keying ---- */

enum { S_IDLE, S_WANT, S_ON, S_TAIL };         /* as apps.c */
static atomic_int state, release;
static _Atomic double want_at;
static double swr_since;                       /* the loop's */
static long long dial;

static void refuse(int why) { int none = 0; atomic_compare_exchange_strong(&trouble, &none, why); }

/* the modem's thread. It waits: from here the modem counts on being on the air */
static int key(void *ctx, int on) {
  (void)ctx;
  if (!on) { atomic_store(&release, 1); return 0; }
  if (!atomic_load(&may)) { if (!atomic_load(&told)) refuse(FTS_ENDED); return 1; }
  double t = mono();
  while (atomic_load(&state) == S_TAIL && mono() - t < 0.3) usleep(1000);
  int s = S_IDLE;
  atomic_store(&release, 0);
  atomic_store(&want_at, mono());
  if (!atomic_compare_exchange_strong(&state, &s, S_WANT)) return s == S_ON ? 0 : 1;
  while ((s = atomic_load(&state)) == S_WANT && mono() - t < 0.5) usleep(1000);
  if (s == S_WANT && atomic_compare_exchange_strong(&state, &s, S_IDLE)) { refuse(FTS_ENDED); return 1; }   /* the radio isn't running */
  return atomic_load(&state) == S_ON ? 0 : 1;
}

static void unkey(int why) {                   /* the loop */
  if (atomic_load(&state) != S_ON) return;
  if (why != FTS_DONE) refuse(why);
  if (droid_tx_operator_ptt() || tune) { atomic_store(&state, S_IDLE); return; }   /* the operator has it now */
  ext_mox_update_immediate(GINT_TO_POINTER(0));       /* at once: the modem has waited until its last sound was out, and the answer comes in a tenth of a second */
  atomic_store(&state, S_TAIL);
}

int droid_wl_keyed(void) { int s = atomic_load(&state); return s == S_ON || s == S_TAIL; }

int droid_wl_mic(double *sample) {
  static float b[BLOCK];
  static int at = BLOCK;
  int s = atomic_load(&state);
  float v = 0;
  if (atomic_load(&running)) {
    if (at >= BLOCK) {
      at = 0;
      pthread_mutex_lock(&life);
      if (modem) {
        dv_render(modem, b, BLOCK, OUT_LATE);
        clock_n += BLOCK;
        if (have_lag && radio_is_transmitting()) {             /* the receiver's silence, up to where its next block will begin */
          static const float none[BLOCK];
          while (clock_n - fed_n - lag - last_n >= BLOCK) feed(none, BLOCK);
        }
      } else memset(b, 0, sizeof b);
      pthread_mutex_unlock(&life);
    }
    v = b[at++];
  } else at = BLOCK;
  if (s != S_ON && s != S_TAIL) return 0;
  *sample = s == S_ON && radio_is_transmitting() ? v : 0;
  return 1;
}

/* Packets: APRS's place on 30 m, 10.1482, is so near the end of the band that the usual TX filter reaches over it, and transmit.c goes
 * by the filter. The packet is 500 Hz wide: for its over only the filter is too, a little more (1800 Hz there is 10.1500). The loop's. */
static int narrowed;
void droid_wl_narrow(int on) {
  if (vfo_get_tx_mode() != modeDIGU) on = 0;
  if (on == narrowed) return;
  narrowed = on;
  if (on) { transmitter->filter_low = 1200; transmitter->filter_high = 1800; tx_set_bandpass(transmitter); }
  else tx_set_filter(transmitter);             /* the user's again */
}

void droid_wl_tx_end(int why) {
  int s = atomic_load(&state);
  if (s == S_WANT) { refuse(why); atomic_compare_exchange_strong(&state, &s, S_IDLE); }
  else if (s == S_ON) { refuse(why); atomic_store(&state, S_TAIL); }
}
void droid_wl_tx_stop(void) {
  droid_wl_tx_end(FTS_ENDED);
  atomic_store(&state, S_IDLE);
  droid_wl_narrow(0);
}
void droid_wl_operator(void) {                 /* the microphone is theirs */
  int s = atomic_exchange(&state, S_IDLE);
  if (s == S_WANT || s == S_ON) refuse(FTS_OPERATOR);
}

void droid_wl_tx_poll(void) {
  int s = atomic_load(&state);
  if (s == S_IDLE) { droid_wl_narrow(droid_app_tuning() == APP_APRS); return; }
  if (s == S_TAIL) { if (!radio_is_transmitting()) atomic_store(&state, S_IDLE); return; }
  double t = mono();
  if (s == S_WANT) {
    int half = atomic_load(&width) / 2;
    if (atomic_load(&packets) && !radio_is_transmitting()) droid_wl_narrow(1);   /* else it's the operator's voice */
    int why = atomic_load(&release) || !atomic_load(&may) ? FTS_ENDED : app_tx_why_not(1500 - half, 1500 + half);
    if (!why && transmitter->drive <= 0) why = FTS_DRIVE;
    if (why) { refuse(why); atomic_compare_exchange_strong(&state, &s, S_IDLE); return; }
    dial = app_heard_on();
    swr_since = 0;
    if (!atomic_compare_exchange_strong(&state, &s, S_ON)) return;   /* before MOX: not one sample of the microphone */
    droid_mox_request(GINT_TO_POINTER(1));
    if (!radio_is_transmitting()) { refuse(FTS_ENDED); atomic_store(&state, S_IDLE); }
    else atomic_fetch_add(&overs, 1);
    return;
  }
  double swr = transmitter->fwd > 0.5 ? transmitter->swr : 1.0;
  if (swr <= SWR_MAX) swr_since = 0;
  else if (swr_since == 0) swr_since = t;
  if (!radio_is_transmitting()) { refuse(FTS_ENDED); atomic_store(&state, S_IDLE); }   /* something else ended it */
  else if (atomic_load(&release)) unkey(FTS_DONE);
  else if (!atomic_load(&may)) unkey(FTS_ENDED);
  else if ((high_swr_seen && transmitter->swr_protection) || (swr_since > 0 && t - swr_since > SWR_FOR)) unkey(FTS_SWR);
  else if (llabs(app_heard_on() - dial) > 2) unkey(FTS_MOVED);
  else if (transmitter->drive <= 0) unkey(FTS_DRIVE);
}

/* ---- the app's ---- */

int wl_start(int pk, char *err, int len) {
  pthread_mutex_lock(&life);
  int have = modem != NULL;
  pthread_mutex_unlock(&life);
  if (have) return 1;
  atomic_store(&may, 0);
  atomic_store(&trouble, 0);
  atomic_store(&told, 0);
  int hz = pk ? 500 : 2300;
  atomic_store(&width, hz);
  atomic_store(&packets, pk);
  dv_config c = { hz, WL_CMD_PORT, OUT_LATE, OUT_LATE + KEY_EARLY, KEY_LATE, pk ? MAX_KEY_PACKET : MAX_KEY, AMP, key, NULL, pk ? -1 : 0 };
  dv *m = dv_start(&c, err, (size_t)len);
  if (!m) return 0;
  pthread_mutex_lock(&life);
  modem = m;
  clock_n = fed_n = 0;
  have_lag = 0;
  pthread_mutex_unlock(&life);
  atomic_store(&running, 1);
  return 1;
}

void wl_stop(void) {
  atomic_store(&may, 0);                       /* the loop lets go */
  for (int i = 0; i < 100 && droid_wl_keyed(); i++) usleep(5000);
  atomic_store(&running, 0);
  pthread_mutex_lock(&life);
  dv *m = modem;
  modem = NULL;
  pthread_mutex_unlock(&life);
  if (m) { dv_abort(m); dv_stop(m); }
}

void wl_may_send(int on) {
  if (on) { atomic_store(&trouble, 0); atomic_store(&told, 0); }
  atomic_store(&may, on != 0);
}
void wl_width(int hz) { if (hz == 500 || hz == 2300 || hz == 2750) atomic_store(&width, hz); }
int wl_packet(const unsigned char *x, int n) { return modem && n > 0 && dv_kiss(modem, x, (size_t)n); }
int wl_packet_back(void) { return modem ? dv_kiss_back(modem) : 0; }
unsigned wl_overs(void) { return atomic_load(&overs); }
int wl_for_packets(void) { return atomic_load(&packets); }
void wl_abort(void) { if (modem) dv_abort(modem); }   /* the app's thread, which alone starts and stops it */
int wl_news(char *line, int len) { return modem ? (int)dv_news(modem, line, (size_t)len) : 0; }
int wl_state(char *line, int len) { return modem ? (int)dv_state(modem, line, (size_t)len) : 0; }
int wl_trouble(void) {
  int why = atomic_exchange(&trouble, 0);
  if (why) atomic_store(&told, 1);
  return why;
}
