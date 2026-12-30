/* droid_verity.h — VerityRF's HF modem inside droidHPSDR (bridge/src/lib.rs). GPL v3 or later. */
#pragma once
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct dv dv;
typedef struct {
  int bandwidth, cmd_port;                /* 500, 2300, 2750; the data port is cmd_port + 1 */
  double ahead, lead, tail, max_key, amp;
  int (*ptt)(void *ctx, int on);          /* 0 = done */
  void *ctx;
  int kiss;                               /* packets without a link (APRS): 0 no; -1 yes, and no ports at all; else on that port too */
} dv_config;
dv *dv_start(const dv_config *c, char *err, size_t len);
void dv_feed(const dv *d, const float *x, size_t n);
void dv_retuned(const dv *d, int again);  /* another frequency: its noise is learnt afresh; again: the same move, when nothing of the old one comes in any more */
void dv_render(const dv *d, float *x, size_t n, double queued);
size_t dv_news(const dv *d, char *buf, size_t len);    /* the next line of what happened, its length; 0 = nothing. DV_LINE is enough */
size_t dv_state(const dv *d, char *buf, size_t len);   /* the line of how things are; both: bridge/src/lib.rs */
#define DV_LINE 1200
int dv_kiss(const dv *d, const unsigned char *x, size_t n);   /* a packet to send: KISS type, AX.25 frame. 0 = it can't be */
int dv_kiss_back(const dv *d);            /* take back what still waits for a clear channel; 0 = nothing, or it's going out */
void dv_abort(const dv *d);
void dv_stop(dv *d);
#ifdef __cplusplus
}
#endif
