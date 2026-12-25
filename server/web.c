/*
 * web.c — the server's settings page (remote section 8, docs/REMOTE-PLAN.md; Randal's pick D, 2026-12-14).
 * The page itself: server/page.html, built into the program.
 *
 * A small web server inside the server's own loop (no thread), on 127.0.0.1 only: a phone, lost or not, can't
 * reach it. Port: the phone's port + 1 (50101). Another web page open in the same browser can send requests to
 * 127.0.0.1 too, so:
 *   - every request but the page itself carries the token written into the page at each start ("X-Token"
 *     header; the QR code's ?t=); a page from elsewhere can't read ours, so it can't know it, and a custom header
 *     from another origin needs a preflight we never answer;
 *   - the Host header must be 127.0.0.1:<port> or localhost:<port> (a name that someone's DNS points at
 *     127.0.0.1 is refused);
 *   - the page can't be put inside a frame on another page (frame-ancestors 'none').
 *
 *   GET /                the page
 *   GET /state           JSON, polled twice a second: the radio, the phone, the HL2, the settings, what happened
 *   GET /qr.svg?t=<tok>  the pairing QR code (the qrencode program), made again when the key or addresses change
 *   POST /do             one action as the body: "stop" (back to receive, Transmit enabled off);
 *                        "set receive_only|max_drive|tx_time_limit|stay_awake <n>" (applied, saved in server.conf);
 *                        "set autostart <0|1>" (the systemd user service, computer.c);
 *                        "new_key" (the phone paired with the old one is let go)
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#include <arpa/inet.h>
#include <netinet/in.h>
#include <openssl/rand.h>
#include <gtk/gtk.h>

#include "mode.h"

#include "droid_app.h"
#include "engine_text.h"
#include "link.h"
#include "web.h"
#include "computer.h"

/* the page, built in (build.sh compiles from the repo's top folder) */
__asm__(".section .rodata\n.global web_page_html\nweb_page_html:\n.incbin \"server/page.html\"\n.byte 0\n.previous");
extern const char web_page_html[];

#define CLIENTS WEB_CLIENTS   /* web_fds() fills 1 + CLIENTS: main.c's array is WEB_FDS long (code review) */
_Static_assert(1 + CLIENTS <= WEB_FDS, "main.c's pollfd array must hold the page's sockets");
typedef struct {
  int fd;
  double opened;
  char in[4096];
  size_t used;
} client;

static client cl[CLIENTS];
static int listen_fd = -1;
static int web_port;
static char token[33];

static double mono(void) {
  struct timespec ts;
  clock_gettime(CLOCK_MONOTONIC, &ts);
  return ts.tv_sec + ts.tv_nsec / 1e9;
}

/* ---- what happened ---- */

#define EVENTS 40
static char events[EVENTS][160];
static int ev_n;   /* events written in all; the last min(ev_n, EVENTS) are kept */

void web_event(const char *fmt, ...) {
  char *e = events[ev_n % EVENTS];
  time_t t = time(NULL);
  struct tm tm;
  localtime_r(&t, &tm);
  int k = (int)strftime(e, 8, "%H:%M ", &tm);
  va_list ap;
  va_start(ap, fmt);
  vsnprintf(e + k, sizeof events[0] - (size_t)k, fmt, ap);
  va_end(ap);
  ev_n++;
}

/* on the air: "On the air" when it starts, "Over, 38 s" when it ends (web_tick) */
static int was_on_air;
static double on_air_at;

