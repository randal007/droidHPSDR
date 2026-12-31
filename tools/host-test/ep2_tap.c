/* The transmit signal as the radio gets it, for a test (LD_PRELOAD): every EP2 packet a program sends to port 1024 goes into
 * $EP2_TAP: a double (CLOCK_MONOTONIC s), then for its 126 samples (48 kHz) MOX, 0, I (int16, little-endian). 512 bytes each. GPL v3 or later. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <netinet/in.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>

static void tap(const void *buf, size_t len) {
  static FILE *f;
  const unsigned char *b = buf;
  if (len != 1032 || b[0] != 0xEF || b[1] != 0xFE || b[2] != 1 || b[3] != 2) return;
  if (!f && !(f = fopen(getenv("EP2_TAP"), "wb"))) return;
  unsigned char o[8 + 126 * 4] = {0};
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  double s = t.tv_sec + t.tv_nsec / 1e9;
  memcpy(o, &s, 8);
  for (int k = 0; k < 126; k++) {
    int h = 8 + 512 * (k / 63), at = h + 8 + 8 * (k % 63);
    o[8 + 4 * k] = b[h + 3] & 1;
    o[8 + 4 * k + 2] = b[at + 5];
    o[8 + 4 * k + 3] = b[at + 4];
  }
  fwrite(o, sizeof o, 1, f);
  fflush(f);
}
ssize_t sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to, socklen_t tolen) {
  static ssize_t (*real)(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
  if (!real) real = dlsym(RTLD_NEXT, "sendto");
  if (getenv("EP2_TAP")) tap(buf, len);
  return real(fd, buf, len, flags, to, tolen);
}
ssize_t __sendto_chk(int fd, const void *buf, size_t len, size_t bl, int flags, const struct sockaddr *to, socklen_t tolen) { return sendto(fd, buf, len, flags, to, tolen); }
