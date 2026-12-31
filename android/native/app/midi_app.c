/*
 * midi_app.c — M8 step 3, MIDI: deskHPSDR's own MIDI layers 2 and 3 (midi2.c,
 * midi3.c) and its actions (actions.c), compiled unchanged, and droidHPSDR's
 * layer 1: the bytes come from Android (Midi.kt: Bluetooth and USB
 * controllers alike), on Android's threads, and run on the loop thread.
 *
 * Randal has no controller, so this is tested only against simulated ones
 * (tools/host-test/midi_test.py). Hence careful:
 *
 *   - a list of the actions a phone can do (supported[]): the rest are for a
 *     second receiver, desktop windows, or quit the program (EXIT_APP);
 *   - "MIDI may transmit" (off at first, as for CAT and TCI) for all that
 *     keys the radio or sets its power. Those don't run deskHPSDR's action
 *     but the app's own way, with its checks (Transmit enabled, band, TX
 *     inhibit, TX timeout, the IO board's tuner start). Ending a
 *     transmission is always allowed;
 *   - a controller that goes away (flat battery, out of range) while it has
 *     the radio transmitting ends that.
 *
 * Assignments live in the radio's props file, in deskHPSDR's own format.
 * midi_save() / midi_restore() are midi_menu.c's midiSaveState() /
 * midiRestoreState(): (C) 2020-2026 Christoph van Wüllen DL1YCF, Heiko Amft
 * DL1BZ (Project deskHPSDR), GPL-3.0-or-later.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <gtk/gtk.h>

#include "actions.h"
#include "dxcluster.h"
#include "ext.h"
#include "greyline.h"
#include "iambic.h"
#include "midi_layer.h"
#include "new_protocol.h"
#include "new_menu.h"
#include "noise_menu.h"
#include "property.h"
#include "ps_menu.h"
#include "radio.h"
#include "receiver.h"
#include "sliders.h"
#include "toolbar.h"
#include "transmitter.h"
#include "vfo.h"
#include "voice_keyer.h"

#include "droid_app.h"
#include "app_tx.h"

int midiIgnoreCtrlPairs = 0;   /* midi_menu.c */

static atomic_int may_tx;       /* "MIDI may transmit" */
static atomic_int refused;      /* times it wasn't allowed (the UI shows it when this grows) */

/* ---- from Android's threads to the loop thread ---- */

typedef struct { unsigned char event, chan, note; short val; } midi_event;
enum { EV_GONE = 100,           /* a controller went away */
       EV_NO_TX,                /* "MIDI may transmit" off */
       EV_CHANGED,              /* what the buttons mean changed: a release may not come, or mean something else */
       EV_CW_PTT = 90 };        /* cw_play.c: the keyer's PTT, val 1 down, 2 released and pressed again */
#define RING 512
static midi_event ring[RING];
static int r_head, r_len;
static int r_lost;              /* what didn't fit: 1 a message (perhaps a release: what the controllers hold on the air ends), 2 << (EV_* - EV_GONE) */
static pthread_mutex_t r_lock = PTHREAD_MUTEX_INITIALIZER;

static int put(int event, int chan, int note, int val) {
  pthread_mutex_lock(&r_lock);
  int fits = r_len < RING;
  if (r_len < RING) ring[(r_head + r_len++) % RING] = (midi_event){ (unsigned char)event, (unsigned char)chan, (unsigned char)note, (short)val };
  else r_lost |= event >= EV_GONE ? 2 << (event - EV_GONE) : 1;
  pthread_mutex_unlock(&r_lock);
  return fits;
}

/* One parser per controller: messages may come in pieces, several at once, or with the status byte left out.
 * p_lock: once droid_midi_gone() returns, no byte of that controller is taken any more. */
static struct { int open; unsigned char status, data[2]; int have; } parser[MIDI_DEVICES];
static pthread_mutex_t p_lock = PTHREAD_MUTEX_INITIALIZER;

void droid_midi_open(int dev) {
  if (dev < 0 || dev >= MIDI_DEVICES) return;
  pthread_mutex_lock(&p_lock);
  memset(&parser[dev], 0, sizeof parser[dev]);
  parser[dev].open = 1;
  pthread_mutex_unlock(&p_lock);
}

static void cw_note(int event, int chan, int note, int val, long long when);

