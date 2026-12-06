/*
 * cat.c — M8 step 1, CAT: deskHPSDR's own CAT server (rigctl.c) and CAT CW
 * (cw_engine.c), compiled unchanged, and what droidHPSDR puts around them.
 *
 * On a phone CAT is TCP only: Android gives an app no serial ports and can't
 * start rigctld, so launch_serial_rigctl() and the rigctld monitor are never
 * called. Nothing in this protocol has a password, so (Randal, 2026-12-06):
 *
 *   - the server listens on the phone only, until "My network too"; then only
 *     private addresses get in (never the mobile network's side);
 *   - "CAT may transmit" (off) decides whether a program may key the radio
 *     or change the drive. Transmit enabled, the band edges, TX inhibit and
 *     the TX timeout apply on top, as to every transmission;
 *   - a program that goes away while it has the radio keyed ends that
 *     transmission.
 *
 * rigctl.c and cw_engine.c reach the transmitter and the network through
 * the droid_cat_*() functions here: CMakeLists.txt renames those calls for
 * the two files only (radio_mox_update -> droid_cat_mox, bind ->
 * droid_cat_bind, ...), so upstream stays untouched.
 *
 * The small setters at the end are deskHPSDR's (sliders.c, radio.c) without
 * their widgets: (C) 2015 John Melton G0ORX/N6LYT, 2024-2026 Heiko Amft
 * DL1BZ (Project deskHPSDR), GPL-3.0-or-later.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <arpa/inet.h>
#include <errno.h>
#include <ifaddrs.h>
#include <limits.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <stdatomic.h>
#include <sys/socket.h>
#include <unistd.h>
#include <gtk/gtk.h>

#include "actions.h"
#include "cw_engine.h"
#include "ext.h"
#include "iambic.h"
#include "new_menu.h"
#include "radio.h"
#include "receiver.h"
#include "rigctl.h"
#include "sliders.h"
#include "startup.h"
#include "tci.h"
#include "toolbar.h"
#include "transmitter.h"
#include "vfo.h"
#include "zoompan.h"

#include "droid_app.h"

/* what the CAT page asks for (loop thread) */
static int want_on, want_net, want_port = 19090;
/* what runs now */
static int on, on_net, on_port;

static atomic_int may_tx;       /* "CAT may transmit" */
static atomic_int net_ok;       /* "My network too", for the server's thread */
static atomic_int bind_error;   /* errno when the port couldn't be opened, else 0 */
static atomic_int refused;      /* times a program was refused (the UI shows it when this grows) */
static atomic_int keyed;        /* a program has the radio transmitting */
static atomic_int keyed_fd = -1;/* its connection */
static atomic_int keyed_gone;   /* that connection closed */
static atomic_int timed_out;    /* the TX timeout ended a program's transmission: not again until it sends RX */
static atomic_int closing;      /* the server is being shut down */
static long long keyed_us;
static int cur_fd = -1;         /* loop thread: the connection whose command runs now */
static int cw_fd = -1;          /* the connection that sent the CW text */

/* ---- the commands, from the programs' threads to the loop thread ----
 * Their own queue, in order. Not g_idle_add's table, which everything shares: a program that sends hundreds
 * at once would fill it, and others' callbacks (the radio's PTT release) would be lost. When this one is
 * full the program's thread waits, so TCP slows the program down. */
#define CAT_QUEUE 64
static struct { gpointer info; int fd; } queue[CAT_QUEUE];
static int q_head, q_len;
static pthread_mutex_t q_lock = PTHREAD_MUTEX_INITIALIZER;

int parse_cmd(void *data);   /* rigctl.c */

guint droid_cat_idle_add(GSourceFunc function, gpointer data) {
  if (function != (GSourceFunc)parse_cmd) return g_idle_add(function, data);
  for (;;) {
    pthread_mutex_lock(&q_lock);
    if (q_len < CAT_QUEUE) {
      int k = (q_head + q_len++) % CAT_QUEUE;
      queue[k].info = data;
      /* rigctl.c: a COMMAND starts with its CLIENT, a CLIENT with its socket */
      queue[k].fd = **(int **)data;
      pthread_mutex_unlock(&q_lock);
      return 1;
    }
    pthread_mutex_unlock(&q_lock);
    if (atomic_load(&closing)) return 1;   /* dropped with the server (its few bytes too) */
    usleep(2000);
  }
}

static void run_commands(void) {
  for (int n = 0; n < CAT_QUEUE; n++) {
    pthread_mutex_lock(&q_lock);
    int have = q_len > 0;
    gpointer info = have ? queue[q_head].info : NULL;
    int fd = have ? queue[q_head].fd : -1;
    if (have) {
      q_head = (q_head + 1) % CAT_QUEUE;
      q_len--;
    }
    pthread_mutex_unlock(&q_lock);
    if (!have) return;
    cur_fd = fd;
    parse_cmd(info);
    cur_fd = -1;
  }
}

