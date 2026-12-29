/*
 * transmit.c — M7, transmit: what deskHPSDR's radio.c (and a few lines of
 * ext.c, sliders.c, actions.c, toolset.c) does around upstream's
 * transmitter.c, which droidHPSDR compiles unchanged.
 *
 * radio.c itself is not compiled (it is the GTK main window), so its
 * transmit functions are copied here, unchanged except that the lines
 * that move GTK panels are left out: rxtx(), radio_set_mox(),
 * radio_set_tune(), radio_set_vox(), the drive level for the HL2, the TX
 * inhibit sources. Where droidHPSDR adds something it says so.
 *
 * droidHPSDR's own safety (docs/M7-INVENTORY.md, Randal's answers):
 *   - "Transmit enabled" (the TX page's safety switch, off until switched
 *     on) and the demo band work as one more TX inhibit source, so every
 *     upstream way into transmit (MOX, TUNE, VOX, the HL2+ mic PTT) is
 *     refused by upstream's own radio_get_tx_inhibit() check;
 *   - the screen PTT is held: the UI repeats it while the finger is down,
 *     and the radio goes back to receive when the repeats stop (a lost
 *     "release" can't leave it transmitting);
 *   - a TX timeout (default 2 min) ends any transmission;
 *   - VOX is off at every start;
 *   - CW (step 3, cw.c): the radio's keyer is armed only while transmitting
 *     is allowed, and the timeout disarms it;
 *   - the radio leaves transmit before the stream stops (radio_core.c).
 *   - VOX (step 2) goes through upstream's vox.c and the same checks, and
 *     is refused out of band like the screen PTT.
 *
 * Step 2, the TX audio chain: the lines of tx_menu.c, equalizer_menu.c and
 * vox_menu.c that store a setting (per mode where deskHPSDR keeps it per
 * mode: mode_settings[] + copy_mode_settings()) and hand it to WDSP
 * (tx_set_compressor / tx_set_dexp / tx_set_equalizer), without the dialogs.
 *
 * Copied from deskHPSDR: radio.c, ext.c, sliders.c set_drive(), actions.c
 * (TUNE_T), toolset.c sort_cfc() / sort_tx_eq(), tx_menu.c spinbtn_cb() /
 * chkbtn_cb(), equalizer_menu.c enable_cb() / freq_changed_cb() /
 * gain_changed_cb(), vox_menu.c: (C) 2015 John Melton
 * G0ORX/N6LYT, 2024-2026 Heiko Amft DL1BZ (Project deskHPSDR),
 * GPL-3.0-or-later.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <ctype.h>
#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <unistd.h>
#include <sys/stat.h>
#include <gtk/gtk.h>
#include <wdsp.h>

#include "audio.h"
#include "band.h"
#include "channel.h"
#include "ext.h"
#include "main.h"
#include "message.h"
#include "mode.h"
#include "new_protocol.h"
#include "old_protocol.h"
#include "property.h"
#include "rtty_engine.h"
#include "radio.h"
#include "receiver.h"
#include "sliders.h"
#include "tci.h"
#include "toolset.h"
#include "transmitter.h"
#include "tx_off.h"
#include "vfo.h"
#include "vox.h"

#include "droid_app.h"
#include "xvtr_band.h"
#include "app_tx.h"
#include "../apps/winlink/wl_radio.h"
#include "rade_mode.h"
#undef get_band_from_frequency

/* ---- radio.c globals the transmit side uses (radio_state.c has the rest) ---- */
_Atomic int mox = 0;
_Atomic int vox = 0;
int pre_mox = 0;
int memory_tune = 0;
int full_tune = 0;
int OCfull_tune_time = 2800; // ms
int high_swr_seen = 0;
int pa_power = PA_5W;        /* droidHPSDR: only compute_power's table; the reading is the HL2's own at any value */
const int pa_power_list[] = {1, 5, 10, 15, 20, 25, 30, 50, 75, 100, 125, 200, 500, 1000};
double pa_trim[11];
double drive_max = 100.0;
double drive_digi_max = 100.0; // maximum drive in DIGU/DIGL
int tx_filter_low = 100;
int tx_filter_high = 2900;
int use_tx_audiochain = 1;
double vox_threshold = 0.001;
double vox_hang = 250.0;
int cw_ramp_width = 9;                 // default value (in ms)
int cw_breakin = 1;                    // 0=disabled 1=enabled
const int tx_dialog_height = 400;
int have_radioberry1 = 0;
int have_radioberry2 = 0;
int have_radioberry3 = 0;
static int pre_tune_mode;
static int pre_tune_cw_internal;
/* main.c: the GTK window (never created here) */
int full_screen;
int use_wayland;
GtkWidget *top_window = NULL;
GtkWidget *topgrid;
/* voice_keyer.c: the voice keyer is not built yet (is_cap: actions.c) */
int is_vk = 0;

/* ---- droidHPSDR's transmit state ---- */
static atomic_int tx_enabled;          /* the safety switch (TX page) */
static atomic_int tx_timeout_s = 120;  /* 0: off */
static atomic_llong ptt_seen_us;       /* last screen PTT repeat */
static atomic_int ptt_screen;          /* the screen PTT holds MOX */
static atomic_int timeouts;            /* times the timeout ended a transmission */
static atomic_int refused;             /* last refusal reason, for the UI (TXR_*) */
static long long tx_since_us;          /* when this transmission started (loop thread) */
static atomic_int tx_since_s;          /* seconds on the air, for the UI */
static atomic_int timed_out;           /* why a screen PTT was ended (TXR_TIMEOUT, TXR_BAND, TXR_MOVED): no TX until it is released */
static atomic_int vox_refusals;        /* VOX refused out of band, for the UI */
static atomic_int pa_file_ok;          /* last PA calibration Save (1, -1 failed) / Load (2, -2 failed) */
/* remote section 6: the server's limits (droid_app.h); the app keeps these */
atomic_int droid_drive_cap = 100;
atomic_int droid_tx_time_cap = 0;
atomic_int droid_link_silent = 0;

/* the TX timeout that applies: the TX page's, within the server's limit */
int droid_tx_time_limit(void) {
  int l = atomic_load(&tx_timeout_s), cap = atomic_load(&droid_tx_time_cap);
  return cap > 0 && (l <= 0 || l > cap) ? cap : l;
}

static long long now_us(void) { return g_get_monotonic_time(); }

/* The demo band and the safety switch hold the radio out of transmit, as
 * one more inhibit source next to upstream's hardware and serial ones. */
static atomic_int tx_stopped;   /* from a stop to the next start's first round: a PTT the protocol thread queued
                                 * meanwhile must not key the radio then (code review) */
void droid_tx_stopped(int on) { atomic_store(&tx_stopped, on); }
static int droid_blocked(void) {
  return !atomic_load(&tx_enabled) || atomic_load(&droid_playback_on) || !can_transmit || atomic_load(&tx_stopped) ||
         atomic_load(&droid_link_silent);
}

/* ---- radio.c: TX inhibit (hardware input, serial input) ---- */

static int inhibit_reason(void) {
  if (atomic_load(&droid_link_silent) && atomic_load(&tx_enabled)) return TXR_LINK;
  return droid_blocked() ? TXR_DISABLED : droid_tx_moved() ? TXR_MOVED : TXR_INHIBIT;
}

#define TX_INHIBIT_SOURCE_HARDWARE 0x01
#define TX_INHIBIT_SOURCE_SERIAL   0x02

static gint tx_inhibit_sources = 0;

int radio_get_tx_inhibit(void) {
  /* droidHPSDR: || the rest. Moved: the radio is still on the old band (headless/xvtr_view.h) */
  return g_atomic_int_get(&tx_inhibit_sources) != 0 || droid_blocked() || droid_tx_moved();
}

static void radio_set_tx_inhibit_source(gint source, int state) {
  gint previous;
  if (state) {
    previous = __atomic_fetch_or(&tx_inhibit_sources, source, __ATOMIC_SEQ_CST);
    if (previous == 0) {
      g_idle_add(ext_mox_update_immediate, GINT_TO_POINTER(0));
    }
  } else {
    __atomic_fetch_and(&tx_inhibit_sources, ~source, __ATOMIC_SEQ_CST);
  }
}

void radio_set_hardware_tx_inhibit(int state) {
  radio_set_tx_inhibit_source(TX_INHIBIT_SOURCE_HARDWARE, state);
}

void radio_set_serial_tx_inhibit(int state) {
  radio_set_tx_inhibit_source(TX_INHIBIT_SOURCE_SERIAL, state);
}

/* ---- radio.c: RX/TX switching. The GTK panel moves are left out:
 *      droidHPSDR's screen follows radio_is_transmitting() itself. ---- */

/* What an app or RADE sends is a finished signal: the speech processing, which deskHPSDR leaves on in USB-D when it was
 * switched on there, would only spoil it (and widen PSK31). Off while it goes out, as for a recording played back
 * (transmitter.c, tx_xmit_captured_data_start()); what's set stays set. */
static int speech_off;
/* RADE V1 as it's made is only 12 dB down beside its carriers. Not over a program's or an app's own sound. Also from the
 * loop during an over: V1 for V2, another TX filter (WDSP does nothing when it's the same). */
int droid_tci_mic_on(void);                     /* tci_app.c: a program sends its own sound */
static void rade_width(void) {
  double low, high;
  if (droid_rade_on(&low, &high) && !droid_tci_mic_on() && !app_tx_keyed()) SetTXABandpassFreqs(transmitter->id, low, high);
}
static void speech_out_of_it(void) {
  int id = transmitter->id;
  SetTXAEQRun(id, 0);
  SetTXALevelerSt(id, 0);
  SetTXAPHROTRun(id, 0);
  SetTXACFCOMPPeqRun(id, 0);
  SetTXACFCOMPRun(id, 0);
  SetTXAosctrlRun(id, 0);
  SetTXACompressorRun(id, 0);
  rade_width();
  if (!speech_off) droid_log("speech processing off: an app's or RADE's signal");
  speech_off = 1;
}
static void speech_back(void) {
  if (!speech_off) return;
  speech_off = 0;
  tx_set_equalizer(transmitter);
  tx_set_compressor(transmitter);
  tx_set_bandpass(transmitter);
  droid_log("speech processing back as it is set");
}

