/*
 * ps_voice_att.c — droidHPSDR's own: PureSignal's Auto Attenuate on voice too, an option (Randal, 2026-12-06, as Thetis
 * does it). deskHPSDR's runs only with Two Tone / Noise (puresignal.c's ps_calibration_timer): after a change of drive the
 * feedback stayed too strong and the ADC overloaded until the next Two Tone.
 *
 * WDSP measures the feedback level at the voice's peaks (GetPSInfo info[4], about 152 is right, the HL2's ADC clips at about
 * 305), so how loud one talks doesn't matter. What it does with it (Randal, 2026-12-23, after the overs of 12-19):
 *   - The drive moves: TX ATT moves with it at once, also in receive. The feedback follows the drive (power = drive), and an
 *     amplifier that isn't quite linear is put right by the next measurement.
 *   - A level outside ps_menu.c's green range (128..181): TX ATT by what is missing. Inside it nothing, so it doesn't hunt.
 *   - Overload flags: one or two are ignored. More: +6 dB when the level isn't known yet; +3 dB when it was right, and
 *     then not lower than that for a minute (same band and drive), or the two would chase each other. Flags that go on
 *     with a feedback already too weak aren't about TX ATT: ignored.
 *   - A clipped or hardly heard feedback taught PureSignal a wrong curve: it starts again. Else the correction stays, and only the
 *     samples collected across the step are thrown away: PS is told "receive" for a moment (SetPSMox), as at the end of an over.
 * Not in CW or TUNE, nor with OneShot (it would lose the held correction). Loop thread. Test: tools/ps/build.sh.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <math.h>
#include <stdatomic.h>
#include <string.h>
#include <gtk/gtk.h>

#include "band.h"
#include "mode.h"
#include "new_protocol.h"
#include "old_protocol.h"
#include "radio.h"
#include "transmitter.h"
#include "vfo.h"
#include "droid_app.h"

enum { GREEN_LO = 128, GREEN_HI = 181, CLIPPING = 275, BAD_HI = 230, BAD_LO = 25 };
enum { IDLE, RESET, RESUME, HOLD };             /* what's due: PS reset, its resume, the end of "receive" */
#define RIGHT 152.293                           /* ps_calibration_timer's */

/* per band: with this drive this TX ATT is right (a fraction of a dB too); att: what it was when last looked at */
static struct { double right; int drive, att; } ref[BANDS + XVTRS];

static int drive_now(void) {
  int cap = atomic_load(&droid_drive_cap);
  return transmitter->drive > cap ? cap : transmitter->drive;
}
static int in_range(double att) { return att < -29 ? -29 : att > 31 ? 31 : (int)lround(att); }   /* the HL2's */
static double db(double ratio) { return 20 * log10(ratio); }

