/* remote_sound.c: the server's sound on the phone (REMOTE-PLAN section 4). */
#ifndef REMOTE_SOUND_H
#define REMOTE_SOUND_H
#include <stdint.h>

typedef struct {
  unsigned underruns, fec, plc, late, overflows, packets;
  int target_ms, fill_ms;
} rs_stat;

/* the core (also on the PC, for the host test) */
void rs_reset(void);                                        /* a fresh start: decoder, numbering, buffer */
void rs_packet(uint32_t seq, const uint8_t *data, int n);   /* one Opus packet from the network (any one thread) */
void rs_pull(float *out, int frames, int channels);         /* the player's callback: the next frames */
void rs_stats(rs_stat *s);

/* Android: play it (AAudio) or stop; and a packet, dropped unless playing */
void droid_remote_sound(int on);
void droid_remote_sound_packet(uint32_t seq, const uint8_t *data, int n);
#endif