void web_tick(void) {
  double t = mono();
  static double last;
  if (t - last < 0.1) return;   /* the main loop comes every 20 ms or sooner: 10 times a second is plenty */
  last = t;
  int on = droid_tx_on_air();
  if (on && !was_on_air) on_air_at = t;
  if (!on && was_on_air) {
    int s = (int)(t - on_air_at + 0.5);
    if (s >= 60) web_event("Over, %d min %d s", s / 60, s % 60);
    else web_event("Over, %d s", s);
  }
  was_on_air = on;
  static double timeouts = -1;   /* transmit.c's count of transmissions the time limit ended */
  double tx[TX_COUNT];
  droid_tx_get(tx);
  if (timeouts >= 0 && tx[TXS_TIMEOUTS] > timeouts) web_event("Back to receive: the time limit (%d s)", (int)tx[TX_TIMEOUT]);
  timeouts = tx[TXS_TIMEOUTS];
  for (int i = 0; i < CLIENTS; i++)   /* a browser that opened and said nothing */
    if (cl[i].fd >= 0 && t - cl[i].opened > 5) { close(cl[i].fd); cl[i].fd = -1; }
}

/* ---- the QR code ---- */

static char qr_code[200];   /* the pairing code it was made for */
static char *qr_svg;
static const char *key_now;

static void qr_make(void) {
  char code[200];
  link_pair_code(web_server_port(), key_now, code, sizeof code);
  if (qr_svg && !strcmp(code, qr_code)) return;
  free(qr_svg);
  qr_svg = NULL;
  snprintf(qr_code, sizeof qr_code, "%s", code);
  int p[2];
  if (pipe(p) != 0) return;
  pid_t pid = fork();
  if (pid == 0) {
    dup2(p[1], 1);
    close(p[0]);
    close(p[1]);
    execlp("qrencode", "qrencode", "-t", "SVG", "-m", "1", "--svg-path", "-o", "-", code, (char *)NULL);
    _exit(127);
  }
  close(p[1]);
  size_t cap = 65536, n = 0;
  char *b = malloc(cap);
  ssize_t r;
  while (b && pid > 0 && n < cap - 1 && (r = read(p[0], b + n, cap - 1 - n)) > 0) n += (size_t)r;
  close(p[0]);
  int st = 0;
  if (pid > 0) waitpid(pid, &st, 0);
  if (b && pid > 0 && WIFEXITED(st) && WEXITSTATUS(st) == 0 && n > 0) { b[n] = 0; qr_svg = b; }
  else free(b);
}

/* ---- the state, as JSON ---- */

typedef struct { char *b; size_t n, cap; } buf;
static void add(buf *o, const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int k = vsnprintf(NULL, 0, fmt, ap);
  va_end(ap);
  if (k < 0) return;
  if (o->n + (size_t)k + 1 > o->cap) {
    size_t cap = o->cap ? o->cap : 4096;
    while (cap < o->n + (size_t)k + 1) cap *= 2;
    char *nb = realloc(o->b, cap);
    if (!nb) return;
    o->b = nb;
    o->cap = cap;
  }
  va_start(ap, fmt);
  vsnprintf(o->b + o->n, o->cap - o->n, fmt, ap);
  va_end(ap);
  o->n += (size_t)k;
}
static void add_str(buf *o, const char *s) {   /* a JSON string */
  add(o, "\"");
  for (; *s; s++) {
    unsigned char c = (unsigned char)*s;
    if (c == '"' || c == '\\') add(o, "\\%c", c);
    else if (c < 0x20) add(o, "\\u%04x", c);
    else add(o, "%c", c);
  }
  add(o, "\"");
}

static unsigned long long rate_bytes;
static double rate_at, rate_kbps;

