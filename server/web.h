/*
 * web.h — the server's settings page (remote section 8): web.c, page.html.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#pragma once
#include <poll.h>
#include <stddef.h>

/* Listen on 127.0.0.1:port (the phone's port + 1). key: the pairing key shown (kept, not copied). 0 = done. */
int web_init(int port, const char *key, char *err, size_t n);
void web_set_key(const char *key);
int web_listening(void);
/* the sockets to wait on (at most WEB_FDS: the listener and the clients), then web_io() with what ppoll() found */
#define WEB_CLIENTS 16   /* browsers open spare connections ahead and say nothing on them: STOP must still get in */
#define WEB_FDS (1 + WEB_CLIENTS)
int web_fds(struct pollfd *p);
void web_io(const struct pollfd *p, int n);
/* often (the main loop): on-air edges for "What happened", slow browsers */
void web_tick(void);
/* a line for "What happened" (main thread) */
void web_event(const char *fmt, ...) __attribute__((format(printf, 1, 2)));

/* ---- what the page asks of server/main.c ---- */
const char *server_version(void);           /* main.c: "1.0-alpha1 (commit)" */
int web_server_port(void);                  /* where phones connect */
void server_radio_ip(char *out, size_t n);  /* the HL2's address: server.conf's, or the one found; "" none yet */
int server_setting(const char *key, int value, char *err, size_t n);
void server_hl2_keep(int field, double v);   /* main.c: an HL2 setting from the phone, into server.conf */   /* applied and saved; 0 = done */
int server_new_key(char *err, size_t n);                               /* the old phone let go; 0 = done */
