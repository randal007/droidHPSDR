/* droid_verity.h — VerityRF's HF modem inside droidHPSDR (bridge/src/lib.rs). GPL v3 or later. */
#pragma once
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct dv dv;
typedef struct {
  int bandwidth, cmd_port, status_port;   /* 500, 2300, 2750; the data port is cmd_port + 1; 0 = no readings */
  double ahead, lead, tail, max_key, amp;
  int (*ptt)(void *ctx, int on);          /* 0 = done */
  void *ctx;
} dv_config;
dv *dv_start(const dv_config *c, char *err, size_t len);
void dv_feed(const dv *d, const float *x, size_t n);
void dv_render(const dv *d, float *x, size_t n, double queued);
void dv_abort(const dv *d);
void dv_stop(dv *d);
#ifdef __cplusplus
}
#endif
