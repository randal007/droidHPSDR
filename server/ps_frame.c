/*
 * ps_frame.c — PureSignal's AmpView over the link (the answer to psDisp; PureSignal.kt PsD.unpack() reads it).
 *
 * The whole frame (Randal, 2026-12-24: thinned to 256 points it looked sparse), as text:
 *   "ns,cp,ref,m0,...,m7,<base64>": x[ns], ym[ns] * x, yc[ns], ys[ns], xm[cp], ymc[cp] * xm, xa[cp], yac[cp], each value a
 * little-endian int16, 32767 = that curve's largest (m0..m7). Up to 49 KB; the phone asks again only when it has come.
 * ym and ymc go as what's drawn, times their x, and no further than twice the graph: they're ratios, and one sample with
 * hardly any feedback would be so large that nothing were left of the others (code review).
 * Checked on both sides against tools/ps/frame.txt (tools/ps/build.sh, ./gradlew psTest).
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include "ps_frame.h"

#include <math.h>
#include <stdio.h>
#include <openssl/evp.h>

#include <gtk/gtk.h>

#include "droid_app.h"

void ps_frame_text(const float *d, char *res, size_t rn) {
  static const int base[8] = {PSD_X, PSD_YM, PSD_YC, PSD_YS, PSD_XM_COR, PSD_YM_COR, PSD_XA_COR, PSD_YA_COR};
  static unsigned char b[2 * (PSD_COUNT - PSD_X)];   /* the main loop is the only caller */
  static float t[PSD_SAMPLES];
  char head[160];
  int ns = (int)d[0], cp = (int)d[1];
  if (ns < 0 || ns > PSD_SAMPLES) ns = 0;
  if (cp < 0 || cp > PSD_POINTS) cp = 0;
  size_t n = 0;
  int k = snprintf(head, sizeof head, "%d,%d,%.5g", ns, cp, isfinite(d[2]) ? (double)d[2] : 0.0);
  for (int a = 0; a < 8; a++) {
    const float *v = d + base[a];
    int c = a < 4 ? ns : cp;
    const float *x = a == 1 ? d + PSD_X : a == 5 ? d + PSD_XM_COR : NULL;
    float m = 0;
    for (int i = 0; i < c; i++) {
      t[i] = x ? v[i] * x[i] : v[i];
      if (x) t[i] = t[i] > 2 ? 2 : t[i] < -2 ? -2 : t[i];
      if (!isfinite(t[i])) t[i] = 0;
      if (fabsf(t[i]) > m) m = fabsf(t[i]);
    }
    for (int i = 0; i < c; i++) {
      int q = m > 0 ? (int)lrintf(t[i] / m * 32767.f) : 0;
      b[n++] = (unsigned char)(q & 255);
      b[n++] = (unsigned char)((q >> 8) & 255);
    }
    k += snprintf(head + k, sizeof head - (size_t)k, ",%.7g", (double)m);
  }
  if ((size_t)k + 2 + (n + 2) / 3 * 4 > rn) { snprintf(res, rn, "0"); return; }   /* never a cut frame */
  k = snprintf(res, rn, "%s,", head);
  EVP_EncodeBlock((unsigned char *)res + k, b, (int)n);
}
