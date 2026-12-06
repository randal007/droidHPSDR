/*
 * tci_app.c — M8 step 2, TCI: deskHPSDR's own TCI server (tci.c, tci_audio.c,
 * rtty_engine.c, on libwebsockets), compiled unchanged, and what droidHPSDR
 * puts around it. TCI carries the audio both ways, so a digital program
 * (WSJT-X and others) needs no sound card in between.
 *
 * As for CAT (cat.c): off until switched on, on this phone only until "My
 * network too", never over the mobile network or a VPN, and "TCI may
 * transmit" (its own switch, Randal 2026-12-06) decides whether a program
 * may key the radio, send CW or RTTY, or change the drive. Transmit enabled,
 * the band edges, TX inhibit and the TX timeout apply on top. tci.c itself
 * knows which program transmits and ends that when it goes away.
 *
 * A page in a browser could open a WebSocket to the phone too: whoever sends
 * a web page's Origin is refused.
 *
 * tci.c and rtty_engine.c reach the transmitter and the network through the
 * droid_tci_*() functions here (CMakeLists.txt renames those calls for them).
 * The small setters at the end are deskHPSDR's (ext.c, noise_menu.c) without
 * their widgets: (C) 2015 John Melton G0ORX/N6LYT, 2024-2026 Heiko Amft
 * DL1BZ (Project deskHPSDR), GPL-3.0-or-later.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <stdatomic.h>
#include <gtk/gtk.h>
#include <libwebsockets.h>

#include "agc.h"
#include "band.h"
#include "cw_engine.h"
#include "ext.h"
#include "filter.h"
#include "mode.h"
#include "old_protocol.h"
#include "radio.h"
#include "receiver.h"
#include "rigctl.h"
#include "rtty_engine.h"
#include "rx_panadapter.h"
#include "sliders.h"
#include "tci.h"
#include "transmitter.h"
#include "vfo.h"

#include "droid_app.h"

/* what the TCI page asks for, what runs now (loop thread) */
static int want_on, want_net, want_port = 40001;
static int on, on_net, on_port;

static atomic_int may_tx;       /* "TCI may transmit" */
static atomic_int net_ok;       /* "My network too", for the server's thread */
static atomic_int failed;       /* the port couldn't be opened */
static atomic_int refused;      /* times a program was refused (the UI shows it when this grows) */
static atomic_int held_count;   /* ... after the TX timeout */
static atomic_int cw_text;      /* CW text from a TCI program is being sent */
static atomic_llong cw_us;
static atomic_int clients;      /* programs connected */
int droid_tci_count;            /* tci.c's own count goes here, not into CAT's cat_control; not used */

/* loop thread */
static int keyed;               /* a TCI program has the radio transmitting */
static long long keyed_us, held_us;

static int allowed(void) {
  if (atomic_load(&may_tx)) return 1;
  atomic_fetch_add(&refused, 1);
  return 0;
}

/* after the TX timeout: not until the program says RX, or stops asking for 5 s */
static int is_held(void) {
  long long t = g_get_monotonic_time();
  if (held_us == 0 || t - held_us > 5000000) {
    held_us = 0;
    return 0;
  }
  held_us = t;
  atomic_fetch_add(&held_count, 1);
  return 1;
}

int droid_tci_keyed(void) { return keyed; }

/* ---- the calls CMakeLists.txt renames in tci.c and rtty_engine.c ---- */

int droid_tci_mox(void *data) {   /* ext_mox_update(), on the loop thread */
  if (GPOINTER_TO_INT(data)) {
    if (!allowed() || is_held()) return G_SOURCE_REMOVE;
    if (tune && block_cat_rx_if_tune) return G_SOURCE_REMOVE;   /* "Ignore CAT during TUNE": not from here either */
    if (droid_tx_refuse_reason()) return G_SOURCE_REMOVE;
    keyed = 1;
    keyed_us = g_get_monotonic_time();
  } else {
    held_us = 0;
    if (!keyed && !atomic_load(&may_tx)) return G_SOURCE_REMOVE;
  }
  return ext_mox_update(data);
}

int ext_tune_update(void *data) {   /* tci.c only: the app's own TUNE, with its checks and the tuner start */
  int state = GPOINTER_TO_INT(data);
  if (state ? !allowed() || is_held() : !atomic_load(&may_tx)) return G_SOURCE_REMOVE;
  if (state) {
    keyed = 1;
    keyed_us = g_get_monotonic_time();
  } else {
    held_us = 0;
  }
  droid_tx_apply(TX_TUNE, state);
  return G_SOURCE_REMOVE;
}

