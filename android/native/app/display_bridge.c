/*
 * display_bridge.c — upstream's display hooks for the app.
 *
 * receiver.c's own display timer (rx_update_display, unchanged) fetches the
 * analyzer pixels with rx_get_pixels() and calls rx_panadapter_update().
 * deskHPSDR draws with cairo there; we copy the visible row, calibrated the
 * same way rx_panadapter.c does, into a small queue the GPU renderer drains.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <stdatomic.h>
#include <stdlib.h>
#include <time.h>
#include <pthread.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <netinet/in.h>
#include <gtk/gtk.h>

#include "adc.h"
#include "band.h"
#include "radio.h"
#include "receiver.h"
#include "meter.h"
#include "rx_panadapter.h"
#include "vfo.h"
#include "waterfall.h"

#include "droid_app.h"

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static droid_row queue[DROID_ROW_QUEUE];
static uint64_t newest;   /* seq of the newest row, 0 = none yet */

/* How old a row is when it's drawn (Randal, 2026-12-19: the smear while tuning must go by itself). It was a fixed
 * 90 ms, but the analyzer's FFT window changes with zoom, sample rate and the FFT size setting (16384 points at
 * 192 kHz = 85 ms, 65536 at 48 kHz = 1.4 s), and a row stands for the middle of its window. So: half the window +
 * WDSP's input block (the analyzer sees it once full) + half a display frame (the newest FFT waits for the display
 * timer) + the trip to the HL2 and back. droid_row_delay_us is a trim on top, from the SDR Device sheet (0 = as
 * computed). The FFT size and block are what receiver.c's rx_set_analyzer() really gave WDSP: SetAnalyzer is
 * wrapped (-Wl,--wrap=SetAnalyzer in CMakeLists.txt and the host build), so upstream's files stay unchanged. */
int droid_row_delay_us = 0;
#define AN_IDS 16
static atomic_int an_fft[AN_IDS], an_block[AN_IDS];   /* by WDSP display id */
int __real_SetAnalyzer(int disp, int n_pixout, int n_fft, int typ, int *flp, int sz, int bf_sz, int win_type, double pi,
                       int ovrlp, int clp, double fscLin, double fscHin, int n_pix, int n_stch, int calset, double fmin,
                       double fmax, int max_w);
int __wrap_SetAnalyzer(int disp, int n_pixout, int n_fft, int typ, int *flp, int sz, int bf_sz, int win_type, double pi,
                       int ovrlp, int clp, double fscLin, double fscHin, int n_pix, int n_stch, int calset, double fmin,
                       double fmax, int max_w) {
  if (disp >= 0 && disp < AN_IDS) { atomic_store(&an_fft[disp], sz); atomic_store(&an_block[disp], bf_sz); }
  return __real_SetAnalyzer(disp, n_pixout, n_fft, typ, flp, sz, bf_sz, win_type, pi, ovrlp, clp, fscLin, fscHin, n_pix,
                            n_stch, calset, fmin, fmax, max_w);
}

static int64_t row_age_us(const RECEIVER *rx) {
  int id = rx->id >= 0 && rx->id < AN_IDS ? rx->id : 0;
  double sz = atomic_load(&an_fft[id]), block = atomic_load(&an_block[id]);
  double rate = rx->sample_rate > 0 ? rx->sample_rate : 192000.0, fps = rx->fps > 0 ? rx->fps : 30.0;
  if (sz <= 0) sz = 16384;
  if (block <= 0) block = rx->buffer_size > 0 ? rx->buffer_size : 1024;
  double s = 0.5 * sz / rate + block / rate + 0.5 / fps + 0.010;
  int64_t us = (int64_t)(s * 1e6) + droid_row_delay_us;
  return us < 0 ? 0 : us;
}
/* the samples a row is made of go this far back: the whole window, not its middle, and room for what isn't known exactly (the
 * HL2 gets a new frequency within a round of old_protocol.c's commands, the network's jitter) */
#define ROW_SLACK_US 45000
int64_t droid_row_span_us(void) {
  const RECEIVER *rx = receiver[0];
  int id = rx->id >= 0 && rx->id < AN_IDS ? rx->id : 0;
  double sz = atomic_load(&an_fft[id]), block = atomic_load(&an_block[id]);
  double rate = rx->sample_rate > 0 ? rx->sample_rate : 192000.0, fps = rx->fps > 0 ? rx->fps : 30.0;
  return (int64_t)(((sz > 0 ? sz : 16384) + (block > 0 ? block : 1024)) / rate * 1e6 + 1e6 / fps) + ROW_SLACK_US;
}
static double meter_dbm = -140.0;
static int droid_rows_again(double mid);
static double noise_floor = -125.0;   /* 20th percentile of the newest row, dBm */

