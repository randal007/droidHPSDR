/*
 * ft8_decode.h — droidHPSDR's FT8, FT4 and FT2 decoder: one interface in front of the decoder in third_party/ft8-qmx (the qmx
 * panadapter's C port of WSJT-X 3.2.1's FT8 decoder; picked in the bake-off of 2026-12-19, docs/APPS-PLAN.md).
 * The FT8 app calls only this, so the decoder behind it can change (Decodium's later, perhaps).
 *
 * FT4 (and FT2 through it): WSJT-X's too, ported in ft4_wsjtx.c.
 *
 * One 15 s slot at 12000 samples/s, int16, as WSJT-X reads it: the absolute level matters (the decoder's
 * false-decode screen compares against the spectrum's baseline in absolute units), so feed it near WSJT-X's own
 * level (its input meter at about 30 dB: an RMS of about 30).
 *
 * Not reentrant inside (the decoder's state is static, ~9 MB): calls are serialised here. GPL v3 or later.
 */
#pragma once
#include <stdint.h>

#define FT8D_RATE 12000
#define FT8D_SLOT_SAMPLES (15 * FT8D_RATE)

/* the modes: FT4 is FT8's faster sister, FT2 is FT4 at twice the speed */
enum { FT8D_FT8, FT8D_FT4, FT8D_FT2, FT8D_MODES };
typedef struct {
  const char *name;
  double period;     /* s, a slot */
  int samples;       /* of a slot, at FT8D_RATE */
  int need;          /* what the decoder reads of it: no message ends later */
  int symbols;       /* sent, with the ramps */
  int symbol;        /* of one, at 48 kHz */
  double start;      /* s into the slot: where ours begins to send */
  double late;       /* s into the slot: up to here an over can start, or its message change */
  double pick_late;  /* the same for a station you just picked: as WSJT-X and OpenX6100, 75 % of the slot, what's past is left out */
  int width;         /* Hz: all its tones */
} ft8d_mode;
extern const ft8d_mode ft8d_modes[FT8D_MODES];
#define FT8D_MAX_SYMBOLS 105

typedef struct {
  int snr;           /* dB in 2500 Hz, as WSJT-X */
  float dt;          /* s, as WSJT-X's DT */
  float freq;        /* audio Hz */
  int ap;            /* 0 plain; 1..6 a priori; 7 a7; 8 a8 (WSJT-X prints "aN") */
  char text[40];
} ft8d_msg;

typedef void (*ft8d_cb)(void *ctx, const ft8d_msg *m);

typedef struct {
  int mode;          /* FT8D_FT8... */
  int fmin, fmax;    /* search band, Hz (WSJT-X: 200..4000) */
  int rx_hz;         /* the RX frequency: AP and a8 look here (WSJT-X: 1500) */
  int depth;         /* 1..3 (WSJT-X's Fast / Normal / Deep) */
  int ap;            /* a priori decoding on */
  int slot;          /* hhmmss of the slot's start (even/odd for a7) */
  int tx_hz;         /* your TX frequency, for AP; 0 = rx_hz */
  int progress;      /* how far your QSO is, for AP (WSJT-X's nQSOProgress): 0 CQ, 1 calling, 2 report, 3 R-report, 4 RR73, 5 73 */
  char mycall[13], hiscall[13], hisgrid[7];   /* "" for none */
} ft8d_opts;

void ft8d_opts_default(ft8d_opts *o);

/* Decode one slot of o->mode (n samples, n <= FT8D_SLOT_SAMPLES; the rest counts as silence). Each message once per slot,
 * in the order found. Returns how many. Blocks for about 2-3 s on a PC; any thread, one at a time. */
int ft8d_decode_slot(const int16_t *wave, int n, const ft8d_opts *o, ft8d_cb cb, void *ctx);

/* FT8 only: the same in two halves, as WSJT-X does live: early once the slot's first 11.8 s are there (it reads no more), late
 * for the whole of it (14.4 s are enough): what's strong is known before the slot is over, so the answer can go out on
 * time. late() follows early() for the same slot, from one thread, with nothing else decoded in between. A message found
 * early isn't given again. Each returns how many it gave. */
#define FT8D_EARLY_SAMPLES (41 * 3456)
int ft8d_decode_early(const int16_t *wave, int n, const ft8d_opts *o, ft8d_cb cb, void *ctx);
int ft8d_decode_late(const int16_t *wave, int n, const ft8d_opts *o, ft8d_cb cb, void *ctx);

/* A message to its tones: ft8d_modes[mode].symbols of them, 0..7 or 0..3. 0 = it can't be sent just so: it's read back,
 * and what came out differs (free text over 13 characters, a call FT8 has no room for). Any thread. */
int ft8d_encode(int mode, const char *text, uint8_t tones[FT8D_MAX_SYMBOLS]);

/* The callsign hash table (hashed calls like <K1ABC> come from it): kept from slot to slot, as WSJT-X does. */
void ft8d_forget_calls(void);
