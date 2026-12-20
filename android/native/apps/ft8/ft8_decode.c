/*
 * ft8_decode.c — see ft8_decode.h. The glue between droidHPSDR and third_party/ft8-qmx: options, one message once
 * per slot (the decoder runs three passes, at 11.8, 13.5 and 15 s, as WSJT-X does), and the callsign hash table,
 * adapted from third_party/ft8-qmx/test/ft8_wsjtx_harness.c (GPL-3, qmx-panadapter): newest wins, as WSJT-X's
 * packjt77.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include "ft8_decode.h"

#include <pthread.h>
#include <stdio.h>
#include <string.h>

#include "ft8_wsjtx.h"

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;

/* ---- the callsign hash table (under lock: the decoder calls it from inside ft8d_decode_slot) ---- */
#define HASH_N 1000
static struct { char call[12]; uint32_t n22; } htab[HASH_N];
static int hn;

static void hash_save(const char *c, uint32_t n22) {
  if (!c || !c[0]) return;
  for (int i = 0; i < hn; i++)
    if (strncmp(htab[i].call, c, 11) == 0) {
      memmove(&htab[i], &htab[i + 1], (size_t)(hn - 1 - i) * sizeof htab[0]);
      hn--;
      break;
    }
  if (hn == HASH_N) { memmove(&htab[0], &htab[1], (HASH_N - 1) * sizeof htab[0]); hn--; }
  strncpy(htab[hn].call, c, 11);
  htab[hn].call[11] = 0;
  htab[hn].n22 = n22;
  hn++;
}

static bool hash_lookup(ftx_callsign_hash_type_t t, uint32_t h, char *c) {
  c[0] = 0;
  for (int i = hn - 1; i >= 0; i--) {
    uint32_t v = htab[i].n22;
    if (t == FTX_CALLSIGN_HASH_12_BITS) v >>= 10;
    else if (t == FTX_CALLSIGN_HASH_10_BITS) v >>= 12;
    if (v == h) { strcpy(c, htab[i].call); return true; }
  }
  return false;
}

static ftx_callsign_hash_interface_t hif = { .lookup_hash = hash_lookup, .save_hash = hash_save };

void ft8d_forget_calls(void) {
  pthread_mutex_lock(&lock);
  hn = 0;
  pthread_mutex_unlock(&lock);
}

void ft8d_opts_default(ft8d_opts *o) {
  memset(o, 0, sizeof *o);
  o->fmin = 200;
  o->fmax = 4000;
  o->rx_hz = 1500;
  o->depth = 3;
  o->ap = 1;
}

/* ---- one slot ---- */
#define SEEN_N 200
typedef struct {
  ft8d_cb cb;
  void *ctx;
  int n;
  char seen[SEEN_N][40];
} slot_run;

static void on_decode(void *ctx, float sync, int snr, float dt, float freq, const char *msg, int nap, float qual) {
  (void)sync; (void)qual;
  slot_run *r = ctx;
  for (int i = 0; i < r->n && i < SEEN_N; i++)
    if (!strcmp(r->seen[i], msg)) return;   /* found again by a later pass */
  if (r->n < SEEN_N) snprintf(r->seen[r->n], sizeof r->seen[0], "%s", msg);
  r->n++;
  ft8d_msg m = { .snr = snr, .dt = dt, .freq = freq, .ap = nap };
  snprintf(m.text, sizeof m.text, "%s", msg);
  if (r->cb) r->cb(r->ctx, &m);
}

int ft8d_decode_slot(const int16_t *wave, int n, const ft8d_opts *o, ft8d_cb cb, void *ctx) {
  static int16_t slot[WSX_NMAX];
  static slot_run run;
  if (n < 0) n = 0;
  if (n > WSX_NMAX) n = WSX_NMAX;
  pthread_mutex_lock(&lock);
  memcpy(slot, wave, (size_t)n * sizeof slot[0]);
  memset(slot + n, 0, (size_t)(WSX_NMAX - n) * sizeof slot[0]);
  wsx_params_t p;
  wsx_default_params(&p);
  p.nfa = o->fmin;
  p.nfb = o->fmax;
  p.nfqso = o->rx_hz;
  p.ndepth = o->depth < 1 ? 1 : o->depth > 3 ? 3 : o->depth;
  p.lapon = o->ap;
  p.nutc = o->slot;
  /* the decoder's AP needs calls to look for; WSJT-X's defaults when none are set */
  if (o->mycall[0]) snprintf(p.mycall, sizeof p.mycall, "%s", o->mycall);
  if (o->hiscall[0]) snprintf(p.hiscall, sizeof p.hiscall, "%s", o->hiscall);
  if (o->hisgrid[0]) snprintf(p.hisgrid, sizeof p.hisgrid, "%s", o->hisgrid);
  p.hash_if = &hif;
  memset(&run, 0, sizeof run);
  run.cb = cb;
  run.ctx = ctx;
  wsx_decode_slot(slot, &p, on_decode, &run);
  int got = run.n;
  pthread_mutex_unlock(&lock);
  return got;
}