void rx_panadapter_init(RECEIVER *rx, int width, int height) { (void)rx; (void)width; (void)height; }
void waterfall_init(RECEIVER *rx, int width, int height) { (void)rx; (void)width; (void)height; }
void waterfall_update(RECEIVER *rx) { (void)rx; }   /* the renderer keeps its own history */

static int cmp_double(const void *a, const void *b) {
  double x = *(const double *)a, y = *(const double *)b;
  return x < y ? -1 : x > y;
}

/* AGC auto (agc_menu.c's "AGC Automatic"): rx_panadapter.c measures the noise
 * floor once a second (60th percentile + 3 dB, smoothed) and every 5 s sets
 * the AGC gain to -noise floor + offset. rx_panadapter.c is replaced by this
 * file, so that part is copied here (deskHPSDR rx_panadapter.c, (C) 2015 John
 * Melton G0ORX/N6LYT, 2024-2026 Heiko Amft DL1BZ, GPL-3.0-or-later). */
static void agc_auto(RECEIVER *rx, const float *samples, int width, double soffset) {
  const double ignore_noise_percentile = 60.0;
  const gint64 noisefloor_measure_interval_us = 1000000;
  const int noisefloor_update_interval = 5;   /* s */
  const double noisefloor_ema_alpha = 0.25;
  const gint64 now_us = g_get_monotonic_time();
  time_t current_time;
  int measured = 0;
  time(&current_time);
  if (width <= 0) return;
  if (!rx->panadapter_smoothed_noise_floor_valid || rx->panadapter_last_noisefloor_measure_us == 0 ||
      now_us - rx->panadapter_last_noisefloor_measure_us >= noisefloor_measure_interval_us) {
    static double sorted[DROID_ROW_MAX];
    for (int i = 0; i < width; i++) sorted[i] = (double)samples[i] + soffset;
    qsort(sorted, width, sizeof(double), cmp_double);
    double level = sorted[(int)((ignore_noise_percentile / 100.0) * width)] + 3.0;
    if (!rx->panadapter_smoothed_noise_floor_valid) {
      rx->panadapter_smoothed_noise_floor = level;
      rx->panadapter_smoothed_noise_floor_valid = 1;
    } else {
      rx->panadapter_smoothed_noise_floor += (level - rx->panadapter_smoothed_noise_floor) * noisefloor_ema_alpha;
    }
    rx->panadapter_last_noisefloor_measure_us = now_us;
    measured = 1;
  }
  if (rx->agc_auto && measured &&
      (rx->panadapter_noisefloor_first_run || rx->panadapter_noisefloor_fast_start_count > 0 ||
       difftime(current_time, rx->panadapter_last_noisefloor_calc_time) >= noisefloor_update_interval)) {
    double target_agc = -rx->panadapter_smoothed_noise_floor + rx->agc_auto_offset;
    if (target_agc < -20.0) target_agc = -20.0;
    else if (target_agc > 120.0) target_agc = 120.0;
    rx->agc_gain = target_agc;
    rx_set_agc_gain(rx);
    rx->panadapter_last_noisefloor_calc_time = current_time;
    rx->panadapter_noisefloor_first_run = 0;
    if (rx->panadapter_noisefloor_fast_start_count > 0) rx->panadapter_noisefloor_fast_start_count--;
  }
}

