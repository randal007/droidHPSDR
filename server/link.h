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
#define LINK_PROTO 23

/* the mic the connected phone picked: 1 its own (by the network, the default), 0 the HL2+ jack (link 8) */
int link_phone_mic(void);
/* server.conf ft8_test: the FT8 app stays on (main.c) */
extern int link_ft8_keep;   /* 2: the phone's "here" (section 6); 3: signed lines and hi (7a); 4: TX spectrum rows; 5: hl2set; 6: serverLog; 7: psDisp (PureSignal in Remote); 8: the HL2+ jack; 9: the FT8 app (ft8, ft8s, awf); 10: FT8 transmit; 11: the JS8 app (js8); 12: the WSPR app (wspr) and its narrow waterfall rows; 13: every newer app (appOn, appCmd, app); 14-16: CLAUDE.md; 17: psDisp whole (ps_frame.c); 19: an app's own drive and TUNE (TX_APP_DRIVE, TX_APP_TUNE); 23: a CW keyer's presses with their times ('K' packets, key_net.h) */
#define LINK_PORT 50100

/* The pairing key: made once, kept in <data>/pairing.key. new_key: make a new one (the old phone is
 * locked out). Fills key[17] with the 16 letters. 0 = done. */
int link_key(const char *data_dir, int new_key, char key[17], char *err, size_t n);

/* The code the phone scans to pair (B4): droidhpsdr:HOME[,TAILSCALE]:PORT:KEY; and showing it as a QR code
 * in the terminal (with the qrencode program; -1 when it isn't installed). */
void link_pair_code(int port, const char key[17], char *out, size_t n);
int link_show_qr(const char *code);
/* This computer's home (first private) and Tailscale addresses; "" when it has none. */
void link_addresses(char home[64], char away[64]);
/* A new pairing key from now on: the phone connected (with the old one) is let go. */
void link_set_key(const char key[17]);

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
/* For the settings page (web.c): the phone (1) or none (0); sent_bytes counts either way. */
typedef struct {
  char name[64], since[16], addr[64];
  int tailscale, rtt_ms;                 /* rtt: the kernel's estimate for the TCP connection, -1 unknown */
  unsigned long long sent_bytes;         /* to the phone since the start, TCP and UDP */
} link_info;
int link_phone_info(link_info *i);

/* audio_net.c: one sound packet to the phone (any thread) */
void link_audio_send(const uint8_t *pkt, size_t len);

/* ---- what the link asks of server/main.c ---- */
enum { RADIO_STOPPED, RADIO_STARTING, RADIO_RUNNING, RADIO_WAITING, RADIO_ERROR };
void server_want(int on);                  /* the phone's start / stop (and a phone gone: stop) */
int server_radio_state(char *text, size_t n);   /* RADIO_*, and the words for it */
int server_starting(void);
int server_pixels(void);                   /* the analyzer's points across the phone's screen */                 /* the radio is starting: its tables are being filled */
void server_say(const char *fmt, ...);
