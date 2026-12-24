/* cw_app.c — see cw_app.h. GPL v3 or later. */
#include "cw_app.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "app_tap.h"
#include "app_tx.h"
#include "cw_find.h"
#include "mode.h"
#include "radio.h"
#include "receiver.h"
#include "vfo.h"

#define PIECE 80
#define KEPT 16384                              /* an hour or more of a full band */
#define SETTLE 0.35                             /* after the dial was turned or the radio sent: what's still on its way is of before, s */
#define HUSH 3                                  /* no sound for this long, s */

typedef struct { long long ms, hz; int id; char t[PIECE + 1], q[PIECE + 1]; } piece;
static piece *ring;
static long long run, made;

static cw_find *f;
static struct place { long long dial; int lsb, cw, pitch, known; } at;     /* what a tone means */
static double upto, wait_until, sound_at, said_at, busy, sound;            /* UTC of the sound's end, no sound before; by mono(); s of work and of sound */
static int sending, most;
static int spoken[CWF_MAX]; static char last[CWF_MAX][2 * 512];            /* the tails as said */

static double clk(clockid_t c) { struct timespec t; clock_gettime(c, &t); return (double)t.tv_sec + (double)t.tv_nsec * 1e-9; }
static double mono(void) { return clk(CLOCK_MONOTONIC); }

static struct place here(void) {
  struct place p = { .dial = app_heard_on(), .known = 1 };
  int m = active_receiver ? vfo[active_receiver->id].mode : modeUSB;
  p.lsb = m == modeLSB || m == modeCWL || m == modeDIGL;
  p.cw = m == modeCWL || m == modeCWU;
  p.pitch = p.cw ? cw_keyer_sidetone_frequency : 0;
  return p;
}
static long long on_air(float hz) { long long o = lroundf(hz) - at.pitch; return at.dial + (at.lsb ? -o : o); }

static void say_piece(long long n) {
  const piece *p = &ring[n % KEPT];
  app_say("t\t%llx\t%lld\t%d\t%lld\t%lld\t%s\t%s", run, n, p->id, p->ms, p->hz, p->t, p->q);
}
static float tone_of(int id) {
  cwf_info l[CWF_MAX];
  for (int i = 0, n = cwf_list(f, l); i < n; i++) if (l[i].id == id) return l[i].hz;
  return 0;
}
static void text(void *who, int id, const cw_letter *l, int n) {
  (void)who;
  float hz = tone_of(id);
  while (n > 0) {
    piece *p = &ring[made % KEPT];
    int k = 0;
    for (; k < n && k < PIECE; k++) { p->t[k] = l[k].sym; p->q[k] = (char)('0' + (l[k].sure != 0)); }
    p->t[k] = p->q[k] = 0;
    p->id = id;
    p->ms = (long long)(upto * 1000);
    p->hz = hz > 0 ? on_air(hz) : 0;
    say_piece(made++);
    l += k;
    n -= k;
  }
}

static void look_around(void) {                 /* the dial, the mode, the pitch */
  struct place p = here();
  if (p.dial == at.dial && p.lsb == at.lsb && p.pitch == at.pitch && at.known) return;
  long long by = (at.dial - p.dial) * (p.lsb ? -1 : 1) + p.pitch - at.pitch;
  int turn = !at.known || p.lsb != at.lsb || llabs(by) > 3000;
  if (at.known && !turn && by == 0) { at = p; return; }
  if (turn) { cwf_break(f, 0); cwf_forget(f); } else cwf_break(f, (float)by);
  at = p;
  cwf_near(f, (float)p.pitch);
  if (upto > 0) wait_until = upto + SETTLE;
}