static void state_json(buf *o) {
  char rtext[256];
  int rs = server_radio_state(rtext, sizeof rtext);
  droid_status s;
  droid_get_status(&s);
  double tx[TX_COUNT];
  droid_tx_get(tx);
  add(o, "{\"version\":");
  add_str(o, server_version());
  add(o, ",\"radio\":%d,\"radio_text\":", rs);
  add_str(o, rtext);
  add(o, ",\"running\":%d,\"freq\":%lld,\"mode\":", s.running, (long long)s.freq);
  add_str(o, s.mode >= 0 && s.mode < MODES ? mode_string[s.mode] : "");
  add(o, ",\"on_air\":%d,\"tx_secs\":%d,\"fwd\":%.1f,\"tx_enabled\":%d", droid_tx_on_air(), (int)tx[TXS_SECONDS],
      tx[TXS_FWD], (int)tx[TX_ENABLED]);

  link_info li;
  int phone = link_phone_info(&li);
  double t = mono();
  if (rate_at == 0 || li.sent_bytes < rate_bytes) { rate_at = t; rate_bytes = li.sent_bytes; }
  else if (t - rate_at >= 1) {
    rate_kbps = (li.sent_bytes - rate_bytes) * 8 / 1000.0 / (t - rate_at);
    rate_at = t;
    rate_bytes = li.sent_bytes;
  }
  add(o, ",\"phone\":");
  if (!phone) add(o, "null");
  else {
    char *sp = strrchr(li.name, ' ');   /* the phone puts an id of its own after its model: not for people */
    if (sp && sp != li.name) *sp = 0;
    add(o, "{\"name\":");
    add_str(o, li.name);
    add(o, ",\"since\":");
    add_str(o, li.since);
    add(o, ",\"addr\":");
    add_str(o, li.addr);
    add(o, ",\"tailscale\":%d,\"rtt_ms\":%d,\"kbps\":%.0f}", li.tailscale, li.rtt_ms, rate_kbps);
  }

  char hl2[256], ip[64];
  droid_text_hl2info(hl2, sizeof hl2);   /* iob|pico|lpf|gateware */
  server_radio_ip(ip, sizeof ip);
  double nc[NC_COUNT];
  droid_netcheck_get(nc);
  add(o, ",\"hl2\":{\"ip\":");
  add_str(o, ip);
  add(o, ",\"iob\":%d,\"have\":%d,\"stall\":%d,\"lost\":%d,\"gap_ms\":%d}", atoi(hl2), (int)nc[NC_R_HAVE],
      (int)nc[NC_R_STALL], (int)nc[NC_R_LOST], (int)nc[NC_R_GAP]);

  char home[64], away[64];
  link_addresses(home, away);
  add(o, ",\"receive_only\":%d,\"max_drive\":%d,\"tx_time_limit\":%d,\"speaker_muted\":%d,\"port\":%d,\"key\":",
      link_receive_only, atomic_load(&droid_drive_cap), atomic_load(&droid_tx_time_cap),
      atomic_load(&droid_speaker_mute), web_server_port());
  add_str(o, key_now ? key_now : "");
  add(o, ",\"autostart\":%d,\"stay_awake\":%d,\"awake_held\":%d", computer_autostart(), computer_stay_awake,
      computer_awake_held());
  add(o, ",\"home\":");
  add_str(o, home);
  add(o, ",\"away\":");
  add_str(o, away);
  add(o, ",\"events\":[");
  int first = ev_n > EVENTS ? ev_n - EVENTS : 0;
  for (int i = ev_n - 1; i >= first; i--) {   /* newest first */
    if (i != ev_n - 1) add(o, ",");
    add_str(o, events[i % EVENTS]);
  }
  add(o, "]}");
}

/* ---- HTTP ---- */

static void reply(int fd, int code, const char *type, const char *body, size_t n) {
  const char *what = code == 200 ? "OK" : code == 403 ? "Forbidden" : code == 404 ? "Not Found" : "Bad Request";
  char h[512];
  int k = snprintf(h, sizeof h,
                   "HTTP/1.1 %d %s\r\nContent-Type: %s\r\nContent-Length: %zu\r\nCache-Control: no-store\r\n"
                   "Content-Security-Policy: frame-ancestors 'none'\r\nX-Frame-Options: DENY\r\n"
                   "X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
                   code, what, type, n);
  /* a local socket: write it all, waiting at most a second */
  const char *parts[2] = { h, body };
  size_t lens[2] = { (size_t)k, n };
  double until = mono() + 1;
  for (int p = 0; p < 2; p++)
    for (size_t off = 0; off < lens[p];) {
      ssize_t w = send(fd, parts[p] + off, lens[p] - off, MSG_NOSIGNAL);
      if (w > 0) { off += (size_t)w; continue; }
      if (w < 0 && errno != EAGAIN && errno != EINTR) return;
      if (mono() > until) return;
      struct pollfd q = { fd, POLLOUT, 0 };
      poll(&q, 1, 100);
    }
}
static void reply_text(int fd, int code, const char *text) { reply(fd, code, "text/plain; charset=utf-8", text, strlen(text)); }

