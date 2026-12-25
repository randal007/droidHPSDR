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
#include <math.h>
#include <stdatomic.h>
#include <unistd.h>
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
#include "tci_audio.h"
#include "transmitter.h"
#include "vfo.h"

#include "droid_app.h"
#include "app_tx.h"
#include "rade_mode.h"

/* what the TCI page asks for, what runs now (loop thread) */
static int want_on, want_net, want_port = 40001;
static int on, on_net, on_port;

static atomic_int may_tx;       /* "TCI may transmit" */
static atomic_int net_ok;       /* "My network too", for the server's thread */
static atomic_int failed;       /* the port couldn't be opened */
static atomic_int refused;      /* times a program was refused (the UI shows it when this grows) */
static atomic_int held_count;   /* ... after the TX timeout */
static atomic_int clients;      /* programs connected */
static atomic_int closing;      /* the server is being shut down */
int droid_tci_count;            /* tci.c's own count goes here, not into CAT's cat_control; not used */

static atomic_int keyed;        /* a TCI program has the radio transmitting */
static atomic_llong keyed_us;
static atomic_llong held_us;    /* the TX timeout ended that: when it last asked again; 0 = not held */

/* CW text from a TCI program being sent, and the connection it came from: the poll stops it when that closes */
static atomic_int cw_text, cw_gone;
static atomic_llong cw_us;
static struct lws *_Atomic cw_from;
static __thread struct lws *here;   /* the server's thread: the connection it is serving */
static __thread int on_server;      /* this is the server's thread */

static double clampd(double v, double lo, double hi) { return v < lo ? lo : v > hi ? hi : v; }

static int allowed(void) {
  if (atomic_load(&may_tx)) return 1;
  atomic_fetch_add(&refused, 1);
  return 0;
}

/* to transmit: also not into an FT8 over, which one of the two would cut off (code review) */
static int may_key(void) {
  if (!allowed()) return 0;
  if (!app_tx_keyed()) return 1;
  atomic_fetch_add(&refused, 1);
  return 0;
}

/* after the TX timeout: not until the program says RX, or stops asking for 5 s */
static int is_held(void) {
  long long t = g_get_monotonic_time(), h = atomic_load(&held_us);
  if (h == 0) return 0;
  if (t - h > 5000000) {
    atomic_store(&held_us, 0);
    return 0;
  }
  atomic_store(&held_us, t);
  atomic_fetch_add(&held_count, 1);
  return 1;
}

static void key_down(void) {
  atomic_store(&keyed_us, g_get_monotonic_time());
  atomic_store(&keyed, 1);
}

int droid_tci_keyed(void) { return atomic_load(&keyed); }

static void cw_stop(void) {
  atomic_store(&cw_gone, 0);
  atomic_store(&cw_from, NULL);
  if (!atomic_exchange(&cw_text, 0)) return;
  cw_engine_clear();
  if (cw_engine_get_terminal()) cw_engine_set_terminal(0);   /* else the CW engine holds MOX with nothing left to send */
}

static int rtty_abort_cb(void *data) {
  (void)data;
  if (rtty_engine_is_active()) rtty_engine_abort();
  return G_SOURCE_REMOVE;
}

/* ---- the calls CMakeLists.txt renames in tci.c, rtty_engine.c and transmitter.c ---- */

int droid_tci_mox(void *data) {   /* ext_mox_update(), on the loop thread */
  if (GPOINTER_TO_INT(data)) {
    if (!may_key() || is_held()) return G_SOURCE_REMOVE;
    if (tune && block_cat_rx_if_tune) return G_SOURCE_REMOVE;   /* "Ignore CAT during TUNE": not from here either */
    if (droid_tx_refuse_reason()) return G_SOURCE_REMOVE;
    key_down();
  } else {
    atomic_store(&held_us, 0);
    if (!atomic_load(&keyed)) return G_SOURCE_REMOVE;           /* the operator's own */
  }
  return droid_mox_request(data);
}

/* ext_mox_update_immediate(), only ever with 0: a program leaves or stops. tci.c may still take it for the one
 * transmitting after a refusal, or after the operator took over. */
int droid_tci_mox_now(void *data) {
  if (!atomic_load(&keyed)) return G_SOURCE_REMOVE;
  return ext_mox_update_immediate(data);
}

int ext_tune_update(void *data) {   /* tci.c only: the app's own TUNE, with its checks and the tuner start */
  int state = GPOINTER_TO_INT(data);
  if (state ? !may_key() || is_held() : !atomic_load(&may_tx)) return G_SOURCE_REMOVE;
  if (state) key_down(); else atomic_store(&held_us, 0);
  droid_tx_apply(TX_TUNE, state);
  return G_SOURCE_REMOVE;
}

