/*
 * psk_mode.c — PSK31 for text_app.c. The receiver is OpenX6100's psk_rx.c, as it came (third_party/openx6100-text); the table and
 * what goes out are from its psk_tx.c, and when it follows a station from its dialog_psk.c.
 *
 *  SPDX-License-Identifier: LGPL-2.1-or-later
 *  Copyright (c) 2026 Kris SP2KMO
 *  Part of OpenX6100 (github.com/OpenX6100)
 */
#include <math.h>
#include <string.h>

#include "psk_rx.h"
#include "psk_tx.h"
#include "text_app.h"

/* the character codes, sent left bit first: 0 = the phase turns, 1 = it stays; two zeros between characters */
static const char *const varicode[128] = {
  "1010101011", "1011011011", "1011101101", "1101110111", "1011101011", "1101011111", "1011101111", "1011111101",
  "1011111111", "11101111", "11101", "1101101111", "1011011101", "11111", "1101110101", "1110101011", "1011110111",
  "1011110101", "1110101101", "1110101111", "1101011011", "1101101011", "1101101101", "1101010111", "1101111011",
  "1101111101", "1110110111", "1101010101", "1101011101", "1110111011", "1011111011", "1101111111", "1", "111111111",
  "101011111", "111110101", "111011011", "1011010101", "1010111011", "101111111", "11111011", "11110111", "101101111",
  "111011111", "1110101", "110101", "1010111", "110101111", "10110111", "10111101", "11101101", "11111111", "101110111",
  "101011011", "101101011", "110101101", "110101011", "110110111", "11110101", "110111101", "111101101", "1010101",
  "111010111", "1010101111", "1010111101", "1111101", "11101011", "10101101", "10110101", "1110111", "11011011", "11111101",
  "101010101", "1111111", "111111101", "101111101", "11010111", "10111011", "11011101", "10101011", "11010101", "111011101",
  "10101111", "1101111", "1101101", "101010111", "110110101", "101011101", "101110101", "101111011", "1010101101",
  "111110111", "111101111", "111111011", "1010111111", "101101101", "1011011111", "1011", "1011111", "101111", "101101",
  "11", "111101", "1011011", "101011", "1101", "111101011", "10111111", "11011", "111011", "1111", "111", "111111",
  "110111111", "10101", "10111", "101", "110111", "1111011", "1101011", "11011111", "1011101", "111010101", "1010110111",
  "110111011", "1010110101", "1011010111", "1110110101",
};
const char *psk_tx_varicode(unsigned char c) { return c < 128 ? varicode[c] : NULL; }
uint16_t psk_tx_get_center(void) { return (uint16_t)text_hz; }

/* ---- receive ---- */

#define GUARD_SEARCH_HZ 18.0f                  /* dialog_psk.c's */
#define GUARD_ERR_HZ 9.0f
#define GUARD_MIN_Q 65
#define FOLLOW_MIN_Q 70
#define FOLLOW_MIN_HZ 2.0f
#define QUIET_AFTER_MS 1500

static void got(char c) { text_rx(c); }
static void psk_open(void) { psk_rx_init(); psk_rx_set_text_cb(got); psk_rx_set_active(true); }
static void psk_close(void) { psk_rx_set_active(false); psk_rx_set_text_cb(NULL); }
static void psk_tune(int hz) { (void)hz; psk_rx_set_active(false); psk_rx_set_active(true); }
static void psk_audio(const float *x, int n) { psk_rx_put_audio_samples((size_t)n, (float *)x); }
static int psk_width(void) { return 62; }
static void psk_state(int *quality, int *lock, float *error) { (void)lock; *quality = psk_rx_quality(); *error = psk_rx_freq_error(); }

/* twice a second: back onto the station when the receiver sits on its idle sideband, and after it when it drifts */
static void psk_tick(void) {
  static int n;
  if (++n % 5 || text_quiet() < QUIET_AFTER_MS) return;
  float err = psk_rx_freq_error(), at = text_hz + err, hz;
  int q = psk_rx_quality();
  if (q >= GUARD_MIN_Q && text_snap(at, GUARD_SEARCH_HZ, &hz) && fabsf(hz - at) > GUARD_ERR_HZ) text_move((int)lroundf(hz));
  else if (q >= FOLLOW_MIN_Q && fabsf(err) >= FOLLOW_MIN_HZ) text_move(text_hz + (int)lroundf(err));
  else return;
  psk_rx_update_center();
}

/* ---- transmit ---- */

#define BAUD 31.25
#define PREAMBLE 32                            /* bits: turns, which is the idle */
#define POSTAMBLE 16                           /* steady carrier */
#define RESUME 16
#define IDLE 8

static enum { P_PRE, P_TEXT, P_POST, P_FADE, P_END } phase;
static unsigned char bits[64];
static int nbits, at, ended;
static double carrier, step, edge;
static long sample, from, to;
static float polarity;

static void push(int v, int n) { while (n-- && nbits < (int)sizeof bits) bits[nbits++] = (unsigned char)v; }
static void code(int c) { for (const char *p = varicode[c]; *p; p++) push(*p == '1', 1); push(0, 2); }

static int more(void) {                        /* the next few bits; 0 = that was all */
  int c;
  nbits = at = 0;
  if (phase == P_PRE) { phase = P_TEXT; push(0, PREAMBLE); return 1; }
  if (phase == P_TEXT) {
    while ((c = text_tx_get()) >= 0) {
      if (c == '\r') continue;
      if (c == '\n') { code('\r'); code('\n'); } else code(c > 127 ? '?' : c);
      return 1;
    }
    if (digi_txq_held(&text_txq)) { push(0, IDLE); return 1; }
    phase = P_POST;
    push(1, POSTAMBLE);
    return 1;
  }
  if (phase == P_FADE) { phase = P_END; return 0; }
  if (digi_txq_close_if_empty(&text_txq)) { phase = P_FADE; push(1, 1); return 1; }   /* down in one bit: no click */
  phase = P_TEXT;                              /* more came during the end */
  push(0, RESUME);
  return 1;
}

static void psk_begin(int hz) {
  phase = P_PRE;
  nbits = at = ended = 0;
  carrier = edge = 0;
  step = 2 * M_PI * hz / 48000.0;
  sample = from = to = 0;
  polarity = 1;
}

static int psk_tx(float *x, int n) {
  int i = 0;
  while (i < n && !ended) {
    if (sample == to) {                        /* the next bit */
      if (to > from && !bits[at - 1]) polarity = -polarity;
      if (at == nbits && !more()) { ended = 1; break; }
      at++;
      from = to;
      edge += 48000.0 / BAUD;
      to = lround(edge);
    }
    /* a steady bit at full level; a turn as a cosine through zero, which keeps it 31 Hz wide */
    float env = bits[at - 1] ? polarity : polarity * (float)cos(M_PI * (double)(sample - from) / (double)(to - from));
    if (sample < 480) env *= 0.5f - 0.5f * (float)cos(M_PI * (double)sample / 480);
    if (phase == P_FADE) env *= 0.5f + 0.5f * (float)cos(M_PI * (double)(sample - from) / (double)(to - from));
    carrier += step;
    if (carrier > 2 * M_PI) carrier -= 2 * M_PI;
    x[i++] = env * (float)sin(carrier);
    sample++;
  }
  return i;
}

const text_mode text_psk = { psk_open, psk_close, psk_tune, psk_audio, NULL, psk_tick, NULL, psk_width, psk_state, psk_begin, psk_tx };