/* a header's value (case ignored), "" when it isn't there */
static void header(const char *req, const char *name, char *out, size_t n) {
  out[0] = 0;
  size_t ln = strlen(name);
  for (const char *l = strstr(req, "\r\n"); l && l[2] != '\r'; l = strstr(l + 2, "\r\n")) {
    const char *h = l + 2;
    if (strncasecmp(h, name, ln) == 0 && h[ln] == ':') {
      h += ln + 1;
      while (*h == ' ') h++;
      size_t k = strcspn(h, "\r\n");
      if (k >= n) k = n - 1;
      memcpy(out, h, k);
      out[k] = 0;
      return;
    }
  }
}

static void action(int fd, const char *body) {
  if (!strcmp(body, "stop")) {
    int was = droid_tx_on_air();
    droid_tx_set(TX_ENABLED, 0);   /* off now, and back to receive on the loop thread (transmit.c) */
    web_event("STOP TRANSMIT pressed%s: Transmit enabled is off", was ? " on the air" : "");
    server_say("the settings page: STOP TRANSMIT (Transmit enabled off)");
    reply_text(fd, 200, "ok");
    return;
  }
  char k[32];
  int v;
  char err[600] = "";
  if (sscanf(body, "set %31s %d", k, &v) == 2) {
    if (server_setting(k, v, err, sizeof err) != 0) { reply_text(fd, 400, err); return; }
    reply_text(fd, 200, "ok");
    return;
  }
  if (!strcmp(body, "new_key")) {
    if (server_new_key(err, sizeof err) != 0) { reply_text(fd, 400, err); return; }
    reply_text(fd, 200, "ok");
    return;
  }
  reply_text(fd, 400, "unknown action");
}

/* the whole request (headers, and for POST its body): answer it; the caller closes */
static void handle(int fd, const char *req, const char *body) {
  char method[8] = "", path[256] = "";
  sscanf(req, "%7s %255s", method, path);
  char host[128], want1[64], want2[64];
  header(req, "Host", host, sizeof host);
  snprintf(want1, sizeof want1, "127.0.0.1:%d", web_port);
  snprintf(want2, sizeof want2, "localhost:%d", web_port);
  if (strcasecmp(host, want1) && strcasecmp(host, want2)) {
    reply_text(fd, 403, "Open it as http://127.0.0.1:<port>/ on the server's own computer.\n");
    return;
  }
  if (!strcmp(method, "GET") && !strcmp(path, "/")) {
    /* the token goes into the page where it says @TOKEN@ */
    const char *at = strstr(web_page_html, "@TOKEN@");
    size_t n = strlen(web_page_html);
    char *p = malloc(n + 40);
    if (!p || !at) { free(p); reply_text(fd, 400, "no page"); return; }
    size_t pre = (size_t)(at - web_page_html);
    memcpy(p, web_page_html, pre);
    memcpy(p + pre, token, 32);
    strcpy(p + pre + 32, at + 7);
    reply(fd, 200, "text/html; charset=utf-8", p, strlen(p));
    free(p);
    return;
  }
  char tok[64];
  header(req, "X-Token", tok, sizeof tok);
  const char *q = strstr(path, "?t=");
  if (q && !tok[0]) snprintf(tok, sizeof tok, "%.32s", q + 3);
  if (strcmp(tok, token)) { reply_text(fd, 403, "The page is out of date: open it again.\n"); return; }
  if (!strcmp(method, "GET") && !strcmp(path, "/state")) {
    buf o = { 0 };
    state_json(&o);
    reply(fd, 200, "application/json", o.b ? o.b : "{}", o.b ? o.n : 2);
    free(o.b);
  } else if (!strcmp(method, "GET") && !strncmp(path, "/qr.svg", 7)) {
    qr_make();
    if (qr_svg) reply(fd, 200, "image/svg+xml", qr_svg, strlen(qr_svg));
    else reply_text(fd, 404, "no QR code: install the qrencode program");
  } else if (!strcmp(method, "POST") && !strcmp(path, "/do")) {
    action(fd, body);
  } else {
    reply_text(fd, 404, "not here");
  }
}