void rx_panadapter_update(RECEIVER *rx) {
  if (rx != receiver[0] || rx->pixel_samples == NULL || rx->pixels <= 0) return;
  /* Not just the zoomed window upstream would draw: as much of the whole
   * (zoomed) analyzer row as fits, centred on the VFO, so dragging a zoomed
   * view finds real data instead of black (Randal, 2026-11-24). While tuning
   * the VFO isn't in the middle of what's received (radio_core.c, "hold"). */
  const double dial = (double)(vfo[rx->id].ctun ? vfo[rx->id].ctun_frequency : vfo[rx->id].frequency);
  const double centre = (double)droid_freq_ago(row_age_us(rx));   /* of the row's data, not of now: see droid_freq_ago() */
  int width = rx->pixels < DROID_ROW_MAX ? rx->pixels : DROID_ROW_MAX;
  int start = rx->pixels / 2 - width / 2 + (int)lround((dial - centre) / ((double)rx->sample_rate / (double)rx->pixels));
  if (start < 0) start = 0;
  if (start + width > rx->pixels) start = rx->pixels - width;

  /* rx_panadapter.c: soffset and min_display (from our start, not upstream's pan) */
  const BAND *band = band_get_band(vfo[rx->id].band);
  double soffset = (double)(rx_gain_calibration - band->gain) + (double)adc[rx->adc].attenuation - adc[rx->adc].gain;
  double hzpp = (double)rx->sample_rate / (double)rx->pixels;
  double fmin = centre - (double)rx->sample_rate * 0.5 + (double)start * hzpp;
  fmin -= droid_cw_shift();   /* rx_panadapter.c: in CW the axis is shifted by the pitch */

  /* A row with a move of the radio's centre in its samples has every signal twice, or drawn out: the row before it again
   * instead, so that the waterfall runs on. Not for ever: something that keeps moving the centre is shown as it comes. */
  static int again;
  if (droid_freq_moved(0, droid_row_span_us()) && again < 2 + (int)(2e-6 * (double)droid_row_span_us() * rx->fps) && droid_rows_again(dial)) {
    again++;
  } else {
    again = 0;
    droid_rows_push(rx->pixel_samples + start, (float)soffset, width, fmin, hzpp, dial);
  }

  agc_auto(rx, rx->pixel_samples + start, width, soffset);

  /* rx_panadapter.c clears the protocol's sticky ADC overload flags after a
   * while (1 s with auto gain, 2 s without); the auto gain thread reads them */
  static int adc_error_count = 0;
  if (adc0_p_ovl || adc1_p_ovl) {
    adc_error_count++;
    if (adc_error_count > (autogain_enabled ? 1 : 2) * rx->fps) {
      adc_error_count = 0;
      adc0_p_ovl = 0;
      adc1_p_ovl = 0;
    }
  }
}

/* The newest row once more, for a screen whose middle is at mid. 0: there is none. */
static int droid_rows_again(double mid) {
  pthread_mutex_lock(&lock);
  int any = newest > 0;
  if (any) {
    droid_row *r = &queue[(newest + 1) % DROID_ROW_QUEUE];
    *r = queue[newest % DROID_ROW_QUEUE];
    r->mid = mid;
    r->seq = ++newest;
  }
  pthread_mutex_unlock(&lock);
  return any;
}

void droid_rows_push(const float *db, float offset, int width, double fmin, double hzpp, double mid) {
  if (width > DROID_ROW_MAX) width = DROID_ROW_MAX;
  pthread_mutex_lock(&lock);
  droid_row *r = &queue[(newest + 1) % DROID_ROW_QUEUE];
  for (int i = 0; i < width; i++) r->db[i] = db[i] + offset;
  r->width = width;
  r->fmin = fmin;
  r->hzpp = hzpp;
  r->mid = mid;
  r->seq = ++newest;

  /* noise floor for the display's auto levels: 1 dB histogram, 20th percentile */
  int hist[200] = { 0 };
  for (int i = 0; i < width; i++) {
    int b = (int)(r->db[i] + 200.0f);
    hist[b < 0 ? 0 : b > 199 ? 199 : b]++;
  }
  int want = width / 5, acc = 0, b = 0;
  while (b < 199 && (acc += hist[b]) < want) b++;
  noise_floor = b - 200.0 + 0.5;
  pthread_mutex_unlock(&lock);
}

void droid_meter_set(double dbm) {
  pthread_mutex_lock(&lock);
  meter_dbm = dbm;
  pthread_mutex_unlock(&lock);
}

void meter_update(RECEIVER *rx, int meter_type, double value, double alc, double swr) {
  (void)alc; (void)swr;
  if (rx == receiver[0] && meter_type == SMETER) {
    pthread_mutex_lock(&lock);
    meter_dbm = value;
    pthread_mutex_unlock(&lock);
  }
}

unsigned long long droid_rows_count(void) {
  pthread_mutex_lock(&lock);
  unsigned long long n = newest;
  pthread_mutex_unlock(&lock);
  return n;
}

double droid_meter_dbm(void) {
  pthread_mutex_lock(&lock);
  double v = meter_dbm;
  pthread_mutex_unlock(&lock);
  return v;
}

static int cmp(const void *a, const void *b) {
  float x = *(const float *)a, y = *(const float *)b;
  return x < y ? -1 : x > y;
}

