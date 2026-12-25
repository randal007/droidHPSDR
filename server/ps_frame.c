/*
 * ps_frame.c — PureSignal's AmpView over the link (the answer to psDisp; PureSignal.kt PsD.unpack() reads it).
 *
 * The whole frame (Randal, 2026-12-24: thinned to 256 points it looked sparse), as text:
 *   "ns,cp,ref,m0,...,m7,<base64>": x[ns], ym[ns], yc[ns], ys[ns], xm[cp], ymc[cp], xa[cp], yac[cp], each value a
 * little-endian int16, 32767 = that curve's largest (m0..m7). Up to 49 KB; the phone asks again only when it has come.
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
  char head[160];
  int ns = (int)d[0], cp = (int)d[1];
  if (ns < 0 || ns > PSD_SAMPLES) ns = 0;
  if (cp < 0 || cp > PSD_POINTS) cp = 0;
  size_t n = 0;
  int k = snprintf(head, sizeof head, "%d,%d,%.5g", ns, cp, isfinite(d[2]) ? (double)d[2] : 0.0);
  for (int a = 0; a < 8; a++) {
    const float *v = d + base[a];
    int c = a < 4 ? ns : cp;
    float m = 0;
    for (int i = 0; i < c; i++) if (isfinite(v[i]) && fabsf(v[i]) > m) m = fabsf(v[i]);
    for (int i = 0; i < c; i++) {
      int q = m > 0 && isfinite(v[i]) ? (int)lrintf(v[i] / m * 32767.f) : 0;
      b[n++] = (unsigned char)(q & 255);
      b[n++] = (unsigned char)((q >> 8) & 255);
    }
    k += snprintf(head + k, sizeof head - (size_t)k, ",%.7g", (double)m);
  }
  if ((size_t)k + 2 + (n + 2) / 3 * 4 > rn) { snprintf(res, rn, "0"); return; }   /* never a cut frame */
  k = snprintf(res, rn, "%s,", head);
  EVP_EncodeBlock((unsigned char *)res + k, b, (int)n);
}