void droid_midi_bytes(int dev, const unsigned char *p, int n, long long when) {
  if (dev < 0 || dev >= MIDI_DEVICES || !droid_radio_running()) return;
  pthread_mutex_lock(&p_lock);
  for (int i = 0; parser[dev].open && i < n; i++) {
    unsigned char b = p[i];
    if (b >= 0xF8) continue;                 /* clock and the like: may come in the middle of a message */
    if (b >= 0x80) {
      parser[dev].status = b < 0xF0 ? b : 0; /* 0xF0..: system messages: skip their bytes */
      parser[dev].have = 0;
      continue;
    }
    unsigned char s = parser[dev].status, type = s & 0xF0;
    if (s == 0) continue;
    parser[dev].data[parser[dev].have++] = b;
    if (parser[dev].have < (type == 0xC0 || type == 0xD0 ? 1 : 2)) continue;
    parser[dev].have = 0;
    int chan = s & 0x0F, d0 = parser[dev].data[0], d1 = parser[dev].data[1];
    switch (type) {
    case 0x80: put(MIDI_NOTE, chan, d0, 0); cw_note(MIDI_NOTE, chan, d0, 0, when); break;
    case 0x90: put(MIDI_NOTE, chan, d0, d1 ? 1 : 0); cw_note(MIDI_NOTE, chan, d0, d1, when); break;   /* Hercules: "on" with velocity 0 is a release */
    case 0xB0: if (!midiIgnoreCtrlPairs || d0 < 32 || d0 >= 64) { put(MIDI_CTRL, chan, d0, d1); cw_note(MIDI_CTRL, chan, d0, d1, when); } break;
    case 0xE0: put(MIDI_PITCH, chan, 0, d0 + 128 * d1); break;
    default: break;
    }
  }
  pthread_mutex_unlock(&p_lock);
}

void droid_midi_gone(int dev) {
  if (dev < 0 || dev >= MIDI_DEVICES) return;
  pthread_mutex_lock(&p_lock);
  parser[dev].open = 0;
  put(EV_GONE, 0, 0, 0);
  pthread_mutex_unlock(&p_lock);
}

/* ---- the assignments: MidiCommandsTable (midi2.c), also edited from the UI's thread ---- */

static pthread_mutex_t table_lock = PTHREAD_MUTEX_INITIALIZER;

/* A CW keyer's key and PTT (Direct): to cw_play.c with their time, as long after it as Android may take to hand them over,
 * so the loop thread's rounds aren't in the dits. The first match counts, as in NewMidiEvent(); a toggle can't key. */
#define CW_LATE 10000   /* us */
static void cw_note(int event, int chan, int note, int val, long long when) {
  if (!when || (event == MIDI_NOTE && chan == 15 && note == 0)) return;   /* midi2.c: a "heart beat" */
  int action = 0, down = val != 0;
  pthread_mutex_lock(&table_lock);
  for (struct desc *d = MidiCommandsTable[note]; d; d = d->next)
    if (d->event == event && (d->channel == chan || d->channel == -1)) {
      if (d->type == MIDI_KEY && !d->toggle) action = d->action;
      if (event == MIDI_CTRL && d->invert) down = !down;
      break;
    }
  pthread_mutex_unlock(&table_lock);
  if (action != CW_KEYER_KEYDOWN && action != CW_KEYER_PTT) return;
  long long now = droid_cwp_now();
  if (when > now || when < now - 1000000) when = now;   /* not a time of ours */
  droid_cwp_event(when + CW_LATE, action == CW_KEYER_PTT ? CWP_PTT : CWP_KEY, down);
}

/* what a phone can do with MIDI */
static const short supported[] = {
  VFO, VFOA, VFOB, VFO_STEP_MINUS, VFO_STEP_PLUS, A_SWAP_B, A_TO_B, B_TO_A, SPLIT, QSPLT, LOCK, CTUN,
  RIT, RIT_CLEAR, RIT_ENABLE, RIT_MINUS, RIT_PLUS, RIT_STEP, XIT, XIT_CLEAR, XIT_ENABLE, XIT_MINUS, XIT_PLUS,
  RITXIT, RITXIT_CLEAR,
  BAND_160, BAND_80, BAND_60, BAND_40, BAND_30, BAND_20, BAND_17, BAND_15, BAND_12, BAND_10, BAND_6, BAND_GEN, BAND_WWV,
  XVTR_1, XVTR_2, XVTR_3, XVTR_4, XVTR_5, XVTR_6, XVTR_7, XVTR_8, XVTR_9, XVTR_10,
  BAND_MINUS, BAND_PLUS, BANDSTACK_MINUS, BANDSTACK_PLUS, MODE_MINUS, MODE_PLUS,
  RCL0, RCL1, RCL2, RCL3, RCL4, RCL5, RCL6, RCL7, RCL8, RCL9,
  FILTER_MINUS, FILTER_PLUS, FILTER_CUT_LOW, FILTER_CUT_HIGH, FILTER_CUT_DEFAULT, IF_SHIFT, IF_WIDTH,
  AF_GAIN, RF_GAIN, AGC, AGC_GAIN, SQUELCH, MUTE_AUDIO, MUTE_RX, NB, NR, SNB, ANF, MNF, MNF_CENTER, MNF_BW,
  CW_AUDIOPEAKFILTER, CW_FREQUENCY, CW_SPEED, CW_ZERO_BEAT, CW_KEYER_SPEED, DIGU_OFFSET, DIGL_OFFSET,
  PTT, MOX, TUNE, TUNE_T, TWO_TONE, VOX, VOXLEVEL, DRIVE, TUNE_DRIVE, MIC_GAIN, COMP_ENABLE, COMPRESSION, PS,
  TX_MONITOR, TX_MONITOR_VOLUME, CW_KEYER_KEYDOWN, CW_KEYER_PTT,
};

