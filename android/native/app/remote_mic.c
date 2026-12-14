/*
 * remote_mic.c — the phone's microphone for remote voice (REMOTE-PLAN section 7d). While the PTT chip is
 * held in Remote, RemoteEngine.kt turns this on: AAudio captures the mic the TX page chose (built-in or a
 * Bluetooth headset, as audio_aaudio.c does in Direct), each 20 ms is packed with Opus, and RemoteEngine
 * takes the packets (droid_remote_mic_next), signs them and sends them to the server with the PTT flag
 * (server/mic_net.c). The release: RemoteEngine turns this off, sends what is still queued, then the
 * "let go" packets.
 *
 * Opus as Randal's measurement picked (2026-12-14): 48 kbit/s, the top at 8 kHz (all the bits go into what a
 * 5 kHz ESSB filter sends), music mode (no speech-codec shaping; WDSP does the TX chain on the server), in-band
 * FEC. If the mic can't open, a thread makes silence packets at the same pace: PTT still keys.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <aaudio/AAudio.h>
#include <opus/opus.h>
#include <pthread.h>
#include <stdatomic.h>
#include <string.h>
#include <time.h>
#include <errno.h>

#include "droid_app.h"
#include "remote_mic.h"

#define FRAME 960
#define Q 32
#define MAXP 400

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cond = PTHREAD_COND_INITIALIZER;
static uint8_t q_data[Q][MAXP];
static int q_len[Q];
static unsigned q_in, q_out;        /* under lock */
static int running;                 /* under lock */
static OpusEncoder *enc;            /* the capture callback or the silence thread, one at a time */
static float acc[FRAME];
static int acc_n;
static AAudioStream *stream;
static pthread_t silence_thread;
static atomic_int silence_on;

static void frame_out(const float *v) {
  uint8_t p[MAXP];
  int n = opus_encode_float(enc, v, FRAME, p, MAXP);
  if (n <= 0) return;
  pthread_mutex_lock(&lock);
  if (q_in - q_out >= Q) q_out++;   /* nobody is taking them: the oldest goes */
  memcpy(q_data[q_in % Q], p, (size_t)n);
  q_len[q_in % Q] = n;
  q_in++;
  pthread_cond_signal(&cond);
  pthread_mutex_unlock(&lock);
}

static aaudio_data_callback_result_t on_mic(AAudioStream *s, void *user, void *data, int32_t frames) {
  (void)s; (void)user;
  const float *f = data;
  for (int32_t i = 0; i < frames; i++) {
    acc[acc_n++] = f[i];
    if (acc_n == FRAME) { frame_out(acc); acc_n = 0; }
  }
  return AAUDIO_CALLBACK_RESULT_CONTINUE;
}

static void *silence(void *arg) {
  (void)arg;
  float z[FRAME] = {0};
  struct timespec next;
  clock_gettime(CLOCK_MONOTONIC, &next);
  while (atomic_load(&silence_on)) {
    next.tv_nsec += 20000000L;
    if (next.tv_nsec >= 1000000000L) { next.tv_nsec -= 1000000000L; next.tv_sec++; }
    while (clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &next, NULL) == EINTR) {}
    frame_out(z);
  }
  return NULL;
}

static AAudioStream *open_mic(void) {
  int bt;
  int dev = droid_mic_device(&bt);
  AAudioStreamBuilder *b;
  AAudioStream *s = NULL;
  if (AAudio_createStreamBuilder(&b) != AAUDIO_OK) return NULL;
  AAudioStreamBuilder_setDirection(b, AAUDIO_DIRECTION_INPUT);
  AAudioStreamBuilder_setSampleRate(b, 48000);
  AAudioStreamBuilder_setChannelCount(b, 1);
  AAudioStreamBuilder_setFormat(b, AAUDIO_FORMAT_PCM_FLOAT);
  AAudioStreamBuilder_setPerformanceMode(b, AAUDIO_PERFORMANCE_MODE_LOW_LATENCY);
  AAudioStreamBuilder_setSharingMode(b, AAUDIO_SHARING_MODE_SHARED);
  if (dev > 0) AAudioStreamBuilder_setDeviceId(b, dev);
  AAudioStreamBuilder_setInputPreset(b, bt ? AAUDIO_INPUT_PRESET_VOICE_COMMUNICATION : AAUDIO_INPUT_PRESET_VOICE_RECOGNITION);
  AAudioStreamBuilder_setDataCallback(b, on_mic, NULL);
  aaudio_result_t r = AAudioStreamBuilder_openStream(b, &s);
  AAudioStreamBuilder_delete(b);
  if (r != AAUDIO_OK) { droid_log("remote mic: open failed: %s", AAudio_convertResultToText(r)); return NULL; }
  if (AAudioStream_requestStart(s) != AAUDIO_OK) { AAudioStream_close(s); return NULL; }
  droid_log("remote mic: %d Hz, device %d%s", AAudioStream_getSampleRate(s), AAudioStream_getDeviceId(s), bt ? " (Bluetooth)" : "");
  return s;
}

int droid_remote_mic(int on) {
  if (on) {
    droid_remote_mic(0);
    if (!enc) {
      int err;
      enc = opus_encoder_create(48000, 1, OPUS_APPLICATION_AUDIO, &err);
      if (!enc) return 0;
      opus_encoder_ctl(enc, OPUS_SET_BITRATE(48000));
      opus_encoder_ctl(enc, OPUS_SET_MAX_BANDWIDTH(OPUS_BANDWIDTH_WIDEBAND));
      opus_encoder_ctl(enc, OPUS_SET_SIGNAL(OPUS_SIGNAL_MUSIC));
      opus_encoder_ctl(enc, OPUS_SET_INBAND_FEC(1));
      opus_encoder_ctl(enc, OPUS_SET_PACKET_LOSS_PERC(10));
    }
    opus_encoder_ctl(enc, OPUS_RESET_STATE);
    acc_n = 0;
    pthread_mutex_lock(&lock);
    q_in = q_out = 0;
    running = 1;
    pthread_mutex_unlock(&lock);
    stream = open_mic();
    if (stream) return 1;
    atomic_store(&silence_on, 1);
    if (pthread_create(&silence_thread, NULL, silence, NULL) != 0) atomic_store(&silence_on, 0);
    return 0;
  }
  if (stream) {
    AAudioStream_requestStop(stream);   /* the callback has returned once this has: no more frames */
    AAudioStream_close(stream);
    stream = NULL;
  }
  if (atomic_exchange(&silence_on, 0)) pthread_join(silence_thread, NULL);
  pthread_mutex_lock(&lock);
  running = 0;
  pthread_cond_broadcast(&cond);
  pthread_mutex_unlock(&lock);
  return 0;
}

int droid_remote_mic_next(uint8_t *out, int max, int timeout_ms) {
  struct timespec until;
  clock_gettime(CLOCK_REALTIME, &until);
  until.tv_nsec += (long)timeout_ms * 1000000L;
  until.tv_sec += until.tv_nsec / 1000000000L;
  until.tv_nsec %= 1000000000L;
  pthread_mutex_lock(&lock);
  while (q_in == q_out && running)
    if (pthread_cond_timedwait(&cond, &lock, &until) == ETIMEDOUT) break;
  int n = 0;
  if (q_in != q_out) {
    n = q_len[q_out % Q] < max ? q_len[q_out % Q] : max;
    memcpy(out, q_data[q_out % Q], (size_t)n);
    q_out++;
  } else if (!running) n = -1;
  pthread_mutex_unlock(&lock);
  return n;
}
