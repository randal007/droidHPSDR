/*
 * tx_buffer.c: how much transmit signal the HL2 keeps in store when it isn't on a cable.
 *
 * old_protocol.c asks the HL2 for 40 ms of it, and in CW for 12, so that keying feels quick (hl2_tx_latency_ms). WiFi hands packets
 * over in bursts, with pauses of 10 to 50 ms: in CW the store ran dry, the signal broke off and the relays chattered (GitHub issue 1,
 * 2026-12-26). So without a wired link CW gets the 40 ms the other modes have. Not more: the HL2 holds about 75, and after a pause
 * what was held up arrives at once and needs the room above. The price: a CW signal 28 ms later than on a cable.
 *
 * The packets are changed on their way out, old_protocol.c stays as it is: the linker sends its sendto() here (__sendto_chk is
 * the fortified one). The server has its own way out (server/p1_wrap.c), which asks droid_tx_buffer() too.
 * GPL v3 or later.
 */
#include <stdatomic.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/types.h>

#include "droid_app.h"

#define WIFI_MS 40

/* buf, or copy with the longer time in it. EP2 to the radio: EF FE 01 02, the number, two times 7F 7F 7F C0..C4 and samples */
const void *droid_tx_buffer(const void *buf, size_t len, unsigned char copy[1032]) {
  const unsigned char *b = buf;
  if (len != 1032 || b[0] != 0xEF || b[1] != 0xFE || b[2] != 1 || b[3] != 2 || droid_ps_link_ok()) return buf;
  const void *r = buf;
  for (int f = 0; f < 2; f++) {
    int c0 = 8 + 512 * f + 3;
    if ((b[c0] & 0xFE) != 0x2E || b[c0 + 4] >= WIFI_MS) continue;
    if (r == buf) { memcpy(copy, buf, 1032); r = copy; }
    copy[c0 + 4] = WIFI_MS;
  }
  if (r != buf) {
    static atomic_int said;
    if (!atomic_exchange(&said, 1)) droid_log("CW over WiFi: %d ms of TX buffer in the radio instead of %d", WIFI_MS, b[8 + 3 + 4] < WIFI_MS && (b[8 + 3] & 0xFE) == 0x2E ? b[8 + 3 + 4] : b[520 + 3 + 4]);
  }
  return r;
}

ssize_t __real_sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to, socklen_t tolen) __attribute__((weak));
ssize_t __real___sendto_chk(int fd, const void *buf, size_t len, size_t buflen, int flags, const struct sockaddr *to, socklen_t tolen) __attribute__((weak));

__attribute__((weak)) ssize_t __wrap_sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to, socklen_t tolen) {
  unsigned char copy[1032];
  return __real_sendto(fd, droid_tx_buffer(buf, len, copy), len, flags, to, tolen);
}
__attribute__((weak)) ssize_t __wrap___sendto_chk(int fd, const void *buf, size_t len, size_t buflen, int flags, const struct sockaddr *to, socklen_t tolen) {
  unsigned char copy[1032];
  const void *b = droid_tx_buffer(buf, len, copy);
  return __real___sendto_chk(fd, b, len, b == buf ? buflen : sizeof copy, flags, to, tolen);
}
