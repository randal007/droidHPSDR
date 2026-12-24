/*
 * jtty_app.c — see jtty_app.h. GPL v3 or later.
 */
#include "jtty_app.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "app_tap.h"
#include "app_tx.h"
#include "apps.h"
#include "jtty_pack.h"
#include "jtty_rx.h"

/* ---- what's heard ---- */

#define LOW 200                                /* where a message's lowest tone is looked for: USB-D's 3.0k filter */
#define HIGH 2800
static jtty_rx_t *rx;
static double zero;                            /* UTC of the receiver's sample 0 */
static long long born;                         /* so that a message's name is never one of an earlier opening's */
static int deaf;                               /* ticks our own signal is still coming out of the receiver */

static struct { jtty_msg_t m; double at; } coming[24];     /* still arriving: as many as jtty_rx.c follows */
static int ncoming;

static void say_msg(const jtty_msg_t *m, double at) {
  app_say("m\t%llx.%u\t%.2f\t%.1f\t%.0f\t%d\t%d\t%d\t%s", born, m->id, at, m->freq, m->snr, m->frames, m->gap, m->done, m->text);
}
static void on_msg(const jtty_msg_t *m, void *x) {
  int i = 0;
  (void)x;
  while (i < ncoming && coming[i].m.id != m->id) i++;
  double at = zero + (double)m->start / JTTY_RATE;
  say_msg(m, at);
  if (m->done) { if (i < ncoming) coming[i] = coming[--ncoming]; return; }
  if (i == 24) return;
  if (i == ncoming) ncoming++;
  coming[i].m = *m;
  coming[i].at = at;
}
/* What's half received ends here. A new receiver: jtty_rx_reset() would call those messages whole, and only seconds later. */
static void fresh_start(void) {
  for (int i = 0; i < ncoming; i++) { coming[i].m.done = coming[i].m.gap = true; say_msg(&coming[i].m, coming[i].at); }
  ncoming = 0;
  jtty_hear_fresh();
  if (rx) jtty_rx_destroy(rx);
  rx = jtty_rx_create(on_msg, NULL);
  if (rx) jtty_rx_set_band(rx, LOW, HIGH - JTTY_BW_HZ);
  born++;                                      /* it counts its messages from 1 again */
}

static void jtty_audio(const float *x, int n, double t0, int fresh) {
  float y[512];
  if (!rx) return;
  if (fresh) fresh_start();
  if (app_sending() || deaf) return;
  for (int i = 0; i < n; i += 512) {
    int k = n - i < 512 ? n - i : 512;
    jtty_hear_level(x + i, y, k);
    zero = t0 + (double)(i - JTTY_HEAR_LATE) / JTTY_RATE - (double)jtty_rx_samples(rx) / JTTY_RATE;
    jtty_rx_feed(rx, y, k);
    jtty_rx_poll(rx);
  }
}

/* ---- the waveform ---- */

#define SPS (JTTY_NSPS * 4)
#define RAMP (JTTY_NSPS / 8 * 4)
static float pulse[3 * SPS];                   /* a symbol's share of the frequency, over the one before it, itself and the next: BT 2 */

void jtty_wave_begin(jtty_wave *w, const uint8_t *tones, int nsym, double f0) {
  if (!pulse[SPS]) for (int i = 0; i < 3 * SPS; i++) {
    double t = (double)i / SPS - 1.5, k = M_PI * sqrt(2 / log(2)) * 2;
    pulse[i] = (float)(0.5 * (erf(k * (t + 0.5)) - erf(k * (t - 0.5))));
  }
  *w = (jtty_wave){ tones, nsym, -RAMP, f0, 0 };
}
int jtty_wave_more(jtty_wave *w, float *x, int n) {
  int end = w->nsym * SPS + RAMP, i = 0;
  for (; i < n && w->at < end; i++, w->at++) {
    int s = w->at < 0 ? -1 : w->at / SPS, in = w->at - s * SPS;
    double f = 0;
    for (int k = -1; k <= 1; k++) {
      int j = s + k;
      j = j < 0 ? 0 : j >= w->nsym ? w->nsym - 1 : j;
      f += w->tones[j] * pulse[in + (1 - k) * SPS];
    }
    double g = 1;
    if (w->at < 0) g = 0.5 - 0.5 * cos(M_PI * (w->at + RAMP) / RAMP);
    else if (w->at >= end - RAMP) g = 0.5 - 0.5 * cos(M_PI * (end - 1 - w->at) / RAMP);
    x[i] = (float)(g * sin(w->phase));
    w->phase += 2 * M_PI * (w->f0 + JTTY_BAUD * f) / 48000;
    if (w->phase > 2 * M_PI) w->phase -= 2 * M_PI;
  }
  return i;
}

/* ---- what's sent ---- */

#define JOBS 8
#define LEAD 9120                              /* 190 ms of nothing after apps.c's 60: with WSJT-X's Tx delay the first symbol isn't lost to a relay */
#define AHEAD 24000                            /* apps.c asks this long before the air */
typedef struct { char tag[24], text[JTTY_MSG_MAX + 1]; int hz, frames, told; /* told: the frame we said it's at */ uint8_t tones[JTTY_MAX_FRAMES * JTTY_NSYM]; } job;
static job jobs[JOBS], before;                 /* jobs[0]: the one going out; before: the one before it, maybe not all out yet */
static int njobs, lead, stopping, running;
static jtty_wave wave;

static void say_job(const job *j, char state) {
  app_say("t\t%s\t%c\t%d\t%d\t%d\t%s", j->tag, state, j->hz, state == 'd' ? j->frames : j->told, j->frames, j->text);
}

