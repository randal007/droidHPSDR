/* olivia_sync.h — Olivia's receiver: where the blocks start and how far off the signal is (olivia_sync.c). GPL v3 or later. */
#pragma once
#include <stdint.h>
#include "olivia_demod.h"

typedef struct olivia_sync olivia_sync;
/* sound at 8 kHz; low: the band's lower edge, Hz; margin: tones it looks either side; got: a block's characters */
olivia_sync *olivia_sync_new(int tones, int bandwidth, double low, int margin, int reverse, void (*got)(const uint8_t *c, int n));
void olivia_sync_free(olivia_sync *s);
void olivia_sync_feed(olivia_sync *s, const float *x, int n);
/* 1 = it has a station; score: how sure (3 = nothing, 10 = very), of the best it sees when it has none; hz: how far off */
int olivia_sync_state(const olivia_sync *s, float *score, float *hz);