static void rxtx(int state) {
  int i;
  if (!can_transmit) {
    t_print("WARNING: rxtx called but no transmitter!");
    return;
  }
  //
  // Abort any running Capture, Transmit, Replay
  //
  switch (capture_state) {
  case CAP_RECORDING:
    capture_state = CAP_RECORD_DONE;
    schedule_action(CAPTURE, PRESSED, 0);
    break;
  case CAP_XMIT:
    capture_state = CAP_XMIT_DONE;
    schedule_action(capture_trigger_action, PRESSED, 0);
    break;
  case CAP_REPLAY:
    capture_state = CAP_REPLAY_DONE;
    schedule_action(REPLAY, PRESSED, 0);
    break;
  }
  pre_mox = state && !duplex;
  if (state) droid_tx_begins();   /* headless/xvtr_view.h */
  if (state && !tune) radio_calc_drive_level();   /* an app's own drive, or the radio's again */
  if (state) {
    droid_xvtr_drive(1);   /* droidHPSDR: this band's; a program may have tuned here just now */
    radio_set_alex_antennas();
    // switch to tx
    RECEIVER *rx_feedback = receiver[PS_RX_FEEDBACK];
    RECEIVER *tx_feedback = receiver[PS_TX_FEEDBACK];
    if (rx_feedback) { rx_feedback->samples = 0; }
    if (tx_feedback) { tx_feedback->samples = 0; }
    if (!duplex) {
      // Start all WDSP receiver slew-downs first so they can run in parallel.
      // Do not proceed until every receiver has completed its flush.
      for (i = 0; i < receivers; i++) {
        rx_begin_off(receiver[i]);
      }
      for (i = 0; i < receivers; i++) {
        rx_wait_off(receiver[i]);
      }
      for (i = 0; i < receivers; i++) {
        receiver[i]->displaying = 0;
        rx_set_displaying(receiver[i]);
      }
    }
    if (transmitter->puresignal) {
      tx_ps_mox(transmitter, 1);
    }
    double low, high;
    if (app_tx_keyed() || droid_rade_on(&low, &high)) speech_out_of_it();
    else speech_back();
    tx_on(transmitter);
    transmitter->displaying = 1;
    tx_set_displaying(transmitter);
  } else {
    // switch to rx
    if (transmitter->puresignal) {
      tx_ps_mox(transmitter, 0);
    }
    tx_off(transmitter);
    speech_back();
    transmitter->displaying = 0;
    tx_set_displaying(transmitter);
    if (!duplex) {
      //
      // Set parameters for the "silence first RXIQ samples after TX/RX transition" feature
      // the default is "no silence", that is, fastest turnaround.
      // Seeing "tails" of the own TX signal (from crosstalk at the T/R relay) has been observed
      // for RedPitayas (the identify themself as STEMlab or HERMES) and HermesLite2 devices,
      // we also include the original HermesLite in this list (which can be enlarged if necessary).
      //
      int do_silence = 0;
      if (device == DEVICE_HERMES_LITE2 || device == DEVICE_HERMES_LITE ||
          device == DEVICE_HERMES || device == DEVICE_STEMLAB || device == DEVICE_STEMLAB_Z20) {
        //
        // These systems get a significant "tail" of the RX feedback signal into the RX after TX/RX,
        // leading to AGC pumping. The problem is most severe if there is a carrier until the end of
        // the TX phase (TUNE, AM, FM), the problem is virtually non-existent for CW, and of medium
        // importance in SSB. On the other hand, one wants a very fast turnaround in CW.
        // So there is no "muting" for CW, 31 msec "muting" for TUNE/AM/FM, and 16 msec for other modes.
        //
        // Note that for doing "TwoTone" the silence is built into tx_set_twotone().
        //
        switch (vfo_get_tx_mode()) {
        case modeCWU:
        case modeCWL:
          do_silence = 0; // no "silence"
          break;
        case modeAM:
        case modeFMN:
          do_silence = 5; // leads to 31 ms "silence"
          break;
        default:
          do_silence = 6; // leads to 16 ms "silence"
          break;
        }
        if (tune) { do_silence = 5; } // 31 ms "silence" for TUNEing in any mode
      }
      for (i = 0; i < receivers; i++) {
#ifdef AUDIO_RINGBUFFER
        audio_reprime_output(receiver[i]);
#endif
        rx_on(receiver[i]);
        receiver[i]->displaying = 1;
        rx_set_displaying(receiver[i]);
        //
        // There might be some left-over samples in the RX buffer that were filled in
        // *before* going TX, delete them
        //
        receiver[i]->samples = 0;
        if (do_silence) {
          receiver[i]->txrxmax = receiver[i]->sample_rate >> do_silence;
        } else {
          receiver[i]->txrxmax = 0;
        }
        receiver[i]->txrxcount = 0;
      }
    }
  }
}

void radio_mox_update(int state) {
  if (!can_transmit) { return; }
  if (state && !TransmitAllowed()) {
    state = 0;
    tx_set_out_of_band(transmitter);
  }
  radio_set_mox(state);
  g_idle_add(ext_vfo_update, NULL);
}

void radio_mox_update_immediate(int state) {
  if (!can_transmit) { return; }
  if (state && !TransmitAllowed()) {
    state = 0;
    tx_set_out_of_band(transmitter);
  }
  radio_set_mox_immediate(state);
  g_idle_add(ext_vfo_update, NULL);
}

void radio_tune_update(int state) {
  if (!can_transmit) { return; }
  // Switching to TUNE is a mode transition, not a speech-tail operation.
  radio_set_mox_immediate(0);  // This will also cancel VOX and TUNE
  if (state && !TransmitAllowed()) {
    state = 0;
    tx_set_out_of_band(transmitter);
  }
  radio_set_tune(state);
  g_idle_add(ext_vfo_update, NULL);
}

static int radio_mox_uses_speech_audio(void) {
  int txmode = vfo_get_tx_mode();
  return txmode != modeCWL && txmode != modeCWU && !tune &&
         !transmitter->twotone && !transmitter->noise;
}

static void radio_set_mox_now(int state) {
  int was_tune = tune;
  if (!can_transmit) { return; }
  if (state && radio_get_tx_inhibit()) { return; }
  //
  // - setting MOX (no matter in which direction) stops TUNEing
  // - setting MOX (no matter in which direction) ends a pending VOX
  // - activating MOX while VOX is pending continues transmission
  // - deactivating MOX while VOX is pending makes a TX/RX transition
  //
  if (tune) {
    radio_set_tune(0);
  }
  vox_cancel();  // remove VOX hang/drain
  //
  // If MOX is activated while VOX is already pending,
  // then switch from VOX to MOX mode but no RX/TX
  // transition is necessary.
  //
  if (state != radio_is_transmitting()) {
    rxtx(state);
  }
  mox  = state;
  tune = 0;
  vox  = 0;
  update_slider_mic_gain_btn();
  if (!tci_is_applying() && (!was_tune || state)) {
    tci_mox_changed(state);
  }
  switch (protocol) {
  case NEW_PROTOCOL:
    schedule_high_priority();
    schedule_receive_specific();
    break;
  default:
    break;
  }
}

/* RADE (apps/rade): what was said last and the frame that says it's over still go out before the transmitter stops */
#define RADE_TAIL_US 1500000
static void radio_graceful_mox_off_complete(void);
static guint rade_tail;
static gint64 rade_tail_until;
static void rade_tail_cancel(void) {
  if (rade_tail == 0) return;
  g_source_remove(rade_tail);
  rade_tail = 0;
  droid_rade_tx_stop();                        /* talking on: a new over from the next sample */
}
static gboolean rade_tail_cb(gpointer data) {
  (void)data;
  if (radio_ptt) { rade_tail = 0; droid_rade_tx_stop(); return G_SOURCE_REMOVE; }   /* pressed again */
  if (!droid_rade_sent() && g_get_monotonic_time() < rade_tail_until) return G_SOURCE_CONTINUE;
  rade_tail = 0;
  if (!tx_off_request(TX_OFF_TARGET_MOX, radio_graceful_mox_off_complete)) radio_set_mox_now(0);
  return G_SOURCE_REMOVE;
}

static void radio_graceful_mox_off_complete(void) {
  /*
   * Hardware PTT is sampled in the protocol thread before its main-loop
   * update runs. If the footswitch was pressed again at the very end of the
   * guard interval, keep TX active instead of producing a short RX pulse.
   * (droidHPSDR: no serial CTS footswitch.)
   */
  if (radio_ptt) droid_rade_tx_stop();         /* RADE's over is over: a new one */
  radio_set_mox_now(radio_ptt ? 1 : 0);
  g_idle_add(ext_vfo_update, NULL);
}