static int is_supported(int action) {
  for (size_t i = 0; i < sizeof supported / sizeof *supported; i++) if (supported[i] == action) return 1;
  return 0;
}

static int type_fits(int action, int type) {   /* midi_menu.c midi_action_valid_for_type() */
  if (action <= NO_ACTION || action >= ACTIONS || !is_supported(action)) return 0;
  if (type != MIDI_KEY && type != MIDI_KNOB && type != MIDI_WHEEL) return 0;
  return !(ActionTable[action].type & TYPE_HIDE) && (ActionTable[action].type & type);
}

static struct desc *find(int note, int channel, int event) {   /* locked */
  for (struct desc *d = MidiCommandsTable[note]; d; d = d->next) if (d->channel == channel && (int)d->event == event) return d;
  return NULL;
}

static void remove_one(int note, int channel, int event) {     /* locked */
  for (struct desc **p = &MidiCommandsTable[note]; *p; p = &(*p)->next) {
    struct desc *d = *p;
    if (d->channel != channel || (int)d->event != event) continue;
    *p = d->next;
    free(d);
    return;
  }
}

static int slot_ok(int event, int channel, int note) {
  return channel >= -1 && channel <= 15 && (event == MIDI_PITCH ? note == 128 : (event == MIDI_NOTE || event == MIDI_CTRL) && note >= 0 && note <= 127);
}

/* v: event, channel, note (128 for the pitch wheel), type, action, invert, toggle, then the wheel's six ranges:
 * very fast left, fast left, left, right, fast right, very fast right (from, to; -1 = none) */
static int assign(const int *v) {
  int event = v[0], channel = v[1], note = v[2], type = v[3], action = v[4];
  if (!slot_ok(event, channel, note) || !type_fits(action, type)) return 0;
  /* midi2.c: a note is a key; the pitch wheel is a knob; a controller is any of the three */
  if ((event == MIDI_NOTE && type != MIDI_KEY) || (event == MIDI_PITCH && type != MIDI_KNOB)) return 0;
  struct desc *d = calloc(1, sizeof *d);
  if (d == NULL) return 0;
  d->event = event;
  d->channel = channel;
  d->type = type;
  d->action = action;
  d->invert = v[5] != 0;
  d->toggle = event == MIDI_CTRL && type == MIDI_KEY && v[6] != 0;
  d->last_cc = -1;
  int *w[] = { &d->vfl1, &d->vfl2, &d->fl1, &d->fl2, &d->lft1, &d->lft2, &d->rgt1, &d->rgt2, &d->fr1, &d->fr2, &d->vfr1, &d->vfr2 };
  for (int i = 0; i < 12; i++) *w[i] = v[7 + i] < -1 ? -1 : v[7 + i] > 127 ? 127 : v[7 + i];
  pthread_mutex_lock(&table_lock);
  remove_one(note, channel, event);
  MidiAddCommand(note, d);
  pthread_mutex_unlock(&table_lock);
  return 1;
}

int droid_midi_assign(const int *v) {
  if (!assign(v)) return 0;
  put(EV_CHANGED, 0, 0, 0);   /* what it held down may mean something else now */
  return 1;
}

void droid_midi_delete(int event, int channel, int note) {
  if (!slot_ok(event, channel, note)) return;
  pthread_mutex_lock(&table_lock);
  remove_one(note, channel, event);
  pthread_mutex_unlock(&table_lock);
  put(EV_CHANGED, 0, 0, 0);
}

void droid_midi_clear(void) {
  pthread_mutex_lock(&table_lock);
  MidiReleaseCommands();
  pthread_mutex_unlock(&table_lock);
  put(EV_CHANGED, 0, 0, 0);
}

static void name_of(int action, char *out, size_t len) {   /* deskHPSDR's names have a line break for its buttons */
  snprintf(out, len, "%s", ActionTable[action].str);
  for (char *c = out; *c; c++) if (*c == '\n') *c = ' ';
}

/* one line each: event|channel|note|type|action|invert|toggle|12 wheel values|name */
void droid_midi_list(char *out, size_t len) {
  size_t n = 0;
  out[0] = 0;
  pthread_mutex_lock(&table_lock);
  for (int note = 0; note <= 128; note++) {
    for (struct desc *d = MidiCommandsTable[note]; d; d = d->next) {
      char name[64];
      name_of(d->action, name, sizeof name);
      int k = snprintf(out + n, len - n, "%d|%d|%d|%d|%d|%d|%d|%d|%d|%d|%d|%d|%d|%d|%d|%d|%d|%d|%d|%s\n", d->event, d->channel, note,
                       d->type, d->action, d->invert, d->toggle, d->vfl1, d->vfl2, d->fl1, d->fl2, d->lft1, d->lft2, d->rgt1,
                       d->rgt2, d->fr1, d->fr2, d->vfr1, d->vfr2, name);
      if (k < 0 || (size_t)k >= len - n) {
        out[n] = 0;
        goto full;
      }
      n += (size_t)k;
    }
  }
full:
  pthread_mutex_unlock(&table_lock);
}

