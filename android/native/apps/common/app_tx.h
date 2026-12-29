/*
 * app_tx.h — the apps' way to the transmitter: transmit.c, cat.c, midi_app.c, tci_app.c and radio_core.c call these,
 * and they go to each app's own transmitter (apps/ft8/ft8_tx.c, apps/js8/js8_key.cpp, apps/wspr/wspr_tx.c; the newer ones' is apps.c, Winlink's and APRS's apps/winlink/wl_radio.c). An app keys through transmit.c
 * like PTT, so Transmit enabled, the band edges, TX inhibit, the TX timeout and, on the remote server, the phone's
 * silence all apply. GPL v3 or later.
 */
#pragma once
#ifdef __cplusplus
extern "C" {
#endif

/* why it stopped or wouldn't start: transmit.c's TXR_* below 20, and these. In step with AppTx.kt */
enum { FTS_DONE = 20, FTS_NO_ANSWER, FTS_WATCHDOG, FTS_MODE, FTS_SPLIT, FTS_FILTER, FTS_MESSAGE, FTS_MOVED, FTS_SWR,
       FTS_OPERATOR, FTS_ENDED, FTS_NO_CALL, FTS_BUSY, FTS_TIME, FTS_CLOCK, FTS_DRIVE };

void app_tx_poll(void);          /* loop thread, every round */
void app_tx_end(int why);        /* loop thread: disarm (transmit.c is already back in receive, or about to be) */
void app_tx_stop(void);          /* radio_core.c's stop, back in receive */
void app_tx_operator(void);      /* loop thread: PTT, TUNE...: the radio is the operator's */
/* the apps' numbers, in step with AppDrive.kt */
enum { APP_FT8 = 1, APP_JS8, APP_WSPR, APP_PSK, APP_RTTY, APP_OLIVIA, APP_HELL, APP_JTTY, APP_SSTV, APP_WINLINK, APP_APRS, APP_NUMBERS };
int app_tx_which(void);          /* whose over goes out; 0 = none */
int app_tx_keyed(void);          /* an over is going out, or its MOX is on its way off */
int app_tx_mic(double *sample);  /* the protocol thread, each TX sample: 1 = an app's, not the microphone's */

/* for the apps, on the loop thread. why an over on these audio frequencies can't go out now; 0 = it can */
int app_tx_why_not(int low_hz, int high_hz);
int app_tx_why_not_in(int low_hz, int high_hz, int lsb);   /* lsb: LSB-D is right too */
long long app_heard_on(void);    /* the dial as it's heard (CTUN, RIT) */
#ifdef __cplusplus
}
#endif