void droid_tci_rtty_mox(int state) {   /* rtty_engine.c's radio_set_mox(1), on the loop thread */
  if (!state) {
    radio_set_mox(0);
    return;
  }
  if (!allowed() || is_held() || droid_tx_refuse_reason()) return;
  keyed = 1;
  keyed_us = g_get_monotonic_time();
  radio_mox_update(1);
}

int droid_tci_rtty_start(void) { return allowed() ? rtty_engine_start() : 0; }
int droid_tci_rtty_text(const char *text) { return allowed() ? rtty_engine_queue_text(text) : 0; }

static int cw_ok(void) {   /* the server's thread */
  if (!allowed()) return 0;
  atomic_store(&cw_text, 1);
  atomic_store(&cw_us, g_get_monotonic_time());
  return 1;
}
int droid_tci_cw_text(const char *text) { return cw_ok() ? cw_engine_queue_text(text) : 0; }
int droid_tci_cw_char(char c) { return cw_ok() ? cw_engine_queue_char(c) : 0; }
int droid_tci_sending_cw(void) { return atomic_load(&cw_text); }

void droid_tci_drive(double value) {
  if (allowed()) radio_set_drive(value < 0 ? 0 : value > 100 ? 100 : value);
}

/* tci.c writes the tune drive itself, in a callback on the loop thread: put back what it wasn't allowed to
 * change. A band change in the same round brings that band's own (that is no program's doing). */
static int td_then, tud_then, td_band;
void droid_tci_before(void) {
  if (transmitter == NULL) return;
  td_then = transmitter->tune_drive;
  tud_then = transmitter->tune_use_drive;
  td_band = vfo[vfo_get_tx_vfo()].band;
}
void droid_tci_after(void) {
  if (transmitter == NULL || atomic_load(&may_tx) || atomic_load(&clients) <= 0) return;
  int b = vfo[vfo_get_tx_vfo()].band;
  if (b != td_band || (transmitter->tune_drive == td_then && transmitter->tune_use_drive == tud_then)) return;
  transmitter->tune_drive = td_then;
  transmitter->tune_use_drive = tud_then;
  BANDSETTINGS *bs = band_get_settings(b);
  if (bs != NULL) bs->tune_drive = td_then;
  atomic_fetch_add(&refused, 1);
}

/* ---- the server's socket ---- */

static lws_callback_function *upstream_cb;

/* The connections that got as far as talking to tci.c (the server's thread). One refused on the way also
 * ends with CLOSED, and tci.c would take that for a program leaving: it never hears of those. */
#define TCI_MAX 16
static struct lws *talking[TCI_MAX];

static int talking_slot(const struct lws *wsi) {
  for (int i = 0; i < TCI_MAX; i++) if (talking[i] == wsi) return i;
  return -1;
}

static int guard_cb(struct lws *wsi, enum lws_callback_reasons reason, void *user, void *in, size_t len) {
  if (reason == LWS_CALLBACK_FILTER_NETWORK_CONNECTION) {
    const struct lws_filter_network_conn_args *a = user;
    if (a != NULL && !droid_net_ok(a->accept_fd)) {
      droid_log("TCI: refused a connection from outside");
      return 1;
    }
    return 0;
  }
  if (reason == LWS_CALLBACK_FILTER_PROTOCOL_CONNECTION) {
    char origin[256] = "";
    if (lws_hdr_total_length(wsi, WSI_TOKEN_ORIGIN) > 0 &&
        (lws_hdr_copy(wsi, origin, sizeof origin, WSI_TOKEN_ORIGIN) < 0 || !strncasecmp(origin, "http", 4) ||
         !strcasecmp(origin, "null"))) {
      droid_log("TCI: refused a web page (%s)", origin);
      return 1;
    }
  }
  if (reason == LWS_CALLBACK_ESTABLISHED) {
    int k = talking_slot(NULL);
    if (k < 0) return -1;   /* full */
    talking[k] = wsi;
    atomic_fetch_add(&clients, 1);
  } else if (reason == LWS_CALLBACK_CLOSED) {
    int k = talking_slot(wsi);
    if (k < 0) return 0;
    talking[k] = NULL;
    atomic_fetch_sub(&clients, 1);
  }
  return upstream_cb(wsi, reason, user, in, len);
}

