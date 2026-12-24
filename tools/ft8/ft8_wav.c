/*
 * ft8_wav.c — decodes 12 kHz mono int16 WAV files with droidHPSDR's FT8 decoder (android/native/apps/ft8), one
 * slot per file, in one run (the callsign table carries over, as in WSJT-X), and prints one line per message:
 *   <file>\t<snr>\t<dt>\t<freq>\t<text>[\taN]
 * and the time each slot took on stderr. Built for the PC by tools/ft8/build.sh, and for the phone (arm64) to
 * time it there. GPL v3 or later.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "ft8_decode.h"

static int load_wav(int16_t *out, int nmax, const char *path) {
  FILE *f = fopen(path, "rb");
  if (!f) return -1;
  fseek(f, 12, SEEK_SET);
  int cid, csz, n = -1;
  while (fread(&cid, 4, 1, f) == 1 && fread(&csz, 4, 1, f) == 1) {
    if (cid == 0x61746164) {   /* "data" */
      int nr = csz / 2;
      n = nr < nmax ? nr : nmax;
      if (fread(out, 2, (size_t)n, f) != (size_t)n) n = -1;
      break;
    }
    fseek(f, csz, SEEK_CUR);
  }
  fclose(f);
  return n;
}

/* WSJT-X's file names end in the slot's time: ..._hhmmss.wav (or _hhmm) */
static int slot_from_name(const char *path) {
  const char *e = strstr(path, ".wav");
  if (!e) e = strstr(path, ".WAV");
  if (!e || e - path < 6) return 0;
  char t[8] = {0};
  if (e[-5] == '_') memcpy(t, e - 4, 4); else memcpy(t, e - 6, 6);
  for (char *q = t; *q; q++) if (*q < '0' || *q > '9') return 0;
  return atoi(t);
}

static const char *cur;
static void got(void *ctx, const ft8d_msg *m) {
  (void)ctx;
  printf("%s\t%d\t%.1f\t%.0f\t%s", cur, m->snr, m->dt, m->freq, m->text);
  if (m->ap) printf("\ta%d", m->ap);
  printf("\n");
}

static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s <wav> [<wav> ...]   (FT8D_DEPTH=1..3, FT8D_MODE=8|4|2)\n", argv[0]); return 1; }
  static int16_t wave[FT8D_SLOT_SAMPLES];
  double total = 0, worst = 0;
  int nmsg = 0;
  for (int i = 1; i < argc; i++) {
    int n = load_wav(wave, FT8D_SLOT_SAMPLES, argv[i]);
    if (n < 0) { fprintf(stderr, "can't read %s\n", argv[i]); return 1; }
    if (getenv("FT8D_GAIN")) {   /* a level test: the same slot louder or quieter */
      double g = atof(getenv("FT8D_GAIN"));
      for (int k = 0; k < n; k++) { double v = wave[k] * g; wave[k] = v > 32767 ? 32767 : v < -32768 ? -32768 : (int16_t)v; }
    }
    ft8d_opts o;
    ft8d_opts_default(&o);
    if (getenv("FT8D_DEPTH")) o.depth = atoi(getenv("FT8D_DEPTH"));
    if (getenv("FT8D_MODE")) o.mode = atoi(getenv("FT8D_MODE")) == 4 ? FT8D_FT4 : atoi(getenv("FT8D_MODE")) == 2 ? FT8D_FT2 : FT8D_FT8;
    if (getenv("FT8D_FMAX")) o.fmax = atoi(getenv("FT8D_FMAX"));
    const char *my = getenv("FT8D_MY"), *his = getenv("FT8D_HIS");   /* a QSO, for the a priori decoding */
    if (my) snprintf(o.mycall, sizeof o.mycall, "%s", my);
    if (his) snprintf(o.hiscall, sizeof o.hiscall, "%s", his);
    if (getenv("FT8D_PROGRESS")) o.progress = atoi(getenv("FT8D_PROGRESS"));
    if (getenv("FT8D_RX")) o.rx_hz = atoi(getenv("FT8D_RX"));
    o.slot = slot_from_name(argv[i]);
    cur = argv[i];
    double t0 = now();
    nmsg += ft8d_decode_slot(wave, n, &o, got, NULL);
    double dt = now() - t0;
    total += dt;
    if (dt > worst) worst = dt;
    fflush(stdout);
  }
  fprintf(stderr, "%d slots, %d messages, %.2f s a slot on average, %.2f s the slowest\n", argc - 1, nmsg,
          total / (argc - 1), worst);
  return 0;
}
