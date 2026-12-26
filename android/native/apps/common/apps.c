/*
 * apps.c — see apps.h. Three threads meet here: the app's own (work), radio_core.c's loop, which keys the radio (apps_tx_poll),
 * and the protocol's, which takes the samples (apps_mic: no locks). An over is keyed as WSPR's and FT8's are (wspr_tx.c), through
 * droid_mox_request(): Transmit enabled, the band edges, TX inhibit, the TX timeout and the remote link's watch all hold.
 * GPL v3 or later.
 */
#include "apps.h"

#include <math.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "radio.h"
#include "receiver.h"
#include "transmitter.h"

#include "app_tap.h"
#include "app_tx.h"
#include "droid_app.h"

extern const droid_app *const droid_apps[];    /* apps_list.c; NULL at its end */

static double mono(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec + t.tv_nsec * 1e-9;
}

/* ---- what waits for the app's thread ---- */

typedef struct job { struct job *next; const droid_app *app; int what; char text[]; } job;   /* what: 1 open, 0 close, 2 a command, 3 tx_end */
#define BLOCK 256
#define BLOCKS 1024                            /* 256 at 12 kHz: 21 s */
typedef struct { double t0; int n, fresh; float x[BLOCK]; } block;

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t wake = PTHREAD_COND_INITIALIZER;
static job *jobs, **jobs_end = &jobs;
static block *blocks;                          /* under lock, with the next three */
static int head, count, lost;
static int started;

static void put(const droid_app *a, int what, const char *text) {
  size_t n = strlen(text);
  job *j = malloc(sizeof *j + n + 1);
  if (!j) return;
  j->next = NULL;
  j->app = a;
  j->what = what;
  memcpy(j->text, text, n + 1);
  pthread_mutex_lock(&lock);
  *jobs_end = j;
  jobs_end = &j->next;
  pthread_cond_signal(&wake);
  pthread_mutex_unlock(&lock);
}

/* the receiver's thread */
static void sound(const float *x, int n, double t0, int fresh) {
  pthread_mutex_lock(&lock);
  for (int i = 0; i < n && blocks; i += BLOCK) {
    if (count == BLOCKS) { lost = 1; break; }
    block *b = &blocks[(head + count++) % BLOCKS];
    b->n = n - i < BLOCK ? n - i : BLOCK;
    b->t0 = t0 + i / 12000.0;
    b->fresh = (fresh && i == 0) || lost;
    lost = 0;
    memcpy(b->x, x + i, sizeof(float) * (size_t)b->n);
  }
  pthread_cond_signal(&wake);
  pthread_mutex_unlock(&lock);
}

/* ---- its lines ---- */

static pthread_mutex_t say_lock = PTHREAD_MUTEX_INITIALIZER;
static char *said;
static size_t said_n, said_cap;
static const droid_app *said_by;               /* the app that is open, or was last */
#define SAID_MAX (8u << 20)                    /* nobody takes them: enough */

static void add(const char *a, size_t n, const char *b, size_t m) {
  pthread_mutex_lock(&say_lock);
  if (said_n + n + m + 2 > said_cap && said_n + n + m < SAID_MAX) {
    size_t c = said_cap ? said_cap * 2 : 4096;
    while (c < said_n + n + m + 2) c *= 2;
    char *p = realloc(said, c);
    if (p) { said = p; said_cap = c; }
  }
  if (said_n + n + m + 2 <= said_cap) {
    memcpy(said + said_n, a, n);
    memcpy(said + said_n + n, b, m);
    said_n += n + m;
    said[said_n++] = '\n';
    said[said_n] = 0;
  }
  pthread_mutex_unlock(&say_lock);
}

void app_say(const char *fmt, ...) {
  char b[4096];
  va_list a;
  va_start(a, fmt);
  int n = vsnprintf(b, sizeof b, fmt, a);
  va_end(a);
  if (n < 0) return;
  add(b, (size_t)n < sizeof b ? (size_t)n : sizeof b - 1, "", 0);
}
void app_say_long(const char *head_, const char *text) { add(head_, strlen(head_), text, strlen(text)); }

