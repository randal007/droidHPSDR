/*
 * cw_side.c — the sidetone of a keyer on the phone, in Remote (REMOTE-PLAN section 9 B): made here the moment the key goes
 * down, because the server's would come a tenth of a second late or more. A stream of its own (AAudio, as all phone sound:
 * CLAUDE.md decision 1), as quick as the phone can: its smallest buffer. It runs, silent, while a keyer is there and the
 * mode is CW, so the first dit sounds at once. Bluetooth headphones add their own delay; nothing helps that.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <aaudio/AAudio.h>
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>

#include "droid_app.h"

#define RATE 48000
#define RAMP (RATE * 5 / 1000)   /* 5 ms up and down: no clicks */

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;   /* the stream's opening and closing */
static AAudioStream *stream;
static atomic_int down, broken, hz = 700, level = 50;
static int ramp;                 /* the callback's */
static double phase;

static aaudio_data_callback_result_t fill(AAudioStream *s, void *user, void *data, int32_t frames) {
  (void)s; (void)user;
  float *f = data;
  double step = 2 * M_PI * atomic_load(&hz) / RATE, vol = 0.6 * atomic_load(&level) / 127;
  int d = atomic_load(&down);
  for (int32_t i = 0; i < frames; i++) {
    if (d ? ramp < RAMP : ramp > 0) ramp += d ? 1 : -1;
    f[i] = ramp ? (float)(vol * 0.5 * (1 - cos(M_PI * ramp / RAMP)) * sin(phase)) : 0;
    phase = ramp ? fmod(phase + step, 2 * M_PI) : 0;
  }
  return AAUDIO_CALLBACK_RESULT_CONTINUE;
}

static void on_error(AAudioStream *s, void *user, aaudio_result_t e) {   /* headphones in or out: a new one at the next ready */
  (void)s; (void)user; (void)e;
  atomic_store(&broken, 1);
}

static void shut(void) {   /* under lock */
  if (stream) {
    AAudioStream_requestStop(stream);
    AAudioStream_close(stream);
  }
  stream = NULL;
}

void droid_cw_side_ready(int pitch, int lev) {
  static long long tried;
  atomic_store(&hz, pitch);
  atomic_store(&level, lev < 0 ? 0 : lev > 127 ? 127 : lev);
  pthread_mutex_lock(&lock);
  if (atomic_exchange(&broken, 0)) shut();
  long long now = droid_cwp_now();
  if (!stream && (!tried || now - tried > 1000000)) {
    AAudioStreamBuilder *b;
    tried = now;
    if (AAudio_createStreamBuilder(&b) == AAUDIO_OK) {
      AAudioStreamBuilder_setSampleRate(b, RATE);
      AAudioStreamBuilder_setChannelCount(b, 1);
      AAudioStreamBuilder_setFormat(b, AAUDIO_FORMAT_PCM_FLOAT);
      AAudioStreamBuilder_setPerformanceMode(b, AAUDIO_PERFORMANCE_MODE_LOW_LATENCY);
      AAudioStreamBuilder_setSharingMode(b, AAUDIO_SHARING_MODE_SHARED);   /* the band's sound plays too */
      AAudioStreamBuilder_setUsage(b, AAUDIO_USAGE_MEDIA);   /* the media volume keys, as the band's sound */
      AAudioStreamBuilder_setContentType(b, AAUDIO_CONTENT_TYPE_SONIFICATION);
      AAudioStreamBuilder_setDataCallback(b, fill, NULL);
      AAudioStreamBuilder_setErrorCallback(b, on_error, NULL);
      ramp = 0;
      if (AAudioStreamBuilder_openStream(b, &stream) != AAUDIO_OK) stream = NULL;
      AAudioStreamBuilder_delete(b);
      if (stream) {
        AAudioStream_setBufferSizeInFrames(stream, 2 * AAudioStream_getFramesPerBurst(stream));
        if (AAudioStream_requestStart(stream) != AAUDIO_OK) shut();
        else droid_log("CW sidetone: buffer %d frames, device %d", AAudioStream_getBufferSizeInFrames(stream), AAudioStream_getDeviceId(stream));
      }
      if (!stream) droid_log("CW sidetone: couldn't open");
    }
  }
  pthread_mutex_unlock(&lock);
}

void droid_cw_side_key(int d) { atomic_store(&down, d); }

void droid_cw_side_close(void) {
  atomic_store(&down, 0);
  pthread_mutex_lock(&lock);
  shut();
  pthread_mutex_unlock(&lock);
}
