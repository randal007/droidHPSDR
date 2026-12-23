/* sndfile.h — in place of libsndfile's, for OpenX6100's decoder.c only: its two functions that read a WAV aren't used here. GPL v3 or later. */
#pragma once
typedef struct { long frames; int samplerate, channels; } SF_INFO;
typedef void SNDFILE;
typedef long sf_count_t;
#define SFM_READ 0
#define sf_open(path, mode, info) ((void)(path), (void)(info), (SNDFILE *)0)
#define sf_close(f) ((void)(f))
#define sf_strerror(f) "no WAV files here"
#define sf_readf_float(f, x, n) ((void)(x), (sf_count_t)(n))