static char *take(const droid_app *want, char id[16]) {
  char *r = NULL;
  pthread_mutex_lock(&say_lock);
  if (said_n && said_by && (!want || want == said_by)) {
    r = said;
    said = NULL;
    said_n = said_cap = 0;
    if (id) snprintf(id, 16, "%s", said_by->id);
  }
  pthread_mutex_unlock(&say_lock);
  return r;
}
static const droid_app *find(const char *id) {
  for (int i = 0; id && droid_apps[i]; i++) if (!strcmp(droid_apps[i]->id, id)) return droid_apps[i];
  return NULL;
}
char *droid_app_take(const char *id) { const droid_app *a = find(id); return a ? take(a, NULL) : NULL; }
char *droid_app_take_any(char id[16]) { return take(NULL, id); }

/* ---- the over ---- */

#define RING 48000                             /* a second; filled half a second ahead */
#define AHEAD 24000
#define START 0.06                             /* s of silence once keyed: the relays */
#define TAIL 0.20                              /* s: the sound's way through WDSP to the radio (FT8: measured), and its buffer */
#define LEVEL 0.95
#define SWR_MAX 3.0
#define SWR_FOR 0.5

enum { S_IDLE, S_WANT, S_ON, S_TAIL };         /* WANT: asked for, the loop keys it; TAIL: MOX is on its way off: silence, never the microphone */
static atomic_int state;
static atomic_int busy;                        /* from app_send() until tx_end() has run */
static float ring[RING];
static atomic_uint wrote, took;                /* samples, both only count up */
static atomic_int all_in, cut;                 /* tx() has given its last; stop now */
static atomic_int ended_why;
static double done_at, swr_since;              /* the loop's */
static long long dial;
static int lo, hi;
static double secs_max;
static int allow_lsb;
static _Atomic double want_at;

int app_sending(void) { return atomic_load(&busy); }
int app_on_air(void) { return atomic_load(&state) == S_ON; }
void app_send_cut(void) { if (atomic_load(&busy)) atomic_store(&cut, 1); }

static void fill(const droid_app *a) {         /* the app's thread */
  if (!a || !a->tx || atomic_load(&all_in)) return;
  unsigned w = atomic_load(&wrote);
  while (w - atomic_load(&took) < AHEAD) {
    float x[480];
    int n = a->tx(x, 480);
    for (int i = 0; i < n; i++) ring[(w + (unsigned)i) % RING] = x[i];
    w += n > 0 ? (unsigned)n : 0;
    atomic_store(&wrote, w);
    if (n < 480) { atomic_store(&all_in, 1); return; }
  }
}

static const droid_app *cur;                   /* the app's thread: which is open */
static unsigned opened, sent_in;               /* its: counts the openings; the one the over belongs to */

static atomic_int who;                         /* whose over it is: app_tx.h's numbers */
static int number(const char *id) {
  static const char *const ids[] = { "psk", "rtty", "oli", "hell", "jtty", "sstv" };
  for (int i = 0; i < 6; i++) if (!strcmp(id, ids[i])) return APP_PSK + i;
  return 0;
}
int apps_which(void) { return atomic_load(&who); }

int app_send(int low_hz, int high_hz, double secs) {
  if (!cur || !cur->tx || atomic_load(&busy)) return 0;
  atomic_store(&busy, 1);
  sent_in = opened;
  atomic_store(&wrote, 0);
  atomic_store(&took, 0);
  atomic_store(&all_in, 0);
  atomic_store(&cut, 0);
  lo = low_hz;
  hi = high_hz;
  secs_max = secs;
  allow_lsb = cur->lsb;
  atomic_store(&who, number(cur->id));
  fill(cur);
  atomic_store(&want_at, mono());
  atomic_store(&state, S_WANT);
  return 1;
}

static void ended(int why) { atomic_store(&ended_why, why); put(NULL, 3, ""); }

static void unkey(int why) {                   /* the loop */
  if (atomic_load(&state) != S_ON) return;
  atomic_store(&ended_why, why);
  if (droid_tx_operator_ptt() || tune) { atomic_store(&state, S_IDLE); ended(why); return; }   /* the operator has it now */
  droid_mox_request(GINT_TO_POINTER(0));       /* first: from here transmitter.c takes no new sample */
  atomic_store(&state, S_TAIL);
}

