/*
 * remote_sound.c — the receiver's sound from droidhpsdr-server, played on the phone (REMOTE-PLAN
 * section 4). The server sends 20 ms Opus packets, numbered (server/audio_net.c); RemoteEngine.kt
 * hands each one here as it comes off the UDP socket.
 *
 * The jitter buffer, all in one ring of 48 kHz mono samples:
 *  - Each packet is decoded as it comes. One missing just before it is rebuilt from its in-band FEC;
 *    more than one, Opus conceals them (PLC). A packet that comes after its turn is dropped. If the
 *    ring ran empty meanwhile, the missing ones' time has passed: nothing is made up for them (that
 *    would only add delay), the next packet starts afresh. So does a number far off either way (the
 *    server's numbering started again).
 *  - Playback waits until the ring holds the target (80 ms to start). An empty ring is a gap: the
 *    target grows 20 ms (up to 300 ms) and playback waits again. 30 s in which the ring never got
 *    below 40 ms: 10 ms less (not under 60 ms). A link that stalls every so often keeps its margin.
 *  - The phone's Reserve setting (rs_set_reserve, ms; 0 = off, all as above): the target starts there and never
 *    goes under it; it still grows. A change while playing holds the sound until the ring has the new target.
 *    1 % slow from 40 ms under the target already, not half of it: the clocks' drift must not eat the reserve.
 *  - While the phone's mic is open (rs_mute) it all plays as silence, or the mic would hear the band; not while
 *    MON is on (rs_monitor): the server's TX monitor comes in this same sound.
 *  - The PC's and the phone's 48 kHz clocks differ a little: when the ring holds 60 ms more than the
 *    target, playback runs 1 % fast (linear interpolation, as buffered_audio.c's catch-up) until it's
 *    back near the target; under half the target, 1 % slow.
 * The core (rs_*) has no Android in it, so tools/host-test runs it on the PC; the AAudio stream that
 * plays it is below, Android only.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <opus/opus.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "recorder.h"
#include "remote_sound.h"

#define RING (48000 * 2)         /* 2 s */
#define FRAME 960                /* 20 ms */
#define MS 48
#define TARGET_START (80 * MS)
#define TARGET_MIN (60 * MS)
#define TARGET_MAX (300 * MS)

static OpusDecoder *dec;
static float ring[RING];
static atomic_uint in_pt, out_pt;   /* free-running sample counts: producer (packets), consumer (playback) */
static pthread_mutex_t dec_lock = PTHREAD_MUTEX_INITIALIZER;   /* the decoder and its sequence (packets, reset) */
static uint32_t expected;
static int have_seq;
static atomic_int reset_asked;      /* the consumer's state, reset by the consumer itself */
static atomic_int draining;         /* rs_drain: play what's there even under the target (the server's mic, released) */
/* the consumer's state (the playback thread only) */
static atomic_int reserve;          /* samples, 0 = automatic (rs_set_reserve) */
static int reserve_used;            /* the one the consumer's target was made with */
static atomic_int muted, monitor;   /* rs_mute, rs_monitor */
static int primed, target = TARGET_START, speed;   /* speed: 0, +1 fast, -1 slow */
static double frac;
static long quiet_frames;
static int lowest;                  /* the least the ring held while playing, in these 30 s */
static atomic_uint st_under, st_fec, st_plc, st_late, st_over, st_packets, st_target, st_fill;

/* the consumer's: the target afresh, from the Reserve setting or the automatic start */
static void target_start(void) {
  reserve_used = atomic_load(&reserve);
  target = reserve_used ? reserve_used : TARGET_START;
  speed = 0;
  quiet_frames = 0;
  lowest = RING;
}

void rs_set_reserve(int ms) {
  atomic_store(&reserve, ms <= 0 ? 0 : (ms < 60 ? 60 : ms > 500 ? 500 : ms) * MS);
}

void rs_mute(int on) { atomic_store(&muted, on); }
void rs_monitor(int on) { atomic_store(&monitor, on); }

static void push(const float *v, int n) {
  rec_feed(v, n);                               /* the Recorder, if it's on */
  unsigned in = atomic_load_explicit(&in_pt, memory_order_relaxed);
  unsigned out = atomic_load_explicit(&out_pt, memory_order_acquire);
  if (in - out + (unsigned)n > RING - 4) { atomic_fetch_add(&st_over, 1); return; }   /* nobody plays it */
  for (int i = 0; i < n; i++) ring[(in + i) % RING] = v[i];
  atomic_store_explicit(&in_pt, in + (unsigned)n, memory_order_release);
}