static void o_open(void) {
  if (!ring) ring = calloc(KEPT, sizeof *ring);
  if (!run) run = (long long)time(NULL);
  if (ring && !f) f = cwf_new(text, NULL);
  if (!f) { app_say("s\t0\t0\t-1\t0\t0\t0\t"); return; }
  at.known = 0;
  upto = wait_until = sound_at = said_at = busy = sound = 0;
  sending = 0;
  most = CWF_MAX;
  cwf_most(f, most);
  memset(spoken, 0, sizeof spoken);
  look_around();
}
static void o_close(void) {
  if (!f) return;
  cwf_break(f, 0);
  cwf_free(f);
  f = NULL;
}
static void tails(void) {
  cwf_info l[CWF_MAX];
  int n = cwf_list(f, l), now[CWF_MAX] = {0};
  static char is[CWF_MAX][2 * 512];
  for (int i = 0; i < n; i++) {
    cw_letter t[500];
    int k = cwf_tail(f, l[i].id, t, 500);
    for (int j = 0; j < k; j++) { is[i][j] = t[j].sym; is[i][k + 1 + j] = (char)('0' + (t[j].sure != 0)); }
    is[i][k] = '\t';
    is[i][2 * k + 1] = 0;
    now[i] = l[i].id;
    int old = -1;
    for (int j = 0; j < CWF_MAX; j++) if (spoken[j] == l[i].id) old = j;
    if (old < 0 ? k > 0 : strcmp(last[old], is[i]) != 0) app_say("l\t%d\t%s", l[i].id, is[i]);
  }
  for (int j = 0; j < CWF_MAX; j++) {            /* gone: nothing more to come of it */
    int still = !spoken[j];
    for (int i = 0; i < n; i++) still |= now[i] == spoken[j];
    if (!still) app_say("l\t%d\t\t", spoken[j]);
  }
  memcpy(spoken, now, sizeof spoken);
  memcpy(last, is, sizeof last);
}
static void o_cmd(int n, char **w) {
  if (!f || !ring) return;
  if (!strcmp(w[0], "pick")) { look_around(); cwf_pick(f, (float)atof(w[1])); said_at = 0; }
  else if (!strcmp(w[0], "clear")) { cwf_forget(f); said_at = 0; }
  else if (!strcmp(w[0], "all")) {
    long long i = 0;
    for (int k = 1; k + 1 < n; k += 2) if (strtoll(w[k], NULL, 16) == run) i = atoll(w[k + 1]);
    if (i < 0 || i > made) i = 0;
    if (i < made - KEPT) i = made - KEPT;
    for (; i < made; i++) say_piece(i);
    app_say("n\t%llx\t%lld", run, made);
    memset(spoken, 0, sizeof spoken);
  } else return;
  tails();
}
static void o_audio(const float *x, int n, double t0, int fresh) {
  if (!f) return;
  double c = clk(CLOCK_THREAD_CPUTIME_ID);
  upto = t0;
  look_around();
  if (radio_is_transmitting()) {                 /* your own sending, or its sidetone */
    if (!sending) cwf_break(f, 0);
    sending = 1;
  } else if (sending) { sending = 0; wait_until = t0 + SETTLE; }
  else if (fresh && sound_at > 0) cwf_break(f, 0);
  upto = t0 + n / 12000.0;
  sound_at = mono();
  if (sending || (t0 < wait_until && wait_until - t0 < 5)) return;
  cwf_audio(f, x, n);
  tails();
  busy += clk(CLOCK_THREAD_CPUTIME_ID) - c;
  if ((sound += n / 12000.0) < 10) return;
  /* too much for this processor: fewer stations at once */
  if (busy > 0.5 * sound && most > 1) cwf_most(f, --most);
  else if (busy < 0.3 * sound && most < CWF_MAX) cwf_most(f, ++most);
  busy /= 2;
  sound /= 2;
}
static void o_tick(void) {
  double now = mono();
  if (!f) { if (now - said_at > 0.5) { said_at = now; app_say("s\t0\t0\t-1\t0\t0\t0\t"); } return; }
  if (sound_at > 0) look_around();
  if (radio_is_transmitting() && !sending) { sending = 1; cwf_break(f, 0); tails(); }     /* no sound comes then */
  if (sound_at > 0 && now - sound_at > HUSH) { cwf_break(f, 0); tails(); sound_at = 0; }
  if (now - said_at < 0.5) return;
  said_at = now;
  char b[1000] = "";
  cwf_info l[CWF_MAX];
  for (int i = 0, n = cwf_list(f, l); i < n; i++)
    snprintf(b + strlen(b), sizeof b - strlen(b), "%s%d,%d,%d,%.1f,%.0f,%.0f,%.0f", i ? ";" : "", l[i].id, l[i].main, l[i].picked, l[i].hz, l[i].wpm, l[i].db, l[i].idle);
  app_say("s\t%d\t%d\t%.0f\t%lld\t%d\t%d\t%s", app_tap_muted(), radio_is_transmitting() != 0, sound > 1 ? 100 * busy / sound : 0, at.dial, at.pitch, at.lsb, b);
}
const droid_app app_cw = { "cw", o_open, o_close, o_cmd, o_audio, o_tick, NULL, NULL, 0 };
