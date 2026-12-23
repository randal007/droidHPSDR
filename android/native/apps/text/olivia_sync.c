/*
 * olivia_sync.c — Olivia's receiver, over OpenX6100's demodulator and block decoder (third_party/openx6100-text).
 *
 * Olivia has no start mark: a block's beginning and the frequency are found by decoding every possibility and seeing which gives
 * sharp peaks. OpenX6100's olivia_rx.c (Kris SP2KMO, GPL-3.0-or-later), which this is made from, stops looking once it has locked;
 * with 8 or 16 tones it often locked on noise, or on the first possibility to look good as a station came up, and then lost most
 * of the over (tools/text/text_test.c). Here it never stops looking, as in fldigi: every block goes with the best of all, and what
 * the best had decoded before it was believed is given too. The other tone order (an over sent on LSB) isn't tried by
 * itself, since with 16 tones it can't be told from the right one: that's a switch.
 *
 *  SPDX-License-Identifier: GPL-3.0-or-later
 *  Copyright (c) 2026 Kris SP2KMO
 *  Part of OpenX6100 (github.com/OpenX6100)
 */
#include "olivia_sync.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#define SLICES (OLIVIA_BLOCK_SYMBOLS * OLIVIA_SLICES_PER_SYMBOL)      /* in a block: the places it can start */
#define PAST 4                                 /* blocks kept for when it's believed */

typedef struct { float sum; float m[PAST]; uint8_t c[PAST][OLIVIA_MAX_BITS]; uint8_t seen; } place;   /* m, c: the newest first */

struct olivia_sync {
  olivia_demod_t d;
  int bits, offsets, margin_bins, reverse;
  float *soft;                                 /* [slice][offset][bit], a block's worth */
  float *energy, *pend;
  int pend_n, at;                              /* at: the slice, 0..SLICES-1 */
  place *p;                                    /* [slice][offset] */
  int locked, lat, loff, bad;
  long long now, said;                         /* slices heard; the one of the last block given */
  float best;
  void (*got)(const uint8_t *, int);
};

olivia_sync *olivia_sync_new(int tones, int bandwidth, double low, int margin, int reverse, void (*got)(const uint8_t *, int)) {
  olivia_sync *s = calloc(1, sizeof *s);
  if (!s) return NULL;
  if (olivia_demod_init(&s->d, tones, bandwidth, 8000, low, margin) < 0) { free(s); return NULL; }
  s->bits = s->d.cfg.bits;
  s->offsets = s->d.offsets;
  s->margin_bins = margin * s->d.carrier_separ;
  s->reverse = reverse;
  s->got = got;
  s->said = -SLICES;
  s->soft = calloc((size_t)(SLICES * s->offsets * s->bits), sizeof(float));
  s->energy = calloc((size_t)s->d.width, sizeof(float));
  s->pend = calloc((size_t)s->d.slice_separ, sizeof(float));
  s->p = calloc((size_t)(SLICES * s->offsets), sizeof(place));
  if (!s->soft || !s->energy || !s->pend || !s->p) { olivia_sync_free(s); return NULL; }
  return s;
}
void olivia_sync_free(olivia_sync *s) {
  if (!s) return;
  olivia_demod_free(&s->d);
  free(s->soft);
  free(s->energy);
  free(s->pend);
  free(s->p);
  free(s);
}

static float judge(olivia_sync *s, int off, uint8_t *c) {      /* the block that ends with this slice */
  float v[OLIVIA_BLOCK_SYMBOLS * OLIVIA_MAX_BITS], snr[OLIVIA_MAX_BITS], sum = 0;
  for (int t = 0; t < OLIVIA_BLOCK_SYMBOLS; t++) {
    int slot = (s->at + OLIVIA_SLICES_PER_SYMBOL * (t + 1)) % SLICES;
    memcpy(v + t * s->bits, s->soft + (slot * s->offsets + off) * s->bits, sizeof(float) * (size_t)s->bits);
  }
  olivia_decode_block_soft(&s->d.cfg, v, c, snr);
  for (int b = 0; b < s->bits; b++) sum += snr[b];
  return sum / (float)s->bits;
}

