/* mic_net.c: the phone's microphone and its PTT on the server (REMOTE-PLAN section 7b/7c). */
#pragma once
#include <stdint.h>

/* The mic packet (phone -> server, UDP): 'M', version 1, flags (bit 0: PTT held), seq (u32, little-endian), one
 * 20 ms Opus frame, then 16 bytes: the first 16 of HMAC-SHA256(session key, everything before them). */
#define MIC_HDR 7
#define MIC_SIG 16

/* main thread (link.c), signature and number already checked */
void mic_net_packet(uint32_t seq, int ptt, const uint8_t *opus, int n);
/* main thread, often (link_tick): the release and the 0.5 s without packets */
void mic_net_tick(void);
/* the phone gone or a new one: back to receive if an over was going */
void mic_net_reset(const char *why);
/* audio_net.c's input thread: the next n samples of the over, or silence */
void mic_net_pull(float *v, int n);
/* the input closed (the phone picked the HL2+ jack, link 8): what's buffered will never be pulled, so drop it, or a
 * release would wait the full second for it (code review) */
void mic_net_flush(void);
/* for the tests: overs started, releases seen, overs ended by the 0.5 s */
void mic_net_counts(unsigned *overs, unsigned *releases, unsigned *dropouts);
