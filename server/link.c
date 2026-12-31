/*
 * link.c — the phone's connection to droidhpsdr-server (remote section 2, docs/REMOTE-PLAN.md).
 * The phone's side: android/app/.../RemoteEngine.kt. A test client: tools/remote-client.py.
 *
 * One TCP connection, text lines ending in \n. Numbers as text; anything that may hold a space or a
 * line break (names, the lists) is %-encoded (bytes <= 0x20, '%' and >= 0x7f as %XX).
 *
 * Who it is: each side proves it knows the pairing key without sending it.
 *   server: droidhpsdr <proto> <nonce_s>
 *   phone:  hello <proto> <nonce_c> <mac_c> <phone name%>
 *           mac_c = hex HMAC-SHA256(key, "phone " nonce_s " " nonce_c)
 *   server: welcome <mac_s> <server version%>
 *           mac_s = hex HMAC-SHA256(key, "server " nonce_c " " nonce_s), which the phone checks
 *     or:   refused <version|key|busy|bad> <words%>   and the server hangs up.
 * The key is the 16 letters shown to the user (A-Z, 2-7), as bytes. Nonces: 32 hex digits.
 * Only one phone at a time: a second one, with the right key, is told who has it ("busy"). The same
 * phone again (same name: the phone puts an id of its own in it) takes over its old connection, which
 * the server may not yet know is gone; the radio keeps running.
 *
 * After welcome both sides make the session key, HMAC-SHA256(key, "session " nonce_s " " nonce_c) (32 bytes),
 * and every line the phone sends ends with " <sig>": the first 16 bytes, as 32 hex digits, of
 * HMAC-SHA256(session key, "<n> <line>"), n counting the phone's lines from 1. A line made up, changed, replayed or
 * left out doesn't match and the server lets the phone go (section 7a; before it, only the handshake proved the
 * key). What the server sends isn't signed: it can't key the radio. The signatures are left out below.
 *
 * Then the phone sends commands, each with its own number counting up:
 *   <seq> <name> <args...>      the Engine's calls by name (Engine.kt), e.g. "17 setFrequency 14074000"
 * and the server answers every one, in order:
 *   done <seq> [result%]        start's reason, xvtrSet's / midiAssign's 1 or 0, serverLog's last 48 KB of the
 *                               server's output (logcap.c; the phone's bug report), psDisp's AmpView frame
 *                               (ps_frame.c)
 * The server sends by itself:
 *   status <ack> <27 numbers>   10 times a second; ack = the last command done (engine_text.h's order)
 *   radio <state> <words%>      when it changes: stopped, starting, running, waiting, error
 *   dsp|tx|cat|tci <numbers>    when they change (Native's dspGet, txGet, catGet, tciGet)
 *   net <numbers>               when they change (about once a second): the link check of the PC's own
 *                               link to the HL2 (netcheck.c, droid_app.h NC_*), for the phone's "radio" dot
 *   list <name> <key> <text%>   when it changes: filters <mode>, bands -, bandstack <band>, memories -,
 *                               ch60 -, hl2info -, hl2set -, xvtr -, oc -, midilist -, midiactions -, ant -
 *   midilearned <7 numbers>, midirefused <n>, spots <text%>   (the last: new ones only)
 *   ft8 <lines%>, ft8s <status>, awf <base64>   while the FT8 app is on (link 9): its new decodes (droid_ft8_lines,
 *                               numbered), its status line, the audio waterfall's new rows (audio_wf.h awf_pack)
 *   js8 <lines%>                while the JS8 app is on (link 11): its events (apps/js8/js8_app.cpp)
 *   wspr <lines%>               while the WSPR app is on (link 12): its events (apps/wspr/wspr_app.h)
 *   app <id> <lines%>           the same for every newer app (link 13; apps/common/apps.h): appOn <id> <0|1>, appCmd <id> <words%>
 *   finder <lines%>             when it changes, every 2 s at most: the modes heard (link 16; apps/finder/finder_app.h), after finderOn 1
 *   ft8t <state%>               when it changes: the FT8 transmitter (link 10; ft8_tx.h droid_ft8_tx_state)
 *   ping                        every 2 s; the phone sends "ping" too, answered "pong" (the delay
 *                               shown on the phone). 10 s of nothing = gone.
 * The phone also sends "here" (no answer) every 250 ms when it has sent nothing else: transmit safety (section 6),
 * below.
 *   udp                         once, after welcome: the waterfall comes by UDP (below)
 * The phone gone (or "stop"): the server stops the radio and lets go of it (REMOTE-PLAN decision 3).
 *
 * The waterfall (section 3): UDP on the same port number. The phone sends "hi <n> <sig>" by UDP every 2 s (n
 * counting up, sig as above over "hi <n>"; an old n is a replay and dropped)
 * from its own socket (so it gets through home routers and Tailscale: the phone opens the way); the rows
 * go to wherever the last good "hi" came from, packed as rows.c says (while transmitting the TX spectrum
 * too, 'T'). Nothing without a "hi" in the last 10 s. The phone picks the quality with the command "rowsQuality <points per screen> <rows a second>".
 *
 * The sound (section 4): the same way, Opus packets from audio_net.c ('A' first) while the phone's
 * "setPhoneAudio 1" holds (put back by itself after a radio restart). "shackSpeaker <0|1>": the HL2+
 * speaker while the phone is connected (0 = silent, the default); back on when the phone goes.
 *
 * The phone's microphone (section 7b/7c, mic_net.h): while its PTT is held the phone sends 20 ms Opus packets by
 * UDP, 'M', 1, flags (bit 0: PTT), seq (u32, little-endian), Opus, then 16 bytes of HMAC(session key, all before
 * them). A wrong signature, or a number not newer than the last one taken, is dropped. PTT rides in them, not
 * beside them: mic_net.c keys on the first, unkeys after the release once the buffer has gone out, or 0.5 s after
 * they stop. In remote the server's mic is this one (TX_MIC_LOCAL 1)
 * unless the phone picks the HL2+ jack (TX_MIC_LOCAL 0, link 8, Randal 2026-12-19: a hand mic at the radio with the
 * phone as a cordless control head): then its packets carry only the PTT, and the radio's own mic samples go out.
 *
 * A CW keyer on the phone (section 9 B, link 23, key_net.h): 'K' packets by UDP, signed and numbered as the mic's: the
 * keyer's PTT and key with the phone's time of each, played here with the same spacing.
 *
 * RECEIVE ONLY unless server.conf says receive_only = 0: "Transmit enabled" can't be switched on from here, and
 * every way into transmit (PTT, TUNE, VOX, CW, CAT, TCI, MIDI) checks it (transmit.c).
 *
 * Transmit safety (section 6): whatever is on the air goes back to receive when the server has heard nothing from
 * the phone for a second (link_tick), held like after the TX timeout: a PTT still held, or a program's repeated TX,
 * has to let go first. Also when the same phone connects again and takes over (it doesn't know it was
 * transmitting). The server's highest drive and TX time limit (server.conf) hold in transmit.c, whatever asks.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <errno.h>
#include <ifaddrs.h>
#include <net/if.h>
#include <netinet/tcp.h>
#include <sys/wait.h>
#include <pthread.h>
#include <stdatomic.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/random.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <openssl/crypto.h>
#include <openssl/evp.h>
#include <openssl/hmac.h>

#include <gtk/gtk.h>

#include "mode.h"

#include "droid_app.h"
#include "engine_text.h"
#include "link.h"
#include "web.h"
#include "mic_net.h"
#include "key_net.h"
#include "rows.h"
#include "ps_frame.h"
#include "logcap.h"
#include "ft8_app.h"
#include "ft8_tx.h"
#include "js8_app.h"
#include "wspr_app.h"
#include "apps.h"
#include "rade_mode.h"
#include "finder_app.h"
#include "audio_wf.h"

/* ---- small helpers ---- */