/* ---- the calls CMakeLists.txt renames in rigctl.c and cw_engine.c ---- */

static int tx_allowed(void) {
  if (atomic_load(&timed_out)) return 0;
  if (atomic_load(&may_tx)) return 1;
  atomic_fetch_add(&refused, 1);
  return 0;
}

static void key_down(int fd) {
  keyed_us = g_get_monotonic_time();
  atomic_store(&keyed_gone, 0);
  atomic_store(&keyed_fd, fd);
  atomic_store(&keyed, 1);
}

static void key_up(void) {
  atomic_store(&keyed, 0);
  atomic_store(&keyed_fd, -1);
}

/* the operator's TUNE, with "Ignore CAT during TUNE": no program ends it */
static int tune_is_operators(void) { return tune && block_cat_rx_if_tune && !atomic_load(&keyed); }

/* TX; RX; ZZTX: without leave to transmit, a program's RX doesn't end the operator's own transmission either */
void droid_cat_mox(int state) {
  if (!state) atomic_store(&timed_out, 0);
  if (state ? !tx_allowed() : !atomic_load(&may_tx)) return;
  if (tune_is_operators()) return;
  if (tune) droid_tx_apply(TX_TUNE, 0);     /* with the IO board's tuner start */
  if (state) {
    if (droid_tx_refuse_reason()) return;   /* the same "no" as the screen PTT, kept for the UI */
    key_down(cur_fd);
  } else {
    key_up();
  }
  radio_mox_update(state);
}

void droid_cat_tune(int state) {   /* ZZTU: the app's own TUNE, its checks and the IO board's tuner start */
  if (!state) atomic_store(&timed_out, 0);
  if (state ? !tx_allowed() : !atomic_load(&may_tx)) return;
  if (tune_is_operators()) return;
  if (state) key_down(cur_fd); else key_up();
  droid_tx_apply(TX_TUNE, state);
}

void droid_cat_twotone(TRANSMITTER *tx, int state) {   /* with PureSignal's own checks (puresignal.c) */
  (void)tx;
  if (!state) atomic_store(&timed_out, 0);
  if (state ? !tx_allowed() : !atomic_load(&may_tx)) return;
  if (state) key_down(cur_fd); else key_up();
  droid_ps_apply(TXP_TWOTONE, state);
}

void droid_cat_drive(double value) {   /* PC: a program could otherwise set an amplifier's drive to 100 % */
  if (!tx_allowed()) return;
  droid_tx_apply(TX_DRIVE, value);     /* as the drive slider: kept per band */
}

/* KY: refused here, not only at MOX: the operator may be transmitting already, and the text would go out */
int droid_cat_queue_text(const char *text) {
  if (!tx_allowed()) return 0;
  cw_fd = cur_fd;
  return cw_engine_queue_text(text);
}

/* cw_engine.c's MOX for that text, through g_idle_add: on the loop thread */
int droid_cat_ext_mox(void *data) {
  if (GPOINTER_TO_INT(data)) {
    if (!tx_allowed()) return G_SOURCE_REMOVE;
    key_down(cw_fd);
  }
  return ext_mox_update(data);
}

/* a connection ends: if it is the one transmitting, the poll ends that */
int droid_cat_close(int fd) {
  if (fd >= 0 && atomic_load(&keyed_fd) == fd) atomic_store(&keyed_gone, 1);
  return close(fd);
}

/* transmit.c: the TX timeout fires (loop thread) */
void droid_cat_timeout(void) {
  if (!atomic_load(&keyed)) return;
  atomic_store(&timed_out, 1);
  cw_engine_clear();
  key_up();
}

/* VX writes vox_enabled directly: rigctl.c gets this copy, the poll passes a change on */
int droid_cat_vox;
static int cat_vox_then;

/* rigctl.c asks for a toolbar action: only those a CAT command needs (the rest are the Andromeda panel's) */
void droid_cat_action(enum ACTION action, enum ACTION_MODE mode, int val) {
  switch (action) {
  case RIT_CLEAR: vfo_rit_value(active_receiver->id, 0); break;
  case XIT_CLEAR: vfo_xit_value(0); break;
  case VFO: if (mode == RELATIVE) vfo_step(val); break;
  default: break;
  }
}