void radio_set_mox(int state) {
  if (!can_transmit) { return; }
  if (state && radio_get_tx_inhibit()) { return; }
  if (!state && atomic_load_explicit(&CAT_rtty_is_active, memory_order_acquire)) {
    /* Manual/foreign MOX OFF aborts native RTTY immediately. */
    rtty_engine_abort();
    return;
  }
  if (state) {
    // PTT/MOX ON while an OFF operation is pending aborts that operation.
    // Since mox is still physically ON, radio_set_mox_now() performs no
    // RX/TX transition and transmission continues without an RX pulse.
    if (tx_off_pending_target(TX_OFF_TARGET_MOX)) droid_rade_tx_stop();
    tx_off_cancel_target(TX_OFF_TARGET_MOX);
    rade_tail_cancel();
    radio_set_mox_now(1);
    return;
  }
  if (mox && radio_mox_uses_speech_audio()) {
    vox_cancel();
    if (rade_tail != 0) { return; }            /* on its way */
    if (!tx_off_pending_target(TX_OFF_TARGET_MOX) && droid_rade_tx_end()) {
      rade_tail_until = g_get_monotonic_time() + RADE_TAIL_US;
      rade_tail = g_timeout_add(10, rade_tail_cb, NULL);
      update_slider_mic_gain_btn();
      return;
    }
    if (tx_off_request(TX_OFF_TARGET_MOX,
                       radio_graceful_mox_off_complete)) {
      // radio_get_mox() now reports the requested logical OFF state, while
      // radio_is_transmitting() remains true until the fence/guard completes.
      update_slider_mic_gain_btn();
      return;
    }
  }
  // CW, TUNE, inactive MOX and unsupported/conflicting states stop directly.
  radio_set_mox_now(0);
}

void radio_set_mox_immediate(int state) {
  tx_off_cancel();
  rade_tail_cancel();
  radio_set_mox_now(state);
}

int radio_get_mox(void) {
  return mox && !tx_off_pending_target(TX_OFF_TARGET_MOX) && rade_tail == 0;
}

void radio_set_vox(int state) {
  if (!can_transmit) { return; }
  if (mox || tune) { return; }
  if (state && radio_get_tx_inhibit()) { return; }
  if (state) {
    tx_off_cancel_target(TX_OFF_TARGET_VOX);
  }
  if (vox != state) {
    rxtx(state);
  }
  vox = state;
  schedule_high_priority();
  schedule_receive_specific();
}

static int app_tune, app_tune_hz;              /* TX_APP_TUNE: whose, and where */
void radio_set_tune(int state) {
  t_print("%s: mox=%d vox=%d tune=%d NewState=%d\n", __func__, mox, vox, tune, state);
  if (!can_transmit) { return; }
  if (state && radio_get_tx_inhibit()) { return; }
  int tune_changed = (tune != state);
  // if state==tune, this function is a no-op
  if (tune != state) {
    tx_off_cancel();
    rade_tail_cancel();
    vox_cancel();
    if (vox || mox) {
      rxtx(0);
      vox = 0;
      mox = 0;
    }
    if (state) {
      //
      // A clean solution is to disable compressor/CFC temporarily
      // while TUNEing (DL1YCF; see radio.c).
      //
      int _save_lev = transmitter->lev_enable;
      int _save_phrot = transmitter->phrot_enable;
      int _save_cfc  = transmitter->cfc;
      int _save_cfc_eq = transmitter->cfc_eq;
      int _save_cmpr = transmitter->compressor;
      transmitter->lev_enable = 0;
      transmitter->phrot_enable = 0;
      transmitter->cfc = 0;
      transmitter->cfc_eq = 0;
      transmitter->compressor = 0;
      // set off if TUNEing, but restore later
      tx_set_compressor(transmitter);
      //
      // Keep previous state in transmitter data, so we just need
      // call tx_set_compressor when TUNEing ends.
      //
      transmitter->lev_enable = _save_lev;
      transmitter->phrot_enable = _save_phrot;
      transmitter->cfc = _save_cfc;
      transmitter->cfc_eq = _save_cfc_eq;
      transmitter->compressor = _save_cmpr;
      if (transmitter->puresignal && ! transmitter->ps_oneshot) {
        //
        // So before start tuning: Reset PS engine (DL1YCF; see radio.c)
        //
        tx_ps_reset(transmitter);
        usleep(50000);
      }
      if (full_tune) {
        if (OCfull_tune_time != 0) {
          struct timeval te;
          gettimeofday(&te, NULL);
          tune_timeout = (te.tv_sec * 1000LL + te.tv_usec / 1000) + (long long) OCfull_tune_time;
        }
      }
      if (memory_tune) {
        if (OCmemory_tune_time != 0) {
          struct timeval te;
          gettimeofday(&te, NULL);
          tune_timeout = (te.tv_sec * 1000LL + te.tv_usec / 1000) + (long long) OCmemory_tune_time;
        }
      }
    }
    schedule_high_priority();
    if (state) {
      if (!duplex) {
        // Start all WDSP receiver slew-downs first, then wait for all of them.
        for (int i = 0; i < receivers; i++) {
          rx_begin_off(receiver[i]);
        }
        for (int i = 0; i < receivers; i++) {
          rx_wait_off(receiver[i]);
        }
        for (int i = 0; i < receivers; i++) {
          receiver[i]->displaying = 0;
          rx_set_displaying(receiver[i]);
          schedule_high_priority();
        }
      }
      int txmode = vfo_get_tx_mode();
      pre_tune_mode = txmode;
      pre_tune_cw_internal = cw_keyer_internal;
      double freq = app_tune ? (txmode == modeDIGL || txmode == modeLSB ? -app_tune_hz : app_tune_hz) : 0.0;   /* where the app sends */
      tx_set_singletone(transmitter, 1, freq);
      switch (txmode) {
      case modeCWL:
        cw_keyer_internal = 0;
        tx_set_mode(transmitter, modeLSB);
        break;
      case modeCWU:
        cw_keyer_internal = 0;
        tx_set_mode(transmitter, modeUSB);
        break;
      }
      tune = state;
      radio_calc_drive_level();
      rxtx(state);
    } else {
      tx_set_singletone(transmitter, 0, 0.0);
      rxtx(state);
      switch (pre_tune_mode) {
      case modeCWL:
      case modeCWU:
        tx_set_mode(transmitter, pre_tune_mode);
        cw_keyer_internal = pre_tune_cw_internal;
        break;
      }
      if (transmitter->puresignal && !transmitter->ps_oneshot) {
        tx_ps_resume(transmitter);
        droid_ps_resumed();
      }
      // restore settings we switched off earlier
      tx_set_compressor(transmitter);
      tune = state;
      app_tune = 0;
      radio_calc_drive_level();
      transmitter->is_tuned = 1;
    }
  }
  if (tune_changed && !tci_is_applying()) {
    tci_tune_changed(state);
    tci_mox_changed(state);
  }
  schedule_high_priority();
  schedule_transmit_specific();
  schedule_receive_specific();
}

int radio_get_tune(void) {
  return tune;
}

int radio_is_transmitting(void) {
  return mox | vox | tune;
}

double radio_get_drive(void) {
  if (can_transmit) {
    return transmitter->drive;
  } else {
    return 0.0;
  }
}

int radio_get_drive_as_int(void) {
  if (can_transmit) {
    return transmitter->drive;
  } else {
    return 0;
  }
}

static int calcLevel(double d) {
  int level = 0;
  int v = vfo_get_tx_vfo();
  const BAND *band = band_get_band(vfo[v].band);
  double target_dbm = 10.0 * log10(d * 1000.0);
  double gbb = band->pa_calibration;
  target_dbm -= gbb;
  double target_volts = sqrt(pow(10, target_dbm * 0.1) * 0.05);
  double volts = fmin((target_volts / 0.8), 1.0);   /* radio.c's min() macro */
  double actual_volts = volts * (1.0 / 0.98);
  if (actual_volts < 0.0) {
    actual_volts = 0.0;
  } else if (actual_volts > 1.0) {
    actual_volts = 1.0;
  }
  level = (int)(actual_volts * 255.0);
  return level;
}

static int clampi(double v, int lo, int hi) { int i = (int)lround(v); return i < lo ? lo : i > hi ? hi : i; }

/* A digital app's own drive (TX_APP_DRIVE), only while that app's over, or its TUNE, goes out: the radio's own drive isn't touched, so
 * nothing stays behind for the next one. 0 on the radio's drive stays nothing (SWR protection puts it there). All on the loop thread. */
static int hand[APP_NUMBERS];                  /* 0: the radio's */
static double drive_for(int app) {
  if (app <= 0 || app >= APP_NUMBERS || !hand[app] || transmitter->drive <= 0) return transmitter->drive;
  return hand[app] > drive_digi_max ? drive_digi_max : hand[app];
}
static double hand_sum(void) {
  long long h = 0;
  for (int i = 1; i < APP_NUMBERS; i++) h = (h * 131 + hand[i]) % 2147483647;
  return (double)h;
}

