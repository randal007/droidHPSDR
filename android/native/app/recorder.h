/*
 * recorder.h — the Recorder app's sound: what the receiver hears, 24 kHz mono, waiting for the phone to write it (Recorder.kt).
 * In Direct from the receiver (app_tap.c, the AF volume taken out), in Remote from the server's sound (remote_sound.c).
 * GPL v3 or later.
 */
#pragma once
#ifdef __cplusplus
extern "C" {
#endif
#define REC_RATE 24000
void rec_on(int on);
int rec_is_on(void);
void rec_gain(float g);                 /* 1 = as fed */
void rec_feed(const float *x, int n);   /* 48 kHz mono; one thread at a time */
int rec_take(short *out, int max);      /* how many there were; another thread */
void rec_play(int on);                  /* a recording plays on the phone: the live sound is silent meanwhile */
int rec_playing(void);
unsigned rec_lost(void);                /* samples nobody took in time, since rec_on(1) */
#ifdef __cplusplus
}
#endif
