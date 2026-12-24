/*
 * rade_mode.h: RADE V1 and V2 as modes of the radio. For deskHPSDR it's USB-D (FreeDV is on the upper sideband on every
 * band) with a filter as wide as the signal; the receiver's sound and the microphone go through rade_voice.c.
 * GPL v3 or later.
 */
#pragma once
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif

enum { MODE_RADE = 20 };             /* droid_set_mode(): 21 = RADE V1, 22 = RADE V2 (Radio.kt Modes) */

/* the loop thread, radio_core.c */
int droid_rade_set_mode(int mode);   /* 1 = it was one of ours, done; else RADE is off now and the mode is yours to set */
void droid_rade_band(void);          /* a band button or an entry of a band's own list: as that entry was left */
void droid_program_mode(int id, int mode);   /* CAT, TCI, MIDI: rigctl.c's, tci.c's and actions.c's calls (CMakeLists.txt) */
void droid_program_band(int id, int b);
void droid_program_bandstack(int b);
void droid_program_store(int slot);
void droid_program_recall(int slot);
void droid_rade_memory(int store, int slot);
void droid_rade_poll(void);
void droid_rade_restore(void);
void droid_rade_save(void);

/* transmit.c, the loop thread: 1 = RADE is on the air and now sends its last; ask droid_rade_sent(), then unkey */
int droid_rade_tx_end(void);
int droid_rade_sent(void);
int droid_rade_on(double *low, double *high);   /* the loop thread: RADE is the mode it sends in, through this filter */
void droid_rade_tx_stop(void);       /* the transmitter is off, or the operator talks on */

int droid_rade_mic(double *sample);  /* the protocol thread, each TX sample: 1 = RADE's */

/* any thread. "call VE7XYZ": sent along in V2 ("call": none); "between 0.5": how much of the receiver is heard between overs */
void droid_rade_cmd(const char *cmd);
/* "version sync snr_dB off_Hz mistune overs mic_dB on_air filter muted calls callsign" ("-": none).
 * on_air: 1 talking, 2 its last. filter: 1 the receive filter is narrower than the signal */
void droid_rade_state(char *out, size_t n);
#ifdef __cplusplus
}
#endif