/* one line each: action|types (1 key, 2 knob, 4 wheel)|transmits|name */
static int is_tx(int a) {
  return a == PTT || a == MOX || a == TUNE || a == TUNE_T || a == TWO_TONE || a == VOX || a == VOXLEVEL || a == DRIVE || a == TUNE_DRIVE ||
         a == CW_KEYER_KEYDOWN || a == CW_KEYER_PTT;
}

void droid_midi_actions(char *out, size_t len) {
  size_t n = 0;
  out[0] = 0;
  for (size_t i = 0; i < sizeof supported / sizeof *supported; i++) {
    char name[64];
    int a = supported[i];
    name_of(a, name, sizeof name);
    int k = snprintf(out + n, len - n, "%d|%d|%d|%s\n", a, ActionTable[a].type & 7, is_tx(a), name);
    if (k < 0 || (size_t)k >= len - n) {
      out[n] = 0;
      return;
    }
    n += (size_t)k;
  }
}

/* ---- learning: the page shows the control that was moved, and nothing runs ---- */

static atomic_int learning;
static pthread_mutex_t learn_lock = PTHREAD_MUTEX_INITIALIZER;
static int learned[7];          /* count, event, channel, note, value, lowest, highest */

void droid_midi_learn(int on) {
  pthread_mutex_lock(&learn_lock);
  memset(learned, 0, sizeof learned);
  pthread_mutex_unlock(&learn_lock);
  atomic_store(&learning, on);
  put(EV_CHANGED, 0, 0, 0);     /* a PTT held when learning starts: its release won't be seen */
}

int droid_midi_learning(void) { return atomic_load(&learning); }

void droid_midi_learned(int *o) {
  pthread_mutex_lock(&learn_lock);
  memcpy(o, learned, sizeof learned);
  pthread_mutex_unlock(&learn_lock);
}

static void learn(const midi_event *e) {
  int note = e->event == MIDI_PITCH ? 128 : e->note;
  if (e->event == MIDI_NOTE && e->chan == 15 && e->note == 0) return;   /* midi2.c: a "heart beat" */
  pthread_mutex_lock(&learn_lock);
  if (learned[0] && learned[1] == e->event && learned[2] == e->chan && learned[3] == note) {
    if (e->val < learned[5]) learned[5] = e->val;
    if (e->val > learned[6]) learned[6] = e->val;
  } else {
    learned[1] = e->event;
    learned[2] = e->chan;
    learned[3] = note;
    learned[5] = learned[6] = e->val;
  }
  learned[4] = e->val;
  learned[0]++;
  pthread_mutex_unlock(&learn_lock);
}

/* ---- what the actions do (loop thread; midi3.c's schedule_action() comes here: CMakeLists.txt) ---- */

enum { H_PTT = 1, H_MOX = 2, H_TUNE = 4, H_TWOTONE = 8, H_CW = 16 };
static atomic_int held;         /* what the controllers have the radio doing on the air */
static long long held_us;
static int seen_on_air;         /* ...and it did go on the air */
static int wait_release;        /* buttons still down when the transmission was ended for them: not again until let go */

/* transmit.c: a controller has the radio, so a program or the paddle's release doesn't end it */
int droid_midi_ptt(void) { return (atomic_load(&held) & (H_PTT | H_MOX | H_CW)) != 0; }

static void hold(int bit) {
  atomic_fetch_or(&held, bit);
  held_us = g_get_monotonic_time();
  seen_on_air = 0;
}

int droid_midi_cw_on(void) { return (atomic_load(&held) & H_CW) != 0; }
static atomic_int cw_begins;    /* PTT presses of the keyer in the ring: what ends now is older than they are */
void droid_midi_cw_ptt(int down) {
  if (down == 1) atomic_fetch_add(&cw_begins, 1);
  if (!put(EV_CW_PTT, 0, 0, down) && down == 1) atomic_fetch_sub(&cw_begins, 1);
}
int droid_midi_cw_begins(void) { return atomic_load(&cw_begins) > 0; }

static int had(int bit) { return atomic_fetch_and(&held, ~bit) & bit; }

static int allowed(void) {
  if (atomic_load(&may_tx)) return 1;
  atomic_fetch_add(&refused, 1);
  return 0;
}

/* a controller is the operator: no program owns what it starts */
static int may_start(int bit) {
  if ((wait_release & bit) || !allowed() || droid_tx_refuse_reason()) return 0;
  droid_cat_operator();
  droid_tci_operator();
  app_tx_operator();
  return 1;
}

/* back to receive, unless the operator also holds another PTT */
static void ptt_off(void) { radio_mox_update(droid_tx_operator_ptt() ? 1 : 0); }

