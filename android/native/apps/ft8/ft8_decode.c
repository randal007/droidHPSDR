/*
 * ft8_decode.c — see ft8_decode.h. The glue between droidHPSDR and third_party/ft8-qmx: options, one message once
 * per slot (the decoder runs three passes, on 11.8, 13.5 and 15 s of it, as WSJT-X does), and the callsign hash table,
 * adapted from third_party/ft8-qmx/test/ft8_wsjtx_harness.c (GPL-3, qmx-panadapter): newest wins, as WSJT-X's
 * packjt77.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include "ft8_decode.h"

#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>

#include "ft4_wsjtx.h"
#include "ft8/encode.h"

const ft8d_mode ft8d_modes[FT8D_MODES] = {
  [FT8D_FT8] = { "FT8", 15.0, 15 * FT8D_RATE, 14 * FT8D_RATE + 4 * FT8D_RATE / 10, 79, 7680, 0.5, 3.0, 11.25, 50 },
  [FT8D_FT4] = { "FT4", 7.5, 15 * FT8D_RATE / 2, FT4_NMAX, 105, 2304, 0.45, 1.5, 5.0, 83 },
  /* others begin at 0 (Decodium), 0.15 (WSJT-X improved, JTDX) or 0.5 s (OpenX6100): all inside what's read */
  [FT8D_FT2] = { "FT2", 3.75, 15 * FT8D_RATE / 4, FT2_NMAX, 105, 1152, 0.2, 0.7, 0.7, 167 },
};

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
  float hz[SEEN_N];
  int width;            /* Hz, a signal of this mode */
} slot_run;

/* Who sent it: the second call, without <>; "" for a CQ or free text */
static void sender(const char *msg, char out[12]) {
  char a[16] = "", b[16] = "";
  out[0] = 0;
  if (sscanf(msg, "%15s %15s", a, b) != 2 || !strcmp(a, "CQ")) return;
  const char *p = b[0] == '<' ? b + 1 : b;
  snprintf(out, 12, "%.11s", p);
  out[strcspn(out, ">")] = 0;
  if (!strpbrk(out, "0123456789") || out[0] == '.') out[0] = 0;
}

/* A message found with your calls taken for granted (a priori, types 1-6) is now and then none: noise, or what's left of a
 * signal already decoded, read as one. About 1 in 80 busy slots, as a contest's "A B R grid" each time (tools: the real hour
 * of ce3tsk with two calls that aren't in it; and an answer on the simulated band moved to Antarctica). So not that form,
 * and nothing on top of what the same station already sent in this slot. */
static int made_up(const slot_run *r, const char *msg, float freq, int nap) {
  char who[12], w[4][16] = { "" }, other[12];
  if (nap < 1 || nap > 6) return 0;
  if (sscanf(msg, "%15s %15s %15s %15s", w[0], w[1], w[2], w[3]) == 4 && strcmp(w[0], "CQ") && !strcmp(w[2], "R")) return 1;
  sender(msg, who);
  if (!who[0]) return 0;
  for (int i = 0; i < r->n && i < SEEN_N; i++) {
    sender(r->seen[i], other);
    if (!strcmp(who, other) && fabsf(freq - r->hz[i]) < r->width) return 1;   /* further off: a DXpedition's other stream */
  }
  return 0;
}

static void on_decode(void *ctx, float sync, int snr, float dt, float freq, const char *msg, int nap, float qual) {
  (void)sync; (void)qual;
  slot_run *r = ctx;
  for (int i = 0; i < r->n && i < SEEN_N; i++)
    if (!strcmp(r->seen[i], msg)) return;   /* found again by a later pass */
  if (made_up(r, msg, freq, nap)) return;
  if (r->n < SEEN_N) { snprintf(r->seen[r->n], sizeof r->seen[0], "%s", msg); r->hz[r->n] = freq; }
  r->n++;
  ft8d_msg m = { .snr = snr, .dt = dt, .freq = freq, .ap = nap };
  snprintf(m.text, sizeof m.text, "%s", msg);
  if (r->cb) r->cb(r->ctx, &m);
}

static int16_t slot[WSX_NMAX];
static slot_run run;
static wsx_params_t prm;

static void load(const int16_t *wave, int n) {
  if (n < 0) n = 0;
  if (n > WSX_NMAX) n = WSX_NMAX;
  memcpy(slot, wave, (size_t)n * sizeof slot[0]);
  memset(slot + n, 0, (size_t)(WSX_NMAX - n) * sizeof slot[0]);
}

/* a call into the hash table, as its newest: a station with a long call sends yours as a hash: <K1ABC> */
static void known(const char *call) {
  char cq[24];
  ftx_message_t m;
  if (!call[0]) return;
  snprintf(cq, sizeof cq, "CQ %s", call);
  ftx_message_init(&m);
  ftx_message_encode(&m, &hif, cq);
}

static void begin(const int16_t *wave, int n, const ft8d_opts *o, ft8d_cb cb, void *ctx) {
  load(wave, n);
  wsx_default_params(&prm);
  prm.nfa = o->fmin;
  prm.nfb = o->fmax;
  prm.nfqso = o->rx_hz;
  prm.nftx = o->tx_hz > 0 ? o->tx_hz : o->rx_hz;
  prm.nqso_progress = o->progress;
  prm.ndepth = o->depth < 1 ? 1 : o->depth > 3 ? 3 : o->depth;
  prm.lapon = o->ap;
  prm.nutc = o->slot;
  /* the decoder's AP needs calls to look for; WSJT-X's defaults when none are set */
  if (o->mycall[0]) snprintf(prm.mycall, sizeof prm.mycall, "%s", o->mycall);
  if (o->hiscall[0]) snprintf(prm.hiscall, sizeof prm.hiscall, "%s", o->hiscall);
  if (o->hisgrid[0]) snprintf(prm.hisgrid, sizeof prm.hisgrid, "%s", o->hisgrid);
  prm.hash_if = &hif;
  known(o->mycall);
  known(o->hiscall);
  memset(&run, 0, sizeof run);
  run.width = ft8d_modes[o->mode].width;
  run.cb = cb;
  run.ctx = ctx;
}

