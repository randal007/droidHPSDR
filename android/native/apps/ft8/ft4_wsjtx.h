/*
 * ft4_wsjtx.h — WSJT-X's FT4 decoder (lib/ft4_decode.f90 and lib/ft4/), ported to C routine by routine for
 * droidHPSDR, on top of the FT8 port in third_party/ft8-qmx (its LDPC and OSD decoder, message unpacking, FFTs).
 * GPL-3; WSJT-X is (c) K1JT, K9AN, G4WJS et al.
 *
 * It reads FT2 as well: FT2 (IU8LMC, 2026) is FT4 at twice the speed, so played at half speed it is FT4 at half its
 * audio frequency (ft4_from_ft2 does that).
 *
 * Shares the FT8 decoder's buffers and callsign table: not at the same time as it (ft8_decode.c holds one lock).
 */
#pragma once
#include <stdint.h>
#include "ft8_wsjtx.h"

#define FT4_NMAX (21 * 3456)             /* 6.048 s at 12 kHz: what it reads of a slot */
#define FT2_NMAX (FT4_NMAX / 2)          /* 3.024 s at 12 kHz */

/* One FT4 slot. Of p: nfa, nfb, nfqso, ndepth, lapon, nqso_progress, mycall, hiscall, hash_if. lowest: no
 * signal is looked for below it, Hz (WSJT-X: 200). */
void ft4_decode_slot(const float dd[FT4_NMAX], int lowest, const wsx_params_t *p, wsx_callback_t cb, void *ctx);

/* FT2_NMAX samples of an FT2 slot to FT4_NMAX at half speed */
void ft4_from_ft2(const float in[FT2_NMAX], float out[FT4_NMAX]);