static double knob(double now, enum ACTION_MODE mode, int val, double lo, double hi) {   /* actions.c KnobOrWheel(), steps of 1 */
  double v = mode == ABSOLUTE ? lo + val * (hi - lo) / 127.0 : mode == RELATIVE ? now + val : now;
  v = round(v);
  return v < lo ? lo : v > hi ? hi : v;
}

/* actions.c CW_KEYER_PTT released, without its PTT: the key up, and the radio's own keyer back */
static void cw_up(void) {
  schedule_action(CW_KEYER_KEYDOWN, RELEASED, 0);   /* this one runs at once */
  atomic_store(&MIDI_cw_is_active, 0);
  schedule_transmit_specific();
}

/* what the controllers hold is theirs no more (it ended, or the operator took it over on the screen) */
static void forget(void) {
  if (atomic_exchange(&held, 0) & H_CW) {
    droid_cwp_drop(0);
    cw_up();
  }
}

void droid_midi_operator(void) { forget(); }   /* radio_core.c: PTT or TUNE on the screen; its release ends it */

/* droid_tx_off_now(): back to receive, whatever it was (the TX timeout, Transmit enabled off, a stop) */
void droid_midi_tx_off(void) {
  wait_release |= atomic_load(&held) & (H_PTT | H_TUNE | H_CW);
  forget();
}

static int vox_armed;           /* VOX is on because of a controller */

/* the releases may never come */
static void let_go(void) {
  wait_release = 0;
  schedule_action(RIT_PLUS, RELEASED, 0);   /* actions.c: the one repeat timer of RIT+/-, XIT+/- */
}

/* "Mute Audio": nothing on the screen shows or ends it, and it is saved */
static void unmute(void) {
  if (receiver[0] != NULL) receiver[0]->local_audio_mute = 0;
}

static int has_action(int action) {
  int yes = 0;
  pthread_mutex_lock(&table_lock);
  for (int i = 0; i < 129 && !yes; i++)
    for (struct desc *d = MidiCommandsTable[i]; d; d = d->next) yes |= d->action == action;
  pthread_mutex_unlock(&table_lock);
  return yes;
}

/* everything the controllers started on the air ends */
static void all_off(const char *why, int vox_too) {
  droid_cwp_drop(0);            /* a refused PTT's key too: its release may never come */
  if (atomic_load(&held)) {
    droid_log("MIDI: %s: back to receive", why);
    droid_tx_off_now();
  }
  if (vox_too && vox_armed && vox_enabled) {
    droid_log("MIDI: %s: VOX off", why);
    droid_tx_apply(TXA_VOX, 0);   /* also ends what it has on the air */
  }
  let_go();
}

/* the keyer's PTT (cw_play.c): actions.c CW_KEYER_PTT; its key: droid_midi_cw_on() */
static void cw_ptt(int press) {
  if (press == 2) { wait_release &= ~H_CW; return; }   /* let go and pressed again at once: no gap on the air */
  if (active_receiver == NULL || atomic_load(&droid_playback_on) || !can_transmit || transmitter == NULL) return;
  if (press && may_start(H_CW)) {
    if (tune) droid_tx_apply(TX_TUNE, 0);
    had(H_TUNE);
    hold(H_CW);
    atomic_store(&MIDI_cw_is_active, 1);
    cw_key_hit = 1;
    schedule_transmit_specific();
    radio_mox_update(1);
  } else if (!press) {
    wait_release &= ~H_CW;
    if (had(H_CW)) {
      cw_up();
      ptt_off();
    }
  }
}

