/* navtex_app.c — see navtex_app.h. GPL v3 or later. */
#include "navtex_app.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "app_tap.h"
#include "app_tx.h"
#include "apps.h"
#include "sitor_rx.h"

#define PIECE 64
#define KEPT 12288                              /* five hours or more of a station that never stops */
#define HUSH 10                                 /* no sound for this long, s: the radio was stopped, or the AF turned all the way down */
#define SETTLE 0.4                              /* after the dial was turned: what's still on its way is of before, s */

typedef struct { long long ms, hz; char what, t[PIECE + 1], q[PIECE + 1]; } piece;
static piece *ring;
static long long run, made;                     /* since when this program counts them; the number of the next */
static piece cur;
static int cur_n;

static sitor_rx *rx;
static long long dial, hz;
#ifdef NAVTEX_MONO                              /* the bench runs faster than time */
double NAVTEX_MONO(void);
#define mono NAVTEX_MONO
#else
static double mono(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (double)t.tv_sec + (double)t.tv_nsec * 1e-9; }
#endif
static double sound_at;                         /* when the last sound came, by mono() like said_at; 0: nothing to end any more */
static double upto, heard, wait_until, said_at;  /* UTC of the end of the sound so far; seconds of it on this frequency; the last status, by mono() */

static void say_piece(long long n) {
  const piece *p = &ring[n % KEPT];
  app_say("t\t%llx\t%lld\t%lld\t%lld\t%c\t%s\t%s", run, n, p->ms, p->hz, p->what, p->t, p->q);
}
static void cut(void) {
  if (!cur_n && cur.what == '=') return;
  cur.t[cur_n] = cur.q[cur_n] = 0;
  ring[made % KEPT] = cur;
  say_piece(made++);
  cur_n = 0;
  cur.what = '=';
}
static void got(void *u, int c, int sure, int age) {
  (void)u;
  long long ms = (long long)((upto - age / 1000.0) * 1000);
  if (c == SITOR_ON) { cut(); cur.what = '+'; cur.ms = ms; cur.hz = hz; return; }
  if (c == SITOR_OFF) {
    if (cur.what == '+') cut();
    if (!cur_n) { cur.ms = ms; cur.hz = hz; }
    cur.what = '-';
    cut();
    return;
  }
  if (cur_n && ms - cur.ms > 2000) cut();
  if (!cur_n) { if (cur.what == '=') cur.ms = ms; cur.hz = hz; }
  cur.t[cur_n] = c == '\n' ? '~' : (char)c;
  cur.q[cur_n++] = (char)('0' + sure);
  if (cur_n == PIECE || c == '\n') cut();
}

static void moved(long long to) {
  if (rx) { sitor_flush(rx); sitor_reset(rx); }
  cut();
  dial = to;
  hz = to + NAVTEX_CENTRE;
  heard = 0;
  wait_until = upto + SETTLE;
}

static void nav_open(void) {
  if (!ring) ring = calloc(KEPT, sizeof *ring);
  if (!run) run = (long long)time(NULL);
  if (!rx) rx = sitor_new(NAVTEX_CENTRE, got, NULL);
  if (!rx || !ring) return;
  cur_n = 0;
  cur.what = '=';
  upto = said_at = sound_at = 0;
  moved(app_heard_on());
  wait_until = 0;
}
static void nav_close(void) {
  if (!rx || !ring) return;
  sitor_flush(rx);
  cut();
  sitor_free(rx);
  rx = NULL;
}
static void nav_cmd(int n, char **w) {
  if (strcmp(w[0], "all") || !ring) return;
  long long i = 0;
  for (int k = 1; k + 1 < n; k += 2) if (strtoll(w[k], NULL, 16) == run) i = atoll(w[k + 1]);
  if (i < 0 || i > made) i = 0;
  if (i < made - KEPT) i = made - KEPT;
  for (; i < made; i++) say_piece(i);
  app_say("n\t%llx\t%lld", run, made);
}
static void nav_audio(const float *x, int n, double t0, int fresh) {
  if (!rx || !ring) return;
  if (fresh && heard > 0) { sitor_flush(rx); sitor_reset(rx); }
  if (llabs(app_heard_on() - dial) > 2) { if (!upto) upto = t0; moved(app_heard_on()); }
  upto = t0 + n / 12000.0;
  sound_at = mono();
  if (t0 < wait_until && wait_until - t0 < 5) return;
  sitor_hear(rx, x, n);
  heard += n / 12000.0;
}
static void nav_tick(void) {
  if (!rx || !ring) return;
  if (llabs(app_heard_on() - dial) > 2) moved(app_heard_on());
  double now = mono();
  if (cur_n && (upto * 1000 - cur.ms > 4500 || now - sound_at > 3)) cut();       /* a slow or broken one: what there is */
  if (sound_at && now - sound_at > HUSH) { sitor_flush(rx); cut(); sitor_reset(rx); sound_at = 0; }
  if (now - said_at < 0.5) return;
  said_at = now;
  sitor_state s = sitor_now(rx);
  app_say("s\t%d\t%.0f\t%.0f\t%.0f\t%d\t%lld\t%.1f", s.locked, s.locked ? s.db : -99, s.locked ? s.off : 0, 100 * s.lead, app_tap_muted(), hz, heard);
}
const droid_app app_navtex = { "nav", nav_open, nav_close, nav_cmd, nav_audio, nav_tick, NULL, NULL, 0 };