struct lws_context *droid_tci_create_context(const struct lws_context_creation_info *info) {
  memset(talking, 0, sizeof talking);
  atomic_store(&clients, 0);
  static struct lws_protocols guarded[8];
  struct lws_context_creation_info i = *info;
  int n = 0;
  for (; n < 7 && info->protocols[n].name; n++) {
    upstream_cb = info->protocols[n].callback;   /* the same one for all of tci.c's */
    guarded[n] = info->protocols[n];
    guarded[n].callback = guard_cb;
  }
  memset(&guarded[n], 0, sizeof guarded[n]);
  i.protocols = guarded;
  if (!atomic_load(&net_ok)) i.iface = "127.0.0.1";
  /* a laptop that drops off the WiFi never says goodbye: notice within about 10 s */
  i.ka_time = 4;
  i.ka_interval = 2;
  i.ka_probes = 3;
  i.options &= ~(uint64_t)LWS_SERVER_OPTION_DO_SSL_GLOBAL_INIT;   /* built without TLS */
  struct lws_context *c = lws_create_context(&i);
  atomic_store(&failed, c == NULL);
  return c;
}

/* ---- start, stop, settings (loop thread, or with it stopped) ---- */

static void server_off(void) {
  if (!on) return;
  shutdown_tci();
  on = 0;
  atomic_store(&failed, 0);
  droid_log("TCI: server off");
}

static void server_update(void) {
  int want = want_on && !atomic_load(&droid_playback_on);
  if (on && (!want || on_net != want_net || on_port != want_port)) server_off();
  if (on || !want) return;
  on = 1;
  on_net = want_net;
  on_port = want_port;
  atomic_store(&net_ok, want_net);
  atomic_store(&failed, 0);
  tci_port = want_port;
  launch_tci();
  droid_log("TCI: server on port %d, %s", want_port, want_net ? "the phone and the network" : "the phone only");
}

static void cw_stop(void) {
  if (atomic_exchange(&cw_text, 0)) cw_engine_clear();
}

static void unkey(const char *why) {
  cw_stop();
  if (rtty_engine_is_active()) rtty_engine_abort();
  if (!keyed) return;
  keyed = 0;
  droid_log("TCI: %s: back to receive", why);
  droid_tx_off_now();
}

void droid_tci_apply(int field, double v) {
  RECEIVER *rx = active_receiver;
  switch (field) {
  case TCIF_ON: want_on = v != 0; server_update(); break;
  case TCIF_NET: want_net = v != 0; server_update(); break;
  case TCIF_PORT: if (v >= 1025 && v <= 65535) { want_port = (int)v; server_update(); } break;
  case TCIF_TX:
    atomic_store(&may_tx, v != 0);
    if (v == 0) unkey("TCI may no longer transmit");
    break;
  case TCIF_RX_ATT: {   /* rigctl_menu.c tci_rxaudio_gain_cb */
    static const double scale[] = { 1.0, 0.70710678, 0.50118723, 0.25118864 };   /* 0, -3, -6, -12 dB */
    int k = (int)v;
    if (rx != NULL && k >= 0 && k < 4) rx->tci_rxaudio_scale = scale[k];
    break;
  }
  case TCIF_TX_ATT: if (can_transmit) transmitter->tci_tx_audio_gain_db = v != 0 ? -3 : 0; break;
  case TCIF_TX_ONLY: tci_txonly = v != 0; break;
  case TCIF_IQ_SWAP: tci_iq_swap = v != 0; break;
  case TCIF_IQ_CONJ: tci_iq_conjugate = v != 0; break;
  case TCIF_UPPER: tci_cmd_uppercase = v != 0; break;
  case TCIF_DEBUG: tci_debug = v != 0; break;
  default: break;
  }
}

void droid_tci_stop(void) {
  want_on = 0;
  cw_stop();
  if (rtty_engine_is_active()) rtty_engine_abort();
  keyed = 0;
  held_us = 0;
  server_off();
}

void droid_tci_timeout(void) {   /* transmit.c: the TX timeout fires */
  if (!keyed) return;
  keyed = 0;
  held_us = g_get_monotonic_time();
  cw_stop();
  if (rtty_engine_is_active()) rtty_engine_abort();
}

void droid_tci_poll(void) {
  long long t = g_get_monotonic_time();
  if (keyed && !radio_is_transmitting() && t - keyed_us > 1000000) keyed = 0;
  if (atomic_load(&cw_text)) {
    if (atomic_load(&clients) <= 0) cw_stop();
    else if (t - atomic_load(&cw_us) > 1000000 && cw_engine_buffer_used() == 0 && !atomic_load(&CAT_cw_is_active))
      atomic_store(&cw_text, 0);
  }
}

