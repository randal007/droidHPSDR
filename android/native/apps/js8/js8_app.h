/*
 * js8_app.h — the JS8 app (docs/APPS-PLAN.md): OpenX6100's JS8 (third_party/openx6100-js8 and js8core, kept as they
 * came) run from here: the receiver's sound decoded at every speed, messages, stations, automatic replies and
 * heartbeats, the inbox, the history, and transmit through transmit.c. On the phone in Direct, on the server in Remote;
 * the screen (Js8.kt) gives commands and takes events, both as text.
 *
 * Nothing transmits because the app opens: AUTO, HB, HB ACK and auto CQ are off then, and only a command starts them.
 * GPL v3 or later.
 */
#pragma once
#ifdef __cplusplus
extern "C" {
#endif

/* where its files go (inbox, history, held messages, FFT plans): before the first droid_js8_on(1) */
void droid_js8_dir(const char *dir);
/* listening on or off. Off: what's being sent stops, everything automatic is switched off */
void droid_js8_on(int v);
/* one command: words separated by tabs (js8_app.cpp, command()) */
void droid_js8_cmd(const char *cmd);
/* the events since the last call, one to a line, fields separated by tabs (js8_app.cpp's list): malloc'd, NULL = none */
char *droid_js8_take(void);

/* the radio's side, all through apps/common/app_tx.c, as ft8_tx.h's */
void droid_js8_tx_poll(void);
void droid_js8_tx_end(int why);
void droid_js8_tx_stop(void);
void droid_js8_operator(void);
int droid_js8_keyed(void);
int droid_js8_mic(double *sample);
#ifdef __cplusplus
}
#endif