void radio_calc_drive_level(void) {
  int level;
  if (!can_transmit) { return; }
  if (droid_tx_moved()) { return; }   /* droidHPSDR: not the new band's power into the old one; xvtr.c does it once it's over */
  double d = tune && app_tune ? drive_for(app_tune) : tune && !transmitter->tune_use_drive ? transmitter->tune_drive : drive_for(tune ? 0 : app_tx_which());
  int cap = atomic_load(&droid_drive_cap);   /* droidHPSDR: the remote server's highest drive (remote section 6) */
  if (d > cap) d = cap;
  level = calcLevel(d);
  //
  // For most of the radios, just copy the "level" and switch off scaling
  //
  transmitter->do_scale = 0;
  transmitter->drive_level = level;
  //
  // The HermesLite-II needs a combination of hardware attenuation and TX IQ scaling.
  // The inverse of the scale factor is needed to reverse the scaling for the TX DAC feedback
  // samples used in the PureSignal case.
  // (droidHPSDR: only the HL2 branch of radio.c's function; Penelope/Atlas left out.)
  //
  if (device == DEVICE_HERMES_LITE2) {
    //
    // Calculate a combination of TX attenuation (values from -7.5 to 0 dB are encoded as 0, 16, 32, ..., 240)
    // and a TX IQ scaling. If level is above 107, the scale factor will be between 0.94 and 1.00, but if
    // level is smaller than 107 it may adopt any value between 0.0 and 1.0
    //
    double d = level;
    if (level > 240) {
      transmitter->drive_level = 240;                     //  0.0 dB hardware ATT
      transmitter->drive_scale = d * 0.0039215;
    } else if (level > 227) {
      transmitter->drive_level = 224;                     // -0.5 dB hardware ATT
      transmitter->drive_scale = d * 0.0041539;
    } else if (level > 214) {
      transmitter->drive_level = 208;                     // -1.0 dB hardware ATT
      transmitter->drive_scale = d * 0.0044000;
    } else if (level > 202) {
      transmitter->drive_level = 192;
      transmitter->drive_scale = d * 0.0046607;
    } else if (level > 191) {
      transmitter->drive_level = 176;
      transmitter->drive_scale = d * 0.0049369;
    } else if (level > 180) {
      transmitter->drive_level = 160;
      transmitter->drive_scale = d * 0.0052295;
    } else if (level > 170) {
      transmitter->drive_level = 144;
      transmitter->drive_scale = d * 0.0055393;
    } else if (level > 160) {
      transmitter->drive_level = 128;
      transmitter->drive_scale = d * 0.0058675;
    } else if (level > 151) {
      transmitter->drive_level = 112;
      transmitter->drive_scale = d * 0.0062152;
    } else if (level > 143) {
      transmitter->drive_level = 96;
      transmitter->drive_scale = d * 0.0065835;
    } else if (level > 135) {
      transmitter->drive_level = 80;
      transmitter->drive_scale = d * 0.0069736;
    } else if (level > 127) {
      transmitter->drive_level = 64;
      transmitter->drive_scale = d * 0.0073868;
    } else if (level > 120) {
      transmitter->drive_level = 48;
      transmitter->drive_scale = d * 0.0078245;
    } else if (level > 113) {
      transmitter->drive_level = 32;
      transmitter->drive_scale = d * 0.0082881;
    } else if (level > 107) {
      transmitter->drive_level = 16;
      transmitter->drive_scale = d * 0.0087793;
    } else {
      transmitter->drive_level = 0;
      transmitter->drive_scale = d * 0.0092995;    // can be between 0.0 and 0.995
    }
    transmitter->drive_iscal = 0.9999 / transmitter->drive_scale;
    transmitter->do_scale = 1;
  }
  schedule_high_priority();
}

void radio_set_drive(double value) {
  t_print("%s: drive=%d\n", __func__, (int) value);
  if (!can_transmit) { return; }
  transmitter->drive = (int) value;
  switch (protocol) {
  case ORIGINAL_PROTOCOL:
  case NEW_PROTOCOL:
    radio_calc_drive_level();
    break;
  }
}

void radio_tx_vfo_changed(void) {
  //
  // When changing the active receiver or changing the split status,
  // the VFO that controls the transmitter my flip between VFOA/VFOB.
  // In these cases, we have to update the TX mode,
  // and re-calculate the drive level from the band-specific PA calibration
  // values.
  //
  if (can_transmit) {
    tx_set_mode(transmitter, vfo_get_tx_mode());
    tx_set_analyzer(transmitter);
    radio_calc_drive_level();
  }
  schedule_high_priority();         // possibly update RX/TX antennas
  schedule_transmit_specific();     // possibly un-set "CW mode"
  schedule_general();               // possibly update PA disable
}

void reassign_pa_trim(void) {
  for (int j = 0; j < 11; j++) {
    pa_trim[j] = j * pa_power_list[pa_power] * 0.1;
  }
}

/* The IO board's AutoTune input (enable_auto_tune): stays off in droidHPSDR
 * until there is a reason; old_protocol.c only calls this when it is on. */
void radio_start_auto_tune(void) {}

/* ---- sliders.c set_drive(), without the slider widget ---- */
void set_drive(double value) {
  int txmode = vfo_get_tx_mode();
  if (txmode == modeDIGU || txmode == modeDIGL) {
    if (value > drive_digi_max) { value = drive_digi_max; }
  }
  radio_set_drive(value);
}

/* vfo.c's set_drive() (CMakeLists.txt): a band's own drive, whichever VFO changes to it and before it has. Not from there:
 * xvtr.c droid_xvtr_drive() sets it when the TX VFO is on another band. */
void droid_band_drive(double value) { (void)value; }

/* ---- ext.c: the protocol thread's requests, run on the loop thread ---- */

/* The paddle in the HL2+ keys the radio whatever the app says: with Transmit enabled off it still made
 * about 1 W (Randal, 2026-12-06); the keyer bit doesn't stop it. With the PA off it makes no power (the
 * amplifier is still keyed), so the PA is on only while transmitting is allowed (cw.c's poll).
 * pa_wanted is the PA page's switch, the one that is saved. Loop thread. */
static int pa_wanted, pa_allowed;
void droid_tx_pa_allow(int allow) {
  pa_allowed = allow;
  int on = pa_wanted && allow;
  if (pa_enabled == on) return;
  pa_enabled = on;
  schedule_high_priority();
  droid_log("PA %s%s", on ? "on" : "off", pa_wanted && !allow ? " (transmitting isn't allowed)" : "");
}

/* cw.c: the same "no" as a PTT, for the radio's keyer */
int droid_tx_blocked(void) { return droid_blocked(); }
int droid_tx_operator_ptt(void) { return atomic_load(&ptt_screen) || radio_ptt || droid_midi_ptt(); }

/* droid_tx_set (any thread, also while stopped): the switch counts from now; the queued TX_ENABLED
 * still does the rest (back to receive) on the loop thread. */
void droid_tx_enabled_now(int on) { atomic_store(&tx_enabled, on); }

/* droidHPSDR: a screen PTT ends; the radio may still hold PTT (the CW keyer sending, the HL2+ mic PTT),
 * and old_protocol.c only reports a change, so transmit then stays with the radio's PTT (code review) */
static void screen_ptt_off(void) {
  radio_mox_update(radio_ptt && !radio_get_tx_inhibit() ? 1 : 0);
}

int droid_mox_request(void *data) {
  int state = GPOINTER_TO_INT(data);
  if (state && atomic_load(&tx_stopped)) return G_SOURCE_REMOVE;   /* left over from the last run */
  if (state && radio_get_tx_inhibit()) {   /* droidHPSDR: say why */
    atomic_store(&refused, inhibit_reason());
    return G_SOURCE_REMOVE;
  }
  /* droidHPSDR: the screen PTT held in CW (Randal: as deskHPSDR, the paddle sends inside it) keeps
   * transmit when the radio's PTT drops after the hang time; the finger's release ends it (a MIDI PTT the same) */
  if (!state && (atomic_load(&ptt_screen) || droid_midi_ptt()) && mox) return G_SOURCE_REMOVE;
  radio_mox_update(state);
  return G_SOURCE_REMOVE;
}

/* the HL2+ mic PTT and the radio's CW keyer (old_protocol.c, radio_ptt); everything else that asks is renamed to
 * something of ours in CMakeLists.txt */
int ext_mox_update(void *data) {
  if (!GPOINTER_TO_INT(data)) droid_cw_released();
  else if (droid_cw_starting()) return G_SOURCE_REMOVE;   /* held since before the start: not a press */
  return droid_mox_request(data);
}

/* transmitter.c's Two Tone / Noise queue their MOX (CMakeLists.txt): not for one that was switched off again before it
 * ran (TUNE, or back to receive), or the open microphone would go out; and its end doesn't end a TUNE, or the radio's key
 * or PTT, that took over */
int droid_tx_gen_mox(void *data) {
  if (GPOINTER_TO_INT(data) ? !transmitter->twotone && !transmitter->noise : tune || radio_ptt) return G_SOURCE_REMOVE;
  return droid_mox_request(data);
}

int ext_mox_update_immediate(void *data) {
  int state = GPOINTER_TO_INT(data);
  radio_mox_update_immediate(state);
  return G_SOURCE_REMOVE;
}

/* droidHPSDR: why a press that keys the radio (PureSignal's Two Tone / Noise) can't, as for the
 * screen PTT; 0 = it may. The reason is kept for the UI (TXS_REFUSED). */
int droid_tx_refuse_reason(void) {
  int why = TXR_NONE;
  if (atomic_load(&timed_out)) why = atomic_load(&timed_out);   /* the screen PTT the timeout stopped is still held */
  else if (radio_get_tx_inhibit()) why = inhibit_reason();
  else if (!TransmitAllowed() && !tx_out_of_band_allowed) why = TXR_BAND;
  else if (droid_cw_stuck()) why = TXR_KEY;
  atomic_store(&refused, why);
  return why;
}

int ext_set_vox(void *data) {
  /* droidHPSDR: out of band, VOX is refused like the screen PTT */
  if (GPOINTER_TO_INT(data) && !TransmitAllowed() && !tx_out_of_band_allowed) {
    atomic_store(&refused, TXR_BAND);
    atomic_fetch_add(&vox_refusals, 1);
    return G_SOURCE_REMOVE;
  }
  if (GPOINTER_TO_INT(data) && droid_cw_stuck()) {   /* it would go out without the PA */
    atomic_store(&refused, TXR_KEY);
    atomic_fetch_add(&vox_refusals, 1);
    return G_SOURCE_REMOVE;
  }
  radio_set_vox(GPOINTER_TO_INT(data));
  return G_SOURCE_REMOVE;
}

int ext_set_duplex(void *data) { (void)data; return G_SOURCE_REMOVE; }   /* duplex: later (Randal) */

/* ---- toolset.c ---- */
void sort_cfc(TRANSMITTER *tx) {
  sort_cfc_profile(tx->cfc_freq, tx->cfc_lvl, tx->cfc_post,
                   tx->cfc_comp_weight, tx->cfc_post_weight);
}

void sort_tx_eq(TRANSMITTER *tx) {
  sort_eq_profile(tx->eq_freq, tx->eq_gain, tx->eq_weight);
}

void get_screen_size(int *width, int *height) { *width = 1280; *height = 600; }

/* ---- not built yet: Protocol 2, the voice keyer
 *      (step 3), slider widgets (PureSignal's timer: puresignal.c) ---- */