/* wanted: the option "Also on voice"; off: PureSignal's OFF button was pressed */
void droid_ps_voice_att(int wanted, int off) {
  static int step, on_before, tries, fresh, hits, floor_att, floor_band = -1, floor_drive, band_before = -1;
  static gint ovf;
  static long long next_us, step_us, quiet_us, hit_us, floor_us, level_us, air_us;
  long long t = g_get_monotonic_time();
  int band = vfo[vfo_get_tx_vfo()].band, mode = vfo_get_tx_mode(), drive = drive_now(), air = radio_is_transmitting();
  if (band < 0 || band >= BANDS + XVTRS) return;
  int gen = transmitter->twotone || transmitter->noise;
  int ready = wanted && !off && transmitter->puresignal && transmitter->auto_on && !transmitter->ps_oneshot && !tune && !gen;
  int on = ready && air && mode != modeCWU && mode != modeCWL;
  int att = transmitter->attenuation;

  if (!on) {                                    /* whatever was begun is ended: never left without PS */
    if (step == HOLD) {
      if (air) tx_ps_mox(transmitter, 1);
      step = IDLE;
    }
    on_before = 0;
  }
  /* PureSignal's restart, once begun, doesn't depend on the options: due at the end of an over, it's done in the next one (WDSP
   * takes the reset only while samples come in). OFF, TUNE, Two Tone, or PureSignal off: they start it anew themselves. */
  if (!air) air_us = t;
  if ((step == RESET || step == RESUME) && (!transmitter->puresignal || off || tune || gen)) step = IDLE;
  if (step == RESET && t - air_us >= 300000 && t >= step_us) {
    tx_ps_reset(transmitter);
    step = RESUME;
    step_us = t + 100000;
  } else if (step == RESUME && (!air || t >= step_us)) {
    tx_ps_resume(transmitter);
    step = IDLE;
    quiet_us = t + 300000;
  }
  if (ready && !air && band != band_before) {   /* A<>B and A>B leave the other band's TX ATT in place (vfo.c) */
    vfo_apply_ps_tx_att();
    att = transmitter->attenuation;
    band_before = band;
  }
  /* set by Two Tone, by hand, or first seen: right for the drive of now */
  if ((gen && transmitter->puresignal && transmitter->auto_on) || ref[band].drive <= 0 || ref[band].att != att) {
    ref[band].right = att;
    ref[band].drive = drive;
    ref[band].att = att;
  }
  if (!ready || t < next_us) return;
  next_us = t + 100000;

  int info[16] = { 0 }, was = att;
  const char *why = NULL;
  tx_ps_getinfo(transmitter, info);
  gint events = g_atomic_int_get(&hl2_adc0_ovf_events);
  if (on && !on_before) {                       /* the gain is still the receiver's for a moment */
    on_before = 1;
    quiet_us = t + 500000;
    fresh = hits = 0;
    ovf = events;
    tries = info[7];
  }
  if (on && (step == RESET || step == RESUME)) return;
  if (step == HOLD && t >= step_us) {
    tx_ps_mox(transmitter, 1);
    step = IDLE;
    quiet_us = t + 300000;
  }
  /* info[7] counts every calibration tried (info[5] only those that worked, which a level far off may never give);
   * info[0] bit 0: that one didn't measure the level (code review) */
  int measured = info[7] != tries && !(info[0] & 1), flags = events - ovf, level = info[4], bad = level > BAD_HI || level < BAD_LO;
  tries = info[7];
  ovf = events;

  if (drive != ref[band].drive && drive > 0 && (on || !air)) {   /* keyed in CW: once it's over */
    ref[band].right += db(sqrt((double)drive / ref[band].drive));
    ref[band].drive = drive;
    att = in_range(ref[band].right);
    bad = 0;
    why = "the drive moved";
  } else if (on && step == IDLE && t >= quiet_us) {
    if (t - hit_us > 1000000) hits = 0;
    if (flags) { hits += flags; hit_us = t; }
    if (measured) { fresh = 1; level_us = t; }
    if (measured && level >= GREEN_LO && level <= GREEN_HI) ref[band].right = att + db(level / RIGHT);
    if (measured && (level < GREEN_LO || level > GREEN_HI)) {
      att = in_range(att + (level > CLIPPING ? 9 : level < BAD_LO ? -15 : db(level / RIGHT)));   /* clipped: more than it says */
      if (att < floor_att && t < floor_us && band == floor_band && drive == floor_drive) att = was < floor_att ? was : floor_att;
      why = "level";
    } else if (hits >= 3 && !(fresh && level < GREEN_LO && t - level_us < 5000000)) {
      att = in_range(att + (fresh ? 3 : 6));
      bad = 1;
      why = "ADC overload";
      if (fresh) { floor_att = att; floor_us = t + 60000000; floor_band = band; floor_drive = drive; }
    }
    if (att != was) ref[band].right = att;
  }
  if (att == was) return;
  droid_log("PS auto att. on voice: %s, feedback %d%s, drive %d, TX ATT %d -> %d dB%s", why, level, fresh ? "" : " (before)", drive,
            was, att, !on ? "" : bad ? ", PS starts again" : ", correction kept");
  transmitter->attenuation = ref[band].att = att;
  droid_ps_store_att();
  schedule_high_priority();
  schedule_transmit_specific();
  fresh = hits = 0;
  if (!on) return;
  if (bad) {
    step = RESET;
    step_us = t + 100000;
  } else {
    if (step != HOLD) tx_ps_mox(transmitter, 0);
    step = HOLD;
    step_us = t + 60000;
  }
}