void droid_midi_action(int action, enum ACTION_MODE mode, int val) {
  if (!is_supported(action) || active_receiver == NULL || atomic_load(&droid_playback_on)) return;
  int press = mode == PRESSED, release = mode == RELEASED, turn = mode == ABSOLUTE || mode == RELATIVE;
  if ((is_tx(action) || action == PS) && (!can_transmit || transmitter == NULL)) return;
  if ((action == MNF && press && !active_receiver->mnf) || (action == MNF_CENTER && !(active_receiver->mnf_cfreq > 0)))
    droid_hold_settle();   /* actions.c puts a new notch by the radio's centre */
  switch (action) {
  case PTT:
    if (press && may_start(H_PTT)) {
      if (tune) droid_tx_apply(TX_TUNE, 0);   /* with the IO board's tuner start */
      had(H_TUNE);
      hold(H_PTT);
      radio_mox_update(1);
    } else if (release) {
      wait_release &= ~H_PTT;
      if (had(H_PTT)) ptt_off();
    }
    break;
  case MOX:
    if (!press) break;
    if (radio_get_mox()) {
      forget();
      radio_mox_update(0);
    } else if (may_start(0)) {
      if (tune) droid_tx_apply(TX_TUNE, 0);
      had(H_TUNE);
      hold(H_MOX);
      radio_mox_update(1);
    }
    break;
  case TUNE:      /* as long as the button is down */
    if (press && !tune && may_start(H_TUNE)) {
      hold(H_TUNE);
      droid_tx_apply(TX_TUNE, 1);
    } else if (release) {
      wait_release &= ~H_TUNE;
      if (had(H_TUNE)) droid_tx_apply(TX_TUNE, 0);
    }
    break;
  case TUNE_T:
    if (!press) break;
    if (tune) {
      had(H_TUNE);
      droid_tx_apply(TX_TUNE, 0);
    } else if (may_start(0)) {
      hold(H_TUNE);
      droid_tx_apply(TX_TUNE, 1);
    }
    break;
  case TWO_TONE:
    if (!press) break;
    if (transmitter->twotone) {
      had(H_TWOTONE);
      droid_ps_apply(TXP_TWOTONE, 0);
    } else if (may_start(0)) {
      hold(H_TWOTONE);
      droid_ps_apply(TXP_TWOTONE, 1);
    }
    break;
  case VOX:
    if (press && (vox_enabled || allowed())) {
      droid_tx_apply(TXA_VOX, !vox_enabled);
      vox_armed = vox_enabled;
    }
    break;
  case VOXLEVEL:           /* turned down, any noise keys the radio */
    if (turn && allowed()) schedule_action(VOXLEVEL, mode, val);
    break;
  case DRIVE:
    if (turn && allowed()) droid_tx_apply(TX_DRIVE, knob(transmitter->drive, mode, val, 0, 100));
    break;
  case TUNE_DRIVE:
    if (turn && allowed()) {
      /* as actions.c, "tune uses drive" goes off, or the knob does nothing: from the power in use, and the new
       * one set first, so that no old tune drive goes on the air in between */
      int now = transmitter->tune_use_drive ? transmitter->drive : transmitter->tune_drive;
      droid_tx_apply(TX_TUNE_DRIVE, knob(now, mode, val, 0, 100));
      droid_tx_apply(TX_TUNE_USE_DRIVE, 0);
    }
    break;
  case CW_KEYER_PTT:       /* these two come through cw_play.c, at their own time, not from here */
  case CW_KEYER_KEYDOWN:
    break;
  case PS:                 /* with the app's "TX ATT is 0" warning */
    if (press) droid_ps_apply(TXP_ENABLE, !transmitter->puresignal);
    break;
  case CW_ZERO_BEAT:
    if (press) droid_cw_apply(TXC_ZB_START, 1);
    break;
  default:
    schedule_action(action, mode, val);
    break;
  }
}

void droid_midi_poll(void) {
  droid_cwp_poll();
  for (int n = 0; n < 256; n++) {   /* the actions wait in the callback table (1024): not too many at once */
    pthread_mutex_lock(&r_lock);
    int have = r_len > 0, lost = r_lost;
    midi_event e = have ? ring[r_head] : (midi_event){0};
    if (have) {
      r_head = (r_head + 1) % RING;
      r_len--;
    } else {
      r_lost = 0;               /* only once all that came before is done: a press may be among it */
    }
    pthread_mutex_unlock(&r_lock);
    if (!have) {
      int gone = lost & 2, no_tx = lost & 4, changed = lost & 8;
      if (lost) all_off("too many messages at once, some lost", gone || no_tx);
      if (gone || (changed && !has_action(MUTE_AUDIO))) unmute();
      break;
    }
    if (e.event == EV_GONE) {
      all_off("a controller is gone", 1);
      unmute();
    } else if (e.event == EV_NO_TX) {
      all_off("MIDI may no longer transmit", 1);
    } else if (e.event == EV_CHANGED) {
      all_off("its buttons changed", 0);
      if (!has_action(MUTE_AUDIO)) unmute();
    } else if (e.event == EV_CW_PTT) {
      if (e.val == 1) atomic_fetch_sub(&cw_begins, 1);
      cw_ptt(e.val);
    }
    else if (atomic_load(&learning)) learn(&e);
    else {
      pthread_mutex_lock(&table_lock);
      NewMidiEvent(e.event, e.chan, e.note, e.val);
      pthread_mutex_unlock(&table_lock);
    }
  }
  if (!vox_enabled) vox_armed = 0;
  if (atomic_load(&held)) {
    if (radio_is_transmitting()) seen_on_air = 1;
    else if (seen_on_air || g_get_monotonic_time() - held_us > 1000000) forget();   /* ended another way, or refused on the way */
  }
}

void droid_midi_set(int field, double v) {   /* any thread */
  if (field == MIDIF_TX) {
    atomic_store(&may_tx, v != 0);
    if (v == 0) put(EV_NO_TX, 0, 0, 0);
  } else if (field == MIDIF_PAIRS) {
    midiIgnoreCtrlPairs = v != 0;
    put(EV_CHANGED, 0, 0, 0);      /* a release may be among what it ignores now */
  }
}

int droid_midi_refused(void) { return atomic_load(&refused); }

/* radio_core.c's start and stop, with no loop thread: nothing from before counts */
void droid_midi_reset(void) {
  droid_cwp_drop(1);
  forget();
  vox_armed = 0;                /* VOX is off at every start */
  let_go();
  unmute();
  pthread_mutex_lock(&r_lock);
  r_len = r_lost = 0;
  pthread_mutex_unlock(&r_lock);
}