static void readable(client *c) {
  ssize_t r = recv(c->fd, c->in + c->used, sizeof c->in - 1 - c->used, 0);
  if (r <= 0) { close(c->fd); c->fd = -1; return; }
  c->used += (size_t)r;
  c->in[c->used] = 0;
  char *end = strstr(c->in, "\r\n\r\n");
  if (!end) {
    if (c->used == sizeof c->in - 1) { reply_text(c->fd, 400, "too long"); close(c->fd); c->fd = -1; }
    return;
  }
  size_t hlen = (size_t)(end + 4 - c->in);
  char hdrs[4096];
  memcpy(hdrs, c->in, hlen);   /* ends with the empty line: header() stops there */
  hdrs[hlen] = 0;
  char cl_s[32];
  header(hdrs, "Content-Length", cl_s, sizeof cl_s);
  size_t want = (size_t)atol(cl_s);
  if (want > 512) { reply_text(c->fd, 400, "too long"); close(c->fd); c->fd = -1; return; }
  if (c->used - hlen < want) return;   /* the body isn't all here yet */
  char body[513];
  memcpy(body, c->in + hlen, want);
  body[want] = 0;
  while (want && (body[want - 1] == '\n' || body[want - 1] == '\r')) body[--want] = 0;
  handle(c->fd, hdrs, body);
  close(c->fd);
  c->fd = -1;
}

int web_init(int port, const char *key, char *err, size_t n) {
  web_port = port;
  key_now = key;
  for (int i = 0; i < CLIENTS; i++) cl[i].fd = -1;
  unsigned char r[16];
  if (RAND_bytes(r, sizeof r) != 1) { snprintf(err, n, "settings page: no random numbers"); return -1; }
  for (int i = 0; i < 16; i++) sprintf(token + 2 * i, "%02x", r[i]);
  listen_fd = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
  int one = 1;
  setsockopt(listen_fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
  struct sockaddr_in a = { .sin_family = AF_INET, .sin_port = htons((uint16_t)port) };
  a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);   /* this computer only */
  if (listen_fd < 0 || bind(listen_fd, (struct sockaddr *)&a, sizeof a) != 0 || listen(listen_fd, 8) != 0) {
    snprintf(err, n, "settings page: can't listen on 127.0.0.1:%d: %s", port, strerror(errno));
    if (listen_fd >= 0) close(listen_fd);
    listen_fd = -1;
    return -1;
  }
  return 0;
}

void web_set_key(const char *key) { key_now = key; }

int web_fds(struct pollfd *p) {
  int k = 0;
  if (listen_fd < 0) return 0;
  p[k++] = (struct pollfd){ .fd = listen_fd, .events = POLLIN };
  for (int i = 0; i < CLIENTS; i++) p[k++] = (struct pollfd){ .fd = cl[i].fd, .events = POLLIN };
  return k;
}

void web_io(const struct pollfd *p, int n) {
  if (n <= 0 || listen_fd < 0) return;
  for (int i = 0; i < CLIENTS && 1 + i < n; i++)
    if (cl[i].fd >= 0 && p[1 + i].fd == cl[i].fd && p[1 + i].revents) readable(&cl[i]);
  if (p[0].revents & POLLIN) {
    int fd;
    while ((fd = accept4(listen_fd, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC)) >= 0) {
      int i;
      for (i = 0; i < CLIENTS && cl[i].fd >= 0; i++) {}
      if (i == CLIENTS) { close(fd); continue; }   /* busy: the browser asks again */
      cl[i].fd = fd;
      cl[i].used = 0;
      cl[i].opened = mono();
    }
  }
}

int web_listening(void) { return listen_fd >= 0; }