void droid_tci_rtty_mox(int state) {   /* rtty_engine.c's radio_set_mox(1), on the loop thread, with its lock held */
  if (!state) {
    radio_set_mox(0);
    return;
  }
  if (!may_key() || is_held() || droid_tx_refuse_reason()) {
    g_idle_add(rtty_abort_cb, NULL);   /* or it would go out with the operator's next PTT */
    return;
  }
  key_down();
  radio_mox_update(1);
}

/* rtty_engine.c's radio_set_mox_immediate(0), when it is done or aborted: not if the operator or an app has taken over */
void droid_tci_rtty_off(int state) {
  if (state || (!droid_tx_operator_ptt() && !tune && !app_tx_keyed())) radio_set_mox_immediate(state);
}

static int rtty_ok(void) { return may_key() && !is_held() && droid_tx_refuse_reason() == 0; }
int droid_tci_rtty_start(void) { return rtty_ok() ? rtty_engine_start() : 0; }
int droid_tci_rtty_text(const char *text) { return rtty_ok() ? rtty_engine_queue_text(text) : 0; }

static int cw_ok(void) {
  if (!may_key()) return 0;
  if (here != NULL) {
    atomic_store(&cw_from, here);
    atomic_store(&cw_gone, 0);
  } else if (!atomic_load(&cw_text)) {
    return 0;   /* tci.c goes on with a message it began, but that was stopped since */
  }
  atomic_store(&cw_us, g_get_monotonic_time());
  atomic_store(&cw_text, 1);
  return 1;
}
int droid_tci_cw_text(const char *text) { return cw_ok() ? cw_engine_queue_text(text) : 0; }
int droid_tci_cw_char(char c) { return cw_ok() ? cw_engine_queue_char(c) : 0; }
void droid_tci_cw_terminal(int enabled) { if (!enabled || cw_ok()) cw_engine_set_terminal(enabled); }
int droid_tci_sending_cw(void) { return atomic_load(&cw_text); }

void droid_tci_drive(double value) {
  if (allowed()) radio_set_drive(value < 0 ? 0 : value > 100 ? 100 : value);
}

/* transmitter.c: a program's audio replaces the microphone only in a transmission of its own. tci.c connects it
 * before the radio has said yes, so a refused program's would go out with the operator's next PTT, or trigger VOX. */
static _Atomic double tx_gain = 0.70794578;   /* the TCI page's slider; tci_audio.c itself knows only 0 and -3 dB (deskHPSDR's default) */
void droid_tci_mic(double *sample) {
  if (app_tx_mic(sample)) return;   /* an app's over (apps/common/app_tx.c) */
  if (!atomic_load(&keyed)) { droid_rade_mic(sample); return; }
  if (!tci_audio_tx_enabled()) {
    tci_get_next_mic_sample(sample);
    return;
  }
  *sample = 0.0;   /* before the program's audio has arrived, and where it runs dry: silence, not the live mic */
  tci_get_next_mic_sample(sample);
  *sample *= atomic_load(&tx_gain);
}
int droid_tci_mic_on(void) { return atomic_load(&keyed) && tci_audio_tx_enabled(); }

/* tci.c runs some commands on the loop thread between these two calls, one at a time. One of them writes the
 * tune drive itself: put back what it wasn't allowed to change. (A band change brings that band's own.) */
void sliders_set_popup_nonmodal(gboolean begin) {
  static int drive, use_drive, band, bs_drive;
  if (transmitter == NULL || !can_transmit) return;
  int b = vfo[vfo_get_tx_vfo()].band;
  BANDSETTINGS *bs = band_get_settings(b);
  if (begin) {
    drive = transmitter->tune_drive;
    use_drive = transmitter->tune_use_drive;
    band = b;
    bs_drive = bs != NULL ? bs->tune_drive : 0;
  } else if (!atomic_load(&may_tx) && b == band && (transmitter->tune_drive != drive || transmitter->tune_use_drive != use_drive)) {
    transmitter->tune_drive = drive;
    transmitter->tune_use_drive = use_drive;
    if (bs != NULL) bs->tune_drive = bs_drive;
    atomic_fetch_add(&refused, 1);
    tci_tune_drive_changed();   /* tci.c has already told everybody the other value */
  }
}

/* A program that sends hundreds of commands waits here for room in the table everything shares (and TCP slows
 * it down), or others' callbacks, such as the radio's PTT release, would be lost. Only the server's thread. */
guint droid_tci_idle_add(GSourceFunc function, gpointer data) {
  while (on_server && !atomic_load(&closing) && droid_compat_free_sources() < 512) usleep(2000);
  return g_idle_add(function, data);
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
  on_server = 1;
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
    if (atomic_load(&cw_from) == wsi) atomic_store(&cw_gone, 1);
  }
  here = wsi;
  int r = upstream_cb(wsi, reason, user, in, len);
  here = NULL;
  return r;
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

static void unkey(const char *why) {
  cw_stop();
  if (rtty_engine_is_active()) rtty_engine_abort();
  if (!atomic_exchange(&keyed, 0)) return;
  droid_log("TCI: %s: back to receive", why);
  droid_tx_program_off();
}