/* ---- the props file: midi_menu.c midiSaveState() / midiRestoreState(), without the device list ---- */

static const char *event_name(int e) { return e == MIDI_NOTE ? "NOTE" : e == MIDI_CTRL ? "CTRL" : e == MIDI_PITCH ? "PITCH" : "NONE"; }
static int event_of(const char *s) { return !strcmp(s, "NOTE") ? MIDI_NOTE : !strcmp(s, "CTRL") ? MIDI_CTRL : !strcmp(s, "PITCH") ? MIDI_PITCH : EVENT_NONE; }
static const char *type_name(int t) { return t == MIDI_KEY ? "KEY" : t == MIDI_KNOB ? "KNOB/SLIDER" : t == MIDI_WHEEL ? "WHEEL" : "NONE"; }
static int type_of(const char *s) { return !strcmp(s, "KEY") ? MIDI_KEY : !strcmp(s, "KNOB/SLIDER") ? MIDI_KNOB : !strcmp(s, "WHEEL") ? MIDI_WHEEL : TYPE_NONE; }

void droid_midi_save(void) {
  pthread_mutex_lock(&table_lock);
  for (int i = 0; i < 129; i++) {
    int entry = -1;
    for (struct desc *cmd = MidiCommandsTable[i]; cmd; cmd = cmd->next) {
      entry++;
      int channel = cmd->channel;
      SetPropI2("midi[%d].entry[%d].channel", i, entry,                      channel);
      SetPropS3("midi[%d].entry[%d].channel[%d].event", i, entry, channel,   event_name(cmd->event));
      SetPropS3("midi[%d].entry[%d].channel[%d].type", i, entry, channel,    type_name(cmd->type));
      SetPropA3("midi[%d].entry[%d].channel[%d].action", i, entry, channel,  cmd->action);
      SetPropI3("midi[%d].entry[%d].channel[%d].invert", i, entry, channel,  cmd->invert);
      SetPropI3("midi[%d].entry[%d].channel[%d].toggle", i, entry, channel,  cmd->toggle);
      if (cmd->type == MIDI_WHEEL) {
        SetPropI3("midi[%d].entry[%d].channel[%d].vfl1", i, entry, channel,       cmd->vfl1);
        SetPropI3("midi[%d].entry[%d].channel[%d].vfl2", i, entry, channel,       cmd->vfl2);
        SetPropI3("midi[%d].entry[%d].channel[%d].fl1", i, entry, channel,        cmd->fl1);
        SetPropI3("midi[%d].entry[%d].channel[%d].fl2", i, entry, channel,        cmd->fl2);
        SetPropI3("midi[%d].entry[%d].channel[%d].lft1", i, entry, channel,       cmd->lft1);
        SetPropI3("midi[%d].entry[%d].channel[%d].lft2", i, entry, channel,       cmd->lft2);
        SetPropI3("midi[%d].entry[%d].channel[%d].rgt1", i, entry, channel,       cmd->rgt1);
        SetPropI3("midi[%d].entry[%d].channel[%d].rgt2", i, entry, channel,       cmd->rgt2);
        SetPropI3("midi[%d].entry[%d].channel[%d].fr1", i, entry, channel,        cmd->fr1);
        SetPropI3("midi[%d].entry[%d].channel[%d].fr2", i, entry, channel,        cmd->fr2);
        SetPropI3("midi[%d].entry[%d].channel[%d].vfr1", i, entry, channel,       cmd->vfr1);
        SetPropI3("midi[%d].entry[%d].channel[%d].vfr2", i, entry, channel,       cmd->vfr2);
      }
    }
    int entries = entry + 1;
    SetPropI1("midi[%d].entries", i, entries);
  }
  pthread_mutex_unlock(&table_lock);
}

