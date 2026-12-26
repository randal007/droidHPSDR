/*
 * apps.h — the frame the newer apps are built in (docs/APPS-PLAN.md): PSK31, RTTY, Olivia, JTTY, SSTV, WeFax, NAVTEX, DSC, the CW
 * reader, the Recorder. One is open at a time. Everything an app does (open, commands, the receiver's sound, the sound it sends)
 * runs on one thread here, so an app needs no locks and may take its time: 20 s of sound wait for it. FT8, JS8 and
 * WSPR came first and have their own.
 *
 * The screen (Kotlin) says droid_app_on / droid_app_cmd and takes the app's lines with droid_app_take, all text, words
 * separated by tabs: on the phone in Direct, over the link in Remote (link.c "appOn", "appCmd", "app"). Nothing transmits
 * because an app opens. GPL v3 or later.
 */
#pragma once
#ifdef __cplusplus
extern "C" {
#endif

typedef struct droid_app {
  const char *id;                                               /* the screen's name for it: "psk" */
  void (*open)(void);
  void (*close)(void);
  void (*cmd)(int n, char **w);                                 /* n words, w[0] the command; w[n] and on are "" (up to 16) */
  void (*audio)(const float *x, int n, double t0, int fresh);   /* 12 kHz; t0: UTC seconds of x[0]; fresh: a new start (app_tap.h) */
  void (*tick)(void);                                           /* every 100 ms or so */
  /* what it sends; NULL: it only listens. The next n samples at 48 kHz, -1..1, into x; returns how many: fewer = that's all.
   * Called about half a second ahead of the air. */
  int (*tx)(float *x, int n);
  void (*tx_end)(int why);                                      /* back in receive: FTS_DONE, or why (app_tx.h) */
  int lsb;                                                      /* 1: it may be sent in LSB-D too (SSTV below 10 MHz); 0: USB-D only */
} droid_app;

/* ---- for the screen (any thread) ---- */
void droid_app_on(const char *id, int on);     /* on: closes another; id NULL and 0: closes whichever is open */
void droid_app_cmd(const char *id, const char *cmd);
char *droid_app_take(const char *id);          /* its lines since the last call, malloc'd; NULL = none */
char *droid_app_take_any(char id[16]);         /* the same, of whichever app has some, and its name (link.c) */

/* ---- for an app, on its thread ---- */
void app_say(const char *fmt, ...) __attribute__((format(printf, 1, 2)));   /* one line, without its \n */
void app_say_long(const char *head, const char *text);                      /* head, then text of any length, one line */
/* Transmit what tx() gives, on these audio frequencies; secs: how long at most, if known (the TX timeout), 0 = not. When it can't
 * start or when it's over, tx_end() says so. 0 = one is going out already. */
int app_send(int low_hz, int high_hz, double secs);
void app_send_cut(void);                       /* back to receive now; tx_end(FTS_DONE) follows */
int app_sending(void);                         /* from app_send() until tx_end() */
int app_on_air(void);                          /* ... and it's keyed */

/* the frame's side of app_tx.c */
void apps_tx_poll(void);
void apps_tx_end(int why);
void apps_tx_stop(void);
void apps_operator(void);
int apps_keyed(void);
int apps_which(void);            /* the last over's app: app_tx.h's numbers */
int apps_mic(double *sample);
#ifdef __cplusplus
}
#endif
