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
#include <limits.h>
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
static long long keyed_us;
static int clients_then;

/* ---- the calls CMakeLists.txt renames in rigctl.c and cw_engine.c ---- */

static int tx_allowed(void) {
  if (atomic_load(&may_tx)) return 1;
  atomic_fetch_add(&refused, 1);
  return 0;
}

static void key_down(void) {
  keyed_us = g_get_monotonic_time();
  atomic_store(&keyed, 1);
}

/* TX; RX; ZZTX: without leave to transmit, a program's RX doesn't end the operator's own transmission either */
void droid_cat_mox(int state) {
  if (state ? !tx_allowed() : !atomic_load(&may_tx)) return;
  if (state) {
    if (droid_tx_refuse_reason()) return;   /* the same "no" as the screen PTT, kept for the UI */
    key_down();
  } else {
    atomic_store(&keyed, 0);
  }
  radio_mox_update(state);
}

void droid_cat_tune(int state) {   /* ZZTU */
  if (state ? !tx_allowed() : !atomic_load(&may_tx)) return;
  if (state) {
    if (droid_tx_refuse_reason()) return;
    key_down();
  } else {
    atomic_store(&keyed, 0);
  }
  radio_tune_update(state);
}

void droid_cat_twotone(TRANSMITTER *tx, int state) {   /* with PureSignal's own checks (puresignal.c) */
  (void)tx;
  if (state ? !tx_allowed() : !atomic_load(&may_tx)) return;
  if (state) key_down(); else atomic_store(&keyed, 0);
  droid_ps_apply(TXP_TWOTONE, state);
}

void droid_cat_drive(double value) {   /* PC: a program could otherwise set an amplifier's drive to 100 % */
  if (!tx_allowed()) return;
  set_drive(value < 0 ? 0 : value > 100 ? 100 : value);
}

/* cw_engine.c (KY: CW text), through g_idle_add: on the loop thread */
int droid_cat_ext_mox(void *data) {
  if (GPOINTER_TO_INT(data)) {
    if (!tx_allowed()) return G_SOURCE_REMOVE;
    key_down();
  }
  return ext_mox_update(data);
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

/* the phone itself and private networks (RFC 1918, link-local) */
static int is_private(uint32_t ip) {
  return (ip >> 24) == 127 || (ip >> 24) == 10 || (ip >> 20) == 0xAC1 || (ip >> 16) == 0xC0A8 || (ip >> 16) == 0xA9FE;
}

int droid_cat_accept(int fd, struct sockaddr *addr, socklen_t *len) {
  int c = accept(fd, addr, len);
  if (c < 0) return c;
  const struct sockaddr_in *a = (const struct sockaddr_in *)addr;
  if (addr->sa_family != AF_INET || !is_private(ntohl(a->sin_addr.s_addr))) {
    droid_log("CAT: refused a connection from outside");
    close(c);
    errno = ECONNABORTED;
    return -1;
  }
  return c;
}

/* ---- start, stop, settings (loop thread, or with it stopped) ---- */

static void server_off(void) {
  if (!on) return;
  shutdown_tcp_rigctl();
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
  if (!atomic_exchange(&keyed, 0)) return;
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
  atomic_store(&keyed, 0);
  cw_engine_clear();
  server_off();
}

void droid_cat_poll(void) {
  int clients = cat_control;
  if (clients < clients_then) unkey("the program that was transmitting is gone");
  clients_then = clients;
  if (atomic_load(&keyed) && !radio_is_transmitting() && g_get_monotonic_time() - keyed_us > 1000000)
    atomic_store(&keyed, 0);   /* refused on the way, or ended by the operator or the timeout */
  if (droid_cat_vox != cat_vox_then) {
    if (!droid_cat_vox ? atomic_load(&may_tx) : tx_allowed()) ext_set_vox(GINT_TO_POINTER(droid_cat_vox != 0));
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
SWITCH *toolbar_switches;                /* the Andromeda panel only */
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