/* the server's own socket: on the phone only, unless the network may connect too */
int droid_cat_bind(int fd, const struct sockaddr *addr, socklen_t len) {
  struct sockaddr_in a;
  if (len != sizeof a || addr->sa_family != AF_INET) return bind(fd, addr, len);
  memcpy(&a, addr, sizeof a);
  if (!atomic_load(&net_ok)) a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  int r = bind(fd, (struct sockaddr *)&a, sizeof a);
  int e = errno;
  atomic_store(&bind_error, r < 0 ? e : 0);
  errno = e;
  return r;
}

/* the mobile network's side: carriers use private addresses too, so the interface decides */
static int is_mobile(uint32_t local) {
  static const char *names[] = { "rmnet", "ccmni", "v4-", "clat", "pdp", "wwan", "seth", "ppp", "tun", NULL };
  struct ifaddrs *all = NULL;
  int mobile = (local >> 16) != 0xC0A8 && (local >> 24) != 127;   /* not listed: only what no carrier uses */
  if (getifaddrs(&all) != 0) return mobile;
  for (struct ifaddrs *i = all; i; i = i->ifa_next) {
    if (!i->ifa_addr || i->ifa_addr->sa_family != AF_INET ||
        ntohl(((struct sockaddr_in *)i->ifa_addr)->sin_addr.s_addr) != local) continue;
    mobile = 0;
    for (int k = 0; names[k]; k++) if (!strncmp(i->ifa_name, names[k], strlen(names[k]))) mobile = 1;
    break;
  }
  freeifaddrs(all);
  return mobile;
}

/* the phone itself and private networks (RFC 1918, link-local) */
static int is_private(uint32_t ip) {
  return (ip >> 24) == 127 || (ip >> 24) == 10 || (ip >> 20) == 0xAC1 || (ip >> 16) == 0xC0A8 || (ip >> 16) == 0xA9FE;
}

int droid_cat_accept(int fd, struct sockaddr *addr, socklen_t *len) {
  int c = accept(fd, addr, len);
  if (c < 0) return c;
  const struct sockaddr_in *a = (const struct sockaddr_in *)addr;
  struct sockaddr_in l;
  socklen_t ll = sizeof l;
  if (addr->sa_family != AF_INET || !is_private(ntohl(a->sin_addr.s_addr)) ||
      getsockname(c, (struct sockaddr *)&l, &ll) != 0 || is_mobile(ntohl(l.sin_addr.s_addr))) {
    droid_log("CAT: refused a connection from outside");
    close(c);
    errno = ECONNABORTED;
    return -1;
  }
  /* a laptop that drops off the WiFi never says goodbye: notice within about 10 s */
  int one = 1, idle = 4, intvl = 2, cnt = 3, ms = 10000;
  setsockopt(c, SOL_SOCKET, SO_KEEPALIVE, &one, sizeof one);
  setsockopt(c, IPPROTO_TCP, TCP_KEEPIDLE, &idle, sizeof idle);
  setsockopt(c, IPPROTO_TCP, TCP_KEEPINTVL, &intvl, sizeof intvl);
  setsockopt(c, IPPROTO_TCP, TCP_KEEPCNT, &cnt, sizeof cnt);
  setsockopt(c, IPPROTO_TCP, TCP_USER_TIMEOUT, &ms, sizeof ms);
  return c;
}

/* ---- start, stop, settings (loop thread, or with it stopped) ---- */

static void server_off(void) {
  if (!on) return;
  atomic_store(&closing, 1);
  shutdown_tcp_rigctl();
  atomic_store(&closing, 0);
  on = 0;
  atomic_store(&bind_error, 0);
  droid_log("CAT: server off");
}

static void server_update(void) {
  int want = want_on && !atomic_load(&droid_playback_on);
  if (on && (!want || on_net != want_net || on_port != want_port)) server_off();
  if (on || !want) return;
  on = 1;
  on_net = want_net;
  on_port = want_port;
  atomic_store(&net_ok, want_net);
  atomic_store(&bind_error, 0);
  rigctl_tcp_port = (unsigned)want_port;
  launch_tcp_rigctl();
  droid_log("CAT: server on port %d, %s", want_port, want_net ? "the phone and the network" : "the phone only");
}

/* a program's transmission ends (it went away, or may no longer transmit) */
static void unkey(const char *why) {
  if (!atomic_load(&keyed)) return;
  key_up();
  droid_log("CAT: %s: back to receive", why);
  cw_engine_clear();
  droid_tx_off_now();
}

void droid_cat_apply(int field, double v) {
  switch (field) {
  case CAT_ON: want_on = v != 0; server_update(); break;
  case CAT_NET: want_net = v != 0; server_update(); break;
  case CAT_PORT: if (v >= 1025 && v <= 65535) { want_port = (int)v; server_update(); } break;
  case CAT_TX:
    atomic_store(&may_tx, v != 0);
    if (v == 0) unkey("CAT may no longer transmit");
    break;
  case CAT_REPORT: rigctl_tcp_autoreporting = v != 0; break;   /* for the next program that connects, as deskHPSDR */
  case CAT_TUNE_BLOCK: block_cat_rx_if_tune = v != 0; break;
  case CAT_DEBUG: rigctl_debug = v != 0; break;
  default: break;
  }
}

