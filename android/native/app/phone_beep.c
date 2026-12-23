/*
 * phone_beep.c — an app's alert on the phone's speaker: 1 to 3 short beeps through AAudio, as all phone sound
 * (CLAUDE.md decision 1). Its own stream, open for the beeps only, on its own thread; the band's sound plays on.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <aaudio/AAudio.h>
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <unistd.h>

#include "droid_app.h"

enum { RATE = 48000, ON = RATE * 12 / 100, EACH = RATE / 5, RAMP = RATE / 200 };
static atomic_int busy;

static void *beeps(void *arg) {
  int n = (int)(intptr_t)arg;
  AAudioStreamBuilder *b;
  AAudioStream *s = NULL;
  if (AAudio_createStreamBuilder(&b) == AAUDIO_OK) {
    AAudioStreamBuilder_setSampleRate(b, RATE);
    AAudioStreamBuilder_setChannelCount(b, 1);
    AAudioStreamBuilder_setFormat(b, AAUDIO_FORMAT_PCM_FLOAT);
    AAudioStreamBuilder_setUsage(b, AAUDIO_USAGE_MEDIA);   /* the media volume keys, as the band's sound */
    AAudioStreamBuilder_setContentType(b, AAUDIO_CONTENT_TYPE_SONIFICATION);
    if (AAudioStreamBuilder_openStream(b, &s) != AAUDIO_OK) s = NULL;
    AAudioStreamBuilder_delete(b);
  }
  if (s && AAudioStream_requestStart(s) == AAUDIO_OK) {
    static float x[EACH];                                  /* one thread at a time: busy */
    for (int i = 0; i < EACH; i++) {
      double a = i >= ON ? 0 : i < RAMP ? (double)i / RAMP : i > ON - RAMP ? (double)(ON - i) / RAMP : 1;
      x[i] = (float)(0.3 * a * sin(2 * M_PI * 1000 * i / RATE));
    }
    for (int k = 0; k < n; k++)
      if (AAudioStream_write(s, x, EACH, 1000000000LL) < 0) break;
    usleep(300000);                                        /* what's still in its buffer */
    AAudioStream_requestStop(s);
  }
  if (s) AAudioStream_close(s);
  atomic_store(&busy, 0);
  return NULL;
}

void droid_phone_beep(int n) {
  pthread_t t;
  if (n < 1 || atomic_exchange(&busy, 1)) return;
  if (pthread_create(&t, NULL, beeps, (void *)(intptr_t)(n > 3 ? 3 : n))) { atomic_store(&busy, 0); return; }
  pthread_detach(t);
}
