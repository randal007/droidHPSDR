/*
 * audio_net.c — upstream's audio backend interface (src/audio_backend.h) for droidhpsdr-server: the
 * receiver's "local audio" goes to the phone instead of a sound card (REMOTE-PLAN section 4).
 *
 * As audio_aaudio.c on the phone: deskHPSDR's buffered_audio.c (unchanged) holds the receiver's sound
 * in its ring and evens out the radio's clock against ours; a thread here pulls 20 ms from it every
 * 20 ms by this PC's clock, makes it mono, packs it with Opus (32 kbit/s, with in-band FEC so the
 * phone can rebuild a lost packet from the next one) and hands it to link.c, which sends it by UDP to
 * where the waterfall goes. Packet: 'A', version 1, seq (u32, little-endian), the Opus frame.
 *
 * The phone turns it on and off with "setPhoneAudio" (its PHONE chip), like phone audio in Direct.
 * The input side (section 7b) is the phone's microphone: mic_net.c.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <errno.h>
#include <opus/opus.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <netinet/in.h>
#include <gtk/gtk.h>

#include "audio.h"
#include "audio_backend.h"
#include "receiver.h"

#include "audio_net.h"
#include "link.h"
#include "mic_net.h"
#include "remote_sound.h"

typedef struct {
  RECEIVER *rx;
  OpusEncoder *enc;
  pthread_t thread;
  atomic_int stop;
} net_out;

/* the packets' numbers go on across a close and open (a radio restart): the phone takes a number that
 * goes back as a late packet (code review) */
static uint32_t seq;

static void *pump(void *arg) {
  net_out *o = arg;
  float st[2 * AUDIO_NET_FRAME], mono[AUDIO_NET_FRAME];
  uint8_t pkt[6 + AUDIO_NET_MAX];
  struct timespec next;
  clock_gettime(CLOCK_MONOTONIC, &next);
  while (!atomic_load(&o->stop)) {
    next.tv_nsec += 20 * 1000000L;
    if (next.tv_nsec >= 1000000000L) { next.tv_nsec -= 1000000000L; next.tv_sec++; }
    while (clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &next, NULL) == EINTR) {}
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    if ((now.tv_sec - next.tv_sec) * 1000 + (now.tv_nsec - next.tv_nsec) / 1000000 > 100) next = now;   /* far behind (a stall): start again from now */
    audio_render_local_output(o->rx, st, AUDIO_NET_FRAME, 2);
    for (int i = 0; i < AUDIO_NET_FRAME; i++) mono[i] = 0.5f * (st[2 * i] + st[2 * i + 1]);
    int n = opus_encode_float(o->enc, mono, AUDIO_NET_FRAME, pkt + 6, AUDIO_NET_MAX);
    if (n <= 0) continue;
    uint32_t s = ++seq;
    pkt[0] = 'A'; pkt[1] = 1;
    pkt[2] = s & 0xff; pkt[3] = (s >> 8) & 0xff; pkt[4] = (s >> 16) & 0xff; pkt[5] = s >> 24;
    link_audio_send(pkt, (size_t)n + 6);
  }
  return NULL;
}

void *audio_backend_output_open(RECEIVER *rx, const char *device_name, int *channels) {
  (void)device_name;
  net_out *o = calloc(1, sizeof *o);
  if (!o) return NULL;
  int err;
  o->rx = rx;
  o->enc = opus_encoder_create(48000, 1, OPUS_APPLICATION_AUDIO, &err);
  if (!o->enc) { free(o); return NULL; }
  opus_encoder_ctl(o->enc, OPUS_SET_BITRATE(32000));
  opus_encoder_ctl(o->enc, OPUS_SET_INBAND_FEC(1));
  opus_encoder_ctl(o->enc, OPUS_SET_PACKET_LOSS_PERC(10));
  if (pthread_create(&o->thread, NULL, pump, o) != 0) {
    opus_encoder_destroy(o->enc);
    free(o);
    return NULL;
  }
  *channels = 2;
  server_say("sound: to the phone (Opus 32 kbit/s)");
  return o;
}

void audio_backend_output_close(void *handle) {
  net_out *o = handle;
  if (!o) return;
  atomic_store(&o->stop, 1);
  pthread_join(o->thread, NULL);
  opus_encoder_destroy(o->enc);
  free(o);
  server_say("sound: off");
}

int audio_backend_output_is_alive(void *handle) { return handle != NULL; }

/* The microphone (section 7b): the phone's, from mic_net.c's jitter buffer into upstream's mic ring, 20 ms every
 * 20 ms by this PC's clock; silence between overs. The TX page's "phone mic" (TX_MIC_LOCAL) opens it; on the server
 * it is always on while a phone is connected (link.c). */
typedef struct {
  pthread_t thread;
  atomic_int stop;
} net_in;

static void *mic_pump(void *arg) {
  net_in *m = arg;
  float v[AUDIO_NET_FRAME];
  struct timespec next;
  clock_gettime(CLOCK_MONOTONIC, &next);
  while (!atomic_load(&m->stop)) {
    next.tv_nsec += 20 * 1000000L;
    if (next.tv_nsec >= 1000000000L) { next.tv_nsec -= 1000000000L; next.tv_sec++; }
    while (clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &next, NULL) == EINTR) {}
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    if ((now.tv_sec - next.tv_sec) * 1000 + (now.tv_nsec - next.tv_nsec) / 1000000 > 100) next = now;
    mic_net_pull(v, AUDIO_NET_FRAME);
    audio_process_local_mic_input(v, AUDIO_NET_FRAME);
  }
  return NULL;
}

void *audio_backend_input_open(const char *device_name) {
  (void)device_name;
  net_in *m = calloc(1, sizeof *m);
  if (!m) return NULL;
  if (pthread_create(&m->thread, NULL, mic_pump, m) != 0) { free(m); return NULL; }
  server_say("mic: the phone's, by the network");
  return m;
}

void audio_backend_input_close(void *handle) {
  net_in *m = handle;
  if (!m) return;
  atomic_store(&m->stop, 1);
  pthread_join(m->thread, NULL);
  free(m);
  mic_net_flush();   /* nobody pulls the buffer now (link 8: the HL2+ jack) */
}

/* no TCI monitor from here */
void *audio_backend_tci_monitor_open(const char *device_name, int *channels) { (void)device_name; (void)channels; return NULL; }
void audio_backend_tci_monitor_close(void *handle) { (void)handle; }
int audio_backend_input_is_alive(void *handle) { return handle != NULL; }
int audio_backend_tci_monitor_is_alive(void *handle) { (void)handle; return 0; }
int audio_backend_get_cards(void) { return 0; }
