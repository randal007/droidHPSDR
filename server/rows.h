/* rows.h — the waterfall's rows packed for UDP (rows.c). GPL v3 or later. */
#ifndef DROIDHPSDR_ROWS_H
#define DROIDHPSDR_ROWS_H
#include <stddef.h>
#include <stdint.h>

#define ROWS_MAX 8192          /* points in a row we send, at most */
#define ROWS_PER_PACKET 1024   /* points in one packet */
#define ROWS_HEADER 30
#define ROWS_PACKET_MAX 1240   /* under Tailscale's 1280 with the IP and UDP headers */

/* The view (a screen of `screen` analyzer points, its middle at mid Hz) plus half a screen each side,
 * thinned to `points` per screen (the highest of each group). Fills out[] (ROWS_MAX), its left edge and
 * Hz per point; returns its points. */
int rows_cut(const float *db, int width, double fmin, double hzpp, double mid, int screen, int points,
             float *out, double *ofmin, double *ohzpp);

/* Packs a row (dBm per point) into packets and hands each to send(). Returns the bytes sent, -1 on a
 * zlib error. kind: 'R' a waterfall row, 'T' a TX spectrum row (relative dB, 0 = full drive; only while
 * transmitting, numbered on its own). */
int rows_pack(char kind, uint32_t seq, const float *v, int n, double fmin, double hzpp,
              void (*send)(const uint8_t *pkt, size_t len, void *ctx), void *ctx);

#endif
