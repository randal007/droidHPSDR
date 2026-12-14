/*
 * link.h — the phone's connection to droidhpsdr-server (remote section 2, docs/REMOTE-PLAN.md).
 * The protocol is described at the top of link.c; the phone's side is RemoteEngine.kt.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#pragma once
#include <poll.h>
#include <stddef.h>
#include <stdint.h>

/* Changes whenever the messages change; the phone and the server must agree (RemoteEngine.kt PROTO). */
#define LINK_PROTO 3   /* 2: the phone's "here" (section 6); 3: signed lines and hi (7a) */
#define LINK_PORT 50100

/* The pairing key: made once, kept in <data>/pairing.key. new_key: make a new one (the old phone is
 * locked out). Fills key[17] with the 16 letters. 0 = done. */
int link_key(const char *data_dir, int new_key, char key[17], char *err, size_t n);

/* The code the phone scans to pair (B4): droidhpsdr:HOME[,TAILSCALE]:PORT:KEY; and showing it as a QR code
 * in the terminal (with the qrencode program; -1 when it isn't installed). */
void link_pair_code(int port, const char key[17], char *out, size_t n);
int link_show_qr(const char *code);

/* Listen on addr:port (addr "" = every address of this computer). 0 = done. */
int link_init(const char *addr, int port, const char key[17], char *err, size_t n);

/* The sockets to wait on (at most LINK_FDS), then link_io() with what ppoll() found. */
#define LINK_FDS 4
int link_fds(struct pollfd *p);
void link_io(const struct pollfd *p, int n);

/* Often (every 50 ms or so): sends the status, the lists, pings; notices a phone that went quiet. */
void link_tick(double now);

/* Receive only (server.conf receive_only, on unless set to 0): the phone can't switch "Transmit enabled" on. */
extern int link_receive_only;

/* A phone is connected and its key checked. */
int link_phone(void);

/* audio_net.c: one sound packet to the phone (any thread) */
void link_audio_send(const uint8_t *pkt, size_t len);

/* ---- what the link asks of server/main.c ---- */
enum { RADIO_STOPPED, RADIO_STARTING, RADIO_RUNNING, RADIO_WAITING, RADIO_ERROR };
void server_want(int on);                  /* the phone's start / stop (and a phone gone: stop) */
int server_radio_state(char *text, size_t n);   /* RADIO_*, and the words for it */
int server_starting(void);
int server_pixels(void);                   /* the analyzer's points across the phone's screen */                 /* the radio is starting: its tables are being filled */
void server_say(const char *fmt, ...);
