/* net_test.c — do the CW reader's networks give in our C what they should? The modern one: its authors' own input and output. The narrow
 * one has none: only that a steady tone and silence read as nothing. GPL v3 or later. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

#include "cw_net.h"

int main(int argc, char **argv) {
  const cw_net *n = cw_net_get();
  if (!n || argc < 2) { puts("no networks"); return 1; }
  char s[600];
  static float f[425][CWM_FEATS], want[80][CWM_TOKENS], got[CWM_TOKENS];
  snprintf(s, sizeof s, "%s/parity_feats.f32", argv[1]);
  FILE *a = fopen(s, "rb");
  snprintf(s, sizeof s, "%s/parity_logits.f32", argv[1]);
  FILE *b = fopen(s, "rb");
  if (!a || !b || fread(f, sizeof f, 1, a) != 1 || fread(want, sizeof want, 1, b) != 1) { puts("no parity files"); return 1; }
  cwm_state *m = cwm_new(n);
  double off = 0;
  int rows = 0;
  for (int i = 0; i < 425; i++) if (cwm_push(m, f[i], got) && rows < 80) { for (int k = 0; k < CWM_TOKENS; k++) off = fmax(off, fabs(got[k] - want[rows][k])); rows++; }
  free(m);
  static float in[CWN_FRAMES][3], out[(CWN_FRAMES + 1) / 2][CWN_CLASSES];
  int letters = 0;
  for (int tone = 0; tone < 2; tone++) {
    for (int i = 0; i < CWN_FRAMES; i++) for (int k = 0; k < 3; k++) in[i][k] = tone ? (k == 1 ? 1.6f : 1.1f) : 0.4f;
    int r = cwn_run(n, (const float (*)[3])in, CWN_FRAMES, out);
    for (int t = 0; t < r; t++) for (int k = 0; k < CWN_CLASSES - 2; k++) letters += out[t][k] > -0.7f;
  }
  printf("networks: %d rows, off by at most %.6f; %d letters in a tone and in silence\n", rows, off, letters);
  return rows != 80 || off > 1e-3 || letters;
}