void rs_reset(void) {
  pthread_mutex_lock(&dec_lock);
  if (!dec) {
    int err;
    dec = opus_decoder_create(48000, 1, &err);
  } else {
    opus_decoder_ctl(dec, OPUS_RESET_STATE);
  }
  have_seq = 0;
  pthread_mutex_unlock(&dec_lock);
  atomic_store(&reset_asked, 1);
  atomic_store(&st_under, 0); atomic_store(&st_fec, 0); atomic_store(&st_plc, 0);
  atomic_store(&st_late, 0); atomic_store(&st_over, 0); atomic_store(&st_packets, 0);
}

/* The server's mic (server/mic_net.c), at the start of an over, with nothing pulling meanwhile: everything afresh
 * now, so the over's first packets aren't thrown away by the consumer's own reset (code review). */
void rs_reset_now(void) {
  rs_reset();
  atomic_store(&reset_asked, 0);
  atomic_store(&draining, 0);
  atomic_store(&in_pt, 0);
  atomic_store(&out_pt, 0);
  primed = 0; frac = 0; target_start();
}

void rs_drain(int on) { atomic_store(&draining, on); }

void rs_packet(uint32_t seq, const uint8_t *data, int n) {
  float pcm[FRAME * 6];
  pthread_mutex_lock(&dec_lock);
  if (!dec) { pthread_mutex_unlock(&dec_lock); return; }
  atomic_fetch_add(&st_packets, 1);
  int32_t d = have_seq ? (int32_t)(seq - expected) : 0;
  if (d < -50 || d > 50) {   /* numbered afresh, or a second or more missing: start afresh */
    opus_decoder_ctl(dec, OPUS_RESET_STATE);
    d = 0;
  }
  if (d < 0) {   /* after its turn (or a copy): what it held was concealed already */
    atomic_fetch_add(&st_late, 1);
    pthread_mutex_unlock(&dec_lock);
    return;
  }
  if (d > 0 && atomic_load_explicit(&in_pt, memory_order_relaxed) - atomic_load_explicit(&out_pt, memory_order_acquire) < FRAME / 2) {
    opus_decoder_ctl(dec, OPUS_RESET_STATE);   /* the ring ran dry: their time is gone, don't add delay */
    d = 0;
  }
  for (int k = 0; k < d - 1; k++) {
    int r = opus_decode_float(dec, NULL, 0, pcm, FRAME, 0);
    if (r > 0) push(pcm, r);
    atomic_fetch_add(&st_plc, 1);
  }
  if (d >= 1) {   /* the one just before: from this packet's FEC */
    int r = opus_decode_float(dec, data, n, pcm, FRAME, 1);
    if (r > 0) push(pcm, r);
    atomic_fetch_add(&st_fec, 1);
  }
  int r = opus_decode_float(dec, data, n, pcm, FRAME * 6, 0);
  if (r > 0) push(pcm, r);
  expected = seq + 1;
  have_seq = 1;
  pthread_mutex_unlock(&dec_lock);
}

