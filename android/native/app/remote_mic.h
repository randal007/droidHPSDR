/* remote_mic.c: the phone's microphone for remote voice (REMOTE-PLAN section 7d). */
#ifndef REMOTE_MIC_H
#define REMOTE_MIC_H
#include <stdint.h>

/* on: open the mic (the device the TX page chose) and start making 20 ms Opus packets; 1 = the mic is open,
 * 0 = it couldn't open (no permission, busy): silence packets are made instead, so PTT still works.
 * off: stop; what is queued can still be taken. */
int droid_remote_mic(int on);
/* the next Opus packet: its length; 0 = none within timeout_ms; -1 = stopped and nothing left */
int droid_remote_mic_next(uint8_t *out, int max, int timeout_ms);
#endif
