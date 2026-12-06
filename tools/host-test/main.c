#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <unistd.h>
#include "droid_app.h"
/* the app's native side without the app: start the radio, then take "field value" lines for CAT / TX */
int main(int c, char **v) {
  droid_start_opts o = {0}; char msg[256] = "";
  o.freq = 14074000; o.mode = 1; o.lna_db = 20; o.codec = 1; o.sample_rate = 48000; o.pixels = 512; o.fps = 10;
  snprintf(o.radio_ip, 64, "%s", v[1]); snprintf(o.props_dir, 256, "%s", v[2]);
  int r = droid_radio_start(&o, msg, sizeof msg);
  printf("@@ start %d %s\n", r, msg); fflush(stdout);
  if (r) return 1;
  char k[16]; int f; double x;
  while (scanf("%15s %d %lf", k, &f, &x) == 3) {
    if (!strcmp(k, "cat")) droid_cat_set(f, x);
    else if (!strcmp(k, "tci")) droid_tci_set(f, x);
    else if (!strcmp(k, "tgt")) { double s[TCIS_COUNT] = {0}; droid_tci_get(s); double t[TX_COUNT] = {0}; droid_tx_get(t); droid_status st; droid_get_status(&st);
      printf("@@ on=%.0f clients=%.0f err=%.0f refused=%.0f held=%.0f onair=%.0f tune=%.0f drive=%.0f tunedrive=%.0f f=%lld mode=%d alc=%.1f\n", s[0], s[1], s[2], s[3], s[4], t[TXS_ON_AIR], t[TX_TUNE], t[TX_DRIVE], t[TX_TUNE_DRIVE], st.freq, st.mode, t[TXS_ALC]); fflush(stdout); }
    else if (!strcmp(k, "txen")) droid_tx_set(TX_ENABLED, x);
    else if (!strcmp(k, "timeout")) droid_tx_set(TX_TIMEOUT, x);
    else if (!strcmp(k, "ptt")) droid_tx_set(TX_PTT, x);
    else if (!strcmp(k, "tune")) droid_tx_set(TX_TUNE, x);
    else if (!strcmp(k, "tx")) droid_tx_set(f, x);
    else if (!strcmp(k, "get")) { double s[CATS_COUNT] = {0}; droid_cat_get(s); double t[TX_COUNT] = {0}; droid_tx_get(t); droid_status st; droid_get_status(&st);
      printf("@@ cat on=%.0f clients=%.0f err=%.0f refused=%.0f | onair=%.0f vox=%.0f tune=%.0f drive=%.0f | f=%lld mode=%d vol=%.1f\n", s[0], s[1], s[2], s[3], t[TXS_ON_AIR], t[TXA_VOX], t[TX_TUNE], t[TX_DRIVE], st.freq, st.mode, st.volume_db); fflush(stdout); }
    else if (!strcmp(k, "stop")) { droid_radio_stop(); printf("@@ stopped\n"); fflush(stdout); }
    else if (!strcmp(k, "start")) { r = droid_radio_start(&o, msg, sizeof msg); printf("@@ start %d %s\n", r, msg); fflush(stdout); }
  }
  droid_radio_stop(); return 0;
}
