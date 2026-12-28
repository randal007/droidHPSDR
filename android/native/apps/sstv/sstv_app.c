/*
 * sstv_app.c — see sstv_app.h: the commands and lines, the finishing on its own thread, a picture to send coming in pieces and
 * checked whole before anything is keyed. Everything but work() runs on the app's thread (apps.h). GPL v3 or later.
 */
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "app_tap.h"
#include "app_tx.h"
#include "apps.h"
#include "sstv_app.h"

#define KEPT 4                                 /* finished pictures kept, for a screen that connects again */
#define LINES 16                               /* of a finished one, every 100 ms: 0.5 MB at once would hold up the link */

static double mono(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }

/* ---- text ---- */
static const char B64[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
static void enc64(const uint8_t *p, int n, char *o) {
  for (; n > 0; p += 3, n -= 3) {
    unsigned v = (unsigned)p[0] << 16 | (n > 1 ? p[1] : 0) << 8 | (n > 2 ? p[2] : 0);
    *o++ = B64[v >> 18]; *o++ = B64[v >> 12 & 63]; *o++ = n > 1 ? B64[v >> 6 & 63] : '='; *o++ = n > 2 ? B64[v & 63] : '=';
  }
  *o = 0;
}
static int dec64(const char *s, uint8_t *o, int room) {   /* how many bytes; -1: it isn't */
  static int8_t t[256];
  if (!t['A']) { memset(t, -1, sizeof t); for (int i = 0; i < 64; i++) t[(uint8_t)B64[i]] = (int8_t)i; t['A'] = 64; }     /* 64: 0, but not the empty table */
  int n = 0, bits = 0;
  unsigned v = 0;
  for (; *s && *s != '='; s++) {
    int c = t[(uint8_t)*s];
    if (c < 0) return -1;
    v = v << 6 | (unsigned)(c & 63);
    if ((bits += 6) >= 8) { bits -= 8; if (n == room) return -1; o[n++] = (uint8_t)(v >> bits); }
  }
  return n;
}
static uint32_t crc(const uint8_t *p, size_t n) {   /* zlib's */
  static uint32_t t[256];
  if (!t[1]) for (uint32_t i = 0; i < 256; i++) { uint32_t c = i; for (int k = 0; k < 8; k++) c = c & 1 ? 0xEDB88320u ^ c >> 1 : c >> 1; t[i] = c; }
  uint32_t c = ~0u;
  while (n--) c = t[(c ^ *p++) & 255] ^ c >> 8;
  return ~c;
}

/* ---- finishing a picture ---- */
typedef struct job { struct job *next; sstv_pic *p; float *x; long n; int clean, ok; } job;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t wake = PTHREAD_COND_INITIALIZER;
static job *todo, *ready;
static int running;
static atomic_int working;
static void step(int w) { atomic_store(&working, w); }
static void push(job **l, job *j) { j->next = NULL; while (*l) l = &(*l)->next; *l = j; }
static void *work(void *x) {
  (void)x;
  for (;;) {
    pthread_mutex_lock(&lock);
    while (!todo) pthread_cond_wait(&wake, &lock);
    job *j = todo;
    todo = j->next;
    pthread_mutex_unlock(&lock);
    j->ok = sstv_finish(j->p, j->x, j->n, j->clean, step);
    free(j->x);
    j->x = NULL;
    pthread_mutex_lock(&lock);
    if (!todo) step(0);
    push(&ready, j);
    pthread_mutex_unlock(&lock);
  }
  return NULL;
}

/* ---- what comes in ---- */
static int clean = 1, restart = 1, joining = 1;
static uint8_t live[320 * 256 * 3], have[256];
static sstv_pic cur;                           /* the one coming in, for "all" */
static int coming;
static sstv_pic *kept[KEPT];                   /* the newest last */
static struct { char id[16]; int kind, row; } outq[2 * KEPT];
static int outn;

static void say_p(const sstv_pic *p) { app_say("p\t%s\t%s\t%d\t%d\t%c\t%.0f", p->id, p->kind->key, p->kind->w, p->kind->h, p->joined ? 'j' : 'v', p->utc); }
static void say_l(int row) { char b[1284]; enc64(live + (size_t)row * cur.kind->w * 3, cur.kind->w * 3, b); app_say("l\t%s\t%d\t%s", cur.id, row, b); }

static void start(const sstv_pic *p) { cur = *p; cur.hz = app_heard_on(); coming = 1; memset(have, 0, sizeof have); say_p(p); }
static void row(const sstv_pic *p, int r, const uint8_t *rgb) {
  if (r > 255) return;
  memcpy(live + (size_t)r * p->kind->w * 3, rgb, (size_t)p->kind->w * 3);
  have[r] = 1;
  say_l(r);
}
static void gone(const sstv_pic *p) { coming = 0; app_say("x\t%s", p->id); }
static void finish(sstv_pic *p, float *x, long n) {
  coming = 0;
  job *j = calloc(1, sizeof *j);
  sstv_pic *c = malloc(sizeof *c);
  if (!j || !c) { free(j); free(c); free(x); app_say("x\t%s", p->id); return; }
  *c = *p;
  c->hz = cur.hz;                              /* where it began: the dial may have moved since */
  *j = (job){ NULL, c, x, n, clean, 0 };
  pthread_mutex_lock(&lock);
  pthread_t t;
  if (!running && pthread_create(&t, NULL, work, NULL) == 0) { pthread_detach(t); running = 1; }
  push(&todo, j);
  step(1);
  pthread_cond_signal(&wake);
  pthread_mutex_unlock(&lock);
}
static void unsupported(const char *n) { app_say("u\t%s", n); }
static void nothing(void) { app_say("n\tnone\t\t"); }
static void who(const char *id, const char *call) { app_say("i\t%s\t%s", id, call); }
static const sstv_out OUT = { start, row, gone, finish, unsupported, nothing, who };

static int height(const sstv_pic *p) { return p->joined ? p->rows : p->kind->h; }
static void queue(const char *id, int kind) {
  for (int i = 0; i < outn; i++) if (!strcmp(outq[i].id, id) && outq[i].kind == kind) { outq[i].row = -1; return; }
  if (outn == 2 * KEPT) return;
  snprintf(outq[outn].id, sizeof outq[0].id, "%s", id);
  outq[outn].kind = kind;
  outq[outn++].row = -1;
}
static void queue_all(const sstv_pic *p) { queue(p->id, 'r'); if (p->clean) queue(p->id, 'c'); }
static void finished(void) {
  for (;;) {
    pthread_mutex_lock(&lock);
    job *j = ready;
    if (j) ready = j->next;
    pthread_mutex_unlock(&lock);
    if (!j) return;
    sstv_pic *p = j->p;
    if (!j->ok) { app_say("x\t%s", p->id); sstv_free(p); }
    else {
      if (p->looks) app_say("n\tlooks\t%s\t%s", sstv_kind_of(p->looks)->key, p->kind->key);
      else if (p->forced && p->nosync) app_say("n\tnosync\t%s\t", p->kind->key);
      sstv_free(kept[0]);
      memmove(kept, kept + 1, sizeof kept - sizeof kept[0]);
      kept[KEPT - 1] = p;
      queue_all(p);
    }
    free(j);
  }
}
static void send_lines(void) {
  for (int n = LINES; n > 0 && outn;) {
    sstv_pic *p = NULL;
    for (int i = 0; i < KEPT; i++) if (kept[i] && !strcmp(kept[i]->id, outq[0].id)) p = kept[i];
    const uint8_t *rgb = !p ? NULL : outq[0].kind == 'c' ? p->clean : p->raw;
    int h = p ? height(p) : 0, w = p ? p->kind->w : 0;
    if (!rgb || outq[0].row >= h) { memmove(outq, outq + 1, sizeof outq[0] * (size_t)--outn); continue; }
    if (outq[0].row < 0) {
      app_say("f\t%s\t%s\t%d\t%d\t%c\t%.0f\t%c\t%08x\t%lld", p->id, p->kind->key, w, h, p->joined ? 'j' : 'v', p->utc, outq[0].kind, crc(rgb, (size_t)w * h * 3), p->hz);
      outq[0].row = 0;
      continue;
    }
    char b[1284];
    enc64(rgb + (size_t)outq[0].row * w * 3, w * 3, b);
    app_say("g\t%s\t%c\t%d\t%s", p->id, outq[0].kind, outq[0].row++, b);
    n--;
  }
}

/* ---- the over ---- */
static struct { char key[16]; const sstv_kind *k; uint32_t crc; uint8_t got[256]; } up;
static uint8_t *rgb_up;
static double tx_s, on_at;                     /* how long it is; when it went on the air */
static int deaf;                               /* ticks our own sound may still come out of the receiver */

static void go(const char *key, const char *id) {
  if (app_sending()) return;
  int ok = rgb_up && *up.key && !strcmp(key, up.key);
  for (int i = 0; ok && i < up.k->h; i++) ok = up.got[i];
  if (!ok || crc(rgb_up, (size_t)up.k->w * up.k->h * 3) != up.crc) { app_say("q\tlines"); return; }
  char who_[18];
  int n = 0;
  for (; *id && n < 17; id++) if (*id >= 0x20 && *id < 0x60) who_[n++] = *id;
  who_[n] = 0;
  if (!sstv_tx_make(up.k, rgb_up, who_, 48000)) return;
  tx_s = sstv_seconds(up.k, who_);
  on_at = 0;
  app_send(1100, 2300, tx_s + 0.5);
}

/* ---- */
static char last[160];
static void status(void) {
  sstv_rx_state r;
  sstv_rx_status(&r);
  int w = atomic_load(&working), tx = app_on_air() ? 2 : app_sending() ? 1 : 0;
  double part = tx == 2 && on_at > 0 ? fmin(1, (mono() - on_at) / tx_s) : 0;
  char b[160];
  snprintf(b, sizeof b, "s\t%d\t%s\t%d\t%d\t%d\t%d\t%d\t%d\t%.0f\t%.0f\t%.0f", tx == 2 ? 0 : r.state, tx == 2 && up.k ? up.k->key : r.kind->key, (int)(r.part * 1000), w, w == 2 && sstv_dnn_progress > 0 ? sstv_dnn_progress : 0,
           tx, (int)(part * 1000), app_tap_muted(), r.off, r.ppm, 10 * floor(r.syncs * 10 + 0.5));
  if (strcmp(b, last)) { strcpy(last, b); app_say("%s", b); }
}

static double sound_at, t_end;                 /* the last block; the time of its end */
static void tick(void) {
  static int n;
  if (app_on_air() && on_at == 0) {            /* only now is what comes in over: kept, as far as it came */
    on_at = mono();
    sstv_rx_end(1);
  }
  if (app_on_air()) deaf = 5; else if (deaf > 0 && --deaf == 0) sstv_rx_reset();
  if (coming && mono() - sound_at > 15) sstv_rx_reset();     /* the radio was stopped, or the AF turned all the way down */
  finished();
  if (!app_on_air()) send_lines();
  if (++n & 1) status();
}

static void audio(const float *x, int n, double t0, int fresh) {
  if (app_on_air() || deaf) return;
  if (fresh) {                                 /* a hole: a short one in a picture is filled, so its lines stay where they are */
    double gap = t0 - t_end;
    if (coming && gap > -0.5 && gap < 10) {
      static const float zero[256];
      for (long m = lround(gap * SR); m > 0; m -= 256) sstv_rx_feed(zero, m < 256 ? (int)m : 256, t0);
    } else sstv_rx_reset();
  }
  sound_at = mono();
  t_end = t0 + (double)n / SR;
  sstv_rx_feed(x, n, t0);
}

static void cmd(int n, char **w) {
  (void)n;
  const char *c = w[0];
  if (!strcmp(c, "all")) {
    *last = 0;
    for (int i = 0; i < KEPT; i++) if (kept[i]) app_say("h\t%s\t%d", kept[i]->id, kept[i]->clean != NULL);
    if (coming) { say_p(&cur); for (int i = 0; i < 256; i++) if (have[i]) say_l(i); }
  } else if (!strcmp(c, "get")) { for (int i = 0; i < KEPT; i++) if (kept[i] && !strcmp(kept[i]->id, w[1])) queue_all(kept[i]); }
  else if (!strcmp(c, "set")) {
    int v = atoi(w[2]);
    if (!strcmp(w[1], "restart")) restart = v != 0;
    else if (!strcmp(w[1], "join")) joining = v != 0;
    else if (!strcmp(w[1], "clean")) clean = v < 0 ? 0 : v > 2 ? 2 : v;
    sstv_rx_set(restart, joining);
  } else if (!strcmp(c, "now")) sstv_rx_now(sstv_kind_by(w[1])->mode);
  else if (!strcmp(c, "keep")) sstv_rx_end(SSTV_KEEP_ASKED);
  else if (!strcmp(c, "drop")) sstv_rx_end(0);
  else if (!strcmp(c, "up")) {
    if (app_sending()) return;
    memset(&up, 0, sizeof up);
    up.k = sstv_kind_by(w[2]);
    up.crc = (uint32_t)strtoul(w[3], NULL, 16);
    if (!rgb_up) rgb_up = malloc(320 * 256 * 3);
    if (rgb_up && up.k->mode) snprintf(up.key, sizeof up.key, "%s", w[1]);
  } else if (!strcmp(c, "ur")) {
    int r = atoi(w[2]);
    if (!*up.key || strcmp(up.key, w[1]) || r < 0 || r >= up.k->h) return;
    int m = dec64(w[3], rgb_up + (size_t)r * up.k->w * 3, (up.k->h - r) * up.k->w * 3);
    for (int i = 0; i < m / (up.k->w * 3); i++) up.got[r + i] = 1;
    int in = 0;
    for (int i = 0; i < up.k->h; i++) in += up.got[i];
    app_say("a\t%s\t%d", up.key, in);
  } else if (!strcmp(c, "go")) go(w[1], w[2]);
  else if (!strcmp(c, "halt")) app_send_cut();
}

static void open_(void) {
  *last = 0;
  coming = outn = deaf = 0;
  memset(&up, 0, sizeof up);
  sstv_rx_set(restart, joining);
  sstv_rx_open(&OUT);
}
static void close_(void) {                     /* what came in so far waits for the next time */
  if (coming) sstv_rx_end(1);
  sstv_rx_close();
  free(rgb_up);
  rgb_up = NULL;
}
static void tx_end(int why) { app_say("e\t%d", why); if (on_at > 0) deaf = 5; on_at = 0; }     /* refused: a picture coming in goes on */

const droid_app app_sstv = { .id = "sstv", .open = open_, .close = close_, .cmd = cmd, .audio = audio, .tick = tick, .tx = sstv_tx_next, .tx_end = tx_end, .lsb = 1 };