void new_protocol_iq_samples(int isample, int qsample) { (void)isample; (void)qsample; }
void new_protocol_cw_audio_samples(short l, short r) { (void)l; (void)r; }
uint64_t new_protocol_tx_fence_begin(void) { return 0; }
int new_protocol_tx_fence_complete(uint64_t fence) { (void)fence; return 1; }
void voice_keyer_stop_for_ptt_takeover(void) {}
void update_slider_mic_gain_btn(void) {}
void update_slider_tune_drive_btn(void) {}

/* ---- the TX spectrum: transmitter.c's display timer hands each new
 *      analyzer row to the TX panadapter; droidHPSDR keeps the newest one
 *      for the GPU view (gl_render.c) ---- */
static pthread_mutex_t txrow_lock = PTHREAD_MUTEX_INITIALIZER;
static float txrow[DROID_ROW_MAX];
static int txrow_w;
static double txrow_fmin, txrow_hzpp;
static uint64_t txrow_seq;

void tx_panadapter_init(TRANSMITTER *tx, int width, int height) { (void)tx; (void)width; (void)height; }

void tx_panadapter_update(TRANSMITTER *tx) {
  int w = tx->pixels < DROID_ROW_MAX ? tx->pixels : DROID_ROW_MAX;
  if (w <= 0) return;
  int v = vfo_get_tx_vfo();
  /* tx_panadapter.c: the span is centred on the TX VFO (its CTUN frequency with CTUN) */
  long long f = vfo[v].ctun ? vfo[v].ctun_frequency : vfo[v].frequency;
  if (vfo[v].xit_enabled) f += vfo[v].xit;   /* old_protocol.c: where it really transmits */
  double span = tx_display_span_hz(tx);
  droid_tx_row_push(tx->pixel_samples, w, (double)f - span / 2, span / tx->pixels);
}

/* also Remote: the server's TX spectrum (RemoteEngine.kt, jni_bridge.c), kept as if this phone made it */
void droid_tx_row_push(const float *db, int w, double fmin, double hzpp) {
  if (w > DROID_ROW_MAX) w = DROID_ROW_MAX;
  if (w <= 0) return;
  pthread_mutex_lock(&txrow_lock);
  memcpy(txrow, db, (size_t)w * sizeof(float));
  txrow_w = w;
  txrow_hzpp = hzpp;
  txrow_fmin = fmin;
  txrow_seq++;
  pthread_mutex_unlock(&txrow_lock);
}

/* Remote: the server is on the air (Tx.poll). Only the drawing reads it: the phone's own transmit safety
 * (droid_tx_on_air) never sees it. */
static atomic_int remote_on_air;
void droid_tx_set_remote_on_air(int on) { atomic_store(&remote_on_air, on != 0); }
int droid_tx_remote_on_air(void) { return atomic_load(&remote_on_air); }

unsigned long long droid_tx_rows_count(void) {
  pthread_mutex_lock(&txrow_lock);
  unsigned long long n = txrow_seq;
  pthread_mutex_unlock(&txrow_lock);
  return n;
}

int droid_tx_row(float *db, int max, double *fmin, double *hzpp, uint64_t *seq) {
  pthread_mutex_lock(&txrow_lock);
  int w = txrow_w < max ? txrow_w : max;
  if (txrow_seq != *seq) {
    memcpy(db, txrow, (size_t)w * sizeof(float));
    *fmin = txrow_fmin;
    *hzpp = txrow_hzpp;
    *seq = txrow_seq;
  } else {
    w = -1;   /* nothing new */
  }
  pthread_mutex_unlock(&txrow_lock);
  return w;
}

/* ---- droidHPSDR: start, settings, safety ---- */

/* radio_core.c, after the props file and the receivers: the transmitter as
 * radio.c's start_radio() makes it for an HL2. */
void droid_tx_create(int pixels) {
  static int made;
  if (made) return;
  made = 1;
  pa_power = PA_5W;
  pa_wanted = 1;    /* radio.c's default; the props file decides */
  GetPropI0("pa_enabled", pa_wanted);
  pa_enabled = 0;   /* droid_tx_pa_allow() switches it on once transmitting is allowed */
  GetPropI0("mic_boost", mic_boost);
  GetPropI0("tx_filter_low", tx_filter_low);
  GetPropI0("tx_filter_high", tx_filter_high);
  GetPropI0("tx_out_of_band", tx_out_of_band_allowed);
  GetPropI0("mute_rx_while_transmitting", mute_rx_while_transmitting);
  GetPropI0("droid_tx_timeout_s", tx_timeout_s);
  GetPropI0("enable_tx_inhibit", enable_tx_inhibit);
  GetPropF0("vox_threshold", vox_threshold);   /* radio.c's; vox_enabled is not read: VOX is off at every start */
  GetPropF0("vox_hang", vox_hang);
  int split_saved = 0;
  GetPropI0("split", split_saved);   /* radio.c restores it; applied once the transmitter exists */
  transmitter = tx_create_transmitter(CHANNEL_TX, pixels, pixels, 200);
  can_transmit = 1;
  transmitter->x = 0;
  transmitter->y = 0;
  /* droidHPSDR: no duplex (later), VOX off at every start (Randal), the radio's own mic until
   * the UI picks another. PureSignal (step 4): the feedback receivers now, PS itself once the
   * stream runs (droid_ps_started), as radio.c does. */
  duplex = 0;
  droid_ps_create(pixels);
  droid_cw_create();
  vox_enabled = 0;
  transmitter->local_microphone = 0;
  g_strlcpy(transmitter->microphone_name, "phone", sizeof transmitter->microphone_name);
  if (device == DEVICE_HERMES_LITE2) reassign_pa_trim();
  radio_calc_drive_level();
  if (split_saved) radio_set_split(1);
  droid_log("transmitter: drive %d, tune drive %d, PA %s, mic gain %.1f dB, TX filter %d..%d, timeout %d s",
            transmitter->drive, transmitter->tune_drive, pa_wanted ? "on" : "off", transmitter->mic_gain,
            transmitter->filter_low, transmitter->filter_high, atomic_load(&tx_timeout_s));
}

/* radio_core.c's save: radio.c's entries for what the TX page sets, and the transmitter's own */
void droid_tx_save(void) {
  if (transmitter == NULL || !can_transmit) return;
  droid_ps_save();
  droid_cw_save();
  SetPropI0("pa_enabled", pa_wanted);
  SetPropI0("mic_boost", mic_boost);
  SetPropI0("tx_filter_low", tx_filter_low);
  SetPropI0("tx_filter_high", tx_filter_high);
  SetPropI0("tx_out_of_band", tx_out_of_band_allowed);
  SetPropI0("mute_rx_while_transmitting", mute_rx_while_transmitting);
  SetPropI0("droid_tx_timeout_s", atomic_load(&tx_timeout_s));
  SetPropI0("enable_tx_inhibit", enable_tx_inhibit);
  SetPropI0("split", split);
  SetPropF0("vox_threshold", vox_threshold);
  SetPropF0("vox_hang", vox_hang);
  tx_save_state(transmitter);
}

/* Back to receive now, whatever is transmitting (loop thread, or with the
 * loop thread stopped). */
static void off_now(int apps_too) {
  if (!can_transmit || transmitter == NULL) return;
  atomic_store(&ptt_screen, 0);
  droid_midi_tx_off();
  if (apps_too) app_tx_end(TXR_DISABLED);
  droid_ps_generators_off();   /* PureSignal's Two Tone / Noise end with it */
  if (tune) {
    radio_tune_update(0);
    if (device == DEVICE_HERMES_LITE2 && hl2_pico_is_present()) hl2_iob_set_antenna_tuner(0);
  }
  if (radio_is_transmitting()) radio_set_mox_immediate(0);
  vox_enabled = 0;
  droid_cw_off();   /* after TUNE ended (it restores the keyer bit): the radio's keyer off until the poll allows it */
}
void droid_tx_off_now(void) { off_now(1); }
/* A CAT or TCI program left while it transmitted: a beacon or QSO waiting its turn isn't its to end, nor is an app's over. */
void droid_tx_program_off(void) { if (!app_tx_keyed()) off_now(0); }

/* Back to receive, and neither the finger still on PTT nor a program's repeated TX starts the next one. */
void droid_tx_off_hold(int why) {
  if (atomic_load(&ptt_screen)) atomic_store(&timed_out, why);
  droid_cw_hold();
  droid_cat_timeout();
  droid_tci_timeout();
  app_tx_end(why);
  droid_tx_off_now();
  if (why != TXR_TIMEOUT) {   /* that one has its own note */
    atomic_store(&refused, why);
    droid_ps_refused();
  }
}

/* Remote section 6: the server heard nothing from the phone for a second (link_tick, every 20 ms while that lasts).
 * Back to receive on the loop thread, held as after the timeout: a PTT still held, or a program's repeated TX, has
 * to let go first. Nothing to do while nothing is on the air: whatever starts later is caught the same way. */
static atomic_int link_lost_queued;
static gboolean link_lost_now(gpointer data) {
  (void)data;
  atomic_store(&link_lost_queued, 0);
  if (!can_transmit || transmitter == NULL || !radio_is_transmitting()) return G_SOURCE_REMOVE;
  droid_log("remote: nothing from the phone for a second: back to receive");
  droid_tx_off_hold(TXR_LINK);
  return G_SOURCE_REMOVE;
}
/* the remote server's highest drive changed (its settings page): what is on the air follows it now */
static gboolean recalc_drive(gpointer data) {
  (void)data;
  if (transmitter != NULL && can_transmit) radio_calc_drive_level();
  return G_SOURCE_REMOVE;
}
void droid_tx_cap_changed(void) { g_idle_add(recalc_drive, NULL); }

void droid_tx_link_lost(void) {
  if (!droid_tx_on_air()) return;
  if (atomic_exchange(&link_lost_queued, 1)) return;   /* one queued is enough */
  g_idle_add(link_lost_now, NULL);
}