static double mono(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec + t.tv_nsec / 1e9;
}

static void hex(const unsigned char *b, size_t n, char *out) {
  for (size_t i = 0; i < n; i++) sprintf(out + 2 * i, "%02x", b[i]);
  out[2 * n] = 0;
}

/* AmpView (psDisp): the frame as text (ps_frame.c); "0" when PureSignal is off (512 empty points otherwise) */
static void ps_disp_text(char *res, size_t rn) {
  static float d[PSD_COUNT];
  if (!droid_ps_is_on() || droid_ps_disp(d, PSD_COUNT) <= 0) snprintf(res, rn, "0");
  else ps_frame_text(d, res, rn);
}

/* %-encode s into a new string (caller frees) */
static char *enc(const char *s) {
  size_t n = strlen(s);
  char *o = malloc(3 * n + 1), *p = o;
  if (!o) return NULL;
  for (const unsigned char *c = (const unsigned char *)s; *c; c++) {
    if (*c <= 0x20 || *c == '%' || *c >= 0x7f) p += sprintf(p, "%%%02X", *c);
    else *p++ = (char)*c;
  }
  *p = 0;
  return o;
}

/* %-decode in place */
static void dec(char *s) {
  char *o = s;
  for (char *c = s; *c; c++) {
    unsigned v;
    if (*c == '%' && c[1] && c[2] && sscanf(c + 1, "%2x", &v) == 1) { *o++ = (char)v; c += 2; }
    else *o++ = *c;
  }
  *o = 0;
}

/* ---- the pairing key ---- */

static char the_key[17];

int link_key(const char *data_dir, int new_key, char key[17], char *err, size_t n) {
  char path[600];
  snprintf(path, sizeof path, "%s/pairing.key", data_dir);
  if (!new_key) {
    FILE *f = fopen(path, "r");
    if (f) {
      char k[32] = "";
      int ok = fgets(k, sizeof k, f) != NULL;
      fclose(f);
      k[strcspn(k, "\r\n")] = 0;
      ok = ok && strlen(k) == 16 && strspn(k, "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567") == 16;
      if (ok) { memcpy(key, k, 17); return 0; }
      snprintf(err, n, "%s is damaged: start with --new-key", path);
      return -1;
    }
  }
  static const char A[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  unsigned char r[16];
  if (getrandom(r, sizeof r, 0) != (ssize_t)sizeof r) { snprintf(err, n, "no random numbers: %s", strerror(errno)); return -1; }
  for (int i = 0; i < 16; i++) key[i] = A[r[i] & 31];   /* 5 bits each: 80 bits */
  key[16] = 0;
  char tmp[620];
  snprintf(tmp, sizeof tmp, "%s.new", path);
  int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
  if (fd < 0 || dprintf(fd, "%s\n", key) < 0 || fsync(fd) != 0 || close(fd) != 0 || rename(tmp, path) != 0) {
    snprintf(err, n, "can't write %s: %s", path, strerror(errno));
    return -1;
  }
  return 0;
}

/* The pairing code the phone scans (Remote.kt setFromCode): droidhpsdr:HOME[,TAILSCALE]:PORT:KEY.
 * HOME: this computer's first private IPv4 address (not the HL2's link-local one); TAILSCALE: tailscale0's,
 * or any 100.64.0.0/10 address. */
void link_addresses(char home[64], char away[64]) {
  home[0] = away[0] = 0;
  struct ifaddrs *ifs;
  if (getifaddrs(&ifs) == 0) {
    for (struct ifaddrs *i = ifs; i; i = i->ifa_next) {
      if (!i->ifa_addr || i->ifa_addr->sa_family != AF_INET || (i->ifa_flags & IFF_LOOPBACK)) continue;
      unsigned a = ntohl(((struct sockaddr_in *)i->ifa_addr)->sin_addr.s_addr);
      char t[64];
      inet_ntop(AF_INET, &((struct sockaddr_in *)i->ifa_addr)->sin_addr, t, sizeof t);
      int ts = !strcmp(i->ifa_name, "tailscale0") || (a & 0xffc00000u) == 0x64400000u;
      int priv = (a >> 24) == 10 || (a & 0xfff00000u) == 0xac100000u || (a & 0xffff0000u) == 0xc0a80000u;
      if (ts && !away[0]) snprintf(away, 64, "%s", t);
      else if (!ts && priv && !home[0]) snprintf(home, 64, "%s", t);
    }
    freeifaddrs(ifs);
  }
}

void link_pair_code(int port, const char key[17], char *out, size_t n) {
  char home[64], away[64];
  link_addresses(home, away);
  if (!home[0] && away[0]) { snprintf(home, sizeof home, "%s", away); away[0] = 0; }
  snprintf(out, n, "droidhpsdr:%s%s%s:%d:%s", home, away[0] ? "," : "", away, port, key);
}

/* Prints the code as a QR code in the terminal with the qrencode program, if it is there. 0 = shown. */
int link_show_qr(const char *code) {
  pid_t p = fork();
  if (p == 0) {
    execlp("qrencode", "qrencode", "-t", "ANSIUTF8", "-m", "2", code, (char *)NULL);
    _exit(127);
  }
  int st = 0;
  if (p < 0 || waitpid(p, &st, 0) < 0) return -1;
  return WIFEXITED(st) && WEXITSTATUS(st) == 0 ? 0 : -1;
}

static void mac(const char *what, const char *a, const char *b, char out[65]) {
  char msg[128];
  snprintf(msg, sizeof msg, "%s %s %s", what, a, b);
  unsigned char m[32];
  unsigned int len = sizeof m;
  HMAC(EVP_sha256(), the_key, 16, (const unsigned char *)msg, strlen(msg), m, &len);
  hex(m, 32, out);
}

/* ---- connections ---- */

typedef struct {
  int fd;
  int authed;                 /* key checked: this is the phone */
  double opened, heard, pinged;
  char nonce[33];
  char in[8192];
  size_t in_used;
  int skipping;               /* the rest of a line too long to keep */
  unsigned long long in_n;    /* lines taken since welcome: each one's signature covers its number (7a) */
  char *out;
  size_t out_used, out_cap;
  int closing;                /* send what's queued, then hang up */
} conn;

#define MAX_CONN 2            /* the phone, plus one more to be told "busy" */
static conn cs[MAX_CONN];
static int listen_fd = -1;
static int udp_fd = -1;
static unsigned char session[32];      /* the phone's session key (7a), from the pairing key and both nonces */
static int have_session;               /* a phone is connected: its "hi" and packets are checked with session */
static unsigned long long hi_last;     /* the number of the last "hi" taken: an older one is a replay */
static uint32_t mic_last;              /* the number of the last mic packet taken (7b) */
static int mic_any;                    /* one taken since this phone connected */
static uint32_t key_last;              /* the same for the CW key's packets (9 B) */
static int key_any;

/* a signature after the handshake (7a): the first 16 bytes of HMAC-SHA256(session key, msg), as 32 hex digits */
static void sig(const char *msg, size_t n, char out[33]) {
  unsigned char m[32];
  unsigned int len = sizeof m;
  HMAC(EVP_sha256(), session, sizeof session, (const unsigned char *)msg, n, m, &len);
  hex(m, 16, out);
}
static struct sockaddr_in udp_peer;    /* where the rows go */
static double udp_heard;               /* the last good "hi"; 0 = none */
static int q_points = 2048, q_fps = 30;
static double rows_credit, rows_credit_at;   /* rows we may send now (the quality's rate, a few saved up) */
static uint64_t rows_pulled;
static pthread_mutex_t peer_lock = PTHREAD_MUTEX_INITIALIZER;   /* udp_peer, udp_heard: audio_net.c's thread reads them */
static int sound_wanted;               /* the phone's PHONE chip */
static double sound_asked;
static uint32_t rows_out;
static atomic_ullong sent_bytes;
static int link_lost_said;             /* "nothing from the phone" written once per transmission */       /* everything sent to the phone, TCP and UDP: the page's data rate */
static char phone_name[64];
static char phone_since[16];

/* what the phone was last sent, to send only what changed */
static struct {
  double status_at, lists_at;
  char radio[300];
  double dsp[128], tx[TX_COUNT], cat[CATS_COUNT], tci[TCIS_COUNT], net[NC_COUNT];
  int dsp_n, have_dsp, have_tx, have_cat, have_tci, have_net;
  int learned[MIDI_LEARNED], have_learned, refused;
  char *lists[64 + 16 + 64 + 8];   /* filters per mode, bandstack per band, the rest */
  uint64_t ft8_last, awf_last;     /* the FT8 app: the last decode and waterfall row sent (link 9) */
  char ft8s[128], ft8t[256], rade[128], finder[16384];
  double finder_at;
} sent;
static long long last_seq;     /* the last command done */
static long long acked;        /* what status says is done: last_seq, once radio_core.c's loop thread has had
                                * time to run it (the setters only queue; it runs the queue every 4 ms) */
static double last_cmd_at;
static double phone_heard_at;  /* the phone's last line (section 6: a second of nothing ends any transmission) */
int link_receive_only = 1;
int link_ft8_keep;             /* server.conf ft8_test: the FT8 app decodes whatever the phone says */

static void conn_reset(conn *c) {
  if (c->fd >= 0) close(c->fd);
  free(c->out);
  memset(c, 0, sizeof *c);
  c->fd = -1;
}

static void forget_sent(void) {
  for (size_t i = 0; i < sizeof sent.lists / sizeof sent.lists[0]; i++) free(sent.lists[i]);
  memset(&sent, 0, sizeof sent);
  sent.refused = -1;
}

static void put(conn *c, const char *fmt, ...) {
  if (c->fd < 0 || c->closing == 2) return;
  va_list ap;
  va_start(ap, fmt);
  int n = vsnprintf(NULL, 0, fmt, ap);
  va_end(ap);
  if (n < 0) return;
  atomic_fetch_add(&sent_bytes, (unsigned long long)n + 1);
  if (c->out_used + (size_t)n + 2 > c->out_cap) {
    size_t cap = c->out_cap ? c->out_cap : 16384;
    while (cap < c->out_used + (size_t)n + 2) cap *= 2;
    if (cap > (4u << 20)) {   /* the phone isn't reading: let it go */
      server_say("the phone isn't reading what it's sent: hanging up");
      c->out_used = 0;
      c->closing = 2;   /* now: waiting for it to read would never end */
      return;
    }
    char *o = realloc(c->out, cap);
    if (!o) return;
    c->out = o;
    c->out_cap = cap;
  }
  va_start(ap, fmt);
  vsnprintf(c->out + c->out_used, (size_t)n + 1, fmt, ap);
  va_end(ap);
  c->out_used += (size_t)n;
  c->out[c->out_used++] = '\n';
}

static void flush(conn *c) {
  while (c->fd >= 0 && c->out_used) {
    ssize_t w = send(c->fd, c->out, c->out_used, MSG_NOSIGNAL);
    if (w < 0) {
      if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) return;
      c->closing = 2;   /* broken: drop at once */
      return;
    }
    memmove(c->out, c->out + w, c->out_used - (size_t)w);
    c->out_used -= (size_t)w;
  }
}

