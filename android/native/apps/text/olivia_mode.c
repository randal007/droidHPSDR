/*
 * olivia_mode.c — Olivia for text_app.c. The coder, modulator and demodulator are OpenX6100's (third_party/openx6100-text), as they
 * came, the search for the signal is olivia_sync.c; this is its olivia_app.c and olivia_tx.c, for one thread and without the X6100's sound.
 *
 *  SPDX-License-Identifier: GPL-3.0-or-later
 *  Copyright (c) 2026 Kris SP2KMO
 *  Part of OpenX6100 (github.com/OpenX6100)
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "olivia_level.h"
#include "olivia_mod.h"
#include "olivia_resamp.h"
#include "olivia_sync.h"
#include "text_app.h"

#define MARGIN 4                               /* tones either side the receiver looks */
static int tones = 32, bw = 1000, reverse;

/* ---- receive: 12 kHz to the 8 kHz Olivia is made for ---- */

static olivia_sync *rx;
static olivia_resamp_t down;
static int down_ok, wait;

static void got(const uint8_t *c, int n) {
  for (int i = 0; i < n; i++) {
    int ch = c[i] & 0x7f;                      /* zeros are the padding of a block that wasn't full */
    if (ch == '\r') ch = '\n';
    if (ch == '\n' || (ch >= 32 && ch < 127)) text_rx(ch);
  }
}
static void build(void) {
  olivia_sync_free(rx);
  if (down_ok) olivia_resamp_free(&down);
  /* a wide one near the edge has less room to look in */
  for (int m = MARGIN; m >= 0 && !(rx = olivia_sync_new(tones, bw, text_hz - bw / 2.0, m, reverse, got)); m--) ;
  down_ok = olivia_resamp_init(&down, 12000, 8000) == 0;
}
static void oli_open(void) { wait = 0; }
static void oli_close(void) {
  olivia_sync_free(rx);
  rx = NULL;
  if (down_ok) olivia_resamp_free(&down);
  down_ok = 0;
}
/* the finder is moved by finger: the receiver, which starts afresh every time, waits until it's still */
static void oli_tune(int hz) { (void)hz; wait = 6; }
static void oli_tick(void) { if (wait && --wait == 0) build(); }
static void oli_audio(const float *x, int n) {
  float y[512];
  if (wait || !rx || !down_ok) return;
  for (int i = 0; i < n; i += 256) {
    int k = n - i < 256 ? n - i : 256;
    if (olivia_resamp_max_out(&down, k) > 512) return;
    k = olivia_resamp_process(&down, x + i, k, y);
    olivia_sync_feed(rx, y, k);
  }
}
static int oli_set(const char *what, const char *v) {
  int t, b;
  if (!strcmp(what, "reverse")) { reverse = atoi(v) != 0; return 1; }
  if (strcmp(what, "mode") || sscanf(v, "%d/%d", &t, &b) != 2) return 0;
  olivia_cfg_t c;
  if (olivia_cfg_init(&c, t, b) != 0 || (double)b / t > 63) return 0;
  tones = t;
  bw = b;
  return 1;
}
static int oli_width(void) { return bw; }
static void oli_state(int *quality, int *lock, float *error) {
  float s;
  *lock = 0;
  if (!rx || wait) return;
  *lock = olivia_sync_state(rx, &s, error);
  /* locked: 3 is hardly to be read, 10 is sure; looking: how much like Olivia the best of it is, 3 = nothing */
  *quality = s <= 3 ? 0 : s >= 12 ? 100 : (int)((s - 3) * 100 / 9 + 0.5f);
}

/* ---- transmit ---- */

#define LEAD 4                                 /* blocks of nothing first: the other receiver needs them to find us */
static olivia_mod_t mod;
static olivia_resamp_t up;
static int tx_ok, lead, tail, left, off, skip;   /* skip: what the level control holds back at the start */
static float *blk, *out;
static enum { P_LEAD, P_TEXT, P_TAIL, P_END } phase;

static void tx_free(void) {
  if (tx_ok) { olivia_mod_free(&mod); olivia_resamp_free(&up); }
  olivia_level_end();
  free(blk);
  free(out);
  blk = out = NULL;
  tx_ok = 0;
}
static void oli_begin(int hz) {
  tx_free();
  if (olivia_mod_init(&mod, tones, bw, 8000, hz - bw / 2.0) != 0) return;
  if (olivia_resamp_init(&up, 8000, 48000) != 0) { olivia_mod_free(&mod); return; }
  int n = olivia_mod_block_samples(&mod);
  int most = n + mod.symbol_len + olivia_level_delay() + OLIVIA_RESAMP_TAPS;
  blk = malloc(sizeof(float) * (size_t)most);
  out = malloc(sizeof(float) * (size_t)olivia_resamp_max_out(&up, most));
  tx_ok = 1;
  /* the tones' middle, not hz: they are put on the nearest step (olivia_mod.c) */
  if (!blk || !out || !olivia_level_begin((olivia_mod_tone_freq(&mod, 0) + olivia_mod_tone_freq(&mod, tones - 1)) / 2, bw)) { tx_free(); return; }
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  olivia_mod_seed(&mod, (uint32_t)(t.tv_nsec ^ t.tv_sec) | 1u);
  phase = P_LEAD;
  lead = LEAD;
  tail = left = off = 0;
  skip = olivia_level_delay();
}

static void ready(int n) {                     /* blk goes out at full level */
  olivia_level(blk, n);
  int k = skip < n ? skip : n;
  skip -= k;
  left = olivia_resamp_process(&up, blk + k, n - k, out);
  off = 0;
}
static int next_block(void) {                  /* 0 = that was all */
  uint8_t c[OLIVIA_MAX_BITS] = { 0 };
  if (phase == P_END) return 0;
  if (phase == P_LEAD && ((digi_txq_pending(&text_txq) == 0 && !digi_txq_held(&text_txq)) || lead-- == 0)) phase = P_TEXT;
  if (phase == P_TAIL && tail-- == 0) {
    if (digi_txq_close_if_empty(&text_txq)) {  /* what the last windows still hold: it fades, instead of being cut */
      phase = P_END;
      int n = olivia_mod_flush(&mod, blk);
      int z = olivia_level_delay() + OLIVIA_RESAMP_TAPS;
      memset(blk + n, 0, sizeof(float) * (size_t)z);
      ready(n + z);
      return 1;
    }
    phase = P_TEXT;                            /* more came meanwhile */
  }
  if (phase == P_TEXT) {
    int n = 0, ch;
    while (n < mod.cfg.bits && (ch = text_tx_get()) >= 0) c[n++] = (uint8_t)(ch == '\n' ? '\r' : ch > 127 ? '?' : ch);
    if (!n && !digi_txq_held(&text_txq)) { phase = P_TAIL; tail = 0; }      /* this empty block closes it */
  }
  olivia_mod_block(&mod, c, blk);
  ready(olivia_mod_block_samples(&mod));
  return 1;
}

static int oli_tx(float *x, int n) {
  int i = 0;
  while (tx_ok && i < n) {
    if (!left && !next_block()) break;
    int k = left < n - i ? left : n - i;
    memcpy(x + i, out + off, sizeof(float) * (size_t)k);
    i += k;
    off += k;
    left -= k;
  }
  if (i < n) tx_free();
  return i;
}

const text_mode text_olivia = { oli_open, oli_close, oli_tune, oli_audio, NULL, oli_tick, oli_set, oli_width, oli_state, oli_begin, oli_tx };
