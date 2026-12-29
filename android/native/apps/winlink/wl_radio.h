/*
 * wl_radio.h: Winlink's modem (VerityRF, bridge/) and this radio: what the receiver hears goes to it, what it sends goes out.
 *
 * It has a way of its own, not the apps' (common/apps.h), because it answers the other station within a tenth of a second:
 *  - Hearing: the receiver's I and Q before WDSP (apps/finder/finder_app.c hands them on), made into USB sound here. So the
 *    volume, AGC, noise reduction and the filter on the screen don't touch it; AGC would hide a signal's start from the modem,
 *    which goes by the level.
 *  - Sending: the modem is asked for each next 64 samples, and keys through transmit.c like the apps: Transmit enabled, band edges,
 *    TX inhibit, the TX timeout, SWR and the remote link's watch all hold.
 * Nothing goes out unless wl_may_send(1) was said: what it's asked by its ports, or a station calling, isn't enough.
 * GPL v3 or later.
 */
#pragma once
#ifdef __cplusplus
extern "C" {
#endif

#define WL_CMD_PORT 8410                       /* VARA's commands, and the data at + 1, on this machine only (VARA's own are 8300) */

/* the app's thread */
int wl_start(int packets, char *err, int len); /* 1 = it's there. packets: for APRS (apps/aprs): no links, no ports, 500 Hz */
int wl_packet(const unsigned char *x, int n);  /* one to send; 0 = it can't be */
int wl_packet_back(void);                      /* the one that waits for a clear channel isn't to go; 0 = none, or it's going out */
unsigned wl_overs(void);                       /* how often it has been on the air */
int wl_for_packets(void);
void wl_stop(void);                            /* lets go of the transmitter first */
void wl_may_send(int on);
void wl_width(int hz);                         /* 500, 2300, 2750: only so much of the band is heard */
void wl_abort(void);                           /* the link ends now, without a goodbye */
int wl_news(char *line, int len);              /* the modem's lines, for the screen (droid_verity.h); 0 = no more */
int wl_state(char *line, int len);
int wl_trouble(void);                          /* why it couldn't send, or was stopped, since the last time asked (app_tx.h); 0 = nothing */

/* finder_app.c; the receiver's thread */
struct _receiver;
void droid_wl_iq(struct _receiver *rx, const double *iq, unsigned frames, double hz);

/* app_tx.c */
void droid_wl_tx_poll(void);
void droid_wl_tx_end(int why);
void droid_wl_tx_stop(void);
void droid_wl_operator(void);
int droid_wl_keyed(void);
void droid_wl_narrow(int on);                  /* the loop: APRS's TX filter, for its TUNE too (transmit.c) */
int droid_wl_mic(double *sample);
#ifdef __cplusplus
}
#endif