/* radio_core.c's stop, the loop thread already gone; the next start's settings start it again */
void droid_cat_stop(void) {
  want_on = 0;
  key_up();
  atomic_store(&timed_out, 0);
  cw_engine_clear();
  server_off();
  pthread_mutex_lock(&q_lock);   /* what they still wanted isn't for the next start */
  q_len = 0;
  pthread_mutex_unlock(&q_lock);
}

void droid_cat_poll(void) {
  run_commands();
  if (atomic_exchange(&keyed_gone, 0)) {
    atomic_store(&timed_out, 0);
    unkey("the program that was transmitting is gone");
  }
  if (cat_control == 0) atomic_store(&timed_out, 0);
  if (atomic_load(&keyed) && !radio_is_transmitting() && g_get_monotonic_time() - keyed_us > 1000000)
    key_up();   /* refused on the way, or ended by the operator or the timeout */
  if (droid_cat_vox != cat_vox_then) {
    if (!droid_cat_vox ? atomic_load(&may_tx) : tx_allowed()) droid_tx_apply(TXA_VOX, droid_cat_vox != 0);   /* VOX armed, not triggered */
  }
  droid_cat_vox = cat_vox_then = vox_enabled;
}

void droid_cat_get(double *o) {   /* any thread */
  o[CATS_ON] = on;
  o[CATS_CLIENTS] = cat_control;
  o[CATS_ERROR] = atomic_load(&bind_error);
  o[CATS_REFUSED] = atomic_load(&refused);
}

/* ---- deskHPSDR's functions and variables rigctl.c uses, without the widgets ---- */

int block_cat_rx_if_tune = 1;
int have_rx_gain = 1, have_rx_att = 0;   /* the HL2: LNA gain, no step attenuator */
int RECEIVERS = 1;                       /* one receiver for now (Randal) */
double div_gain, div_phase;              /* diversity: needs RX2 */
char g_lpf_data[6][64], g_rx200_data[4][64];
int lpf_udp_port, lpf_udp_valid, rx200_udp_port, rx200_udp_valid;
int sertune_invert, sertune_ptt_hold_ms; /* serial ports: not on Android */
static SWITCH no_switches[8];            /* the Andromeda panel's, all NO_ACTION: a program can ask for them */
SWITCH *toolbar_switches = no_switches;
char workdir[PATH_MAX];

void set_af_gain(int rx, double value) {
  if (rx >= receivers) { return; }
  receiver[rx]->volume = value;
  rx_set_af_gain(receiver[rx]);
}

void set_agc_gain(int rx, double value) {
  if (rx >= receivers) { return; }
  receiver[rx]->agc_gain = value;
  rx_set_agc(receiver[rx]);
}

void set_rf_gain(int rx, double value) {
  if (rx >= receivers) { return; }
  int a = receiver[rx]->adc;
  adc[a].gain = value < adc[a].min_gain ? adc[a].min_gain : value > adc[a].max_gain ? adc[a].max_gain : value;
}

void set_squelch(RECEIVER *rx) {
  rx->squelch_enable = rx->squelch > 0.0;
  rx_set_squelch(rx);
}

int set_locked(int state) {
  state = state ? 1 : 0;
  if (locked == state) { return 0; }
  locked = state;
  return 1;
}

void set_attenuation_value(double attenuation) { (void)attenuation; }   /* have_rx_att is 0 */
void set_zoom(int rx, double value) { (void)rx; (void)value; }          /* the phone's pinch sets it */
void radio_change_receivers(int r) { (void)r; }
void radio_set_satmode(int mode) { (void)mode; }
void radio_protocol_run(void) {}    /* ZZ commands that restart the stream: the app does that itself */
void radio_protocol_stop(void) {}
void keyer_update(void) {}          /* iambic.c, the host's keyer: not compiled, the HL2+ has its own */
void new_menu(void) {}
void start_ps(void) {}
void start_tx(void) {}

/* tci.c comes next (M8 step 2) */
void tci_agc_gain_changed(int id) { (void)id; }
void tci_agc_mode_changed(int id) { (void)id; }
void tci_drive_changed(void) {}
void tci_rx_filter_band_changed(int id) { (void)id; }
void tci_rx_mute_changed(int id) { (void)id; }
void tci_tx_footswitch_changed(int state) { (void)state; }
void tci_volume_changed(int id) { (void)id; }
