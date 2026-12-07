/*
 * oc.c — M8 step 4, the OC outputs (deskHPSDR's oc_menu.c): seven switches in
 * the radio that follow the band, per band for receive and for transmit, and
 * some more during TUNE. old_protocol.c sends them.
 *
 * With the HL2's N2ADR filter board all seven pick its filters
 * (headless/n2adr.c), so they can only be set with the filter board "None", or
 * for a transverter band, never while transmitting. Going back from None to the filter board clears
 * what was set by hand: the page couldn't, and it would switch in a second
 * filter.
 *
 * oc_menu.c: Copyright (C) 2016 - John Melton G0ORX/N6LYT, 2024-2026 - Heiko
 * Amft DL1BZ (Project deskHPSDR); GPL-3.0-or-later.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <gtk/gtk.h>
#include <string.h>

#include "band.h"
#include "property.h"
#include "radio.h"
#include "radio_menu.h"
#include "vfo.h"

#include "droid_app.h"

/* the operator's: what goes out is OCtune etc. (tune_update) */
static int tune_mask, full_ms = 2800, memory_ms = 550, use_memory;

/*
 * deskHPSDR adds OCtune during TUNE only for the time of a "Full tune" or a
 * "Memory tune" (two toolbar actions, which the app doesn't have: the page
 * chooses between the two times), or for all of TUNE when the memory tune time
 * is 0. Here 0 ms in the chosen one means all of TUNE.
 */
static void tune_update(void) {
  int ms = use_memory ? memory_ms : full_ms;
  OCtune = filter_board == NO_FILTER_BOARD ? tune_mask : 0;
  full_tune = !use_memory && ms > 0;
  memory_tune = use_memory && ms > 0;
  OCfull_tune_time = full_ms;
  OCmemory_tune_time = ms == 0 ? 0 : memory_ms > 0 ? memory_ms : 1;
}

static void board_update(void) {
  if (filter_board == N2ADR) n2adr_oc_settings();
  else if (filter_board == N2ADR_TX) n2adr_oc_settings_tx();
  tune_update();
}

static void all_off(int bands) {
  for (int b = 0; b < bands; b++) {
    BAND *band = band_get_band(b);
    band->OCrx = band->OCtx = 0;
  }
}

/* radio_core.c, after the band settings of the props file */
void droid_oc_restore(void) {
  int board = N2ADR;
  GetPropI0("filter_board", board);
  GetPropI0("OCtune", tune_mask);
  GetPropI0("OCfull_tune_time", full_ms);
  GetPropI0("OCmemory_tune_time", memory_ms);
  GetPropI0("droid_oc_use_memory", use_memory);
  tune_mask &= 0x7F;
  full_ms = CLAMP(full_ms, 0, 9999);
  memory_ms = CLAMP(memory_ms, 0, 9999);
  filter_board = board == NO_FILTER_BOARD || board == N2ADR_TX ? board : N2ADR;
  board_update();
}

void droid_oc_save(void) {   /* the bands' own: bandSaveState() */
  SetPropI0("filter_board", filter_board);
  SetPropI0("OCtune", tune_mask);
  SetPropI0("OCfull_tune_time", full_ms);
  SetPropI0("OCmemory_tune_time", memory_ms);
  SetPropI0("droid_oc_use_memory", use_memory);
}

static int board_wanted = -1;   /* chosen while transmitting: not until it ends */

/* 0 RX + TX + HPF, 1 TX only, 2 none (loop thread) */
void droid_oc_board(int choice) {
  board_wanted = -1;
  if (radio_is_transmitting()) {
    board_wanted = choice;
    return;
  }
  int board = choice == 2 ? NO_FILTER_BOARD : choice == 1 ? N2ADR_TX : N2ADR;
  if (filter_board == NO_FILTER_BOARD && board != NO_FILTER_BOARD) {
    all_off(BANDS);   /* the transverter bands keep theirs: the page sets those with the board too */
    tune_mask = 0;
  }
  filter_board = board;
  board_update();
}

void droid_oc_poll(void) {   /* loop thread, every round */
  if (board_wanted >= 0 && !radio_is_transmitting()) droid_oc_board(board_wanted);
}

/* loop thread; the outputs: the bits that change over */
void droid_oc_apply(int field, int b, int value) {
  if (radio_is_transmitting()) return;
  /* a transverter band too with the filter board: it doesn't set those (as in deskHPSDR) */
  int xvtr = (field == OC_RX || field == OC_TX) && b >= BANDS;
  if (filter_board != NO_FILTER_BOARD && !xvtr) return;
  switch (field) {
  case OC_RX:
  case OC_TX: {
    if (b < 0 || b >= BANDS + XVTRS) break;
    BAND *band = band_get_band(b);
    if (field == OC_RX) band->OCrx ^= value & 0x7F;
    else band->OCtx ^= value & 0x7F;
    break;
  }
  case OC_TUNE: tune_mask ^= value & 0x7F; break;
  case OC_FULL_MS: full_ms = CLAMP(value, 0, 9999); break;
  case OC_MEMORY_MS: memory_ms = CLAMP(value, 0, 9999); break;
  case OC_USE_MEMORY: use_memory = value != 0; break;
  case OC_ALL_OFF:
    all_off(BANDS + XVTRS);
    tune_mask = 0;
    break;
  default: break;
  }
  tune_update();
}

/* For the page. First line: the board (0..2)|tune|full ms|memory ms|memory chosen|the band in use; then one line
 * per band: number|title|receive|transmit, in oc_menu.c's order. */
void droid_oc_get(char *out, size_t len) {
  int n = snprintf(out, len, "%d|%d|%d|%d|%d|%d\n", filter_board == NO_FILTER_BOARD ? 2 : filter_board == N2ADR_TX ? 1 : 0,
                   tune_mask, full_ms, memory_ms, use_memory, vfo[VFO_A].band);
  for (int k = -1; k < BANDS + XVTRS; k++) {
    int b = k < 0 ? bandGen : k;
    if (k > band10 && k < BANDS) continue;   /* radio.c radio_max_band(): an HL2 ends at 10 m */
    const BAND *band = band_get_band(b);
    if (band->title[0] == 0) continue;       /* a transverter band not in use */
    if (n < 0 || (size_t)n >= len) return;
    n += snprintf(out + n, len - n, "%d|%s|%d|%d\n", b, band->title, band->OCrx, band->OCtx);
  }
}
