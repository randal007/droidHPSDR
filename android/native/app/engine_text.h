/*
 * engine_text.h — the radio's status and lists as numbers and text, the same for the app's JNI
 * bridge (jni_bridge.c) and the remote server (server/link.c), so both send identical things.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#pragma once
#include <stddef.h>

/* [running, freq, mode, filterLow, filterHigh, sampleRate, meterDbm, lostPackets, adcOverloads, lna, volume,
 *  noiseFloor, phoneAudio, freqB, modeB, ritOn, rit, ctun, locked, split, step, band, bandstack, filter, agc,
 *  rows, ritStep] (Kotlin: Radio.kt's poll loop) */
#define DROID_STATUS_N 27
void droid_status_values(double v[DROID_STATUS_N]);

/* one entry per line, fields split by '|' (Native.kt's comments) */
void droid_text_filters(int mode, char *out, size_t n);   /* title|low|high */
void droid_text_bands(char *out, size_t n);               /* title|fmin|fmax */
void droid_text_bandstack(int band, char *out, size_t n); /* first line current; freq|mode|filter */
void droid_text_memories(char *out, size_t n);            /* freq|mode */
void droid_text_channels60m(char *out, size_t n);         /* "freq:width;..." */
void droid_text_hl2settings(char *out, size_t n);         /* codec|board|hpf|ppm|adc|force|splitOff|region60|iaru */
void droid_text_hl2info(char *out, size_t n);             /* iob|pico|lpf|gateware */