static conn *the_phone(void) {
  for (int i = 0; i < MAX_CONN; i++)
    if (cs[i].fd >= 0 && cs[i].authed) return &cs[i];
  return NULL;
}

static void phone_gone(conn *c, const char *why);
static in_addr_t c_peer_addr(conn *c) {   /* network order; 0 unknown */
  struct sockaddr_in a;
  socklen_t al = sizeof a;
  return getpeername(c->fd, (struct sockaddr *)&a, &al) == 0 && a.sin_family == AF_INET ? a.sin_addr.s_addr : 0;
}
int link_phone(void) { return the_phone() != NULL; }

int link_phone_info(link_info *i) {
  memset(i, 0, sizeof *i);
  i->sent_bytes = atomic_load(&sent_bytes);
  conn *c = the_phone();
  if (!c) return 0;
  snprintf(i->name, sizeof i->name, "%s", phone_name);
  snprintf(i->since, sizeof i->since, "%s", phone_since);
  struct sockaddr_in a;
  socklen_t al = sizeof a;
  if (getpeername(c->fd, (struct sockaddr *)&a, &al) == 0 && a.sin_family == AF_INET) {
    inet_ntop(AF_INET, &a.sin_addr, i->addr, sizeof i->addr);
    i->tailscale = (ntohl(a.sin_addr.s_addr) & 0xffc00000u) == 0x64400000u;
  }
  struct tcp_info ti;
  socklen_t tl = sizeof ti;
  i->rtt_ms = getsockopt(c->fd, IPPROTO_TCP, TCP_INFO, &ti, &tl) == 0 ? (int)(ti.tcpi_rtt / 1000) : -1;
  return 1;
}

void link_set_key(const char key[17]) {
  memcpy(the_key, key, 17);
  for (int k = 0; k < MAX_CONN; k++)
    if (cs[k].fd >= 0) {
      if (cs[k].authed) put(&cs[k], "refused key %s", "A new key was made on the server: pair again");
      phone_gone(&cs[k], "was let go: a new key");
    }
}

static void udp_forget(void) {
  pthread_mutex_lock(&peer_lock);
  have_session = 0;
  udp_heard = 0;
  pthread_mutex_unlock(&peer_lock);
}

/* audio_net.c's thread, every 20 ms: a sound packet to where the rows go */
void link_audio_send(const uint8_t *pkt, size_t len) {
  pthread_mutex_lock(&peer_lock);
  if (udp_fd >= 0 && udp_heard && mono() - udp_heard <= 10)
    if (sendto(udp_fd, pkt, len, 0, (struct sockaddr *)&udp_peer, sizeof udp_peer) > 0) atomic_fetch_add(&sent_bytes, len);
  pthread_mutex_unlock(&peer_lock);
}

static void phone_gone(conn *c, const char *why) {
  if (c->authed) {
    if (!link_ft8_keep) droid_ft8_on(0);   /* the FT8 app stops with the phone (server.conf ft8_test keeps it) */
    droid_js8_on(0);                       /* and JS8, with everything automatic in it */
    droid_wspr_on(0);                      /* and WSPR, with its beacon */
    droid_finder_on(0);
    droid_app_on(NULL, 0);                 /* and whichever of the newer ones is open */
    mic_net_reset("the phone went");
    key_net_reset("the phone went");
    udp_forget();
    sound_wanted = 0;
    atomic_store(&droid_speaker_mute, 0);   /* the shack speaker back for whoever is there */
    server_say("the phone %s %s: stopping the radio", phone_name, why);
    web_event("Phone gone: %s", why);
    server_want(0);
    forget_sent();
  }
  conn_reset(c);
}

