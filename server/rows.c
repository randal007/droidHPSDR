/*
 * rows.c — the waterfall's rows for the phone, packed for UDP (remote section 3, docs/REMOTE-PLAN.md).
 * The phone's side: RemoteEngine.kt (RowAssembler). A test reader: tools/remote-client.py.
 *
 * Each row the analyzer makes (display_bridge.c, the same rows the phone draws in Direct) is
 *   - cut to the view plus half a screen on each side (a screen: the analyzer's points across the
 *     phone's span, 2048), so a drag finds real data at once;
 *   - thinned to the quality's points per screen, keeping the highest point of each group, so no
 *     signal vanishes;
 *   - put in 1 dB steps, a byte each (dBm + 200, 0..255), each byte minus its left neighbour (mod 256),
 *     the first of each packet as it is;
 *   - split into packets of at most 1024 points, each zlib'd on its own: a lost packet loses only its
 *     piece of the row, and every packet stays under Tailscale's 1280 bytes.
 *
 * A packet, little-endian:
 *   0     'R' (a waterfall row) or 'T' (a TX spectrum row while transmitting: relative dB, 0 = full drive, the
 *         whole row thinned to the quality's points; numbered on its own)
 *   1     version (1)
 *   2-5   row number (counts up)
 *   6     this packet's number, 7  packets in the row
 *   8-9   first point of this packet, 10-11  its points, 12-13  points in the whole row
 *   14-21 double: Hz at the left edge of the row's point 0;  22-29 double: Hz per point
 *   30-   zlib (with its header): the packet's bytes
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <math.h>
#include <stdint.h>
#include <string.h>
#include <zlib.h>

#include "rows.h"

static void put16(uint8_t *p, unsigned v) { p[0] = (uint8_t)v; p[1] = (uint8_t)(v >> 8); }
static void put32(uint8_t *p, uint32_t v) { for (int i = 0; i < 4; i++) p[i] = (uint8_t)(v >> (8 * i)); }
static void put64d(uint8_t *p, double d) {
  uint64_t v;
  memcpy(&v, &d, 8);
  for (int i = 0; i < 8; i++) p[i] = (uint8_t)(v >> (8 * i));
}

int rows_cut(const float *db, int width, double fmin, double hzpp, double mid, int screen, int points,
             float *out, double *ofmin, double *ohzpp) {
  if (width <= 0 || screen <= 0 || points <= 0) return 0;
  int group = screen / points;
  if (group < 1) group = 1;
  int keep = screen * 2;   /* the screen plus half a screen each side */
  if (keep > width) keep = width;
  double at = (mid - fmin) / hzpp - keep / 2;
  int start = at < 0 ? 0 : at > width - keep ? width - keep : (int)at;
  int n = keep / group;
  if (n > ROWS_MAX) n = ROWS_MAX;
  for (int i = 0; i < n; i++) {
    const float *g = db + start + i * group;
    float m = g[0];
    for (int k = 1; k < group; k++) if (g[k] > m) m = g[k];
    out[i] = m;
  }
  *ofmin = fmin + start * hzpp;
  *ohzpp = hzpp * group;
  return n;
}

int rows_pack(char kind, uint32_t seq, const float *v, int n, double fmin, double hzpp,
              void (*send)(const uint8_t *pkt, size_t len, void *ctx), void *ctx) {
  if (n <= 0) return 0;
  int parts = (n + ROWS_PER_PACKET - 1) / ROWS_PER_PACKET;
  if (parts > 255) return 0;
  uint8_t raw[ROWS_PER_PACKET], pkt[ROWS_PACKET_MAX];
  size_t bytes = 0;
  for (int p = 0; p < parts; p++) {
    int first = p * ROWS_PER_PACKET, k = n - first < ROWS_PER_PACKET ? n - first : ROWS_PER_PACKET;
    int prev = 0;
    for (int i = 0; i < k; i++) {
      double d = v[first + i];
      int b = isfinite(d) ? (int)lrint(d) + 200 : 0;
      b = b < 0 ? 0 : b > 255 ? 255 : b;
      raw[i] = (uint8_t)(i ? b - prev : b);
      prev = b;
    }
    pkt[0] = (uint8_t)kind;
    pkt[1] = 1;
    put32(pkt + 2, seq);
    pkt[6] = (uint8_t)p;
    pkt[7] = (uint8_t)parts;
    put16(pkt + 8, (unsigned)first);
    put16(pkt + 10, (unsigned)k);
    put16(pkt + 12, (unsigned)n);
    put64d(pkt + 14, fmin);
    put64d(pkt + 22, hzpp);
    uLongf zl = sizeof pkt - ROWS_HEADER;
    if (compress2(pkt + ROWS_HEADER, &zl, raw, (uLong)k, 6) != Z_OK) return -1;
    send(pkt, ROWS_HEADER + zl, ctx);
    bytes += ROWS_HEADER + zl;
  }
  return (int)bytes;
}
