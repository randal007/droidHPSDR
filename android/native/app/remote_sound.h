/* remote_sound.c: the server's sound on the phone (REMOTE-PLAN section 4). */
#ifndef REMOTE_SOUND_H
#define REMOTE_SOUND_H
#include <stdint.h>

typedef struct {
  unsigned underruns, fec, plc, late, overflows, packets;
  int target_ms, fill_ms;
  unsigned in_ms, out_ms;   /* since rs_reset_now (the server's mic): what went in, what was played */
} rs_stat;

/* the core (also on the PC, for the host test) */
void rs_reset(void);                                        /* a fresh start: decoder, numbering, buffer */
void rs_packet(uint32_t seq, const uint8_t *data, int n);   /* one Opus packet from the network (any one thread) */
void rs_pull(float *out, int frames, int channels);         /* the player's callback: the next frames */
void rs_stats(rs_stat *s);
void rs_set_reserve(int ms);                                /* the least it holds back, 60-500 ms; 0 = automatic (any thread) */
void rs_mute(int on);                                       /* the phone's mic is open: play silence (any thread) */
void rs_monitor(int on);                                    /* ...unless MON plays into headphones: what's sent is heard in this sound */
/* the server's mic (server/mic_net.c): afresh now, only while nothing pulls; and play out what's left (the release) */
void rs_reset_now(void);
void rs_drain(int on);

/* Android: play it (AAudio) or stop; and a packet, dropped unless playing */
void droid_remote_sound(int on);
void droid_remote_sound_packet(uint32_t seq, const uint8_t *data, int n);
#endif