void droid_midi_restore(void) {
  pthread_mutex_lock(&table_lock);
  MidiReleaseCommands();
  pthread_mutex_unlock(&table_lock);
  for (int i = 0; i < 129; i++) {
    int entries = -1;
    GetPropI1("midi[%d].entries", i, entries);
    for (int entry = 0; entry < entries && entry < 64; entry++) {
      char str[128];
      int channel = -2;
      GetPropI2("midi[%d].entry[%d].channel", i, entry,      channel);
      if (channel < -1 || channel > 15) { continue; }
      g_strlcpy(str, "NONE", 128);
      GetPropS3("midi[%d].entry[%d].channel[%d].event", i, entry, channel, str);
      int event = event_of(str);
      g_strlcpy(str, "NONE", 128);
      GetPropS3("midi[%d].entry[%d].channel[%d].type", i, entry, channel, str);
      int type = type_of(str);
      int action = NO_ACTION, invert = 0, toggle = 0;
      GetPropA3("midi[%d].entry[%d].channel[%d].action", i, entry, channel, action);
      GetPropI3("midi[%d].entry[%d].channel[%d].invert", i, entry, channel, invert);
      GetPropI3("midi[%d].entry[%d].channel[%d].toggle", i, entry, channel, toggle);
      int vfl1 = -1, vfl2 = -1, fl1 = -1, fl2 = -1, lft1 = 0, lft2 = 63, rgt1 = 65, rgt2 = 127, fr1 = -1, fr2 = -1, vfr1 = -1, vfr2 = -1;
      if (type == MIDI_WHEEL) {
        GetPropI3("midi[%d].entry[%d].channel[%d].vfl1", i, entry, channel,  vfl1);
        GetPropI3("midi[%d].entry[%d].channel[%d].vfl2", i, entry, channel,  vfl2);
        GetPropI3("midi[%d].entry[%d].channel[%d].fl1", i, entry, channel,   fl1);
        GetPropI3("midi[%d].entry[%d].channel[%d].fl2", i, entry, channel,   fl2);
        GetPropI3("midi[%d].entry[%d].channel[%d].lft1", i, entry, channel,  lft1);
        GetPropI3("midi[%d].entry[%d].channel[%d].lft2", i, entry, channel,  lft2);
        GetPropI3("midi[%d].entry[%d].channel[%d].rgt1", i, entry, channel,  rgt1);
        GetPropI3("midi[%d].entry[%d].channel[%d].rgt2", i, entry, channel,  rgt2);
        GetPropI3("midi[%d].entry[%d].channel[%d].fr1", i, entry, channel,   fr1);
        GetPropI3("midi[%d].entry[%d].channel[%d].fr2", i, entry, channel,   fr2);
        GetPropI3("midi[%d].entry[%d].channel[%d].vfr1", i, entry, channel,  vfr1);
        GetPropI3("midi[%d].entry[%d].channel[%d].vfr2", i, entry, channel,  vfr2);
      }
      pthread_mutex_lock(&table_lock);
      int twice = find(i, channel, event) != NULL;
      pthread_mutex_unlock(&table_lock);
      const int v[19] = { event, channel, i, type, action, invert, toggle, vfl1, vfl2, fl1, fl2, lft1, lft2, rgt1, rgt2, fr1, fr2, vfr1, vfr2 };
      if (twice || !assign(v)) droid_log("MIDI: assignment left out (control %d, channel %d, action %d)", i, channel, action);
    }
  }
}

/* ---- deskHPSDR's functions and variables actions.c uses ---- */

void set_mic_gain(double value) { droid_tx_apply(TX_MIC_GAIN, value); }
void set_tx_monitor_gain(double value) { tx_set_monitor_gain_db(value); }
void radio_split_toggle(void) { radio_set_split(!split); }
int ext_update_notch(void *data) {
  (void)data;
  update_notch();
  return G_SOURCE_REMOVE;
}
int vfo_encoder_divisor = 1;

SWITCH switches_toolbar[MAX_FUNCTIONS][MAX_SWITCHES];
/* only reached from actions that aren't in supported[]: windows, menus, RX2, the voice keyer */
char atuwin_ACTION[9], atuwin_TITLE[32], atuwin_URL[64], dxc_address[32], dxc_login[16], own_locator[15];
int display_width = 1280, dxcwin_h, dxcwin_w, dxcwin_x, dxcwin_y, function;
long int dxc_port;
void dxcluster_open_window(const char *host, long int port, const char *login, int w, int h, int x, int y) {
  (void)host; (void)port; (void)login; (void)w; (void)h; (void)x; (void)y;
}
void keyer_straight_event(int state) { (void)state; }
void open_atu_window(GtkWindow *t, const char *a, const char *b) { (void)t; (void)a; (void)b; }
void open_greyline_win(int w, const char *l) { (void)w; (void)l; }
void ps_zero_att_warning_show(GtkWindow *p) { (void)p; }   /* PureSignal's own warning: puresignal.c */
void radio_end_capture(void) {}
void radio_end_xmit_captured_data(void) {}
void radio_reconfigure_screen(void) {}
void radio_start_capture(void) {}
void radio_start_xmit_captured_data(void) {}
void set_diversity(int state) { (void)state; }
void set_diversity_gain(double v) { (void)v; }
void set_diversity_phase(double v) { (void)v; }
void set_linein_gain(double v) { (void)v; }
void show_popup_slider(enum ACTION a, int rx, double lo, double hi, double step, double v, const char *t) {
  (void)a; (void)rx; (void)lo; (void)hi; (void)step; (void)v; (void)t;
}
void start_agc(void) {}
void start_band(void) {}
void start_bandstack(void) {}
void start_diversity(void) {}
void start_filter(void) {}
void start_mode(void) {}
void start_noise(void) {}
void start_rx(void) {}
void start_store(void) {}
void start_vfo(int v) { (void)v; }
void stop_program(void) {}
void update_slider_ps_btn(void) {}
void update_toolbar_labels(void) {}
int voice_keyer_is_open(void) { return 0; }
void voice_keyer_play_slot(int slot) { (void)slot; }
void voice_keyer_show(void) {}
void voice_keyer_stop(void) {}