/* tx_menu.c's TX filter: the global values, then the transmitter's own (unless it follows RX) */
static void apply_tx_filter(void) {
  if (transmitter == NULL) return;
  transmitter->filter_low = tx_filter_low;
  transmitter->filter_high = tx_filter_high;
  tx_set_filter(transmitter);
}

static double clampd(double v, double lo, double hi) { return v < lo ? lo : v > hi ? hi : v; }

/* ---- step 2: the TX audio chain ---- */

_Static_assert(TXA_ADDGAIN_GAIN == 103 && TXP_ENABLE == 169 && TXP_ZERO_WARN == 182 && TXPS_FEEDBACK == 184 &&
               TXPS_BAND == 193 && TXC_SPEED == 194 && TXC_REARM == 205 && TXCS_ARMED == 206 && TXCS_CW == 211 &&
               TX_COUNT == 212, "TXA_* / TXP_* / TXC_* numbering: keep in step with Tx in Transmit.kt");


/* A frequency point of the TX EQ or the CFC: in order, 10 Hz apart
 * (equalizer_menu.c freq_changed_cb(), tx_menu.c CFCFREQ). */
static double point_freq(const double *f, int k, double v) {
  double lo = k > 1 ? f[k - 1] + 10.0 : 10.0;
  double hi = k < 12 ? f[k + 1] - 10.0 : 16000.0;
  return clampd(v, lo, hi);
}

/* tx_menu.c / equalizer_menu.c / vox_menu.c: set it on the transmitter, keep
 * it for the mode where deskHPSDR does, hand it to WDSP. Returns 0 when the
 * field is not one of the chain's. */
static int tx_audio_apply(TRANSMITTER *tx, int field, double v) {
  int mode = vfo_get_tx_mode();
  struct _mode_settings *ms = &mode_settings[mode];
  int on = v != 0;
  switch (field) {
  case TXA_COMP: tx->compressor = on; ms->compressor = on; copy_mode_settings(mode); tx_set_compressor(tx); return 1;
  case TXA_COMP_LEVEL:
    tx->compressor_level = clampi(v, 0, 20); ms->compressor_level = tx->compressor_level;
    copy_mode_settings(mode); tx_set_compressor(tx); return 1;
  case TXA_LEV: tx->lev_enable = on; ms->lev_enable = on; copy_mode_settings(mode); tx_set_compressor(tx); return 1;
  case TXA_LEV_GAIN:
    tx->lev_gain = clampd(v, 0, 15); ms->lev_gain = tx->lev_gain; copy_mode_settings(mode); tx_set_compressor(tx); return 1;
  case TXA_LEV_DECAY: tx->lev_decay = clampi(v, 0, 500); tx_set_compressor(tx); return 1;
  case TXA_CESSB:
    tx->cessb_enable = on;
    if (tx->low_latency) { tx->low_latency = 0; tx_set_latency(tx); }
    tx_set_compressor(tx);
    return 1;
  case TXA_PHROT: tx->phrot_enable = on; ms->phrot_enable = on; copy_mode_settings(mode); tx_set_compressor(tx); return 1;
  case TXA_PHROT_STAGES: tx->phrot_stage = clampi(v, 1, 15); tx_set_compressor(tx); return 1;
  case TXA_PHROT_FREQ: tx->phrot_freq = clampd(v, 1, 500); tx_set_compressor(tx); return 1;
  case TXA_CFC: tx->cfc = on; ms->cfc = on; copy_mode_settings(mode); tx_set_compressor(tx); return 1;
  case TXA_CFC_EQ: tx->cfc_eq = on; ms->cfc_eq = on; copy_mode_settings(mode); tx_set_compressor(tx); return 1;
  case TXA_EQ: tx->eq_enable = on; ms->en_txeq = on; copy_mode_settings(mode); tx_set_equalizer(tx); return 1;
  case TXA_CTFMODE: tx->eq_ctfmode = on; tx_set_eq_ctfmode(tx); return 1;
  case TXA_DEXP: tx->dexp = on; ms->dexp = on; break;
  case TXA_DEXP_TRIGGER: tx->dexp_trigger = clampi(v, -40, -10); ms->dexp_trigger = tx->dexp_trigger; break;
  case TXA_DEXP_EXP: tx->dexp_exp = clampi(v, 0, 30); ms->dexp_exp = tx->dexp_exp; break;
  case TXA_DEXP_ATTACK: tx->dexp_attack = 0.001 * clampd(v, 1, 250); ms->dexp_attack = tx->dexp_attack; break;
  case TXA_DEXP_RELEASE: tx->dexp_release = 0.001 * clampd(v, 1, 500); ms->dexp_release = tx->dexp_release; break;
  case TXA_DEXP_HOLD: tx->dexp_hold = 0.001 * clampd(v, 10, 1500); ms->dexp_hold = tx->dexp_hold; break;
  case TXA_DEXP_TAU: tx->dexp_tau = 0.001 * clampd(v, 1, 250); ms->dexp_tau = tx->dexp_tau; break;
  case TXA_DEXP_HYST: tx->dexp_hyst = clampd(v, 0.05, 0.95); ms->dexp_hyst = tx->dexp_hyst; break;
  case TXA_DEXP_FILTER: tx->dexp_filter = on; ms->dexp_filter = on; break;
  case TXA_DEXP_FILTER_LOW: tx->dexp_filter_low = clampi(v, 0, 1200); ms->dexp_filter_low = tx->dexp_filter_low; break;
  case TXA_DEXP_FILTER_HIGH: tx->dexp_filter_high = clampi(v, 500, 10000); ms->dexp_filter_high = tx->dexp_filter_high; break;
  case TXA_VOX:
    vox_enabled = on;
    /* droidHPSDR: switched off while it holds the radio in transmit, back to receive now (not after the hang) */
    if (!on && vox && !mox && !tune) { vox_cancel(); radio_set_vox(0); }
    return 1;
  case TXA_VOX_THRESH: vox_threshold = clampd(v, 0, 1); return 1;
  case TXA_VOX_HANG: vox_hang = clampd(v, 0, 1000); return 1;
  case TXA_MON: tx_set_monitor(on); return 1;
  case TXA_MON_GAIN: tx_set_monitor_gain_db(clampd(v, -40, 0)); return 1;
  case TXA_MON_POST: tx_set_monitor_post(on); return 1;
  case TXA_ADDGAIN: tx->addgain_enable = on; tx_set_mic_gain(tx); return 1;
  case TXA_ADDGAIN_GAIN: tx->addgain_gain = clampd(v, 1, 20); tx_set_mic_gain(tx); return 1;
  default:
    if (field >= TXA_EQ_GAIN0 && field < TXA_EQ_GAIN0 + 13) {
      int k = field - TXA_EQ_GAIN0;
      tx->eq_gain[k] = clampd(v, -20, 20); ms->tx_eq_gain[k] = tx->eq_gain[k];
      copy_mode_settings(mode); tx_set_equalizer(tx);
      return 1;
    }
    if (field > TXA_EQ_FREQ0 && field < TXA_EQ_FREQ0 + 13) {
      int k = field - TXA_EQ_FREQ0;
      tx->eq_freq[k] = point_freq(tx->eq_freq, k, v); ms->tx_eq_freq[k] = tx->eq_freq[k];
      copy_mode_settings(mode); tx_set_equalizer(tx);
      return 1;
    }
    if (field > TXA_CFC_FREQ0 && field < TXA_CFC_FREQ0 + 13) {
      int k = field - TXA_CFC_FREQ0;
      tx->cfc_freq[k] = point_freq(tx->cfc_freq, k, v); ms->cfc_freq[k] = tx->cfc_freq[k];
      copy_mode_settings(mode); tx_set_compressor(tx);
      return 1;
    }
    if (field >= TXA_CFC_LVL0 && field < TXA_CFC_LVL0 + 13) {
      int k = field - TXA_CFC_LVL0;
      tx->cfc_lvl[k] = clampd(v, 0, 20); ms->cfc_lvl[k] = tx->cfc_lvl[k];
      copy_mode_settings(mode); tx_set_compressor(tx);
      return 1;
    }
    if (field >= TXA_CFC_POST0 && field < TXA_CFC_POST0 + 13) {
      int k = field - TXA_CFC_POST0;
      tx->cfc_post[k] = clampd(v, -20, 20); ms->cfc_post[k] = tx->cfc_post[k];
      copy_mode_settings(mode); tx_set_compressor(tx);
      return 1;
    }
    return 0;
  }
  /* the DEXP cases */
  copy_mode_settings(mode);
  tx_set_dexp(tx);
  return 1;
}