void rs_pull(float *out, int frames, int channels) {
  unsigned o = atomic_load_explicit(&out_pt, memory_order_relaxed);
  unsigned in = atomic_load_explicit(&in_pt, memory_order_acquire);
  if (atomic_exchange(&reset_asked, 0)) {   /* drop what's there: start from the next packet */
    o = in;
    primed = 0; frac = 0; target_start();
  }
  int fill = (int)(in - o);
  if (atomic_load(&reserve) != reserve_used) {   /* the setting changed while playing */
    int was = reserve_used, had = target;
    target_start();
    if (reserve_used > was && had > target) target = had;   /* turned on or up: keep what it had grown to */
    if (fill < target) primed = 0;   /* hold until there is that much; more than that plays out 1 % fast, below */
  }
  atomic_store(&st_fill, (unsigned)fill);
  atomic_store(&st_target, (unsigned)target);
  if (!primed && (fill >= target || (atomic_load(&draining) && fill >= 2))) primed = 1;
  if (primed && fill < lowest) lowest = fill;
  if (primed) {
    if (fill > target + 60 * MS) speed = 1;
    else if (fill < (reserve_used ? target - 40 * MS : target / 2)) speed = -1;
    else if ((speed == 1 && fill <= target + 10 * MS) || (speed == -1 && fill >= target)) speed = 0;
  }
  int quiet = atomic_load(&muted) && !atomic_load(&monitor);
  double step = speed > 0 ? 1.01 : speed < 0 ? 0.99 : 1.0;
  for (int i = 0; i < frames; i++) {
    float v = 0;
    if (primed) {
      if (in - o < 2) {   /* empty: a gap. Wait for more, and keep more from now on */
        primed = 0;
        speed = 0;
        frac = 0;
        quiet_frames = 0;
        lowest = RING;
        if (!atomic_load(&draining)) {   /* played out after a release: that's the end, not a gap */
          int most = reserve_used > TARGET_MAX ? reserve_used : TARGET_MAX;
          target = target + 20 * MS > most ? most : target + 20 * MS;
          atomic_fetch_add(&st_under, 1);
        }
      } else {
        float a = ring[o % RING], b = ring[(o + 1) % RING];
        v = a + (float)frac * (b - a);
        frac += step;
        while (frac >= 1.0) { frac -= 1.0; o++; }
      }
    }
    for (int c = 0; c < channels; c++) *out++ = quiet ? 0 : v;
  }
  atomic_store_explicit(&out_pt, o, memory_order_release);
  if (primed && (quiet_frames += frames) > 30L * 48000) {   /* 30 s, never near empty: a little less delay */
    if (lowest > 40 * MS && target - 10 * MS >= (reserve_used ? reserve_used : TARGET_MIN)) target -= 10 * MS;
    quiet_frames = 0;
    lowest = RING;
  }
}

void rs_stats(rs_stat *s) {
  s->underruns = atomic_load(&st_under);
  s->fec = atomic_load(&st_fec);
  s->plc = atomic_load(&st_plc);
  s->late = atomic_load(&st_late);
  s->overflows = atomic_load(&st_over);
  s->packets = atomic_load(&st_packets);
  s->target_ms = (int)atomic_load(&st_target) / MS;
  s->fill_ms = (int)atomic_load(&st_fill) / MS;
  s->in_ms = atomic_load(&in_pt) / MS;
  s->out_ms = atomic_load(&out_pt) / MS;
}

#ifdef __ANDROID__
/* ---- the AAudio stream that plays it (as audio_aaudio.c's, reopened on a new output) ---- */
#include <aaudio/AAudio.h>
#include <time.h>
#include <unistd.h>
#include "droid_app.h"

static AAudioStream *stream;
static pthread_mutex_t stream_lock = PTHREAD_MUTEX_INITIALIZER;
static atomic_int playing, reopening;   /* playing: PHONE is on (wanted), whether or not a stream opened */
static atomic_int have_stream;
static _Atomic long long tried_ms;      /* the last try to open one */

static long long now_ms(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1000LL + t.tv_nsec / 1000000;
}

static aaudio_data_callback_result_t on_data(AAudioStream *s, void *user, void *data, int32_t frames) {
  (void)s; (void)user;
  rs_pull((float *)data, frames, 2);
  if (rec_playing()) memset(data, 0, sizeof(float) * 2 * (size_t)frames);   /* the Recorder plays one */
  return AAUDIO_CALLBACK_RESULT_CONTINUE;
}

static void on_error(AAudioStream *s, void *user, aaudio_result_t err);

