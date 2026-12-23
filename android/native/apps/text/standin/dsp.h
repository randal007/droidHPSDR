/* dsp.h — in place of OpenX6100's: nothing subscribes here, text_app.c hands the sound over. GPL v3 or later. */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
static inline uint32_t dsp_audio_subscribe_float(void (*cb)(size_t, float *), uint32_t rate) { (void)cb; (void)rate; return 1; }
static inline void dsp_audio_set_active(uint32_t id, bool on) { (void)id; (void)on; }