/* The mean of the last four blocks. Noise gives 2.8, and the best of all the places at any moment: measured, tools/text/text_test.c
 * "noise". A block by itself says less, the fewer characters it has. */
static float believe(const olivia_sync *s) { return s->bits <= 3 ? 3.6f : s->bits == 4 ? 3.5f : 3.4f; }

static void slice(olivia_sync *s, const float *x) {
  olivia_demod_slice(&s->d, x, s->energy);
  for (int o = 0; o < s->offsets; o++)
    olivia_demod_soft(&s->d, s->energy, o * s->d.offset_step - s->margin_bins, s->reverse, s->soft + (s->at * s->offsets + o) * s->bits);
  s->now++;
  if (s->now >= SLICES) {
    place *row = s->p + s->at * s->offsets;
    for (int o = 0; o < s->offsets; o++) {
      place *q = &row[o];
      memmove(q->m + 1, q->m, sizeof(float) * (PAST - 1));
      memmove(q->c[1], q->c[0], (PAST - 1) * OLIVIA_MAX_BITS);
      q->m[0] = judge(s, o, q->c[0]);
      if (q->seen < PAST) q->seen++;
      q->sum = 0;
      for (int i = 0; i < PAST; i++) q->sum += i < q->seen ? q->m[i] : 2.8f;
      q->sum /= PAST;
    }
    /* the best of all, a few times in a symbol's time is enough */
    int b = 0;
    float best = 0;
    for (int i = 0; i < SLICES * s->offsets; i++) if (s->p[i].sum > best) { best = s->p[i].sum; b = i; }
    s->best = best;
    int at = b / s->offsets, off = b % s->offsets;
    if (at == s->at && best > believe(s) &&
        (!s->locked || ((at != s->lat || off != s->loff) && best > s->p[s->lat * s->offsets + s->loff].sum + 0.15f))) {
      place *q = &s->p[b];
      int old = s->locked;
      s->locked = 1;
      s->lat = at;
      s->loff = off;
      s->bad = 0;
      /* what it had read while it wasn't believed; a move of a little gives no block twice */
      for (int i = PAST - 1; i > 0; i--) {
        long long then = s->now - (long long)i * SLICES;
        if (i < q->seen && then > s->said + SLICES / 2 && q->m[i] > (old ? 3.3f : 3.6f)) { s->got(q->c[i], s->bits); s->said = then; }
      }
    }
    if (s->locked && s->at == s->lat) {
      place *q = &row[s->loff];
      if (q->m[0] > 3.1f) { if (s->now > s->said + SLICES / 2) { s->got(q->c[0], s->bits); s->said = s->now; } s->bad = 0; }
      else if (++s->bad >= 3 || q->sum < 3.1f) s->locked = 0;
    }
  }
  s->at = (s->at + 1) % SLICES;
}

void olivia_sync_feed(olivia_sync *s, const float *x, int n) {
  while (n > 0) {
    int k = s->d.slice_separ - s->pend_n;
    if (k > n) k = n;
    memcpy(s->pend + s->pend_n, x, sizeof(float) * (size_t)k);
    s->pend_n += k;
    x += k;
    n -= k;
    if (s->pend_n == s->d.slice_separ) { slice(s, s->pend); s->pend_n = 0; }
  }
}

int olivia_sync_state(const olivia_sync *s, float *score, float *hz) {
  *score = s->locked ? s->p[s->lat * s->offsets + s->loff].sum : s->best;
  *hz = s->locked ? (float)olivia_demod_offset_hz(&s->d, s->loff * s->d.offset_step - s->margin_bins) : 0;
  return s->locked;
}
