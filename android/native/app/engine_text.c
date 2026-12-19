/*
 * engine_text.c — see engine_text.h. Moved out of jni_bridge.c unchanged (remote section 2b).
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <stdio.h>
#include <string.h>

#include "droid_app.h"
#include "engine_text.h"

void droid_status_values(double v[DROID_STATUS_N]) {
  droid_status s;
  droid_get_status(&s);
  double t[DROID_STATUS_N] = { s.running, (double)s.freq, s.mode, s.filter_low, s.filter_high, s.sample_rate,
                               s.meter_dbm, s.lost_packets, s.adc_overloads, s.lna_db, s.volume_db, s.noise_floor,
                               s.phone_audio, (double)s.freq_b, s.mode_b, s.rit_on, (double)s.rit, s.ctun, s.locked,
                               s.split, s.step, s.band, s.bandstack, s.filter, s.agc, (double)s.rows, s.rit_step };
  memcpy(v, t, sizeof t);
}

void droid_text_filters(int mode, char *out, size_t n) {
  char t[16][16];
  int lo[16], hi[16];
  int k = droid_filters(mode, t, lo, hi, 16);
  out[0] = 0;
  for (int i = 0; i < k; i++) {
    char line[64];
    snprintf(line, sizeof line, "%s|%d|%d\n", t[i], lo[i], hi[i]);
    strncat(out, line, n - strlen(out) - 1);
  }
}

void droid_text_bands(char *out, size_t n) {
  char t[64][16];
  long long a[64], b[64];
  int k = droid_bands(t, a, b, 64);
  out[0] = 0;
  for (int i = 0; i < k; i++) {
    char line[96];
    snprintf(line, sizeof line, "%s|%lld|%lld\n", t[i], a[i], b[i]);
    strncat(out, line, n - strlen(out) - 1);
  }
}

void droid_text_bandstack(int band, char *out, size_t n) {
  long long f[16];
  int m[16], fl[16], cur = 0;
  int k = droid_bandstack_entries(band, f, m, fl, 16, &cur);
  snprintf(out, n, "%d\n", cur);
  for (int i = 0; i < k; i++) {
    char line[64];
    snprintf(line, sizeof line, "%lld|%d|%d\n", f[i], m[i], fl[i]);
    strncat(out, line, n - strlen(out) - 1);
  }
}

void droid_text_memories(char *out, size_t n) {
  long long f[16];
  int m[16];
  int k = droid_memories(f, m, 16);
  out[0] = 0;
  for (int i = 0; i < k; i++) {
    char line[64];
    snprintf(line, sizeof line, "%lld|%d\n", f[i], m[i]);
    strncat(out, line, n - strlen(out) - 1);
  }
}

void droid_text_channels60m(char *out, size_t n) {
  long long f[16], w[16];
  int k = droid_channels_60m(f, w, 16);
  out[0] = 0;
  for (int i = 0; i < k; i++) {
    size_t l = strlen(out);
    snprintf(out + l, n - l, "%s%lld:%lld", i ? ";" : "", f[i], w[i]);
  }
}

void droid_text_hl2settings(char *out, size_t n) {
  double v[HL2_IARU_REGION + 1];
  droid_hl2_settings(v);
  size_t l = 0;
  out[0] = 0;
  for (int i = 0; i <= HL2_IARU_REGION && l < n; i++) l += (size_t)snprintf(out + l, n - l, "%s%.10g", i ? "|" : "", v[i]);
}

void droid_text_hl2info(char *out, size_t n) {
  int iob, pico, gw;
  char lpf[32];
  droid_hl2_info(&iob, &pico, lpf, sizeof lpf, &gw);
  snprintf(out, n, "%d|%d|%s|%d", iob, pico, lpf, gw);
}