static void tx_audio_get(const TRANSMITTER *tx, double *o) {
  o[TXA_COMP] = tx->compressor;
  o[TXA_COMP_LEVEL] = tx->compressor_level;
  o[TXA_LEV] = tx->lev_enable;
  o[TXA_LEV_GAIN] = tx->lev_gain;
  o[TXA_LEV_DECAY] = tx->lev_decay;
  o[TXA_CESSB] = tx->cessb_enable;
  o[TXA_PHROT] = tx->phrot_enable;
  o[TXA_PHROT_STAGES] = tx->phrot_stage;
  o[TXA_PHROT_FREQ] = tx->phrot_freq;
  o[TXA_CFC] = tx->cfc;
  o[TXA_CFC_EQ] = tx->cfc_eq;
  o[TXA_EQ] = tx->eq_enable;
  o[TXA_CTFMODE] = tx->eq_ctfmode;
  o[TXA_DEXP] = tx->dexp;
  o[TXA_DEXP_TRIGGER] = tx->dexp_trigger;
  o[TXA_DEXP_EXP] = tx->dexp_exp;
  o[TXA_DEXP_ATTACK] = 1000.0 * tx->dexp_attack;
  o[TXA_DEXP_RELEASE] = 1000.0 * tx->dexp_release;
  o[TXA_DEXP_HOLD] = 1000.0 * tx->dexp_hold;
  o[TXA_DEXP_TAU] = 1000.0 * tx->dexp_tau;
  o[TXA_DEXP_HYST] = tx->dexp_hyst;
  o[TXA_DEXP_FILTER] = tx->dexp_filter;
  o[TXA_DEXP_FILTER_LOW] = tx->dexp_filter_low;
  o[TXA_DEXP_FILTER_HIGH] = tx->dexp_filter_high;
  o[TXA_VOX] = vox_enabled;
  o[TXA_VOX_THRESH] = vox_threshold;
  o[TXA_VOX_HANG] = vox_hang;
  o[TXA_MON] = tx_get_monitor();
  o[TXA_MON_GAIN] = tx_get_monitor_gain_db();
  o[TXA_MON_POST] = tx_get_monitor_post();
  o[TXA_ADDGAIN] = tx->addgain_enable;
  o[TXA_ADDGAIN_GAIN] = tx->addgain_gain;
  for (int k = 0; k < 13; k++) {
    o[TXA_EQ_GAIN0 + k] = tx->eq_gain[k];
    o[TXA_EQ_FREQ0 + k] = tx->eq_freq[k];
    o[TXA_CFC_FREQ0 + k] = tx->cfc_freq[k];
    o[TXA_CFC_LVL0 + k] = tx->cfc_lvl[k];
    o[TXA_CFC_POST0 + k] = tx->cfc_post[k];
  }
  o[TXS_VOX_PEAK] = vox_get_peak();
  o[TXS_VOX_REFUSED] = atomic_load(&vox_refusals);
  o[TXS_TX_MODE] = vfo_get_tx_mode();
  o[TXS_SCREEN_PTT] = atomic_load(&ptt_screen);
}

/* a drive kept for a band: 0 would mean "not set" (vfo.c, band.c), and the band come back with another one's */
static int kept(int drive) { return drive < 1 ? 1 : drive; }

/* On the loop thread (radio_core.c CMD_TX). */
int droid_app_tune_ok(double v) {
  int a = (int)v / 10000;
  if (!can_transmit || a <= 0 || a >= APP_NUMBERS) return 0;
  if (radio_is_transmitting()) { atomic_store(&refused, TXR_NONE); return 0; }
  droid_wl_narrow(a == APP_APRS);              /* near a band's end only its own narrow filter fits; back at the next round, or when TUNE is over */
  return droid_tx_refuse_reason() == TXR_NONE && transmitter->drive > 0;
}
int droid_app_tuning(void) { return tune ? app_tune : 0; }

void droid_tx_apply(int field, double v) {
  if (field == TX_ENABLED) {
    atomic_store(&tx_enabled, v != 0);
    if (v == 0) droid_tx_off_now();
    return;
  }
  if (field == TX_PTT && v == 0) atomic_store(&timed_out, 0);   /* released, perhaps with the radio stopped: the next press may transmit */
  if (field == TX_TIMEOUT) { atomic_store(&tx_timeout_s, (int)clampd(v, 0, 3600)); return; }
  if (transmitter == NULL || !can_transmit) return;
  switch (field) {
  case TX_PTT:
    if (v != 0) {
      atomic_store(&ptt_seen_us, now_us());
      if (atomic_load(&ptt_screen) && mox) break;   /* a repeat while held */
      /* still the finger the timeout stopped: wait for a release (code review: the repeats re-keyed) */
      if (atomic_load(&timed_out)) { atomic_store(&refused, atomic_load(&timed_out)); break; }
      if (radio_get_tx_inhibit()) { atomic_store(&refused, inhibit_reason()); break; }
      if (!TransmitAllowed() && !tx_out_of_band_allowed) { atomic_store(&refused, TXR_BAND); break; }
      if (droid_cw_stuck()) { atomic_store(&refused, TXR_KEY); break; }   /* it would go out without the PA */
      atomic_store(&refused, TXR_NONE);
      atomic_store(&ptt_screen, 1);
      radio_mox_update(1);
    } else {
      if (atomic_load(&ptt_screen)) {
        atomic_store(&ptt_screen, 0);
        screen_ptt_off();
      }
    }
    break;
  case TX_TUNE: {   /* actions.c TUNE_T: TUNE, and with the Pico the IO board's tuner start/stop */
    int state = radio_get_tune();
    int want = v != 0;
    if (want == state) break;
    if (want && radio_get_tx_inhibit()) { atomic_store(&refused, inhibit_reason()); break; }
    if (want && !TransmitAllowed() && !tx_out_of_band_allowed) { atomic_store(&refused, TXR_BAND); break; }
    if (want && droid_cw_stuck()) { atomic_store(&refused, TXR_KEY); break; }
    atomic_store(&refused, TXR_NONE);
    atomic_store(&ptt_screen, 0);
    if (want) droid_ps_generators_off();   /* TUNE's carrier replaces PureSignal's Two Tone / Noise */
    radio_tune_update(want);
    if (device == DEVICE_HERMES_LITE2 && hl2_pico_is_present()) hl2_iob_set_antenna_tuner(want ? 1 : 0);
    break;
  }
  case TX_APP_DRIVE: {
    int a = (int)v / 1000, d = (int)v % 1000;
    if (a <= 0 || a >= APP_NUMBERS) break;
    hand[a] = clampi(d, 0, 100);
    radio_calc_drive_level();
    break;
  }
  case TX_APP_TUNE: {                          /* TUNE without the IO board's tuner: it's for the level */
    if (v == 0) { if (tune && app_tune) radio_tune_update(0); break; }
    int a = (int)v / 10000;
    if (!droid_app_tune_ok(v)) break;
    atomic_store(&ptt_screen, 0);
    app_tune = a;
    app_tune_hz = clampi((int)v % 10000, 0, 4000);
    radio_tune_update(1);
    if (!tune) app_tune = 0;
    break;
  }
  case TX_DRIVE: {
    /* sliders.c's drive slider; with "per band" the band keeps it (band.c, vfo.c) */
    set_drive(clampd(v, 0, drive_max));
    BANDSETTINGS *bs = band_get_settings(vfo[vfo_get_tx_vfo()].band);
    if (bs != NULL && transmitter->drive_per_band) bs->tx_drive = kept(transmitter->drive);
    break;
  }
  case TX_TUNE_DRIVE: {
    transmitter->tune_drive = (int)clampd(v, 0, 100);
    BANDSETTINGS *bs = band_get_settings(vfo[vfo_get_tx_vfo()].band);
    if (bs != NULL && transmitter->drive_per_band) bs->tune_drive = kept(transmitter->tune_drive);
    if (tune) radio_calc_drive_level();
    break;
  }
  case TX_TUNE_USE_DRIVE: transmitter->tune_use_drive = v != 0; if (tune) radio_calc_drive_level(); break;
  case TX_DRIVE_PER_BAND: {
    BANDSETTINGS *bs = band_get_settings(vfo[vfo_get_tx_vfo()].band);
    if (v != 0 && !transmitter->drive_per_band && bs != NULL) {   /* from what is set now, not what the band had once */
      bs->tx_drive = kept(transmitter->drive);
      bs->tune_drive = kept(transmitter->tune_drive);
    }
    transmitter->drive_per_band = v != 0;
    break;
  }
  case TX_MIC_GAIN: transmitter->mic_gain = clampd(v, -12.0, 50.0); tx_set_mic_gain(transmitter); break;
  case TX_MIC_BOOST: mic_boost = v != 0; schedule_high_priority(); break;
  case TX_MIC_LOCAL:   /* the phone's (or Bluetooth) mic: deskHPSDR's local microphone */
    if (v != 0 && !transmitter->local_microphone) {
      if (audio_open_input() == 0) transmitter->local_microphone = 1;
      droid_log("phone microphone %s", transmitter->local_microphone ? "on" : "could not start");
    } else if (v == 0 && transmitter->local_microphone) {
      transmitter->local_microphone = 0;
      audio_close_input();
      droid_log("phone microphone off: HL2+ mic jack");
    }
    break;
  case TX_FILTER_LOW: tx_filter_low = (int)clampd(v, 0, tx_filter_high - 100); apply_tx_filter(); break;
  case TX_FILTER_HIGH: tx_filter_high = (int)clampd(v, tx_filter_low + 100, 10000); apply_tx_filter(); break;
  case TX_USE_RX_FILTER: transmitter->use_rx_filter = v != 0; tx_set_filter(transmitter); break;
  case TX_SWR_PROT: transmitter->swr_protection = v != 0; break;
  case TX_SWR_ALARM: transmitter->swr_alarm = clampd(v, 1.0, 10.0); break;
  case TX_OUT_OF_BAND: tx_out_of_band_allowed = v != 0; break;
  case TX_MUTE_RX: mute_rx_while_transmitting = v != 0; break;
  case TX_PA: pa_wanted = v != 0; droid_tx_pa_allow(pa_allowed); break;
  case TX_PA_POWER: break;   /* older phones send it: the meter has one scale */
  /* radio_menu.c toggle_cb on enable_tx_inhibit; off again: the input no longer holds TX off
   * (old_protocol.c then clears the hardware source itself) */
  case TX_INHIBIT_EN: enable_tx_inhibit = v != 0; break;
  /* vfo_menu.c / actions.c: XIT on the TX VFO */
  case TX_XIT_ON: vfo_xit_onoff(v != 0); break;
  case TX_XIT: vfo_xit_value((long long)clampd(v, -9999, 9999)); break;
  case TX_PA_FILE: {   /* pa_menu.c Save / Import, with band.c's own functions and file name */
    char name[64], file[128];
    snprintf(name, sizeof name, "%s", radio->name);
    for (size_t i = 0; name[i]; i++) if (!isalnum((unsigned char)name[i])) name[i] = '_';
    snprintf(file, sizeof file, "pa_calibration_%s.props", name);   /* band.c make_pa_calibration_filename() */
    if (v == 1) {
      /* property.c writes a new file and puts it in the old one's place once complete: another inode = saved */
      struct stat was, is;
      int had = stat(file, &was) == 0;
      PaCalibrationSave();
      atomic_store(&pa_file_ok, stat(file, &is) == 0 && (!had || is.st_ino != was.st_ino) ? 1 : -1);
    } else if (v == 2) {
      int ok = PaCalibrationLoad(file);
      atomic_store(&pa_file_ok, ok ? 2 : -2);
      radio_calc_drive_level();
    }
    break;
  }
  default:
    if (droid_ps_apply(field, v)) break;
    if (droid_cw_apply(field, v)) break;
    if (tx_audio_apply(transmitter, field, v)) {
      if (speech_off) speech_out_of_it();      /* changed during an over: from the next one */
      break;
    }
    if (field >= TX_PA_CAL0 && field < TX_PA_CAL0 + BANDS) {   /* pa_menu.c: 38.8 .. 70 dB */
      BAND *b = band_get_band(field - TX_PA_CAL0);
      b->pa_calibration = clampd(v, 38.8, 70.0);
      radio_calc_drive_level();
      atomic_store(&pa_file_ok, 0);   /* "Saved" / "Loaded" no longer describes what's set */
    }
    break;
  }
}

