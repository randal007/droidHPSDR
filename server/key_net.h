/*
 * key_net.h — a CW keyer on the phone, through the network (REMOTE-PLAN section 9 B). key_net.c says how.
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>

/* The packet, all numbers little-endian: 'K', 1, flags (bit 0 PTT down, bit 1 key down, the
 * other six: PTT's presses, counted), number (u32, counting up), the
 * phone's clock now (u64, us), the newest event's number (u32), how many events follow (u8, 12 at most), each: how long
 * before "now" (u32, us), what (u8: bit 0 down, bit 1 PTT, else the key), newest first; then 16 bytes of
 * HMAC(session key, all before them). */
#define KEY_HDR 20
#define KEY_EVENT 5
#define KEY_EVENTS 12
#define KEY_SIG 16

void key_net_packet(const uint8_t *b, size_t n);   /* link.c, main thread: its signature and number are good; n without the signature */
void key_net_tick(void);                           /* main thread, often: the phone gone quiet */
void key_net_reset(const char *why);               /* main thread: the phone went, or a new one came */
