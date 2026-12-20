/*
 * tap_test.c — the FT8 app's way in, end to end on the PC: plays a 12 kHz FT8 WAV as the receiver's 48 kHz
 * stereo sound (with the AF volume at -20 dB, as WDSP would have it) into droid_rx_tap() in real time, starting
 * at a :00/:15/:30/:45 boundary, and prints what the decoder thread found for that slot. Then compare with
 * ft8_wav on the same file. Built and run by tools/ft8/build.sh --tap <wav> (about 35 s). GPL v3 or later.
 */
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "radio.h"
#include "receiver.h"
#include "vfo.h"
#include "ft8_app.h"

RECEIVER *active_receiver;
struct _vfo vfo[MAX_VFOS];
int tci_audio_is_active(void) { return 0; }
void tci_audio_rx_block(RECEIVER *rx, const float *s, guint n) { (void)rx; (void)s; (void)n; }
void droid_log(const char *f, ...) { va_list a; va_start(a, f); vprintf(f, a); putchar('\n'); fflush(stdout); va_end(a); }

static double wall(void) { struct timespec t; clock_gettime(CLOCK_REALTIME, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
static void sleep_until(double t) {
  double d;
  while ((d = t - wall()) > 0) { struct timespec ts = { (time_t)d, (long)((d - (time_t)d) * 1e9) }; nanosleep(&ts, NULL); }
}

int main(int argc, char **argv) {
  if (argc < 2) return 1;
  FILE *f = fopen(argv[1], "rb");
  if (!f) return 1;
  static int16_t w[15 * 12000];
  fseek(f, 44, SEEK_SET);
  size_t n = fread(w, 2, 15 * 12000, f);
  fclose(f);
  static RECEIVER rx;
  rx.audio_channel = STEREO;
  rx.volume = -20.0;
  rx.tci_rxaudio_scale = 1.0;
  active_receiver = &rx;
  droid_ft8_on(1);
  double g = pow(10.0, 0.05 * rx.volume) / 3000.0;   /* the panel gain in, about an AGC level out (the tap scales each slot anyway) */
  double start = floor(wall() / 15.0) * 15.0 + 15.0;
  printf("waiting for %.0f (the next slot)\n", start); fflush(stdout);
  sleep_until(start - 1.0);
  enum { B = 1024 };
  static float blk[2 * B];
  /* 1 s of silence first, then the slot, then 1 s more; each 48 kHz block when its time has come */
  long total = (long)(17 * 48000);
  for (long k0 = 0; k0 < total; k0 += B) {
    for (int i = 0; i < B; i++) {
      long k = k0 + i - 48000;   /* 48 kHz sample number from the slot's start */
      double s = 0;
      if (k >= 0 && k / 4 < (long)n) {   /* 12 to 48 kHz, linear in between */
        long j = k / 4; double fr = (k % 4) / 4.0;
        double a = w[j], b = (j + 1 < (long)n) ? w[j + 1] : 0;
        s = (a + (b - a) * fr) * g;
      }
      blk[2 * i] = blk[2 * i + 1] = (float)s;
    }
    sleep_until(start - 1.0 + (k0 + B) / 48000.0);
    droid_rx_tap(&rx, blk, B);
  }
  sleep_until(start + 15.0 + 4.0);   /* the decoder wakes at +15.3 and takes ~2.5 s */
  char buf[16384];
  droid_ft8_lines(0, buf, sizeof buf);
  printf("--- lines\n%s", buf);
  return 0;
}
