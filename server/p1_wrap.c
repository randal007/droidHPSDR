/*
 * p1_wrap.c — lets the server stop its side of the stream without sending
 * the radio a stop, without editing old_protocol.c: the linker sends its
 * sendto() calls here first (server/build.sh: -Wl,--wrap=sendto).
 *
 * When the radio's data stops coming, another program has usually taken the
 * radio (deskHPSDR's start sends it a stop, then starts its own stream). Our
 * stop would end that program's stream, so while droid_p1_hold_stop is set
 * the stop packet is dropped; upstream's stop does everything else as always.
 * An HL2 can't be asked who it is streaming to: its discovery answer says
 * "free" even while it streams (gateware 75, 2026-12-10).
 *
 * Every other call goes straight through, but for tx_buffer.c's change.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <stdatomic.h>
#include <sys/socket.h>
#include <sys/types.h>
#include "droid_app.h"

atomic_int droid_p1_hold_stop;

ssize_t __real_sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to, socklen_t tolen);

/* metis_start_stop(0) over UDP: 64 bytes, EF FE 04 00 */
ssize_t __wrap_sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to, socklen_t tolen) {
  const unsigned char *b = buf;
  if (len == 64 && b[0] == 0xEF && b[1] == 0xFE && b[2] == 0x04 && b[3] == 0x00 && atomic_load(&droid_p1_hold_stop))
    return (ssize_t)len;   /* as if sent */
  unsigned char copy[1032];
  return __real_sendto(fd, droid_tx_buffer(buf, len, copy), len, flags, to, tolen);   /* this PC itself on WiFi (tx_buffer.c); a bridge further on isn't seen */
}