void droid_tci_get(double *o) {   /* any thread */
  o[TCIS_ON] = on;
  o[TCIS_CLIENTS] = atomic_load(&clients);
  o[TCIS_ERROR] = atomic_load(&failed);
  o[TCIS_REFUSED] = atomic_load(&refused);
  o[TCIS_HELD] = atomic_load(&held_count);
}

/* ---- deskHPSDR's functions and variables tci.c uses, without the widgets ---- */

int tci_iq_swap, tci_iq_conjugate, tci_cmd_uppercase;
int active_device_index;        /* the HL2 is the only one discovered */
int display_extra_sliders;

int ext_normalize_rx_filter_band(int mode, int *low, int *high) {
  if (low == NULL || high == NULL) { return 0; }
  int a = abs(*low), b = abs(*high);
  switch (mode) {
  case modeLSB:
  case modeDIGL:
    *low = -(a > b ? a : b);
    *high = -(a < b ? a : b);
    break;
  case modeUSB:
  case modeDIGU:
    *low = a < b ? a : b;
    *high = a > b ? a : b;
    break;
  default:
    if (*low > *high) {
      int tmp = *low;
      *low = *high;
      *high = tmp;
    }
    break;
  }
  return *low < *high;
}

int ext_rx_filter_update(void *data) {
  EXT_RX_FILTER_UPDATE *fu = data;
  if (fu == NULL) { return G_SOURCE_REMOVE; }
  int id = fu->receiver_id, low = fu->low, high = fu->high;
  g_free(fu);
  if (id < 0 || id >= receivers || receiver[id] == NULL) { return G_SOURCE_REMOVE; }
  int mode = vfo[id].mode, matched = -1;
  if (mode < 0 || mode >= MODES || !ext_normalize_rx_filter_band(mode, &low, &high)) { return G_SOURCE_REMOVE; }
  for (int i = 0; i < FILTERS && matched < 0; i++) {
    if (filters[mode][i].low == low && filters[mode][i].high == high) { matched = i; }
  }
  if (matched < 0) {
    matched = filterVar1;
    filters[mode][filterVar1].low = low;
    filters[mode][filterVar1].high = high;
  }
  vfo[id].filter = matched;
  rx_filter_changed(receiver[id]);
  return G_SOURCE_REMOVE;
}

static double clampd(double v, double lo, double hi) { return v < lo ? lo : v > hi ? hi : v; }

int ext_set_af_gain(void *data) {
  EXT_AF_GAIN_UPDATE *u = data;
  if (u != NULL && u->receiver_id >= 0 && u->receiver_id < receivers) set_af_gain(u->receiver_id, clampd(u->value, -40.0, 0.0));
  g_free(u);
  return G_SOURCE_REMOVE;
}

int ext_set_agc_gain(void *data) {
  EXT_AGC_GAIN_UPDATE *u = data;
  if (u != NULL && u->receiver_id >= 0 && u->receiver_id < receivers) set_agc_gain(u->receiver_id, clampd(u->value, -20.0, 120.0));
  g_free(u);
  return G_SOURCE_REMOVE;
}

int ext_set_agc_mode(void *data) {
  EXT_AGC_MODE_UPDATE *u = data;
  if (u != NULL && u->receiver_id >= 0 && u->receiver_id < receivers && u->agc >= 0 && u->agc < AGC_LAST) {
    receiver[u->receiver_id]->agc = u->agc;
    rx_set_agc(receiver[u->receiver_id]);
  }
  g_free(u);
  return G_SOURCE_REMOVE;
}

/* an IQ client's sample rate: the app owns that (it restarts the stream); the client gets the rate there is */
int ext_set_iq_samplerate(void *data) {
  (void)data;
  return G_SOURCE_REMOVE;
}

void update_anf(void) { droid_dsp_update_anf(); }          /* noise_menu.c */
void update_notch(void) { rx_set_notch(active_receiver); }

/* spots on the spectrum: later in M8 */
void pan_add_dx_spot_source(double freq_khz, const char *dxcall, PAN_SPOT_SOURCE source) { (void)freq_khz; (void)dxcall; (void)source; }
void pan_delete_dx_spot(const char *dxcall) { (void)dxcall; }
void pan_clear_labels(void) {}

void sliders_set_popup_nonmodal(gboolean enabled) { (void)enabled; }
void update_drive_scale(void) {}
void update_slider_af_gain_btn(void) {}
void update_slider_squelch(RECEIVER *rx) { (void)rx; }