static AAudioStream *open_stream(void) {
  AAudioStreamBuilder *b;
  AAudioStream *s = NULL;
  if (AAudio_createStreamBuilder(&b) != AAUDIO_OK) return NULL;
  AAudioStreamBuilder_setDirection(b, AAUDIO_DIRECTION_OUTPUT);
  AAudioStreamBuilder_setSampleRate(b, 48000);
  AAudioStreamBuilder_setChannelCount(b, 2);
  AAudioStreamBuilder_setFormat(b, AAUDIO_FORMAT_PCM_FLOAT);
  AAudioStreamBuilder_setPerformanceMode(b, AAUDIO_PERFORMANCE_MODE_LOW_LATENCY);
  AAudioStreamBuilder_setSharingMode(b, AAUDIO_SHARING_MODE_SHARED);
  AAudioStreamBuilder_setUsage(b, AAUDIO_USAGE_MEDIA);   /* the media volume keys set the level, as in Direct */
  AAudioStreamBuilder_setContentType(b, AAUDIO_CONTENT_TYPE_SPEECH);
  AAudioStreamBuilder_setDataCallback(b, on_data, NULL);
  AAudioStreamBuilder_setErrorCallback(b, on_error, NULL);
  aaudio_result_t r = AAudioStreamBuilder_openStream(b, &s);
  AAudioStreamBuilder_delete(b);
  if (r != AAUDIO_OK) {
    droid_log("remote sound: open failed: %s", AAudio_convertResultToText(r));
    return NULL;
  }
  if (AAudioStream_requestStart(s) != AAUDIO_OK) {
    AAudioStream_close(s);
    return NULL;
  }
  return s;
}

static void *reopen(void *arg) {
  (void)arg;
  usleep(200000);   /* let Android settle on the new output */
  pthread_mutex_lock(&stream_lock);
  if (atomic_load(&playing)) {
    if (stream) AAudioStream_close(stream);
    stream = open_stream();
    atomic_store(&have_stream, stream != NULL);
    tried_ms = now_ms();
    droid_log("remote sound: reopened on the new output (%s)", stream ? "ok" : "failed");
  }
  pthread_mutex_unlock(&stream_lock);
  atomic_store(&reopening, 0);
  return NULL;
}

static void on_error(AAudioStream *s, void *user, aaudio_result_t err) {
  (void)s; (void)user;
  droid_log("remote sound: stream error %s", AAudio_convertResultToText(err));
  if (err != AAUDIO_ERROR_DISCONNECTED || atomic_exchange(&reopening, 1)) return;
  pthread_t t;
  if (pthread_create(&t, NULL, reopen, NULL) == 0) pthread_detach(t);
  else atomic_store(&reopening, 0);
}

void droid_remote_sound(int on) {
  pthread_mutex_lock(&stream_lock);
  if (on && !atomic_load(&playing)) {
    rs_reset();
    atomic_store(&playing, 1);
    stream = open_stream();
    atomic_store(&have_stream, stream != NULL);
    tried_ms = now_ms();
    droid_log("remote sound: %s", stream ? "playing" : "could not start (trying again every 2 s)");
  } else if (!on && atomic_load(&playing)) {
    atomic_store(&playing, 0);
    if (stream) {
      AAudioStream_requestStop(stream);
      AAudioStream_close(stream);
      stream = NULL;
    }
    atomic_store(&have_stream, 0);
    rs_stat st;
    rs_stats(&st);
    droid_log("remote sound: off (%u packets, %u gaps, %u rebuilt by FEC, %u concealed, %u late; target %d ms)",
              st.packets, st.underruns, st.fec, st.plc, st.late, st.target_ms);
  }
  pthread_mutex_unlock(&stream_lock);
}

/* a later try to open the stream, on its own thread: opening can take a few hundred ms,
   and the packets come on RemoteEngine's UDP thread, which also carries the waterfall (code review) */
static void *retry(void *arg) {
  (void)arg;
  pthread_mutex_lock(&stream_lock);
  if (atomic_load(&playing) && !stream) {
    rs_reset();
    stream = open_stream();
    atomic_store(&have_stream, stream != NULL);
    if (stream) droid_log("remote sound: playing (on a later try)");
  }
  atomic_store(&tried_ms, now_ms());
  pthread_mutex_unlock(&stream_lock);
  atomic_store(&reopening, 0);
  return NULL;
}

void droid_remote_sound_packet(uint32_t seq, const uint8_t *data, int n) {
  if (!atomic_load(&playing)) return;
  /* no stream (it couldn't open, or a reopen failed): try again every 2 s, decode nothing meanwhile */
  if (!atomic_load(&have_stream)) {
    if (now_ms() - atomic_load(&tried_ms) >= 2000 && !atomic_exchange(&reopening, 1)) {
      atomic_store(&tried_ms, now_ms());   /* no second thread while this one runs */
      pthread_t t;
      if (pthread_create(&t, NULL, retry, NULL) == 0) pthread_detach(t);
      else atomic_store(&reopening, 0);
    }
    return;
  }
  rs_packet(seq, data, n);
}
#endif