/* Peak labels, as upstream's rx_panadapter.c finds them (Display menu:
 * "Number of Peaks to label", "Panadapter Ignore Adjacent Peaks", "Hide Peaks
 * Below Noise Floor", "Panadapter Noise Floor Percentile", "Peak Labels in
 * Passband Only"): local maxima of the visible part of the newest row
 * [view_lo, view_hi], optionally only inside [pb_lo, pb_hi], above the
 * percentile + 3 dB, one per ignore range (visible width / divider), the
 * strongest num of them, strongest first. Returns how many. */
int droid_peaks(double view_lo, double view_hi, double pb_lo, double pb_hi, int num, int divider, int hide_noise,
                double percentile, double *f, float *d) {
  static float row[DROID_ROW_MAX], sorted[DROID_ROW_MAX];
  int w;
  double fmin, hzpp;
  if (num < 1) return 0;
  if (num > 32) num = 32;
  pthread_mutex_lock(&lock);
  if (newest == 0) {
    pthread_mutex_unlock(&lock);
    return 0;
  }
  const droid_row *r = &queue[newest % DROID_ROW_QUEUE];
  w = r->width;
  fmin = r->fmin;
  hzpp = r->hzpp;
  memcpy(row, r->db, sizeof(float) * (size_t)w);
  pthread_mutex_unlock(&lock);

  int i0 = (int)ceil((view_lo - fmin) / hzpp), i1 = (int)floor((view_hi - fmin) / hzpp);
  if (i0 < 1) i0 = 1;
  if (i1 > w - 2) i1 = w - 2;
  int mywidth = i1 - i0 + 1;
  if (mywidth < 3) return 0;
  double noise_level = -1e9;
  if (hide_noise) {
    memcpy(sorted, row + i0, sizeof(float) * (size_t)mywidth);
    /* the percentile by sorting, like upstream */
    qsort(sorted, (size_t)mywidth, sizeof(float), cmp);
    int k = (int)(percentile / 100.0 * mywidth);
    if (k < 0) k = 0;
    if (k >= mywidth) k = mywidth - 1;
    noise_level = sorted[k] + 3.0;
  }
  if (divider < 1) divider = 1;
  int ignore = (mywidth + divider - 1) / divider;
  double peaks[32];
  int pos[32];
  for (int a = 0; a < num; a++) { peaks[a] = -200; pos[a] = -1; }
  for (int i = i0; i <= i1; i++) {
    double fi = fmin + (i + 0.5) * hzpp;
    if (fi < pb_lo || fi > pb_hi) continue;
    double s = row[i];
    if (s < noise_level || !(s > row[i - 1] && s > row[i + 1])) continue;
    int replace = -1;
    for (int j = 0; j < num; j++) {
      if (pos[j] >= 0 && pos[j] >= i - ignore && pos[j] <= i + ignore) {
        replace = s > peaks[j] ? j : -2;
        break;
      }
    }
    if (replace >= 0) {
      peaks[replace] = s;
      pos[replace] = i;
    } else if (replace == -1) {
      int low = 0;
      for (int j = 1; j < num; j++) if (peaks[j] < peaks[low]) low = j;
      if (s > peaks[low]) { peaks[low] = s; pos[low] = i; }
    }
  }
  int out = 0;
  for (int a = 0; a < num; a++) {   /* strongest first */
    int best = -1;
    for (int j = 0; j < num; j++) if (pos[j] >= 0 && (best < 0 || peaks[j] > peaks[best])) best = j;
    if (best < 0) break;
    f[out] = fmin + (pos[best] + 0.5) * hzpp;
    d[out] = (float)peaks[best];
    out++;
    pos[best] = -1;
  }
  return out;
}

double droid_noise_floor(void) {
  pthread_mutex_lock(&lock);
  double v = noise_floor;
  pthread_mutex_unlock(&lock);
  return v;
}

int droid_rows_pull(uint64_t *seq, void (*fn)(const droid_row *row, void *ctx), void *ctx) {
  static droid_row copy;   /* only the GL thread pulls */
  int n = 0;
  for (;;) {
    pthread_mutex_lock(&lock);
    uint64_t want = *seq + 1;
    if (newest >= DROID_ROW_QUEUE && want <= newest - DROID_ROW_QUEUE) want = newest - DROID_ROW_QUEUE + 1;
    if (want > newest) {
      pthread_mutex_unlock(&lock);
      return n;
    }
    copy = queue[want % DROID_ROW_QUEUE];
    pthread_mutex_unlock(&lock);
    *seq = want;
    fn(&copy, ctx);
    n++;
  }
}