int apps_keyed(void) { int s = atomic_load(&state); return s == S_ON || s == S_TAIL; }

int apps_mic(double *sample) {
  static int quiet;                            /* this thread's: samples since it was keyed */
  int s = atomic_load(&state);
  if (s != S_ON && s != S_TAIL) { quiet = 0; return 0; }
  *sample = 0;
  if (s == S_TAIL || !radio_is_transmitting()) return 1;
  if (quiet < (int)(START * 48000)) { quiet++; return 1; }
  unsigned t = atomic_load(&took);
  if (t == atomic_load(&wrote)) return 1;      /* the end, or the app is late */
  *sample = ring[t % RING] * LEVEL;
  atomic_store(&took, t + 1);
  return 1;
}

/* why it ended, from transmit.c or the loop; the sound stops here */
void apps_tx_end(int why) {
  int s = atomic_load(&state);
  if (s == S_WANT) { if (atomic_compare_exchange_strong(&state, &s, S_IDLE)) ended(why); }
  else if (s == S_ON) { atomic_store(&ended_why, why); atomic_store(&state, S_TAIL); }
}
void apps_tx_stop(void) {
  apps_tx_end(FTS_ENDED);
  if (atomic_load(&state) == S_TAIL) { atomic_store(&state, S_IDLE); ended(atomic_load(&ended_why)); }
}
void apps_operator(void) {                     /* the microphone is theirs */
  int s = atomic_load(&state);
  if (s == S_IDLE) return;
  int why = s == S_TAIL ? atomic_load(&ended_why) : FTS_OPERATOR;
  atomic_store(&state, S_IDLE);
  ended(why);
}

void apps_tx_poll(void) {
  int s = atomic_load(&state);
  if (s == S_TAIL && !radio_is_transmitting()) { atomic_store(&state, S_IDLE); ended(atomic_load(&ended_why)); return; }
  double t = mono();
  if (s == S_WANT) {
    if (t - atomic_load(&want_at) > 1) return; /* the radio was stopped: too old (work() drops it) */
    int limit = droid_tx_time_limit(), why;
    if (atomic_load(&cut)) why = FTS_DONE;
    else if (limit > 0 && secs_max > limit - 1) why = FTS_TIME;
    else if (!(why = app_tx_why_not_in(lo, hi, allow_lsb)) && transmitter->drive <= 0) why = FTS_DRIVE;
    if (why) { if (atomic_compare_exchange_strong(&state, &s, S_IDLE)) ended(why); return; }
    dial = app_heard_on();
    done_at = swr_since = 0;
    if (!atomic_compare_exchange_strong(&state, &s, S_ON)) return;   /* before MOX: not one sample of the microphone */
    droid_mox_request(GINT_TO_POINTER(1));
    if (!radio_is_transmitting()) { atomic_store(&state, S_IDLE); ended(FTS_ENDED); }
  } else if (s == S_ON) {
    double swr = transmitter->fwd > 0.5 ? transmitter->swr : 1.0;
    if (swr <= SWR_MAX) swr_since = 0;
    else if (swr_since == 0) swr_since = t;
    int out = atomic_load(&all_in) && atomic_load(&took) == atomic_load(&wrote);
    if (!out) done_at = 0;
    else if (done_at == 0) done_at = t;
    if (!radio_is_transmitting()) { atomic_store(&state, S_IDLE); ended(FTS_ENDED); }   /* something else ended it */
    else if (atomic_load(&cut)) unkey(FTS_DONE);
    else if ((high_swr_seen && transmitter->swr_protection) || (swr_since > 0 && t - swr_since > SWR_FOR)) unkey(FTS_SWR);
    else if (llabs(app_heard_on() - dial) > 2) unkey(FTS_MOVED);
    else if (transmitter->drive <= 0) unkey(FTS_DRIVE);
    else if (done_at > 0 && t - done_at > TAIL) unkey(FTS_DONE);
  }
}

/* ---- the app's thread ---- */

static void shut(void) {
  if (!cur) return;
  app_send_cut();                              /* here too: a "send" that was still waiting has started it after droid_app_on()'s; nobody would end it (code review) */
  if (cur->close) cur->close();
  cur = NULL;
}