static void next_job(void) {
  jobs[0].told = 0;
  jtty_wave_begin(&wave, jobs[0].tones, jobs[0].frames * JTTY_NSYM, jobs[0].hz);
}
static void drop_first(void) {
  njobs--;
  memmove(jobs, jobs + 1, sizeof(job) * (size_t)njobs);
}

static void start_over(void) {
  double secs = 0.3;
  for (int i = 0; i < njobs && jobs[i].hz == jobs[0].hz; i++) secs += jobs[i].frames * (double)JTTY_FRAME_SAMPLES / JTTY_RATE + 0.01;
  lead = LEAD;
  stopping = 0;
  running = 1;
  before.tag[0] = 0;
  next_job();
  if (!app_send(jobs[0].hz - 16, jobs[0].hz + 110, secs)) {
    running = 0;
    for (int i = 0; i < njobs; i++) say_job(&jobs[i], 'n');
    njobs = 0;
    app_say("e\t%d", FTS_BUSY);
  }
}

static int jtty_tx(float *x, int n) {
  int k = 0;
  for (; k < n && lead > 0; k++, lead--) x[k] = 0;
  while (k < n && njobs) {
    k += jtty_wave_more(&wave, x + k, n - k);
    if (before.tag[0] && wave.at > AHEAD) { say_job(&before, 'd'); before.tag[0] = 0; }
    int f = wave.at < AHEAD ? 0 : (wave.at - AHEAD) / (SPS * JTTY_NSYM);
    if (app_on_air() && f + 1 > jobs[0].told) { jobs[0].told = f + 1; say_job(&jobs[0], 'a'); }     /* on_air: not yet when it's asked for the first of it */
    if (k == n || njobs < 2 || jobs[1].hz != jobs[0].hz) break;      /* another frequency: an over of its own, checked for itself */
    if (before.tag[0]) say_job(&before, 'd');
    before = jobs[0];
    drop_first();
    next_job();
  }
  return k;
}

static void jtty_tx_end(int why) {
  int good = why == FTS_DONE && !stopping;
  running = 0;
  deaf = 5;
  if (before.tag[0]) say_job(&before, good ? 'd' : 'x');
  before.tag[0] = 0;
  if (njobs) {
    say_job(&jobs[0], good ? 'd' : jobs[0].told ? 'x' : 'n');
    drop_first();
  }
  if (why == FTS_DONE && njobs) { start_over(); return; }
  for (int i = 0; i < njobs; i++) say_job(&jobs[i], 'n');
  njobs = 0;
  app_say("e\t%d", why);
  fresh_start();
}

static void queue(int n, char **w) {           /* key TAG N HZ MY HIS NR, send TAG HZ TEXT */
  int key = w[0][0] == 'k';
  jtty_payload_t p[JTTY_MAX_FRAMES];
  job j;
  if (n < (key ? 7 : 4)) return;
  memset(&j, 0, sizeof j);
  snprintf(j.tag, sizeof j.tag, "%s", w[1]);
  j.hz = atoi(w[key ? 3 : 2]);
  j.hz = j.hz < LOW ? LOW : j.hz > HIGH - 110 ? HIGH - 110 : j.hz;
  if (njobs == JOBS) { say_job(&j, 'f'); return; }
  if (key) j.frames = jtty_pack_macro(atoi(w[2]), w[4], w[5], (uint32_t)atoi(w[6]), p, j.text, sizeof j.text);
  else j.frames = jtty_pack_text(w[3], p, j.text, sizeof j.text);
  if (!j.frames) { say_job(&j, key ? 'c' : 'e'); return; }
  for (int i = 0; i < j.frames; i++) jtty_frame_tones(p[i], j.tones + i * JTTY_NSYM);
  jobs[njobs++] = j;
  say_job(&j, 'w');
  if (!running) start_over();
}

/* ---- the app ---- */

static char last[32];
static void jtty_open(void) {
  struct timespec t;
  clock_gettime(CLOCK_REALTIME, &t);
  born = t.tv_sec * 1000LL + t.tv_nsec / 1000000;
  njobs = running = stopping = deaf = 0;
  before.tag[0] = last[0] = 0;
  ncoming = 0;
  fresh_start();
}
static void jtty_close(void) {
  njobs = 0;
  if (rx) jtty_rx_destroy(rx);
  rx = NULL;
}

static void jtty_cmd(int n, char **w) {
  if (!strcmp(w[0], "key") || !strcmp(w[0], "send")) queue(n, w);
  else if (!strcmp(w[0], "stop")) {
    if (!running) return;
    for (int i = 1; i < njobs; i++) say_job(&jobs[i], 'n');        /* one asked for after this still goes */
    if (njobs) njobs = 1;
    stopping = 1;
    app_send_cut();
  }
  else if (!strcmp(w[0], "forget")) { fresh_start(); app_say("f\t%s", n > 1 ? w[1] : ""); }
}

static void jtty_tick(void) {
  char s[32];
  if (deaf) deaf--;
  snprintf(s, sizeof s, "s\t%d\t%d", !app_sending() ? 0 : app_on_air() ? 2 : 1, app_tap_muted());
  if (strcmp(s, last)) { app_say("%s", s); snprintf(last, sizeof last, "%s", s); }
}

const droid_app app_jtty = { .id = "jtty", .open = jtty_open, .close = jtty_close, .cmd = jtty_cmd, .audio = jtty_audio, .tick = jtty_tick, .tx = jtty_tx, .tx_end = jtty_tx_end };
