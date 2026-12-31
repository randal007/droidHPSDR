#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <unistd.h>
#include <stdatomic.h>
#include <time.h>
#include <math.h>
#include <glib.h>
#include "droid_app.h"
#include "ft8_app.h"
#include "ft8_tx.h"
#include "js8_app.h"
#include "wspr_app.h"
#include "wspr_demod.h"
#include "apps.h"
#include "app_tap.h"
#include "audio_wf.h"
#include "rade_mode.h"
#include "finder_app.h"
#include "radio.h"
#include "transmitter.h"
#include "vfo.h"
extern int cw_key_down, pa_enabled;
int droid_test_mute(void);   /* mkstubs.py */
extern atomic_int MIDI_cw_is_active;
/* what goes to the radio while transmitting (run.sh wraps old_protocol.c's function): kept for "cap 0 0", which decodes it as
 * FT8 at the clock's slot and says what it was, how loud, and when it began and ended */
static char cap_text[200];
static double wall(void) { struct timespec t; clock_gettime(CLOCK_REALTIME, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
#define CAPN (48000 * 20)
static float cap[CAPN]; static volatile int cap_on; static int cap_n; static double cap_t0, cap_peak;
void __real_old_protocol_iq_audio_samples(int i, int q, int l, int r);
/* a WSPR over is too long for that: at 12 kHz, whole. WSPR's clock here is the real one and what "wjump" put on it, so a
 * test needn't wait two minutes for every slot */
static double wspr_skew;
double wspr_wall(void) { return wall() + wspr_skew; }
static float wcap[120 * 12000]; static long wcap_n; static double wcap_t0, wcap_from, wcap_to, wcap_peak;
static void wcap_put(double i, double q) {
  static double a;
  double m = hypot(i, q);
  if (!wcap_n) wcap_t0 = wspr_wall();
  double t = wcap_t0 + wcap_n / 48000.0;
  if (m > 0.001) { if (!wcap_from) wcap_from = t; wcap_to = t; }
  if (m > wcap_peak) wcap_peak = m;
  a += i;
  if (++wcap_n % 4 == 0) { if (wcap_n / 4 <= 120 * 12000) wcap[wcap_n / 4 - 1] = (float)(a / 4); a = 0; }
}
static FILE *fcap; static long fcap_n, fcap_loud;   /* "fcap 1 0 file": all of it into a file, 48 kHz floats */
static void wcap_got(const wspr_candidate_t *c, const char *call, const char *grid, int dbm, int e, void *x) {
  (void)e; (void)x; size_t n = strlen(cap_text); snprintf(cap_text + n, sizeof cap_text - n, "%s%s %s %d|%.1f", n ? "~" : "", call, grid, dbm, c->freq_hz);
}
static void wcap_say(void) {
  static float re[120 * 375], im[120 * 375]; static wspr_bb_t bb;
  double slot = floor(wcap_from / 120) * 120;
  long n = wcap_n / 4 < 120 * 12000 ? wcap_n / 4 : 120 * 12000;
  wspr_bb_init(&bb, 1500); cap_text[0] = 0;
  n = wspr_bb_process(&bb, wcap, n, re, im, 120 * 375);
  wspr_demod_decode_all(re, im, n, 1500, 110, 20, wcap_got, NULL, NULL);
  printf("@@ peak=%.4f from=%.2f to=%.2f text=%s\n", wcap_peak, wcap_from - slot, wcap_to - slot, cap_text); fflush(stdout);
}
/* "mic 1 0 file": the phone's microphone is that file (48 kHz floats), from its start at every over; "hcap 1 0 file": the
 * receiver's sound as the apps get it (12 kHz floats) */
static float *micv; static long mic_n, mic_i;
float __real_audio_get_next_mic_sample(void);
float __wrap_audio_get_next_mic_sample(void) {
  if (!micv) return __real_audio_get_next_mic_sample();
  if (!radio_is_transmitting()) { mic_i = 0; return 0; }
  return mic_i < mic_n ? micv[mic_i++] : 0;
}
static FILE *hcap;
static void hcap_got(const float *x, int n, double t0, int fresh) { (void)t0; (void)fresh; fwrite(x, 4, (size_t)n, hcap); }
void __wrap_old_protocol_iq_audio_samples(int i, int q, int l, int r) {
  if (cap_on == 3) { float s = i / 8388608.f; double m = hypot(i, q) / 8388608.0; if (m > cap_peak) cap_peak = m; if (m > 0.0001) fcap_loud++; fwrite(&s, 4, 1, fcap); fcap_n++; }
  else if (cap_on == 2) wcap_put(i / 8388608.0, q / 8388608.0);
  else if (cap_on == 1 && cap_n < CAPN) {
    if (!cap_n) cap_t0 = wall();
    double m = hypot(i, q) / 8388608.0;
    if (m > cap_peak) cap_peak = m;
    cap[cap_n++] = (float)(i / 8388608.0);
  }
  __real_old_protocol_iq_audio_samples(i, q, l, r);
}
static void cap_got(void *c, const ft8d_msg *m) { size_t n = strlen(cap_text); snprintf(cap_text + n, sizeof cap_text - n, "%s%s|%.1f|%.2f", n ? "~" : "", m->text, m->freq, m->dt); }
static char cap_me[13];
static void cap_say(void) {
  static int16_t w[FT8D_SLOT_SAMPLES];
  int cap_lo = -1, cap_hi = 0;
  for (int i = 0; i < cap_n; i++) if (fabsf(cap[i]) > cap_peak / 2) { if (cap_lo < 0) cap_lo = i; cap_hi = i; }
  double slot = floor((cap_t0 + 1) / 15) * 15;   /* captured from just before, or in, the slot */
  long off = lround((cap_t0 - slot) * 48000);
  memset(w, 0, sizeof w);
  for (int i = 0; i < FT8D_SLOT_SAMPLES; i++) {
    double a = 0;
    for (int k = 0; k < 4; k++) { long n = 4L * i + k - off; if (n >= 0 && n < cap_n) a += cap[n]; }
    w[i] = (int16_t)(a / 4 * 3000 / (cap_peak > 0 ? cap_peak : 1) + (rand() % 61 - 30));
  }
  cap_text[0] = 0;
  ft8d_opts o; ft8d_opts_default(&o); o.fmax = 3000; o.ap = 0;
  if (cap_me[0]) { o.ap = 1; snprintf(o.mycall, sizeof o.mycall, "%s", cap_me); }   /* as the station called: it knows its own call */
  ft8d_decode_slot(w, FT8D_SLOT_SAMPLES, &o, cap_got, NULL);
  printf("@@ peak=%.4f from=%.2f to=%.2f text=%s\n", cap_peak, cap_lo < 0 ? -1 : cap_t0 - slot + cap_lo / 48000.0, cap_t0 - slot + cap_hi / 48000.0, cap_text); fflush(stdout);
}
static char *rest(void) { static char b[8192]; if (scanf("%8191[^\n]", b) != 1) b[0] = 0; for (char *c = b; *c; c++) if (*c == '|') *c = '\t'; return b[0] == ' ' ? b + 1 : b; }
/* the spectrum rows since the last call, for a carrier at row_hz: where each one's peak is, how wide it is 20 dB down, the row's edges */
static double row_hz;
static void row_see(const droid_row *r, void *x) {
  (void)x;
  int a = (int)((row_hz - 25000 - r->fmin) / r->hzpp), b = (int)((row_hz + 25000 - r->fmin) / r->hzpp), m = -1;
  if (a < 0) a = 0;
  if (b > r->width) b = r->width;
  for (int i = a; i < b; i++) if (m < 0 || r->db[i] > r->db[m]) m = i;
  int l = m, h = m;
  if (m >= 0) for (int i = a; i < b; i++) if (r->db[i] > r->db[m] - 20) { if (i < l) l = i; if (i > h) h = i; }
  printf("%.0f,%.0f,%.0f,%.0f,%.1f ", m < 0 ? 99999 : r->fmin + (m + 0.5) * r->hzpp - row_hz, (h - l + 1) * r->hzpp, r->fmin, r->fmin + r->width * r->hzpp, m < 0 ? -200 : r->db[m]);
}
/* the app's native side without the app: start the radio, then take "field value" lines for CAT / TX */
static long long press_at;
int main(int c, char **v) {
  if (getenv("WISDOM")) droid_wisdom(getenv("WISDOM"));   /* WDSP's FFT plans, made once (run.sh): else every start plans them again */
  if (c < 3) return 0;
  droid_start_opts o = {0}; char msg[256] = "";
  o.freq = 14074000; o.mode = 1; o.lna_db = 20; o.codec = 1; o.sample_rate = getenv("RATE") ? atoi(getenv("RATE")) : 48000; o.pixels = getenv("PIXELS") ? atoi(getenv("PIXELS")) : 512; o.fps = getenv("FPS") ? atoi(getenv("FPS")) : 10;
  snprintf(o.radio_ip, 64, "%s", v[1]); snprintf(o.props_dir, 256, "%s", v[2]);
  { char d[600]; snprintf(d, sizeof d, "%s/js8", v[2]); droid_js8_dir(d); }
  int r = droid_radio_start(&o, msg, sizeof msg);
  printf("@@ start %d %s\n", r, msg); fflush(stdout);
  if (r) return 1;
  char k[16]; int f; double x;
  while (scanf("%15s %d %lf", k, &f, &x) == 3) {
    if (!strcmp(k, "cat")) droid_cat_set(f, x);
    else if (!strcmp(k, "tci")) droid_tci_set(f, x);
    else if (!strcmp(k, "spots")) { static char t[65536]; droid_spots_take(t, sizeof t); for (char *c = t; *c; c++) if (*c == '\n') *c = '~'; printf("@@ spots %s\n", t); fflush(stdout); }
    else if (!strcmp(k, "tgt")) { double s[TCIS_COUNT] = {0}; droid_tci_get(s); double t[TX_COUNT] = {0}; droid_tx_get(t); droid_status st; droid_get_status(&st);
      printf("@@ on=%.0f clients=%.0f err=%.0f refused=%.0f held=%.0f onair=%.0f tune=%.0f drive=%.0f tunedrive=%.0f f=%lld mode=%d alc=%.1f\n", s[0], s[1], s[2], s[3], s[4], t[TXS_ON_AIR], t[TX_TUNE], t[TX_DRIVE], t[TX_TUNE_DRIVE], st.freq, st.mode, t[TXS_ALC]); fflush(stdout); }
    /* a simulated MIDI controller: "mo dev 0", "mg dev 0", "mset field v", "mlearn on 0"; "mb dev n" + n bytes in hex;
     * "ma 0 0" + an assignment's 19 numbers; "mdel 0 0" + event channel note; mget: the state */
    else if (!strcmp(k, "mo")) droid_midi_open(f);
    else if (!strcmp(k, "mg")) droid_midi_gone(f);
    else if (!strcmp(k, "mset")) droid_midi_set(f, x);
    else if (!strcmp(k, "mlearn")) droid_midi_learn(f);
    else if (!strcmp(k, "mclear")) droid_midi_clear();
    else if (!strcmp(k, "mb")) { static unsigned char b[65536]; int n = (int)x; for (int i = 0; i < n; i++) { unsigned u; if (scanf("%2x", &u) != 1) return 2; b[i] = u; } droid_midi_bytes(f, b, n, press_at ? press_at : droid_cwp_now()); press_at = 0; }
    else if (!strcmp(k, "mat")) press_at = (long long)x;   /* "mat 0 us": when the next "mb" was pressed (Android says so too) */
    else if (!strcmp(k, "ma")) { int a[MIDI_ASSIGN]; for (int i = 0; i < MIDI_ASSIGN; i++) if (scanf("%d", &a[i]) != 1) return 2; printf("@@ assign %d\n", droid_midi_assign(a)); fflush(stdout); }
    else if (!strcmp(k, "mdel")) { int e, ch, no; if (scanf("%d %d %d", &e, &ch, &no) != 3) return 2; droid_midi_delete(e, ch, no); }
    else if (!strcmp(k, "mlist") || !strcmp(k, "mactions")) { static char t[65536]; if (k[1] == 'l') droid_midi_list(t, sizeof t); else droid_midi_actions(t, sizeof t);
      for (char *c = t; *c; c++) if (*c == '\n') *c = '~'; printf("@@ %s\n", t); fflush(stdout); }
    else if (!strcmp(k, "mget")) { double t[TX_COUNT] = {0}; droid_tx_get(t); droid_status st; droid_get_status(&st); int l[MIDI_LEARNED]; droid_midi_learned(l);
      printf("@@ refused=%d held=%d onair=%.0f tune=%.0f twotone=%.0f vox=%.0f drive=%.0f tunedrive=%.0f mic=%.0f comp=%.0f ps=%.0f cwspeed=%.0f f=%lld mode=%d vol=%.1f cwdown=%d cwact=%d rit=%lld thr=%.2f mute=%d tuse=%.0f learn=%d,%d,%d,%d,%d,%d,%d\n", droid_midi_refused(), droid_midi_ptt(),
             t[TXS_ON_AIR], t[TX_TUNE], t[TXP_TWOTONE], t[TXA_VOX], t[TX_DRIVE], t[TX_TUNE_DRIVE], t[TX_MIC_GAIN], t[TXA_COMP], t[TXP_ENABLE], t[TXC_SPEED], st.freq, st.mode, st.volume_db, cw_key_down > 0, atomic_load(&MIDI_cw_is_active), (long long)st.rit, t[TXA_VOX_THRESH], droid_test_mute(), t[TX_TUNE_USE_DRIVE], l[0], l[1], l[2], l[3], l[4], l[5], l[6]); fflush(stdout); }
    else if (!strcmp(k, "txget")) { double t[TX_COUNT] = {0}; droid_tx_get(t);
      printf("@@ onair=%.0f pa=%d tune=%.0f twotone=%.0f noise=%.0f mox=%d vox=%.0f refused=%.0f lock=%.0f armed=%.0f timeouts=%.0f rptt=%.0f drive=%.0f pafile=%.0f alc=%.1f level=%.1f apptune=%.0f hands=%.0f\n", t[TXS_ON_AIR], pa_enabled, t[TX_TUNE], t[TXP_TWOTONE], t[TXP_NOISE], mox, t[TXA_VOX],
             t[TXS_REFUSED], t[TXCS_LOCK], t[TXCS_ARMED], t[TXS_TIMEOUTS], t[TXS_RADIO_PTT], t[TX_DRIVE], t[TXS_PA_FILE_OK], t[TXS_ALC], transmitter ? transmitter->drive_level + transmitter->drive_scale : 0, t[TX_APP_TUNE], t[TX_APP_DRIVE]); fflush(stdout); }
    /* transverter bands: "xv slot 0" + title ("-" = none) min max LO error gain disablePA calibration; xvget */
    else if (!strcmp(k, "xv")) { char ti[32]; long long a, b, l, e; int g, d; double c; if (scanf("%31s %lld %lld %lld %lld %d %d %lf", ti, &a, &b, &l, &e, &g, &d, &c) != 8) return 2;
      for (char *q = ti; *q; q++) if (*q == '_') *q = ' '; printf("@@ xv %d\n", droid_xvtr_set(f, !strcmp(ti, "-") ? "" : ti, a, b, l, e, g, d, c)); fflush(stdout); }
    else if (!strcmp(k, "xvget")) { static char t[8192]; droid_xvtr_get(t, sizeof t); for (char *c = t; *c; c++) if (*c == '\n') *c = '~'; droid_status st; droid_get_status(&st);
      printf("@@ f=%lld band=%d fb=%lld %s\n", st.freq, st.band, st.freq_b, t); fflush(stdout); }
    /* PureSignal only over USB Ethernet (netcheck.c): "pslink 1 0" = the phone's Ethernet start; ncget: the check */
    else if (!strcmp(k, "pslink")) droid_netcheck_set_link(f, v[2]);
    else if (!strcmp(k, "ncreset")) droid_netcheck_reset();
    else if (!strcmp(k, "nclost")) droid_netcheck_link_lost();
    else if (!strcmp(k, "ncforget")) droid_netcheck_forget();
    else if (!strcmp(k, "boost")) droid_netcheck_set_boost(f);
    else if (!strcmp(k, "ncget")) { double n[NC_COUNT] = {0}; droid_netcheck_get(n); double t[TX_COUNT] = {0}; droid_tx_get(t);
      printf("@@ link=%.0f refused=%.0f have=%.0f windows=%.0f secs=%.1f rate=%.0f gap=%.2f burst=%.2f lost=%.0f txsecs=%.1f fifo=%.1f under=%.0f over=%.0f bad=%.0f ps=%.0f onair=%.0f drops=%.0f dropmax=%.1f boost=%.0f nice=%.0f rhave=%.0f rgap=%.1f rlost=%.0f rdrop=%.1f rstall=%.0f\n",
             n[NC_LINK_OK], n[NC_REFUSED], n[NC_HAVE], n[NC_WINDOWS], n[NC_SECS], n[NC_RATE], n[NC_WORST_GAP], n[NC_WORST_BURST], n[NC_LOST],
             n[NC_TX_SECS], n[NC_FIFO_MIN], n[NC_UNDERRUNS], n[NC_OVERRUNS], n[NC_BAD], t[TXP_ENABLE], t[TXS_ON_AIR], n[NC_OUTAGES], n[NC_WORST_OUTAGE], n[NC_BOOST], n[NC_BOOST_NICE],
             n[NC_R_HAVE], n[NC_R_GAP], n[NC_R_LOST], n[NC_R_DROP], n[NC_R_STALL]); fflush(stdout); }
    else if (!strcmp(k, "vfoop")) droid_vfo_op(f);
    else if (!strcmp(k, "ctun")) droid_ctun(f);
    /* the apps' waterfall since the last call: rows, the newest one's age, its strongest bin (Hz, and dB over its quiet third) */
    else if (!strcmp(k, "awfget")) { static uint64_t last; static uint8_t r[AWF_KEEP][AWF_BINS]; static double t[AWF_KEEP]; int n = awf_rows(last, r[0], t, AWF_KEEP, &last); printf("@@ awf %d", n);
      if (n) { int m = 20, h[256] = {0}, a = 0, q = 0; for (int b = 20; b < AWF_BINS; b++) { if (r[n - 1][b] > r[n - 1][m]) m = b; h[r[n - 1][b]]++; } while ((a += h[q]) < 164) q++;
        printf(" %.2f %.0f %.1f", wall() - fabs(t[n - 1]), m * AWF_HZ, (r[n - 1][m] - q) / 2.0); }
      printf("\n"); fflush(stdout); }
    else if (!strcmp(k, "ritset")) droid_rit(f, (long long)x);
    else if (!strcmp(k, "zoom")) droid_set_zoom(f);
    else if (!strcmp(k, "dspset")) droid_dsp_set(f, x);
    else if (!strcmp(k, "stepi")) droid_step(f);
    /* the waterfall while tuning: "rowsee 0 hz" (scroll_test.py) */
    else if (!strcmp(k, "rowsee")) { static uint64_t seq; row_hz = x; printf("@@ rows "); droid_rows_pull(&seq, row_see, NULL); printf("\n"); fflush(stdout); }
    else if (!strcmp(k, "vget")) { droid_status st; droid_get_status(&st); printf("@@ f=%lld ctun=%d band=%d lo=%lld fb=%lld\n", st.freq, st.ctun, st.band, vfo[0].frequency, st.freq_b); fflush(stdout); }
    else if (!strcmp(k, "mem")) droid_memory(f, (int)x);
    /* the OC outputs: "oc field value" + band; "board n 0"; ocget */
    else if (!strcmp(k, "oc")) { int b; if (scanf("%d", &b) != 1) return 2; droid_oc_set(f, b, (int)x); }
    else if (!strcmp(k, "board")) droid_hl2_set(HL2_FILTER_BOARD, f);
    else if (!strcmp(k, "band")) droid_band(f);
    else if (!strcmp(k, "bs")) droid_bandstack(f);
    else if (!strcmp(k, "ocget")) { static char t[8192]; droid_oc_get(t, sizeof t); for (char *c = t; *c; c++) if (*c == '\n') *c = '~'; printf("@@ %s\n", t); fflush(stdout); }
    else if (!strcmp(k, "save")) droid_save();
    else if (!strcmp(k, "freq")) droid_set_frequency((long long)x);
    else if (!strcmp(k, "mode")) droid_set_mode(f);
    else if (!strcmp(k, "fpre")) droid_filter_preset(f);   /* the filter buttons: 2 in DIGU and DIGL is 3.0k */
    else if (!strcmp(k, "txen")) droid_tx_set(TX_ENABLED, x);
    else if (!strcmp(k, "timeout")) droid_tx_set(TX_TIMEOUT, x);
    else if (!strcmp(k, "ptt")) droid_tx_set(TX_PTT, x);
    else if (!strcmp(k, "tune")) droid_tx_set(TX_TUNE, x);
    else if (!strcmp(k, "tx")) droid_tx_set(f, x);
    else if (!strcmp(k, "get")) { double s[CATS_COUNT] = {0}; droid_cat_get(s); double t[TX_COUNT] = {0}; droid_tx_get(t); droid_status st; droid_get_status(&st);
      printf("@@ cat on=%.0f clients=%.0f err=%.0f refused=%.0f | onair=%.0f vox=%.0f tune=%.0f drive=%.0f | f=%lld mode=%d vol=%.1f\n", s[0], s[1], s[2], s[3], t[TXS_ON_AIR], t[TXA_VOX], t[TX_TUNE], t[TX_DRIVE], st.freq, st.mode, st.volume_db); fflush(stdout); }
    /* FT8: "ft8 1 0"; "fc 0 0" + a command, | for tab; "hear hz snr" + a decode from the slot before this one; ftget: state and lines */
    else if (!strcmp(k, "ft8")) droid_ft8_on(f);
    else if (!strcmp(k, "fc")) droid_ft8_cmd(rest());
    else if (!strcmp(k, "ftstat")) { char t[128]; droid_ft8_status(t, sizeof t); printf("@@ %s\n", t); fflush(stdout); }
    else if (!strcmp(k, "hear")) droid_ft8_tx_heard((int64_t)(floor(wall() / 15) - 1) * 15, f, (int)x, rest());
    else if (!strcmp(k, "ftget")) { char t[512]; static char l[65536]; static uint64_t last; droid_ft8_tx_state(t, sizeof t); last = droid_ft8_lines(last, l, sizeof l);
      for (char *c = t; *c; c++) if (*c == '\t') *c = '|'; for (char *c = l; *c; c++) if (*c == '\n') *c = '~'; else if (*c == '\t') *c = ',';
      printf("@@ %s#%s\n", t, l); fflush(stdout); }
    /* JS8: "js8 1 0"; "jc 0 0" + a command, | for tab; jget: its lines since the last one, ~ between them, | for tab */
    else if (!strcmp(k, "js8")) droid_js8_on(f);
    else if (!strcmp(k, "jc")) droid_js8_cmd(rest());
    else if (!strcmp(k, "jget")) { char *l = droid_js8_take(); for (char *c = l; c && *c; c++) if (*c == '\n') *c = '~'; else if (*c == '\t') *c = '|';
      printf("@@ %s\n", l ? l : ""); free(l); fflush(stdout); }
    else if (!strcmp(k, "fcap")) { char *l = rest(); if (f) { fcap = fopen(l, "wb"); fcap_n = fcap_loud = 0; cap_peak = 0; cap_on = 3; }
      else { cap_on = 0; usleep(50000); fclose(fcap); printf("@@ peak=%.4f s=%.2f loud=%.2f\n", cap_peak, fcap_n / 48000.0, fcap_loud / 48000.0); fflush(stdout); } }
    /* the newer apps: "app 1 0 psk"; "ac 0 0 psk" + a command, | for tab; "aget 0 0 psk": its lines, as jget's */
    else if (!strcmp(k, "app") || !strcmp(k, "ac") || !strcmp(k, "aget")) {
      char id[16], *l = rest(); int at = 0; sscanf(l, "%15s %n", id, &at); l += at;
      if (k[2] == 'p') droid_app_on(id, f); else if (k[1] == 'c') droid_app_cmd(id, l);
      else { l = droid_app_take(id); for (char *c = l; c && *c; c++) if (*c == '\n') *c = '~'; else if (*c == '\t') *c = '|'; printf("@@ %s\n", l ? l : ""); free(l); fflush(stdout); }
    }
    /* WSPR: "wspr 1 0"; "wc 0 0" + a command; wget: its lines, as jget's; wcap 1/0: what goes to the radio, decoded, and when it
     * began and ended; "wjump 0 s": WSPR's clock on to s seconds before the next slot; wclock: where in the slot it is */
    else if (!strcmp(k, "wspr")) droid_wspr_on(f);
    else if (!strcmp(k, "wc")) droid_wspr_cmd(rest());
    else if (!strcmp(k, "wget")) { char *l = droid_wspr_take(); for (char *c = l; c && *c; c++) if (*c == '\n') *c = '~'; else if (*c == '\t') *c = '|';
      printf("@@ %s\n", l ? l : ""); free(l); fflush(stdout); }
    else if (!strcmp(k, "wcap")) { if (f) { wcap_n = 0; wcap_from = wcap_to = wcap_peak = 0; cap_on = 2; } else { cap_on = 0; usleep(50000); wcap_say(); } }
    else if (!strcmp(k, "wjump")) wspr_skew += (floor(wspr_wall() / 120) + 1) * 120 - x - wspr_wall();
    else if (!strcmp(k, "wclock")) { printf("@@ %.2f\n", wspr_wall() - floor(wspr_wall() / 120) * 120); fflush(stdout); }
    else if (!strcmp(k, "tcimox")) { extern int droid_tci_mox(void *); g_idle_add(droid_tci_mox, GINT_TO_POINTER(f)); }   /* a TCI program's TX */
    else if (!strcmp(k, "rit")) droid_rit(f, (long long)x);
    else if (!strcmp(k, "cap")) { if (f) { cap_n = 0; cap_peak = 0; cap_on = 1; } else { cap_on = 0; cap_say(); } }
    else if (!strcmp(k, "capme")) snprintf(cap_me, sizeof cap_me, "%.12s", rest());
    else if (!strcmp(k, "mic")) { char *l = rest(); FILE *i = fopen(l, "rb"); static float b[48000 * 40]; mic_n = i ? (long)fread(b, 4, 48000 * 40, i) : 0; if (i) fclose(i); micv = f ? b : NULL; transmitter->local_microphone = f; }
    else if (!strcmp(k, "hcap")) { char *l = rest(); if (f) { hcap = fopen(l, "wb"); app_tap(TAP_JS8, hcap_got); } else { app_tap(TAP_JS8, NULL); fclose(hcap); printf("@@ heard\n"); fflush(stdout); } }
    else if (!strcmp(k, "rc")) droid_rade_cmd(rest());
    else if (!strcmp(k, "rget")) { char s[128]; droid_rade_state(s, sizeof s); droid_status st; droid_get_status(&st); double t[TX_COUNT] = {0}; droid_tx_get(t);
      printf("@@ mode=%d lo=%d hi=%d filter=%d onair=%.0f dbm=%.1f rade=%s\n", st.mode, st.filter_low, st.filter_high, st.filter, t[TXS_ON_AIR], st.meter_dbm, s); fflush(stdout); }
    else if (!strcmp(k, "finder")) droid_finder_on(f);
    else if (!strcmp(k, "fget")) { static char s[16384]; droid_finder_text(s, sizeof s); for (char *c = s; *c; c++) if (*c == '\n') *c = '~'; else if (*c == '\t') *c = '|'; printf("@@ %s\n", s); fflush(stdout); }
    else if (!strcmp(k, "stop")) { droid_radio_stop(); printf("@@ stopped\n"); fflush(stdout); }
    else if (!strcmp(k, "start")) { r = droid_radio_start(&o, msg, sizeof msg); printf("@@ start %d %s\n", r, msg); fflush(stdout); }
  }
  droid_radio_stop(); return 0;
}
