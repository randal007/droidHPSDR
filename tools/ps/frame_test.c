/* ps_frame.c against tools/ps/frame.txt, which the phone's side is checked with too (PsFrameTest.kt); and a full frame fits. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <gtk/gtk.h>
#include "droid_app.h"
#include "../../server/ps_frame.h"
static float d[PSD_COUNT];
static char res[64 * 1024];   /* as link.c's */
static void fill(int ns, int cp) {   /* the same sums as PsFrameTest.kt's */
  memset(d, 0, sizeof d); d[0] = ns; d[1] = cp; d[2] = -12.5f;
  for (int i = 0; i < ns; i++) { float x = (float)i / ns; d[PSD_X + i] = x; d[PSD_YM + i] = 1.5f - x; d[PSD_YC + i] = x - .5f; d[PSD_YS + i] = -x; }
  if (ns > 3) d[PSD_YM + 3] = 90000;   /* a sample with hardly any feedback */
  for (int i = 0; i < cp; i++) { float x = (float)i / cp; d[PSD_XM_COR + i] = x; d[PSD_YM_COR + i] = 1 + x; d[PSD_XA_COR + i] = x; d[PSD_YA_COR + i] = 170 * x - 90; }
}
int main(int c, char **v) {
  static char want[4096]; int bad = 0;
  fill(20, 8); ps_frame_text(d, res, sizeof res);
  if (c > 2) { FILE *f = fopen(v[1], "w"); fprintf(f, "%s\n", res); fclose(f); }
  FILE *f = fopen(v[1], "r"); if (!f || !fgets(want, sizeof want, f)) return 1;
  want[strcspn(want, "\n")] = 0;
  if (strcmp(want, res)) { puts("FAIL the frame isn't tools/ps/frame.txt's"); bad = 1; }
  fill(PSD_SAMPLES, PSD_POINTS); d[PSD_X + 5] = NAN; d[PSD_YM + 7] = INFINITY; ps_frame_text(d, res, sizeof res);
  size_t n = strlen(res); if (n < 49152 || n > 49400 || strpbrk(res, " %\n") || strstr(res, "nan") || strstr(res, "inf")) { printf("FAIL a full frame: %zu\n", n); bad = 1; }
  ps_frame_text(d, res, 40000); if (strcmp(res, "0")) { puts("FAIL too small a buffer"); bad = 1; }
  printf("AmpView frame: %s, a full one %zu bytes\n", bad ? "WRONG" : "right", n); return bad;
}