int ft8d_decode_early(const int16_t *wave, int n, const ft8d_opts *o, ft8d_cb cb, void *ctx) {
  pthread_mutex_lock(&lock);
  begin(wave, n, o, cb, ctx);
  wsx_decode_early(slot, &prm, on_decode, &run);
  int got = run.n;
  pthread_mutex_unlock(&lock);
  return got;
}

int ft8d_decode_late(const int16_t *wave, int n, const ft8d_opts *o, ft8d_cb cb, void *ctx) {
  (void)o;   /* early()'s: one slot, one set of them */
  pthread_mutex_lock(&lock);
  load(wave, n);
  int before = run.n;
  run.width = ft8d_modes[o->mode].width;
  run.cb = cb;
  run.ctx = ctx;
  wsx_decode_late(slot, &prm, on_decode, &run);
  int got = run.n - before;
  pthread_mutex_unlock(&lock);
  return got;
}

/* FT2 is read at half speed (ft4_wsjtx.h): its frequencies are half, its times double, and half the noise per Hz is
 * twice as much: 3 dB */
static void on_ft2(void *ctx, float sync, int snr, float dt, float freq, const char *msg, int nap, float qual) {
  on_decode(ctx, sync, snr + 3, (dt + 0.5f) / 2 - 0.15f, freq * 2, msg, nap, qual);
}

static int decode_ft4(const int16_t *wave, int n, const ft8d_opts *o, ft8d_cb cb, void *ctx) {
  static float dd[FT4_NMAX], in[FT2_NMAX];
  const int ft2 = o->mode == FT8D_FT2;
  pthread_mutex_lock(&lock);
  begin(wave, n, o, cb, ctx);
  if (ft2) {
    for (int i = 0; i < FT2_NMAX; i++) in[i] = slot[i];
    ft4_from_ft2(in, dd);
    prm.nfa /= 2;
    prm.nfb /= 2;
    prm.nfqso /= 2;
  } else {
    for (int i = 0; i < FT4_NMAX; i++) dd[i] = slot[i];
  }
  ft4_decode_slot(dd, ft2 ? 100 : 200, &prm, ft2 ? on_ft2 : on_decode, &run);
  int got = run.n;
  pthread_mutex_unlock(&lock);
  return got;
}

int ft8d_decode_slot(const int16_t *wave, int n, const ft8d_opts *o, ft8d_cb cb, void *ctx) {
  if (o->mode != FT8D_FT8) return decode_ft4(wave, n, o, cb, ctx);
  int got = ft8d_decode_early(wave, n, o, cb, ctx);
  return got + ft8d_decode_late(wave, n, o, cb, ctx);
}

/* ---- sending ---- */
/* its own small table: the decoder holds the other one for a second at a time */
static pthread_mutex_t enc_lock = PTHREAD_MUTEX_INITIALIZER;
static struct { char call[12]; uint32_t n22; } etab[4];
static int en;
static void enc_save(const char *c, uint32_t n22) {
  if (!c || !c[0] || en >= 4) return;
  snprintf(etab[en].call, sizeof etab[0].call, "%.11s", c);
  etab[en++].n22 = n22;
}
static bool enc_lookup(ftx_callsign_hash_type_t t, uint32_t h, char *c) {
  c[0] = 0;
  for (int i = 0; i < en; i++) {
    uint32_t v = etab[i].n22 >> (t == FTX_CALLSIGN_HASH_12_BITS ? 10 : t == FTX_CALLSIGN_HASH_10_BITS ? 12 : 0);
    if (v == h) { strcpy(c, etab[i].call); return true; }
  }
  return false;
}
static ftx_callsign_hash_interface_t eif = { .lookup_hash = enc_lookup, .save_hash = enc_save };

static void plain(const char *in, char *out, int size) {   /* without <>, single spaces */
  int n = 0;
  for (; *in && n < size - 1; in++) {
    if (*in == '<' || *in == '>') continue;
    if (*in == ' ' && (n == 0 || out[n - 1] == ' ')) continue;
    out[n++] = *in;
  }
  while (n > 0 && out[n - 1] == ' ') n--;
  out[n] = 0;
}

int ft8d_encode(int mode, const char *text, uint8_t tones[FT8D_MAX_SYMBOLS]) {
  char want[64], back[64], got[64];
  ftx_message_t m;
  ftx_message_offsets_t off;
  plain(text, want, sizeof want);
  if (!want[0]) return 0;
  pthread_mutex_lock(&enc_lock);
  en = 0;
  ftx_message_init(&m);
  memset(back, 0, sizeof back);
  int ok = ftx_message_encode(&m, &eif, want) == FTX_MESSAGE_RC_OK && ftx_message_decode(&m, &eif, back, &off) == FTX_MESSAGE_RC_OK;
  pthread_mutex_unlock(&enc_lock);
  if (!ok) return 0;
  plain(back, got, sizeof got);
  if (strcmp(want, got)) return 0;
  if (mode == FT8D_FT8) ft8_encode(m.payload, tones);
  else ft4_encode(m.payload, tones);   /* scrambled in there; FT2's are the same */
  return 1;
}