/* For the UI: the settings and the live state (Radio.kt reads them). */
void droid_tx_get(double *o) {
  memset(o, 0, sizeof(double) * TX_COUNT);
  o[TX_ENABLED] = atomic_load(&tx_enabled);
  o[TX_TIMEOUT] = droid_tx_time_limit();   /* what applies: the remote server's limit shows on the phone */
  if (transmitter == NULL || !can_transmit) return;
  TRANSMITTER *tx = transmitter;
  o[TX_PTT] = mox;
  o[TX_TUNE] = tune;
  o[TX_DRIVE] = tx->drive;
  o[TX_APP_DRIVE] = hand_sum();
  o[TX_APP_TUNE] = tune ? app_tune : 0;
  o[TX_TUNE_DRIVE] = tx->tune_drive;
  o[TX_TUNE_USE_DRIVE] = tx->tune_use_drive;
  o[TX_DRIVE_PER_BAND] = tx->drive_per_band;
  o[TX_MIC_GAIN] = tx->mic_gain;
  o[TX_MIC_BOOST] = mic_boost;
  o[TX_MIC_LOCAL] = tx->local_microphone;
  o[TX_FILTER_LOW] = tx_filter_low;
  o[TX_FILTER_HIGH] = tx_filter_high;
  o[TX_USE_RX_FILTER] = tx->use_rx_filter;
  o[TX_SWR_PROT] = tx->swr_protection;
  o[TX_SWR_ALARM] = tx->swr_alarm;
  o[TX_OUT_OF_BAND] = tx_out_of_band_allowed;
  o[TX_MUTE_RX] = mute_rx_while_transmitting;
  o[TX_PA] = pa_wanted;
  o[TX_PA_POWER] = pa_power;
  for (int b = 0; b < BANDS && TX_PA_CAL0 + b < TX_COUNT; b++) o[TX_PA_CAL0 + b] = band_get_band(b)->pa_calibration;
  /* live, read-only */
  o[TXS_ON_AIR] = radio_is_transmitting();
  o[TXS_FWD] = tx->fwd;
  o[TXS_REV] = tx->rev;
  o[TXS_SWR] = tx->swr;
  o[TXS_ALC] = radio_is_transmitting() ? tx->alc : -100.0;
  o[TXS_MIC] = radio_is_transmitting() ? GetTXAMeter(tx->id, TXA_MIC_PK) : -100.0;
  o[TXS_HIGH_SWR] = high_swr_seen;
  o[TXS_SECONDS] = atomic_load(&tx_since_s);
  o[TXS_TIMEOUTS] = atomic_load(&timeouts);
  o[TXS_REFUSED] = atomic_load(&refused);
  o[TXS_RADIO_PTT] = radio_ptt;
  o[TXS_UNDERRUN] = tx_fifo_underrun;
  o[TXS_OVERRUN] = tx_fifo_overrun;
  o[TXS_OUT_OF_BAND] = tx->out_of_band;
  o[TXS_MAX_W] = 8;   /* the bar's end, no choice (Randal, 2026-12-23): the HL2 is rated 5 W, Randal's gives 7 on 20 m */
  /* the flag, not hl2_pico_is_present(): that queues a VFO update each call, and this runs on every poll (the
   * server's settings page twice a second): with the radio stopped nothing empties the queue, and after a minute
   * every g_idle_add was dropped */
  o[TXS_PICO] = device == DEVICE_HERMES_LITE2 && hl2_pico_present;
  o[TX_INHIBIT_EN] = enable_tx_inhibit;
  o[TXS_INHIBITED] = (g_atomic_int_get(&tx_inhibit_sources) & TX_INHIBIT_SOURCE_HARDWARE) != 0;
  o[TXS_PA_FILE_OK] = atomic_load(&pa_file_ok);
  int txv = vfo_get_tx_vfo();
  o[TX_XIT_ON] = vfo[txv].xit_enabled;
  o[TX_XIT] = vfo[txv].xit;
  tx_audio_get(tx, o);
  droid_ps_get(o);
  droid_cw_get(o);
}

int droid_tx_on_air(void) { return can_transmit && radio_is_transmitting(); }

void droid_tx_ptt_seen(void) { atomic_store(&ptt_seen_us, now_us()); }

/* The loop thread calls this every few ms: the screen PTT's repeats, the
 * TX timeout. */
void droid_tx_poll(void) {
  if (speech_off) rade_width();
  if (transmitter == NULL || !can_transmit) return;
  long long t = now_us();
  /* rx_panadapter.c (not compiled) shows "High SWR" for 3 s and the TX FIFO
   * under/overrun for 2 s, then clears them: the same here, for the screen */
  static long long swr_seen_us, fifo_seen_us;
  if (high_swr_seen) {
    if (swr_seen_us == 0) swr_seen_us = t;
    else if (t - swr_seen_us > 3000000) { high_swr_seen = 0; swr_seen_us = 0; }
  }
  if (tx_fifo_underrun || tx_fifo_overrun) {
    if (fifo_seen_us == 0) fifo_seen_us = t;
    else if (t - fifo_seen_us > 2000000) { tx_fifo_underrun = 0; tx_fifo_overrun = 0; fifo_seen_us = 0; }
  }
  droid_ps_poll();   /* Two Tone / Noise end with the transmission */
  droid_cw_poll();   /* the radio's keyer: armed only while transmitting is allowed */
  static int was;                              /* an app's over began or ended: the radio's keyer (CW) doesn't pass through rxtx() */
  int app = app_tx_which();
  if (app != was) { was = app; radio_calc_drive_level(); }
  int on = radio_is_transmitting();
  static long long log_us;
  static unsigned frames_then;
  if (!on) {
    log_us = 0;   /* the next transmission's log starts fresh */
    tx_since_us = 0;
    atomic_store(&tx_since_s, 0);
    return;
  }
  if (tx_since_us == 0) tx_since_us = t;
  atomic_store(&tx_since_s, (int)((t - tx_since_us) / 1000000));
  if (tune && app_tune) {
    /* upstream's SWR protection leaves TUNE alone (its low drive); this one has the mode's: the apps' own limit (apps.c) */
    static long long swr_us;
    if (transmitter->fwd <= 0.5 || transmitter->swr <= 3.0) swr_us = 0;
    else if (swr_us == 0) swr_us = t;
    int high = swr_us && t - swr_us > 500000;
    if (high) atomic_store(&refused, TXR_SWR);
    if (high || t - tx_since_us > 10000000) { swr_us = 0; radio_tune_update(0); return; }
  }
  /* once a second on the air: what goes out, for checking on the radio (logcat droidHPSDR) */
  if (log_us == 0) {   /* first moment on the air: a baseline, nothing from the receive gap */
    log_us = t;
    frames_then = droid_mic_frames();
    (void)droid_mic_peak();
  } else if (t - log_us >= 1000000) {
    unsigned fr = droid_mic_frames();
    float pk = droid_mic_peak();
    double secs = (t - log_us) / 1e6;
    char ps[160];
    droid_ps_line(ps, sizeof ps);
    droid_log("TX %s: fwd %.2f W, SWR %.2f, ALC %.1f dB, WDSP mic %.1f dB, %s mic%s, drive %d (level %d), PA %s%s",
              tune ? "TUNE" : mox ? "MOX" : "VOX", transmitter->fwd, transmitter->swr, transmitter->alc,
              GetTXAMeter(transmitter->id, TXA_MIC_PK),
              transmitter->local_microphone ? "phone" : "HL2+", "", (int)(tune && app_tune ? drive_for(app_tune) : drive_for(app_tx_which())), transmitter->drive_level,
              pa_enabled ? "on" : "OFF", ps);
    if (transmitter->local_microphone)
      droid_log("TX phone mic: %.0f frames/s, peak %.3f", (fr - frames_then) / secs, pk);
    frames_then = fr;
    log_us = t;
  }
  /* a held screen PTT repeats every 250 ms; 1.5 s without one = the finger is gone */
  if (atomic_load(&ptt_screen) && mox && t - atomic_load(&ptt_seen_us) > 1500000) {
    droid_log("screen PTT: no repeat for 1.5 s, back to receive");
    atomic_store(&ptt_screen, 0);
    screen_ptt_off();
  }
  int limit = droid_tx_time_limit();
  if (limit > 0 && t - tx_since_us > (long long)limit * 1000000) {
    droid_log("TX timeout (%d s): back to receive", limit);
    droid_cw_timeout();   /* in CW the radio's keyer may still be keying: disarm it (before the count: the UI's note) */
    atomic_fetch_add(&timeouts, 1);
    droid_tx_off_hold(TXR_TIMEOUT);
    tx_since_us = 0;
  }
}