int link_init(const char *addr, int port, const char key[17], char *err, size_t n) {
  memcpy(the_key, key, 17);
  for (int i = 0; i < MAX_CONN; i++) { cs[i].fd = -1; conn_reset(&cs[i]); }
  forget_sent();
  listen_fd = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
  if (listen_fd < 0) { snprintf(err, n, "socket: %s", strerror(errno)); return -1; }
  int one = 1;
  setsockopt(listen_fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
  struct sockaddr_in a = { .sin_family = AF_INET, .sin_port = htons((unsigned short)port) };
  if (!addr[0]) a.sin_addr.s_addr = htonl(INADDR_ANY);
  else if (inet_pton(AF_INET, addr, &a.sin_addr) != 1) { snprintf(err, n, "listen: not an IPv4 address: %s", addr); return -1; }
  if (bind(listen_fd, (struct sockaddr *)&a, sizeof a) != 0 || listen(listen_fd, 4) != 0) {
    snprintf(err, n, "can't listen on port %d: %s", port, strerror(errno));
    close(listen_fd);
    listen_fd = -1;
    return -1;
  }
  udp_fd = socket(AF_INET, SOCK_DGRAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
  if (udp_fd < 0 || bind(udp_fd, (struct sockaddr *)&a, sizeof a) != 0) {
    snprintf(err, n, "can't use UDP port %d: %s", port, strerror(errno));
    close(listen_fd);
    listen_fd = -1;
    if (udp_fd >= 0) close(udp_fd);
    udp_fd = -1;
    return -1;
  }
  return 0;
}

int link_fds(struct pollfd *p) {
  int k = 0;
  if (listen_fd >= 0) p[k++] = (struct pollfd){ .fd = listen_fd, .events = POLLIN };
  if (udp_fd >= 0) p[k++] = (struct pollfd){ .fd = udp_fd, .events = POLLIN };
  for (int i = 0; i < MAX_CONN; i++)
    if (cs[i].fd >= 0) p[k++] = (struct pollfd){ .fd = cs[i].fd, .events = POLLIN | (cs[i].out_used ? POLLOUT : 0) };
  return k;
}

/* The phone's mic packet (7b, mic_net.h): signed over all of it, its number newer than the last one taken (so
 * nothing old can be played, or key the radio, again). */
/* link 8: the mic the phone picked (1 its own by the network, 0 the HL2+ jack); every radio start sets it again
 * (main.c try_start), so a restart while connected keeps the hand mic (code review) */
static atomic_int phone_mic = 1;
int link_phone_mic(void) { return atomic_load(&phone_mic); }

static void mic_in(const uint8_t *b, size_t r) {
  if (!have_session || r < MIC_HDR + MIC_SIG || b[1] != 1) return;   /* the release's may carry no sound */
  unsigned char m[32];
  unsigned int len = sizeof m;
  HMAC(EVP_sha256(), session, sizeof session, b, r - MIC_SIG, m, &len);
  if (CRYPTO_memcmp(m, b + r - MIC_SIG, MIC_SIG)) return;
  uint32_t seq = (uint32_t)b[3] | (uint32_t)b[4] << 8 | (uint32_t)b[5] << 16 | (uint32_t)b[6] << 24;
  if (mic_any && (int32_t)(seq - mic_last) <= 0) return;
  mic_any = 1;
  mic_last = seq;
  mic_net_packet(seq, b[2] & 1, b + MIC_HDR, (int)(r - MIC_HDR - MIC_SIG));
}

static void key_in(const uint8_t *b, size_t r) {
  if (!have_session || r < KEY_HDR + KEY_SIG || b[1] != 1) return;
  unsigned char m[32];
  unsigned int len = sizeof m;
  HMAC(EVP_sha256(), session, sizeof session, b, r - KEY_SIG, m, &len);
  if (CRYPTO_memcmp(m, b + r - KEY_SIG, KEY_SIG)) return;
  uint32_t seq = (uint32_t)b[3] | (uint32_t)b[4] << 8 | (uint32_t)b[5] << 16 | (uint32_t)b[6] << 24;
  if (key_any && (int32_t)(seq - key_last) <= 0) return;
  key_any = 1;
  key_last = seq;
  key_net_packet(b, r - KEY_SIG);
}

/* The phone's UDP: mic packets ('M'), the CW key's ('K'), and "hi <n> <sig>" (n counting up, sig over "hi <n>"): that's where the rows
 * go. Anything else, an old number (a replay) or a wrong signature, is dropped unread. */
static void udp_in(void) {
  for (int i = 0; i < 64; i++) {
    char b[1500];
    struct sockaddr_in from;
    socklen_t fl = sizeof from;
    ssize_t r = recvfrom(udp_fd, b, sizeof b - 1, 0, (struct sockaddr *)&from, &fl);
    if (r < 0) return;
    if (r > 0 && b[0] == 'M') { mic_in((const uint8_t *)b, (size_t)r); continue; }
    if (r > 0 && b[0] == 'K') { key_in((const uint8_t *)b, (size_t)r); continue; }
    if (r > 80) continue;
    b[r] = 0;
    unsigned long long n;
    char got[40], want[33], msg[40];
    if (!have_session || sscanf(b, "hi %llu %39s", &n, got) != 2 || strlen(got) != 32 || n <= hi_last) continue;
    int ml = snprintf(msg, sizeof msg, "hi %llu", n);
    sig(msg, (size_t)ml, want);
    if (CRYPTO_memcmp(want, got, 32)) continue;
    hi_last = n;
    if (!udp_heard || from.sin_addr.s_addr != udp_peer.sin_addr.s_addr || from.sin_port != udp_peer.sin_port) {
      char a[INET_ADDRSTRLEN];
      inet_ntop(AF_INET, &from.sin_addr, a, sizeof a);
      server_say("waterfall: to %s:%d", a, ntohs(from.sin_port));
    }
    pthread_mutex_lock(&peer_lock);
    udp_peer = from;
    udp_heard = mono();
    pthread_mutex_unlock(&peer_lock);
  }
}

static void row_send(const uint8_t *pkt, size_t len, void *ctx) {
  (void)ctx;
  if (sendto(udp_fd, pkt, len, 0, (struct sockaddr *)&udp_peer, sizeof udp_peer) > 0) atomic_fetch_add(&sent_bytes, len);
}

/* every new row from the analyzer: to the phone, at the quality's rate (the rest are skipped) */
static void row_out(const droid_row *row, void *ctx) {
  double t = *(const double *)ctx;
  rows_credit += (t - rows_credit_at) * q_fps;
  rows_credit_at = t;
  if (rows_credit > 2) rows_credit = 2;
  if (!udp_heard || t - udp_heard > 10 || rows_credit < 1) return;
  static float v[ROWS_MAX];
  double fmin, hzpp;
  int n = rows_cut(row->db, row->width, row->fmin, row->hzpp, row->mid, server_pixels(), q_points, v, &fmin, &hzpp);
  if (n <= 0) return;
  rows_pack('R', ++rows_out, v, n, fmin, hzpp, row_send, NULL);
  rows_credit -= 1;
}

/* while on the air: the transmitter's newest spectrum row, so the phone shows the TX spectrum as in Direct
 * (each one new; the transmitter's display rate, at most one per tick) */
static void tx_row_out(double t) {
  static float raw[ROWS_MAX], v[ROWS_MAX];
  static uint64_t seen;
  static uint32_t tx_rows_out;
  double fmin, hzpp;
  int w = droid_tx_row(raw, ROWS_MAX, &fmin, &hzpp, &seen);
  if (w <= 0 || !udp_heard || t - udp_heard > 10) return;
  int group = (w + q_points - 1) / q_points, n = 0;   /* the highest of each group: no peak lost */
  if (group < 1) group = 1;
  for (int i = 0; i + group <= w; i += group) {
    float m = raw[i];
    for (int k = 1; k < group; k++) if (raw[i + k] > m) m = raw[i + k];
    v[n++] = m;
  }
  rows_pack('T', ++tx_rows_out, v, n, fmin, hzpp * group, row_send, NULL);
}

static void accept_one(void) {
  struct sockaddr_in from;
  socklen_t fl = sizeof from;
  int fd = accept4(listen_fd, (struct sockaddr *)&from, &fl, SOCK_NONBLOCK | SOCK_CLOEXEC);
  if (fd < 0) return;
  conn *c = NULL;
  for (int i = 0; i < MAX_CONN && !c; i++) if (cs[i].fd < 0) c = &cs[i];
  if (!c) { close(fd); return; }   /* a phone and someone being told "busy" already */
  int one = 1;
  setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
  conn_reset(c);
  c->fd = fd;
  c->opened = c->heard = c->pinged = mono();
  unsigned char r[16];
  if (getrandom(r, sizeof r, 0) != (ssize_t)sizeof r) { conn_reset(c); return; }
  hex(r, sizeof r, c->nonce);
  put(c, "droidhpsdr %d %s", LINK_PROTO, c->nonce);
  flush(c);
}

static void refuse(conn *c, const char *code, const char *words) {
  char *w = enc(words);
  put(c, "refused %s %s", code, w ? w : "");
  free(w);
  c->closing = 1;
}

static void hello(conn *c, char *line) {
  int proto = 0;
  char nonce_c[40] = "", mac_c[80] = "", name[200] = "";
  if (sscanf(line, "hello %d %39s %79s %199s", &proto, nonce_c, mac_c, name) < 4 || strlen(nonce_c) != 32 ||
      strlen(mac_c) != 64) {
    refuse(c, "bad", "not a DroidHPSDR phone");
    return;
  }
  if (proto != LINK_PROTO) {
    char w[160];
    snprintf(w, sizeof w, "the app speaks version %d, this server %d: update the %s", proto, LINK_PROTO,
             proto < LINK_PROTO ? "app" : "server");
    refuse(c, "version", w);
    server_say("a phone with another version tried to connect (app %d, server %d)", proto, LINK_PROTO);
    return;
  }
  char want[65];
  mac("phone", c->nonce, nonce_c, want);
  if (CRYPTO_memcmp(want, mac_c, 64) != 0) {
    refuse(c, "key", "the key doesn't match: scan the server's code again");
    server_say("a phone with the wrong key tried to connect");
    web_event("A phone with the wrong key was refused");
    return;
  }
  dec(name);
  conn *old = the_phone();
  if (old && !strcmp(phone_name, name)) {
    /* the same phone again (its name carries an id of its own): the link dropped and it came back before
     * its old connection timed out. Take over, and keep the radio running. */
    server_say("the phone %s connected again: taking over its old connection", phone_name);
    droid_tx_link_lost();   /* it doesn't know it was transmitting: back to receive (section 6) */
    conn_reset(old);
    old = NULL;
  }
  if (old) {
    char w[160];
    snprintf(w, sizeof w, "%s has it, since %s", phone_name, phone_since);
    refuse(c, "busy", w);
    server_say("another phone (%s) was told %s", name, w);
    web_event("A second phone was told the radio is in use");
    return;
  }
  c->authed = 1;
  phone_heard_at = mono();
  atomic_store(&droid_link_silent, 0);
  snprintf(phone_name, sizeof phone_name, "%.63s", name);
  time_t t = time(NULL);
  strftime(phone_since, sizeof phone_since, "%H:%M", localtime(&t));
  char back[65];
  mac("server", nonce_c, c->nonce, back);
  put(c, "welcome %s droidhpsdr-server", back);
  /* 7a: the session key, HMAC-SHA256(pairing key, "session <nonce_s> <nonce_c>"): new every connection, never sent */
  char sm[128];
  int sl = snprintf(sm, sizeof sm, "session %s %s", c->nonce, nonce_c);
  unsigned int len = sizeof session;
  pthread_mutex_lock(&peer_lock);
  HMAC(EVP_sha256(), the_key, 16, (const unsigned char *)sm, (size_t)sl, session, &len);
  have_session = 1;
  hi_last = 0;
  udp_heard = 0;
  pthread_mutex_unlock(&peer_lock);
  c->in_n = 0;
  mic_any = 0;
  key_any = 0;
  key_net_reset("a new connection");
  mic_net_reset("a phone connected");
  atomic_store(&phone_mic, 1);
  droid_tx_set(TX_MIC_LOCAL, 1);   /* 7b: the phone's mic by the network (audio_net.c), until the phone picks the HL2+ jack */
  put(c, "udp");
  sound_wanted = 0;
  atomic_store(&droid_speaker_mute, 1);   /* silent while remote, until the phone says otherwise */
  /* the FT8 app: every connection gets the decodes of the last 45 s again (3 slots: what a short drop can have lost)
   * and nothing older (the whole queue made old decodes look new: code review); the phone drops the ones it has
   * (Ft8.seen). Simpler than following what a dead connection did or didn't get (code review 2 and 3). */
  forget_sent();
  sent.ft8_last = droid_ft8_recent(45);
  sent.awf_last = awf_newest();
  /* the QSOs to log of the last hour too: one that ended while the phone was away isn't lost (the phone knows the ones it has) */
  static char qsos[16384];
  if (droid_ft8_qsos(3600, qsos, sizeof qsos)) {
    char *e = enc(qsos);
    if (e) put(c, "ft8 %s", e);
    free(e);
  }
  last_seq = 0;
  acked = 0;
  server_say("phone connected: %s", phone_name);
  web_event("Phone connected%s", (ntohl(c_peer_addr(c)) & 0xffc00000u) == 0x64400000u ? " (Tailscale)" : " (home)");
}

/* ---- the commands: the Engine's calls by name ---- */

#define MAX_ARGS 24

static long long L(char **a, int i) { return strtoll(a[i], NULL, 10); }
static int I(char **a, int i) { return (int)strtol(a[i], NULL, 10); }
static double D(char **a, int i) { return strtod(a[i], NULL); }

/* runs one call; result: what "done" carries (may stay empty). Returns 0, or -1 for an unknown call
 * or the wrong number of arguments. */
static int run(const char *name, char **a, int n, char *res, size_t rn) {
#define NEED(k) do { if (n != (k)) return -1; } while (0)
  res[0] = 0;
  if (!strcmp(name, "start")) { NEED(0); server_want(1); }
  else if (!strcmp(name, "stop")) { NEED(0); server_want(0); }
  else if (!strcmp(name, "serverLog")) { NEED(0); logcap_get(res, rn); }
  else if (!strcmp(name, "psDisp")) { NEED(0); ps_disp_text(res, rn); }
  else if (!strcmp(name, "setFrequency")) { NEED(1); droid_set_frequency(L(a, 0)); }
  else if (!strcmp(name, "setMode")) { NEED(1); droid_set_mode(I(a, 0)); }
  else if (!strcmp(name, "setFilter")) { NEED(2); droid_set_filter(I(a, 0), I(a, 1)); }
  else if (!strcmp(name, "setVolumeDb")) { NEED(1); droid_set_volume_db(D(a, 0)); }
  else if (!strcmp(name, "setLnaDb")) { NEED(1); droid_set_lna_db(D(a, 0)); }
  else if (!strcmp(name, "setPhoneAudio")) { NEED(1); sound_wanted = I(a, 0) != 0; sound_asked = mono(); droid_set_phone_audio(sound_wanted); }
  else if (!strcmp(name, "shackSpeaker")) { NEED(1); atomic_store(&droid_speaker_mute, I(a, 0) == 0); }
  else if (!strcmp(name, "setZoom")) { NEED(1); droid_set_zoom(I(a, 0)); }
  else if (!strcmp(name, "rowsQuality")) {   /* the waterfall: points per screen, rows a second */
    NEED(2);
    int p = I(a, 0), f = I(a, 1);
    q_points = p < 128 ? 128 : p > 4096 ? 4096 : p;
    q_fps = f < 1 ? 1 : f > 60 ? 60 : f;
  }
  else if (!strcmp(name, "setDisplay")) {
    NEED(4);
    droid_set_fps(I(a, 0));
    droid_set_window(I(a, 1));
    droid_set_detector(I(a, 2));
    droid_set_pan_fft(I(a, 3));
  }
  else if (!strcmp(name, "setRowDelayMs")) { NEED(1); droid_row_delay_us = I(a, 0) * 1000; }
  else if (!strcmp(name, "filterPreset")) { NEED(1); droid_filter_preset(I(a, 0)); }
  else if (!strcmp(name, "band")) { NEED(1); droid_band(I(a, 0)); }
  else if (!strcmp(name, "bandstack")) { NEED(1); droid_bandstack(I(a, 0)); }
  else if (!strcmp(name, "vfoOp")) { NEED(1); droid_vfo_op(I(a, 0)); }
  else if (!strcmp(name, "rit")) { NEED(2); droid_rit(I(a, 0), L(a, 1)); }
  else if (!strcmp(name, "ctun")) { NEED(1); droid_ctun(I(a, 0)); }
  else if (!strcmp(name, "lock")) { NEED(1); droid_lock(I(a, 0)); }
  else if (!strcmp(name, "step")) { NEED(1); droid_step(I(a, 0)); }
  else if (!strcmp(name, "agc")) { NEED(1); droid_agc(I(a, 0)); }
  else if (!strcmp(name, "memory")) { NEED(2); droid_memory(I(a, 0), I(a, 1)); }
  else if (!strcmp(name, "save")) { NEED(0); droid_save(); }
  else if (!strcmp(name, "dspSet")) { NEED(2); droid_dsp_set(I(a, 0), D(a, 1)); }
  else if (!strcmp(name, "txSet")) {
    NEED(2);
    if (I(a, 0) == TX_ENABLED && D(a, 1) != 0 && link_receive_only) snprintf(res, rn, "receive only");
    else {
      if (I(a, 0) == TX_MIC_LOCAL) atomic_store(&phone_mic, D(a, 1) != 0);   /* kept for the next radio start (main.c) */
      droid_tx_set(I(a, 0), D(a, 1));
    }
  }
  else if (!strcmp(name, "hl2Set")) { NEED(2); droid_hl2_set(I(a, 0), D(a, 1)); server_hl2_keep(I(a, 0), D(a, 1)); }
  else if (!strcmp(name, "catSet")) { NEED(2); droid_cat_set(I(a, 0), D(a, 1)); }
  else if (!strcmp(name, "tciSet")) { NEED(2); droid_tci_set(I(a, 0), D(a, 1)); }
  else if (!strcmp(name, "ft8On")) { NEED(1); if (!link_ft8_keep || I(a, 0)) droid_ft8_on(I(a, 0)); }
  else if (!strcmp(name, "ft8Settings")) {   /* depth fmin fmax rx_hz mycall% hiscall% hisgrid% */
    NEED(7);
    dec(a[4]); dec(a[5]); dec(a[6]);
    droid_ft8_settings(I(a, 0), I(a, 1), I(a, 2), I(a, 3), a[4], a[5], a[6]);
  }
  else if (!strcmp(name, "ft8Cmd")) { NEED(1); dec(a[0]); droid_ft8_cmd(a[0]); }   /* ft8_tx.h: transmit.c decides */
  else if (!strcmp(name, "js8On")) { NEED(1); droid_js8_on(I(a, 0)); }
  else if (!strcmp(name, "js8Cmd")) { NEED(1); dec(a[0]); droid_js8_cmd(a[0]); }   /* js8_app.cpp; transmit.c decides */
  else if (!strcmp(name, "wsprOn")) { NEED(1); droid_wspr_on(I(a, 0)); }
  else if (!strcmp(name, "wsprCmd")) { NEED(1); dec(a[0]); droid_wspr_cmd(a[0]); }   /* wspr_tx.c; transmit.c decides */
  else if (!strcmp(name, "finderOn")) { NEED(1); droid_finder_on(I(a, 0)); }   /* the mode finder, apps/finder/finder_app.h */
  else if (!strcmp(name, "radeCmd")) { NEED(1); dec(a[0]); droid_rade_cmd(a[0]); }   /* apps/rade/rade_mode.h */
  else if (!strcmp(name, "appOn")) { NEED(2); droid_app_on(a[0], I(a, 1)); }
  else if (!strcmp(name, "appCmd")) { NEED(2); dec(a[1]); droid_app_cmd(a[0], a[1]); }
  else if (!strcmp(name, "xvtrSet")) {
    NEED(9);
    dec(a[1]);
    snprintf(res, rn, "%d", droid_xvtr_set(I(a, 0), a[1], L(a, 2), L(a, 3), L(a, 4), L(a, 5), I(a, 6), I(a, 7), D(a, 8)) ? 1 : 0);
  }
  else if (!strcmp(name, "ocSet")) { NEED(3); droid_oc_set(I(a, 0), I(a, 1), I(a, 2)); }
  else if (!strcmp(name, "midiSet")) { NEED(2); droid_midi_set(I(a, 0), D(a, 1)); }
  else if (!strcmp(name, "midiOpen")) { NEED(1); droid_midi_open(I(a, 0)); }
  else if (!strcmp(name, "midiGone")) { NEED(1); droid_midi_gone(I(a, 0)); }
  else if (!strcmp(name, "midiBytes")) {   /* slot, then the bytes as hex */
    NEED(2);
    unsigned char b[512];
    size_t k = strlen(a[1]) / 2;
    if (k > sizeof b) return -1;
    for (size_t i = 0; i < k; i++) { unsigned v; if (sscanf(a[1] + 2 * i, "%2x", &v) != 1) return -1; b[i] = (unsigned char)v; }
    droid_midi_bytes(I(a, 0), b, (int)k, 0);   /* 0: its CW key and PTT come in 'K' packets, with their times */
  }
  else if (!strcmp(name, "midiAssign")) {
    NEED(MIDI_ASSIGN);
    int v[MIDI_ASSIGN];
    for (int i = 0; i < MIDI_ASSIGN; i++) v[i] = I(a, i);
    snprintf(res, rn, "%d", droid_midi_assign(v) ? 1 : 0);
  }
  else if (!strcmp(name, "midiDelete")) { NEED(3); droid_midi_delete(I(a, 0), I(a, 1), I(a, 2)); }
  else if (!strcmp(name, "midiClear")) { NEED(0); droid_midi_clear(); }
  else if (!strcmp(name, "midiLearn")) { NEED(1); droid_midi_learn(I(a, 0)); }
  else if (!strcmp(name, "setBandRxAnt")) { NEED(2); droid_set_band_rx_ant(I(a, 0), I(a, 1)); }
  else if (!strcmp(name, "ritStep")) { NEED(1); droid_set_rit_step(I(a, 0)); }
  else return -1;
  return 0;
#undef NEED
}

static void command(conn *c, char *line) {
  if (!strcmp(line, "ping")) { put(c, "pong"); return; }
  if (!strcmp(line, "here")) return;   /* only that the phone is there (line_in noted it) */
  char *a[MAX_ARGS + 2];
  int n = 0;
  for (char *t = strtok(line, " "); t && n < MAX_ARGS + 2; t = strtok(NULL, " ")) a[n++] = t;
  if (n < 2) return;
  char *end;
  long long seq = strtoll(a[0], &end, 10);
  if (*end || seq <= last_seq) { server_say("a command out of order from the phone: \"%s\"", a[1]); return; }
  static char res[64 * 1024];   /* serverLog's 48 KB; the main loop is the only caller */
  if (n - 2 > MAX_ARGS || run(a[1], a + 2, n - 2, res, sizeof res) != 0) {
    server_say("the phone sent a call this server doesn't know: %s (%d numbers)", a[1], n - 2);
    snprintf(res, sizeof res, "unknown");
  }
  last_seq = seq;
  last_cmd_at = mono();
  char *r = enc(res);
  if (r && r[0]) put(c, "done %lld %s", seq, r);
  else put(c, "done %lld", seq);
  free(r);
}

static void line_in(conn *c, char *line) {
  c->heard = mono();
  if (c->closing) return;
  if (!c->authed) { hello(c, line); return; }
  /* 7a: every line ends with " <sig>", sig over "<number> <line>", the number counting lines since welcome: a
   * line made up, changed, replayed or left out doesn't match, and the phone is let go */
  char *sp = strrchr(line, ' ');
  static char msg[sizeof ((conn *)0)->in + 32];
  char want[33];
  int ml = sp && strlen(sp + 1) == 32 ? (*sp = 0, snprintf(msg, sizeof msg, "%llu %s", ++c->in_n, line)) : -1;
  if (ml > 0 && (size_t)ml < sizeof msg) sig(msg, (size_t)ml, want);
  if (ml <= 0 || (size_t)ml >= sizeof msg || CRYPTO_memcmp(want, sp + 1, 32)) {
    phone_gone(c, "sent a line with a wrong signature");
    return;
  }
  phone_heard_at = c->heard;
  atomic_store(&droid_link_silent, 0);   /* now, not at the next tick: a PTT in this same batch must not be refused */
  command(c, line);
}

void link_io(const struct pollfd *p, int n) {
  for (int k = 0; k < n; k++) {
    if (!p[k].revents) continue;
    if (p[k].fd == listen_fd) { accept_one(); continue; }
    if (p[k].fd == udp_fd) { udp_in(); continue; }
    conn *c = NULL;
    for (int i = 0; i < MAX_CONN; i++) if (cs[i].fd == p[k].fd) c = &cs[i];
    if (!c) continue;
    if (p[k].revents & POLLOUT) flush(c);
    if (p[k].revents & (POLLIN | POLLHUP | POLLERR)) {
      ssize_t r = recv(c->fd, c->in + c->in_used, sizeof c->in - 1 - c->in_used, 0);
      if (r <= 0) {
        if (r < 0 && (errno == EAGAIN || errno == EINTR)) continue;
        phone_gone(c, "hung up");
        continue;
      }
      c->in_used += (size_t)r;
      c->in[c->in_used] = 0;
      char *s = c->in, *e;
      while ((e = strchr(s, '\n')) != NULL) {
        *e = 0;
        if (e > s && e[-1] == '\r') e[-1] = 0;
        if (c->skipping) c->skipping = 0;
        else line_in(c, s);
        s = e + 1;
        if (c->fd < 0) break;
      }
      if (c->fd < 0) continue;
      c->in_used = strlen(s);
      memmove(c->in, s, c->in_used + 1);
      if (c->in_used == sizeof c->in - 1) { c->in_used = 0; c->skipping = 1; }
    }
  }
}

/* ---- what the server sends by itself ---- */

static void nums(char *out, size_t n, const double *v, int k) {
  size_t l = 0;
  out[0] = 0;
  for (int i = 0; i < k && l < n; i++) l += (size_t)snprintf(out + l, n - l, " %.15g", v[i]);
}

/* send a list when it differs from what the phone has */
static void list(conn *c, int slot, const char *name, const char *key, const char *text) {
  if (sent.lists[slot] && !strcmp(sent.lists[slot], text)) return;
  free(sent.lists[slot]);
  sent.lists[slot] = strdup(text);
  char *e = enc(text);
  if (e) put(c, "list %s %s %s", name, key, e);
  free(e);
}

static void send_lists(conn *c) {
  static char big[65536];
  int slot = 0;
  char key[16];
  for (int m = 0; m < MODES && m < 64; m++, slot++) {
    char t[1024];
    droid_text_filters(m, t, sizeof t);
    snprintf(key, sizeof key, "%d", m);
    list(c, slot, "filters", key, t);
  }
  slot = 64;
  droid_text_bands(big, sizeof big);
  int nb = 0;
  for (const char *p = big; *p; p++) nb += *p == '\n';
  list(c, slot++, "bands", "-", big);
  char ants[512] = "";
  for (int b = 0; b < nb && b < 64; b++) {
    char t[1024];
    droid_text_bandstack(b, t, sizeof t);
    snprintf(key, sizeof key, "%d", b);
    list(c, 64 + 16 + b, "bandstack", key, t);
    size_t l = strlen(ants);
    snprintf(ants + l, sizeof ants - l, "%s%d", b ? "," : "", droid_band_rx_ant(b));
  }
  list(c, slot++, "ant", "-", ants);
  char t[1024];
  droid_text_memories(t, sizeof t);
  list(c, slot++, "memories", "-", t);
  droid_text_channels60m(t, sizeof t);
  list(c, slot++, "ch60", "-", t);
  droid_text_hl2info(t, sizeof t);
  list(c, slot++, "hl2info", "-", t);
  droid_text_hl2settings(t, sizeof t);
  list(c, slot++, "hl2set", "-", t);
  droid_xvtr_get(big, sizeof big);
  list(c, slot++, "xvtr", "-", big);
  droid_oc_get(big, sizeof big);
  list(c, slot++, "oc", "-", big);
  droid_midi_list(big, sizeof big);
  list(c, slot++, "midilist", "-", big);
  droid_midi_actions(big, sizeof big);
  list(c, slot++, "midiactions", "-", big);
  droid_spots_take(big, sizeof big);
  if (big[0]) {
    char *e = enc(big);
    if (e) put(c, "spots %s", e);
    free(e);
  }
}

/* The FT8 app (link 9): its new decodes, its status line and the audio waterfall's new rows, while it is on. The
 * decodes carry the server's own numbers, so a phone that connects again drops what it already has. */
static void send_ft8(conn *c) {
  static char big[32768];
  if (!droid_ft8_is_on() && !sent.ft8s[0]) return;
  uint64_t l = droid_ft8_lines(sent.ft8_last, big, sizeof big);
  if (l != sent.ft8_last && big[0]) {
    sent.ft8_last = l;
    char *e = enc(big);
    if (e) put(c, "ft8 %s", e);
    free(e);
  }
  char st[128];
  droid_ft8_status(st, sizeof st);
  if (strcmp(st, sent.ft8s)) {
    snprintf(sent.ft8s, sizeof sent.ft8s, "%s", st);
    put(c, "ft8s %s", st);
  }
  char tx[256];
  droid_ft8_tx_state(tx, sizeof tx);
  if (strcmp(tx, sent.ft8t)) {
    snprintf(sent.ft8t, sizeof sent.ft8t, "%s", tx);
    char *e = enc(tx);
    if (e) put(c, "ft8t %s", e);
    free(e);
  }
}

/* An app's events since the last time (JS8: link 11, WSPR: link 12), malloc'd. A long list goes in pieces, cut between lines. */
static void send_events(conn *c, const char *app, char *t) {
  if (!t) return;
  for (char *p = t; *p;) {
    size_t n = strlen(p);
    char *cut = NULL;
    if (n > 16000) { cut = p + 16000; while (cut > p && *cut != '\n') cut--; if (cut == p) cut = strchr(p, '\n'); }
    if (cut) *cut = 0;
    char *e = enc(p);
    if (e) put(c, "%s %s", app, e);
    free(e);
    if (!cut) break;
    p = cut + 1;
  }
  free(t);
}

/* the audio waterfall's new rows, for whichever app is on */
static void send_awf(conn *c) {
  static uint8_t rows[AWF_KEEP * AWF_PACKED];
  static char b64[((AWF_KEEP * AWF_PACKED + 2) / 3) * 4 + 1];
  int n = awf_pack(&sent.awf_last, rows, sizeof rows);
  if (n > 0) {
    EVP_EncodeBlock((unsigned char *)b64, rows, n);
    put(c, "awf %s", b64);
  }
}

static void send_changes(conn *c) {
  send_ft8(c);
  char ra[128];
  droid_rade_state(ra, sizeof ra);
  if (strcmp(ra, sent.rade)) {
    snprintf(sent.rade, sizeof sent.rade, "%s", ra);
    put(c, "rade %s", ra);
  }
  if (mono() - sent.finder_at >= 2) {
    static char fi[sizeof sent.finder];
    sent.finder_at = mono();
    droid_finder_text(fi, sizeof fi);
    if (strcmp(fi, sent.finder)) {
      memcpy(sent.finder, fi, sizeof fi);
      char *e = enc(fi);
      if (e) put(c, "finder %s", e);
      free(e);
    }
  }
  send_events(c, "js8", droid_js8_take());
  send_events(c, "wspr", droid_wspr_take());
  char id[16], app[24];
  char *t = droid_app_take_any(id);
  if (t) { snprintf(app, sizeof app, "app %s", id); send_events(c, app, t); }
  send_awf(c);
  char line[4096];
  char words[256];
  int st = server_radio_state(words, sizeof words);
  static const char *names[] = { "stopped", "starting", "running", "waiting", "error" };
  char r[300];
  snprintf(r, sizeof r, "%s %s", names[st], words);
  if (strcmp(r, sent.radio)) {
    snprintf(sent.radio, sizeof sent.radio, "%s", r);
    char *e = enc(words);
    put(c, "radio %s %s", names[st], e ? e : "");
    free(e);
  }
  double v[128];
  int n = droid_dsp_count();
  if (n > 128) n = 128;
  droid_dsp_get(v);
  if (!sent.have_dsp || n != sent.dsp_n || memcmp(v, sent.dsp, n * sizeof v[0])) {
    memcpy(sent.dsp, v, n * sizeof v[0]);
    sent.dsp_n = n;
    sent.have_dsp = 1;
    nums(line, sizeof line, v, n);
    put(c, "dsp%s", line);
  }
  double nc[NC_COUNT];
  droid_netcheck_get(nc);
  if (!sent.have_net || memcmp(nc, sent.net, sizeof nc)) {
    memcpy(sent.net, nc, sizeof nc);
    sent.have_net = 1;
    nums(line, sizeof line, nc, NC_COUNT);
    put(c, "net%s", line);
  }
  double tx[TX_COUNT];
  droid_tx_get(tx);
  if (!sent.have_tx || memcmp(tx, sent.tx, sizeof tx)) {
    memcpy(sent.tx, tx, sizeof tx);
    sent.have_tx = 1;
    nums(line, sizeof line, tx, TX_COUNT);
    put(c, "tx%s", line);
  }
  double cat[CATS_COUNT];
  droid_cat_get(cat);
  if (!sent.have_cat || memcmp(cat, sent.cat, sizeof cat)) {
    memcpy(sent.cat, cat, sizeof cat);
    sent.have_cat = 1;
    nums(line, sizeof line, cat, CATS_COUNT);
    put(c, "cat%s", line);
  }
  double tci[TCIS_COUNT];
  droid_tci_get(tci);
  if (!sent.have_tci || memcmp(tci, sent.tci, sizeof tci)) {
    memcpy(sent.tci, tci, sizeof tci);
    sent.have_tci = 1;
    nums(line, sizeof line, tci, TCIS_COUNT);
    put(c, "tci%s", line);
  }
  int learned[MIDI_LEARNED];
  droid_midi_learned(learned);
  if (!sent.have_learned || memcmp(learned, sent.learned, sizeof learned)) {
    memcpy(sent.learned, learned, sizeof learned);
    sent.have_learned = 1;
    size_t l = 0;
    for (int i = 0; i < MIDI_LEARNED; i++) l += (size_t)snprintf(line + l, sizeof line - l, " %d", learned[i]);
    put(c, "midilearned%s", line);
  }
  int refused = droid_midi_refused();
  if (refused != sent.refused) {
    sent.refused = refused;
    put(c, "midirefused %d", refused);
  }
}

void link_tick(double now) {
  (void)now;
  double t = mono();
  /* Section 6: anything on the air (PTT, TUNE, Two Tone, VOX, CAT, TCI, MIDI, the radio's key) needs the phone heard
   * within the last second: it sends "here" every 250 ms. No phone at all counts the same. Checked every tick, so a
   * transmission that starts later is caught too. */
  int silent = t - phone_heard_at > 1.0;
  atomic_store(&droid_link_silent, silent);   /* nothing new starts (transmit.c droid_blocked) */
  if (silent && droid_tx_on_air()) {           /* and what is on the air ends */
    if (!link_lost_said) web_event("Back to receive: nothing from the phone for 1 s");
    link_lost_said = 1;
    droid_tx_link_lost();
  }
  if (!droid_tx_on_air()) link_lost_said = 0;
  key_net_tick();                             /* 9 B: 0.5 s without the CW key's packets */
  mic_net_tick();                             /* 7c: the mic's release, or 0.5 s without its packets */
  droid_rows_pull(&rows_pulled, row_out, &t);   /* drained even with no phone listening: no old rows later */
  if (droid_tx_on_air()) tx_row_out(t);
  for (int i = 0; i < MAX_CONN; i++) {
    conn *c = &cs[i];
    if (c->fd < 0) continue;
    if (c->closing == 2 || (c->closing && !c->out_used)) { phone_gone(c, "was let go"); continue; }
    if (!c->authed) {
      if (t - c->opened > 5) conn_reset(c);   /* no proper hello within 5 s */
      continue;
    }
    if (t - c->heard > 10) { phone_gone(c, "went quiet for 10 s"); continue; }
    if (t - c->pinged >= 2) { put(c, "ping"); c->pinged = t; }
    if (t >= sent.status_at) {
      double v[DROID_STATUS_N];
      char line[1024];
      droid_status_values(v);
      /* the sound is off after a radio restart (radio_core.c's stop): the phone still wants it */
      char rw[160];
      if (sound_wanted && v[12] == 0 && t - sound_asked > 2 && server_radio_state(rw, sizeof rw) == RADIO_RUNNING) {
        droid_set_phone_audio(1);
        sound_asked = t;
      }
      nums(line, sizeof line, v, DROID_STATUS_N);
      if (t - last_cmd_at >= 0.05) acked = last_seq;   /* else the old value with the new ack: a jump back */
      put(c, "status %lld%s", acked, line);
      send_changes(c);
      sent.status_at = t + 0.1;
    }
    if (t >= sent.lists_at && !server_starting()) {   /* the start fills these tables: after it */
      send_lists(c);
      sent.lists_at = t + 0.5;
    }
    flush(c);
  }
}
