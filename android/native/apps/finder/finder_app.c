/*
 * finder_app.c: see finder_app.h.
 *
 * The way in: receiver.c hands each block of I and Q to TCI; CMakeLists.txt renames that hand-off to droid_rx_iq() here, which
 * passes the block on unchanged. The receiver's thread only copies into a queue: a close look can take a second or two, and the
 * queue holds four at 384 kHz. What doesn't fit is left out.
 *
 * GPL v3 or later.
 */
#include "finder_app.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

#include <gtk/gtk.h>

#include "droid_app.h"
#include "finder.h"
#include "../winlink/wl_radio.h"
#include "radio.h"
#include "receiver.h"
#include "tci_audio.h"

#define SLOT 1024                              /* samples */
#define SLOTS 1600
typedef struct { int n, rate; double hz; float iq[2 * SLOT]; } slot;

static atomic_int want;
static slot *q;                                /* under q_lock; the receiver never waits for it */
static atomic_uint head, tail;                 /* written, read */
static pthread_mutex_t q_lock = PTHREAD_MUTEX_INITIALIZER;

static pthread_mutex_t text_lock = PTHREAD_MUTEX_INITIALIZER;
static char text[16384];

static pthread_mutex_t life = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t wake = PTHREAD_COND_INITIALIZER;
static int started;

extern void tci_rx_iq_block(RECEIVER *rx, const double *iq, guint frames);

void droid_rx_iq(RECEIVER *rx, const double *iq, guint frames) {
  tci_rx_iq_block(rx, iq, frames);
  if (rx == NULL || rx->id != 0 || rx->sample_rate <= 0 || radio_is_transmitting()) return;
  double hz = (double)droid_freq_ago(30000) - droid_cw_shift();      /* the radio is about that much behind the dial */
  droid_wl_iq(rx, iq, frames, hz);                                   /* Winlink's modem hears here too */
  if (!atomic_load(&want)) return;
  if (pthread_mutex_trylock(&q_lock)) return;
  if (q) for (guint at = 0; at < frames;) {
    unsigned h = atomic_load(&head);
    if (h - atomic_load(&tail) >= SLOTS) break;
    slot *s = &q[h % SLOTS];
    guint n = frames - at < SLOT ? frames - at : SLOT;
    for (guint i = 0; i < n; i++) {            /* HPSDR's order: Q first */
      s->iq[2 * i] = (float)iq[2 * (at + i) + 1];
      s->iq[2 * i + 1] = (float)iq[2 * (at + i)];
    }
    s->n = (int)n; s->rate = rx->sample_rate; s->hz = hz;
    atomic_store(&head, h + 1);
    at += n;
  }
  pthread_mutex_unlock(&q_lock);
}

static void write_down(finder *f) {
  enum { MOST = 256 };
  static fnd_sig s[MOST];
  static char t[sizeof text];
  int n = f ? fnd_list(f, s, MOST) : 0;
  size_t l = 0;
  t[0] = 0;
  for (int i = 0; i < n && l + 100 < sizeof t; i++) {
    const char *name = fnd_name(s[i].mode), *kind = s[i].kind;
    if (!*name) { name = kind; kind = ""; }     /* one only its RSID names */
    l += (size_t)snprintf(t + l, sizeof t - l, "%s\t%s\t%d\t%.0f\t%.0f\t%.0f\n", name, kind, fnd_sure(&s[i]), s[i].lo, s[i].hi, s[i].hz);
  }
  pthread_mutex_lock(&text_lock);
  memcpy(text, t, l + 1);
  pthread_mutex_unlock(&text_lock);
}

static double mono(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (double)t.tv_sec + (double)t.tv_nsec * 1e-9; }

static void *run(void *arg) {
  (void)arg;
  setpriority(PRIO_PROCESS, (id_t)syscall(SYS_gettid), 10);          /* the radio's own threads and the screen come first */
  for (;;) {
    pthread_mutex_lock(&life);
    while (!atomic_load(&want)) pthread_cond_wait(&wake, &life);
    pthread_mutex_unlock(&life);
    finder *f = fnd_new();
    slot *m = malloc(SLOTS * sizeof(slot));
    if (!f || !m) { fnd_free(f); free(m); atomic_store(&want, 0); continue; }
    pthread_mutex_lock(&q_lock); q = m; atomic_store(&tail, atomic_load(&head)); pthread_mutex_unlock(&q_lock);
    double told = 0;
    while (atomic_load(&want)) {
      int did = 0;
      for (unsigned t = atomic_load(&tail); t != atomic_load(&head) && atomic_load(&want); t++) {
        fnd_iq(f, m[t % SLOTS].iq, m[t % SLOTS].n, m[t % SLOTS].rate, m[t % SLOTS].hz);
        atomic_store(&tail, t + 1);
        did = 1;
      }
      if (did) { struct timespec u; clock_gettime(CLOCK_REALTIME, &u); fnd_clock(f, (double)u.tv_sec + (double)u.tv_nsec * 1e-9); }      /* WSPR's overs go by it */
      int looked = did && fnd_work(f);
      if (mono() - told > 1) { told = mono(); write_down(f); }
      if (!looked) usleep(40000);
    }
    pthread_mutex_lock(&q_lock); q = NULL; pthread_mutex_unlock(&q_lock);
    free(m);
    fnd_free(f);
    write_down(NULL);
  }
  return NULL;
}

void droid_finder_on(int v) {
  pthread_mutex_lock(&life);
  if (v && !started) {
    pthread_t t;
    if (!pthread_create(&t, NULL, run, NULL)) { pthread_detach(t); started = 1; }
  }
  atomic_store(&want, v != 0);
  pthread_cond_signal(&wake);
  pthread_mutex_unlock(&life);
}

void droid_finder_text(char *out, size_t n) {
  out[0] = 0;
  if (!atomic_load(&want) || !droid_radio_running()) return;
  pthread_mutex_lock(&text_lock);
  snprintf(out, n, "%s", text);
  pthread_mutex_unlock(&text_lock);
}