static void server_off(void) {
  if (!on) return;
  unkey("the server is switched off");   /* shutdown_tci() forgets who transmits before they are gone */
  atomic_store(&closing, 1);
  shutdown_tci();
  atomic_store(&closing, 0);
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
  /* the two levels, dB: sliders (Randal), where deskHPSDR has 0 / -3 / -6 / -12 and 0 / -3 */
  case TCIF_RX_GAIN: if (rx != NULL) rx->tci_rxaudio_scale = pow(10.0, 0.05 * clampd(v, -40.0, 20.0)); break;
  case TCIF_TX_GAIN:
    atomic_store(&tx_gain, pow(10.0, 0.05 * clampd(v, -40.0, 0.0)));
    if (can_transmit) transmitter->tci_tx_audio_gain_db = 0;
    break;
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
  server_off();
  atomic_store(&held_us, 0);
}

void droid_tci_timeout(void) {   /* transmit.c: the TX timeout fires */
  if (rtty_engine_is_active()) rtty_engine_abort();
  if (!atomic_exchange(&keyed, 0)) return;
  atomic_store(&held_us, g_get_monotonic_time());
  cw_stop();
}

/* The operator presses PTT or TUNE, or the mic's PTT: the radio is theirs from here. */
void droid_tci_operator(void) {
  atomic_store(&keyed, 0);
  cw_stop();
  if (rtty_engine_is_active()) rtty_engine_abort();   /* its MOX off: droid_tci_rtty_off() */
}

void droid_tci_poll(void) {
  long long t = g_get_monotonic_time();
  if (atomic_load(&keyed) && !radio_is_transmitting() && t - atomic_load(&keyed_us) > 1000000) atomic_store(&keyed, 0);
  if (atomic_load(&keyed) && atomic_load(&clients) <= 0) unkey("no program is left");
  if (atomic_load(&cw_text)) {
    if (atomic_load(&clients) <= 0 || atomic_load(&cw_gone)) cw_stop();
    else if (t - atomic_load(&cw_us) > 1000000 && cw_engine_buffer_used() == 0 && !atomic_load(&CAT_cw_is_active) &&
             !cw_engine_get_terminal())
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
void update_notch(void) { rx_set_notch(active_receiver); rx_frequency_changed(active_receiver); droid_notch_follow(); }

/* Spots from a TCI program (its log, its cluster window): queued here, taken a few times a second by
 * Spots.kt, which keeps all spots. Full: the oldest goes. */
#define SPOTQ 256
static pthread_mutex_t spot_lock = PTHREAD_MUTEX_INITIALIZER;
static struct { char what; long long hz; char call[32]; } spotq[SPOTQ];
static int spot_first, spot_count;

static void spot_put(char what, long long hz, const char *call) {
  pthread_mutex_lock(&spot_lock);
  if (what == 'C') spot_count = 0;   /* all gone anyway */
  if (spot_count == SPOTQ) { spot_first = (spot_first + 1) % SPOTQ; spot_count--; }
  int i = (spot_first + spot_count++) % SPOTQ, n = 0;
  spotq[i].what = what;
  spotq[i].hz = hz;
  /* plain characters only: it becomes a Java string, with | and a new line between the parts */
  for (; *call && n < (int)sizeof spotq[i].call - 1; call++)
    if (*call > ' ' && *call < 127 && *call != '|') spotq[i].call[n++] = *call;
  spotq[i].call[n] = 0;
  pthread_mutex_unlock(&spot_lock);
}

void droid_spots_take(char *b, size_t size) {   /* one a line: A (add), D (delete) or C (clear all)|Hz|call */
  size_t n = 0;
  b[0] = 0;
  pthread_mutex_lock(&spot_lock);
  while (spot_count > 0 && n + 64 < size) {
    n += (size_t)snprintf(b + n, size - n, "%c|%lld|%s\n", spotq[spot_first].what, spotq[spot_first].hz, spotq[spot_first].call);
    spot_first = (spot_first + 1) % SPOTQ;
    spot_count--;
  }
  pthread_mutex_unlock(&spot_lock);
}

void pan_add_dx_spot_source(double freq_khz, const char *dxcall, PAN_SPOT_SOURCE source) {
  (void)source;   /* only TCI's come this way */
  if (dxcall != NULL && freq_khz > 0.0 && freq_khz < 1e9) spot_put('A', (long long)(freq_khz * 1000.0 + 0.5), dxcall);
}
void pan_delete_dx_spot(const char *dxcall) { if (dxcall != NULL && dxcall[0]) spot_put('D', 0, dxcall); }
void pan_clear_labels(void) { spot_put('C', 0, ""); }

void update_drive_scale(void) {}
void update_slider_af_gain_btn(void) {}
void update_slider_squelch(RECEIVER *rx) { (void)rx; }
