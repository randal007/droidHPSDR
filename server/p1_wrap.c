/*
 * p1_wrap.c — the server's watch on upstream's Protocol 1 socket, without
 * editing old_protocol.c: the linker sends its recvfrom() and sendto() calls
 * here first (server/build.sh: -Wl,--wrap=recvfrom,--wrap=sendto).
 *
 *   - Each of the radio's data packets that arrives is counted
 *     (droid_p1_data_packets), so radio_core.c can tell whether the radio
 *     still streams to us or to another program.
 *   - While droid_p1_hold_stop is set, the stop packet is not sent: another
 *     program has the radio, and the stop would end its stream. Upstream's
 *     stop does everything else as always.
 *
 * Every other call goes straight through. UDP only: over TCP (an HL2 doesn't
 * use it) the radio's data arrives in pieces and isn't counted.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <stdatomic.h>
#include <sys/socket.h>
#include <sys/types.h>

#include "droid_app.h"

ssize_t __real_recvfrom(int fd, void *buf, size_t len, int flags, struct sockaddr *from, socklen_t *fromlen);
ssize_t __real_sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to, socklen_t tolen);

/* old_protocol.c's packets: 1032 bytes, EF FE 01 then the end point (6: the radio's data) */
ssize_t __wrap_recvfrom(int fd, void *buf, size_t len, int flags, struct sockaddr *from, socklen_t *fromlen) {
  ssize_t n = __real_recvfrom(fd, buf, len, flags, from, fromlen);
  const unsigned char *b = buf;
  if (n == 1032 && b[0] == 0xEF && b[1] == 0xFE && b[2] == 0x01 && b[3] == 0x06)
    atomic_fetch_add(&droid_p1_data_packets, 1);
  return n;
}

/* metis_start_stop(0) over UDP: 64 bytes, EF FE 04 00 (over TCP the data isn't counted, so its
 * 1032-byte stop is never held back) */
ssize_t __wrap_sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to, socklen_t tolen) {
  const unsigned char *b = buf;
  if (len == 64 && b[0] == 0xEF && b[1] == 0xFE && b[2] == 0x04 && b[3] == 0x00 && atomic_load(&droid_p1_hold_stop))
    return (ssize_t)len;   /* as if sent */
  return __real_sendto(fd, buf, len, flags, to, tolen);
}