static void do_job(job *j) {
  if (j->what == 1) {
    if (cur == j->app) return;                 /* it's open already */
    shut();
    pthread_mutex_lock(&say_lock);
    said_n = 0;
    said_by = j->app;
    pthread_mutex_unlock(&say_lock);
    cur = j->app;
    opened++;
    if (cur->open) cur->open();
  } else if (j->what == 0) {
    if (!j->app || j->app == cur) shut();
  } else if (j->what == 2 && cur == j->app && cur->cmd) {
    char *w[17];
    int n = 0;
    for (char *p = j->text; n < 16; ) {
      w[n++] = p;
      p = strchr(p, '\t');
      if (!p) break;
      *p++ = 0;
    }
    for (int i = n; i < 17; i++) w[i] = (char *)"";
    cur->cmd(n, w);
  } else if (j->what == 3) {
    int why = atomic_load(&ended_why);
    atomic_store(&busy, 0);
    if (cur && cur->tx_end && sent_in == opened) cur->tx_end(why);   /* not for one that was closed meanwhile */
  }
}

static void *work(void *x) {
  (void)x;
  static block b;
  double ticked = 0;
  for (;;) {
    pthread_mutex_lock(&lock);
    if (!jobs && !count) {
      struct timespec t;
      clock_gettime(CLOCK_REALTIME, &t);
      t.tv_nsec += cur ? 20000000 : 500000000;
      if (t.tv_nsec >= 1000000000) { t.tv_sec++; t.tv_nsec -= 1000000000; }
      pthread_cond_timedwait(&wake, &lock, &t);
    }
    job *j = jobs;
    if (j) { jobs = j->next; if (!jobs) jobs_end = &jobs; }
    int have = 0;
    if (!j && count) { b = blocks[head]; head = (head + 1) % BLOCKS; count--; have = 1; }
    pthread_mutex_unlock(&lock);
    if (j) { do_job(j); free(j); }
    if (have && cur && cur->audio) cur->audio(b.x, b.n, b.t0, b.fresh);
    if (cur && atomic_load(&busy)) fill(cur);
    double t = mono();
    int s = S_WANT;                            /* no loop to key it: the radio isn't running. It mustn't go out when it starts */
    if (atomic_load(&state) == S_WANT && t - atomic_load(&want_at) > 1 && atomic_compare_exchange_strong(&state, &s, S_IDLE)) ended(FTS_ENDED);
    if (cur && cur->tick && t - ticked >= 0.1) { ticked = t; cur->tick(); }
  }
  return NULL;
}

/* ---- the screen's ---- */

void droid_app_on(const char *id, int on) {
  static pthread_mutex_t one = PTHREAD_MUTEX_INITIALIZER;
  static const droid_app *last;                /* the one switched on last */
  const droid_app *a = find(id);
  if (on ? !a : id && !a) return;
  pthread_mutex_lock(&one);
  /* one that's closed late, after another was opened: the sound and the transmitter are the other's; one that's open already: it goes on */
  if (on ? a == last && started && atomic_load(&state) == S_IDLE : a && a != last) { pthread_mutex_unlock(&one); return; }
  last = on ? a : NULL;
  if (on && !started) {
    pthread_t t;
    pthread_mutex_lock(&lock);
    if (!blocks) blocks = calloc(BLOCKS, sizeof *blocks);
    pthread_mutex_unlock(&lock);
    if (blocks && pthread_create(&t, NULL, work, NULL) == 0) { pthread_detach(t); started = 1; }
  }
  if (started) {
    app_tap(TAP_FRAME, NULL);                  /* nothing more for the one before */
    app_send_cut();
    pthread_mutex_lock(&lock);
    count = 0;
    lost = 1;
    pthread_mutex_unlock(&lock);
    put(a, on ? 1 : 0, "");
    if (on) app_tap(TAP_FRAME, sound);
  }
  pthread_mutex_unlock(&one);
}

void droid_app_cmd(const char *id, const char *cmd) {
  const droid_app *a = find(id);
  if (a && started) put(a, 2, cmd);
}
