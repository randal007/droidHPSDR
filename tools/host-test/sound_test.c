/*
 * sound_test.c — the phone's jitter buffer for remote sound (android/native/app/remote_sound.c) on a
 * made-up network, in simulated time: the plan's "an hour of listening without clicks or growing
 * delay, also with made-up loss and delay" (REMOTE-PLAN section 4).
 *
 * A 1 kHz tone, Opus-coded as server/audio_net.c does (20 ms, 32 kbit/s, in-band FEC), sent every
 * 20 ms by the "PC's" clock; each packet delayed by the "network" (a base delay, random jitter, in
 * order as on one path, some lost, now and then a stall that holds everything up, then lets it all through at once); played by
 * the "phone" 5 ms at a time by its own clock, a little faster or slower than the PC's.
 * Checks: the tone comes out right, few gaps, the delay doesn't grow, loss is rebuilt.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <math.h>
#include <opus/opus.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "remote_sound.h"
#include "recorder.h"

static int pass, fail;
static void ck(const char *name, int ok, const char *info) {
  printf("%s %s   [%s]\n", ok ? "PASS" : "FAIL", name, info);
  ok ? pass++ : fail++;
}

typedef struct { double at; unsigned seq; int n; unsigned char d[400]; } pkt;

static unsigned rnd = 12345;
static double urand(void) { rnd = rnd * 1103515245u + 12345u; return ((rnd >> 8) & 0xffffff) / 16777216.0; }

/* one run: `secs` of simulated time; returns through *res what was measured */
typedef struct { unsigned gaps, fec, plc, late; int fill_first, fill_last, fill_least, target_last, maxfill; double hz, clicks_per_min; } result;

static void run(double secs, double ppm, double jitter_ms, double loss, int stalls, result *res) {
  int err;
  OpusEncoder *enc = opus_encoder_create(48000, 1, OPUS_APPLICATION_AUDIO, &err);
  opus_encoder_ctl(enc, OPUS_SET_BITRATE(32000));
  opus_encoder_ctl(enc, OPUS_SET_INBAND_FEC(1));
  opus_encoder_ctl(enc, OPUS_SET_PACKET_LOSS_PERC(10));
  rs_reset();
  static pkt q[4096];   /* in flight, in order (a ring: head .. tail) */
  unsigned qh = 0, qt = 0;
  unsigned seq = 0;
  double next_send = 0, next_pull = 0, phase = 0, last_at = 0;
  double pc_ms = 20.0 * (1 + ppm * 1e-6);   /* the PC's 20 ms, by the phone's clock */
  float out[240 * 2], prev = 0;
  long crossings = 0, cross_from = (long)(secs * 1000) - 60000, clicks = 0, minutes = 0;
  int last_sign = 0, fill_sum = 0, fill_n = 0;
  memset(res, 0, sizeof *res);
  res->fill_first = -1;
  res->fill_least = 1 << 20;
  for (long t = 0; t < (long)(secs * 1000); t++) {
    while (t >= next_send) {   /* the server: a packet every 20 ms of its clock */
      float pcm[960];
      for (int i = 0; i < 960; i++) { pcm[i] = 0.5f * (float)sin(phase); phase += 2 * M_PI * 1000 / 48000; }
      pkt *p = &q[qt % 4096];
      p->n = opus_encode_float(enc, pcm, 960, p->d, sizeof p->d);
      p->seq = ++seq;
      double delay = 30 + jitter_ms * urand() * urand() * 2;   /* mostly small, now and then large */
      if (stalls && fmod(next_send, 20000) < 250) delay += 250 - fmod(next_send, 20000);   /* every 20 s: held 250 ms */
      p->at = next_send + delay;
      if (p->at < last_at) p->at = last_at;   /* one path keeps them in order: a held-up packet holds up those after it */
      last_at = p->at;
      if (urand() >= loss && qt - qh < 4095) qt++;
      next_send += pc_ms;
    }
    while (qh != qt && q[qh % 4096].at <= t) {   /* the network: what has arrived */
      pkt *p = &q[qh++ % 4096];
      rs_packet(p->seq, p->d, p->n);
    }
    if (t >= next_pull) {   /* the phone: 5 ms at a time */
      rs_pull(out, 240, 2);
      next_pull += 5;
      for (int i = 0; i < 240; i++) {
        float v = out[2 * i];
        if (fabsf(v - prev) > 0.2f) clicks++;   /* a 1 kHz tone at 0.5 moves at most 0.065 a sample */
        prev = v;
        int s = v > 0.05f ? 1 : v < -0.05f ? -1 : 0;
        if (s && s != last_sign) { if (last_sign && t >= cross_from) crossings++; last_sign = s; }
      }
      rs_stat st;
      rs_stats(&st);
      if (t % 60000 == 0 && t > 0) {   /* the average fill each minute */
        minutes++;
        int avg = fill_n ? fill_sum / fill_n : 0;
        if (minutes == 2) res->fill_first = avg;
        res->fill_last = avg;
        if (minutes >= 2 && avg < res->fill_least) res->fill_least = avg;
        fill_sum = fill_n = 0;
      }
      fill_sum += st.fill_ms; fill_n++;
      if (t > 60000 && st.fill_ms > res->maxfill) res->maxfill = st.fill_ms;
    }
  }
  rs_stat st;
  rs_stats(&st);
  res->gaps = st.underruns; res->fec = st.fec; res->plc = st.plc; res->late = st.late; res->target_last = st.target_ms;
  res->hz = crossings / 2.0 / 60.0;
  res->clicks_per_min = clicks / (secs / 60);
  opus_encoder_destroy(enc);
}

/* a steady stream on a clean link, with one event in the middle: the numbering starts again at 1 (the
 * server's radio restarted), or 30 packets (600 ms) lost at once. Returns the most the ring held in
 * the last 10 s of 30, and how many packets were dropped as late. */
static void event(int renumber, int lose, int *fill_end, unsigned *late) {
  int err;
  OpusEncoder *enc = opus_encoder_create(48000, 1, OPUS_APPLICATION_AUDIO, &err);
  opus_encoder_ctl(enc, OPUS_SET_INBAND_FEC(1));
  rs_reset();
  float pcm[960], out[240 * 2];
  unsigned char d[400];
  double phase = 0;
  unsigned seq = 0;
  *fill_end = 0;
  for (int t = 0; t < 30000; t += 5) {
    if (t % 20 == 0) {
      for (int i = 0; i < 960; i++) { pcm[i] = 0.5f * (float)sin(phase); phase += 2 * M_PI * 1000 / 48000; }
      int n = opus_encode_float(enc, pcm, 960, d, sizeof d);
      if (renumber && t == 15000) seq = 0;
      ++seq;
      if (!(lose && t >= 15000 && t < 15600)) rs_packet(seq, d, n);
    }
    rs_pull(out, 240, 2);
    rs_stat st;
    rs_stats(&st);
    if (t >= 20000 && st.fill_ms > *fill_end) *fill_end = st.fill_ms;
  }
  rs_stat st;
  rs_stats(&st);
  *late = st.late;
  opus_encoder_destroy(enc);
}

/* the Reserve setting changed while playing, on a clean link: on (250 ms) at 10 s, off at 40 s */
static void change(int *before, int *on, int *off, unsigned *gaps) {
  int err;
  OpusEncoder *enc = opus_encoder_create(48000, 1, OPUS_APPLICATION_AUDIO, &err);
  float pcm[960] = { 0 }, out[240 * 2];
  unsigned char d[400];
  unsigned seq = 0;
  rs_stat st;
  rs_reset();
  for (int t = 0; t < 70000; t += 5) {
    if (t == 10000) { rs_stats(&st); *before = st.fill_ms; rs_set_reserve(250); }
    if (t == 40000) { rs_stats(&st); *on = st.fill_ms; rs_set_reserve(0); }
    if (t % 20 == 0) rs_packet(++seq, d, opus_encode_float(enc, pcm, 960, d, sizeof d));
    rs_pull(out, 240, 2);
  }
  rs_stats(&st);
  *off = st.fill_ms;
  *gaps = st.underruns;
  opus_encoder_destroy(enc);
}

/* the Reserve switched on (200 ms) after the automatic target has grown past it: the target then */
static int grown(void) {
  int err;
  OpusEncoder *enc = opus_encoder_create(48000, 1, OPUS_APPLICATION_AUDIO, &err);
  float pcm[960] = { 0 }, out[240 * 2];
  unsigned char d[400];
  unsigned seq = 0;
  rs_stat st;
  rs_reset();
  for (int t = 0; t < 20000; t += 5) {
    if (t % 20 == 0) ++seq;
    /* every second a 600 ms hole until 15 s: a gap each time */
    if (t % 20 == 0 && (t > 15000 || t % 1000 < 400)) rs_packet(seq, d, opus_encode_float(enc, pcm, 960, d, sizeof d));
    if (t == 16000) rs_set_reserve(200);
    rs_pull(out, 240, 2);
  }
  rs_stats(&st);
  rs_set_reserve(0);
  opus_encoder_destroy(enc);
  return st.target_ms;
}

/* the mic open from 5 s to 7 s, 500 ms held back: a tone until 400 ms after the press (a slow link's way there and
 * back), then silence (the server transmits), the tone again from 7 s. `hole`: nothing came for 0.8 s just before
 * the press, so the ring refills during it. The loudest the speaker plays while the mic is open, and after 8 s */
static void press(int hole, float *during, float *later) {
  int err;
  OpusEncoder *enc = opus_encoder_create(48000, 1, OPUS_APPLICATION_AUDIO, &err);
  float pcm[960], out[240 * 2];
  unsigned char d[400];
  unsigned seq = 0;
  double phase = 0;
  *during = *later = 0;
  rs_set_reserve(500);
  rs_reset();
  for (int t = 0; t < 9000; t += 5) {
    if (t % 20 == 0) {
      float a = t < 5400 || t > 7000 ? 0.5f : 0;
      for (int i = 0; i < 960; i++) { pcm[i] = a * (float)sin(phase); phase += 2 * M_PI * 1000 / 48000; }
      int n = opus_encode_float(enc, pcm, 960, d, sizeof d);
      ++seq;
      if (!hole || t < 4100 || t >= 4900) rs_packet(seq, d, n);
    }
    if (t == 5000) rs_mute(1);
    if (t == 7000) rs_mute(0);
    rs_pull(out, 240, 2);
    for (int i = 0; i < 480; i++) {
      if (t >= 5000 && t < 7000 && fabsf(out[i]) > *during) *during = fabsf(out[i]);
      if (t >= 8000 && fabsf(out[i]) > *later) *later = fabsf(out[i]);
    }
  }
  rs_set_reserve(0);
  opus_encoder_destroy(enc);
}

/* MON on: the phone keeps playing with its mic open, and stops when MON goes off during the over */
static void mon(float *on, float *off) {
  int err;
  OpusEncoder *enc = opus_encoder_create(48000, 1, OPUS_APPLICATION_AUDIO, &err);
  float pcm[960], out[240 * 2];
  unsigned char d[400];
  unsigned seq = 0;
  double phase = 0;
  *on = *off = 0;
  rs_reset();
  rs_monitor(1);
  rs_mute(1);
  for (int t = 0; t < 4000; t += 5) {
    if (t % 20 == 0) {
      for (int i = 0; i < 960; i++) { pcm[i] = 0.5f * (float)sin(phase); phase += 2 * M_PI * 1000 / 48000; }
      rs_packet(++seq, d, opus_encode_float(enc, pcm, 960, d, sizeof d));
    }
    if (t == 2000) rs_monitor(0);
    rs_pull(out, 240, 2);
    for (int i = 0; i < 480; i++) {
      float *m = t < 2000 ? on : off;
      if (fabsf(out[i]) > *m) *m = fabsf(out[i]);
    }
  }
  rs_mute(0);
  opus_encoder_destroy(enc);
}

/* the Recorder: 48 to 24 kHz, nothing made up, nothing lost unless nobody takes it */
static double rec_tone(double hz, int *n) {
  short o[24000];
  float x[1024];
  double ph = 0, p = 0;
  int got = 0, k;
  rec_on(1);
  for (int b = 0; b < 47; b++) { for (int i = 0; i < 1024; i++) { x[i] = 0.5f * (float)sin(ph); ph += 2 * M_PI * hz / 48000; } rec_feed(x, 1024); while ((k = rec_take(o, 500)) > 0) { for (int i = 0; i < k; i++) if (got + i > 100) p += o[i] * (double)o[i]; got += k; } }
  *n = got;
  rec_on(0);
  return sqrt(p / (got - 101)) * M_SQRT2 / 32767;
}
static void recorder(void) {
  char b[96];
  int n, m;
  float x[4800] = {0};
  short o[4800];
  double a = rec_tone(1000, &n), c = rec_tone(9000, &m), d = rec_tone(15000, &m);
  snprintf(b, sizeof b, "%d of 24064, 1 kHz %.3f, 9 kHz %.3f, 15 kHz %.5f", n, a, c, d);
  ck("recorder: all of it, half the rate, level kept, nothing folded back", n == 24064 && a > 0.495 && a < 0.505 && c > 0.48 && d < 0.0005, b);
  rec_feed(x, 4800); m = rec_take(o, 4800); rec_on(1);
  for (int i = 0; i < 100; i++) rec_feed(x, 4800);
  int k = 0, r; while ((r = rec_take(o, 4800)) > 0) k += r;
  snprintf(b, sizeof b, "off: %d; 10 s not taken: kept %d, lost %u", m, k, rec_lost());
  ck("...off: nothing; not taken for 10 s: the first 8 are there and it says what's missing", m == 0 && k == 192000 && rec_lost() == 48000, b);
  rec_on(1); rec_gain(10);
  for (int i = 0; i < 4800; i++) x[i] = 0.05f;
  rec_feed(x, 4800); k = rec_take(o, 4800); rec_gain(1);
  snprintf(b, sizeof b, "%d", o[2000]);
  ck("...Remote's volume taken out", k == 2400 && abs(o[2000] - 16383) < 20, b);
  rec_on(0);
}

int main(void) {
  recorder();
  {
    char b[120];
    int f;
    unsigned late;
    event(1, 0, &f, &late);
    snprintf(b, sizeof b, "%u late, the ring at most %d ms after", late, f);
    ck("the server numbers afresh (its radio restarted): the sound goes on", late == 0 && f > 20, b);
    event(0, 1, &f, &late);
    snprintf(b, sizeof b, "the ring at most %d ms 5-15 s after", f);
    ck("600 ms lost at once: no delay added after it", f < 150, b);
  }
  char b[200];
  result r;
  /* home WiFi: a little jitter, no loss, the clocks 50 ppm apart: an hour */
  run(3600, 50, 20, 0, 0, &r);
  snprintf(b, sizeof b, "%.1f Hz", r.hz);
  ck("home WiFi, an hour: the tone comes out at 1 kHz", fabs(r.hz - 1000) < 15, b);
  snprintf(b, sizeof b, "%u gaps, %.2f clicks a minute", r.gaps, r.clicks_per_min);
  ck("...no gaps after the start, no clicks", r.gaps <= 1 && r.clicks_per_min < 0.5, b);
  snprintf(b, sizeof b, "minute 2 %d ms, minute 60 %d ms, target %d ms", r.fill_first, r.fill_last, r.target_last);
  ck("...the delay doesn't grow (the PC's clock 50 ppm slow)", r.fill_last <= r.fill_first + 20 && r.fill_last < 150, b);
  run(1200, -50, 20, 0, 0, &r);
  snprintf(b, sizeof b, "minute 2 %d ms, minute 60 %d ms, %u gaps", r.fill_first, r.fill_last, r.gaps);
  ck("...nor shrink into gaps (the PC's clock 50 ppm fast, 20 minutes)", r.fill_last >= 30 && r.gaps <= 1, b);
  /* a bad link: 60 ms of jitter, 3 % lost, a 250 ms stall every 20 s, the clocks 200 ppm apart: an hour */
  run(3600, 200, 60, 0.03, 1, &r);
  snprintf(b, sizeof b, "%.1f Hz", r.hz);
  ck("bad link, an hour: the tone still comes out at 1 kHz", fabs(r.hz - 1000) < 25, b);
  snprintf(b, sizeof b, "%u rebuilt by FEC, %u concealed, %u late", r.fec, r.plc, r.late);
  ck("...lost packets rebuilt (FEC) or concealed", r.fec + r.plc > 3000, b);
  snprintf(b, sizeof b, "%u gaps in an hour, target %d ms, the most held %d ms", r.gaps, r.target_last, r.maxfill);
  ck("...the buffer grows to ride the stalls: at most a gap a minute, delay bounded", r.gaps <= 60 && r.target_last <= 300 && r.maxfill < 700, b);
  snprintf(b, sizeof b, "minute 2 %d ms, minute 60 %d ms", r.fill_first, r.fill_last);
  ck("...and the delay doesn't keep growing", r.fill_last <= r.fill_first + 150, b);
  /* the phone's Reserve setting */
  run(600, 50, 20, 0, 1, &r);
  unsigned auto_gaps = r.gaps;
  rs_set_reserve(300);
  run(600, 50, 20, 0, 1, &r);
  snprintf(b, sizeof b, "%u gaps in 10 minutes (automatic: %u), target %d ms", r.gaps, auto_gaps, r.target_last);
  ck("Reserve 300 ms: rides 250 ms stalls from the start", r.gaps == 0 && auto_gaps > 0 && r.target_last == 300, b);
  rs_set_reserve(200);
  run(1200, 50, 20, 0, 0, &r);
  snprintf(b, sizeof b, "target %d ms after 20 quiet minutes, %d ms held", r.target_last, r.fill_last);
  ck("Reserve 200 ms: never shrinks under it, the delay doesn't grow", r.target_last == 200 && r.fill_last > 150 && r.fill_last < 280, b);
  run(600, 50, 20, 0, 1, &r);
  snprintf(b, sizeof b, "target %d ms, %u gaps", r.target_last, r.gaps);
  ck("...and still grows when that isn't enough", r.target_last > 200 && r.gaps < 8, b);
  rs_set_reserve(0);
  int before, on, off;
  change(&before, &on, &off, &r.gaps);
  snprintf(b, sizeof b, "%d ms, on: %d ms, off again: %d ms; %u gaps", before, on, off, r.gaps);
  ck("Reserve on and off while playing: takes hold, and lets go", before < 120 && on > 220 && on < 320 && off < 150 && r.gaps == 0, b);
  rs_set_reserve(300);
  run(3600, 50, 20, 0, 0, &r);
  snprintf(b, sizeof b, "the least in any minute %d ms, %u gaps", r.fill_least, r.gaps);
  ck("Reserve 300 ms, an hour, the PC's clock 50 ppm slow: the drift doesn't eat it", r.fill_least > 240 && r.gaps == 0, b);
  rs_set_reserve(0);
  int g = grown();
  snprintf(b, sizeof b, "target %d ms", g);
  ck("Reserve 200 ms switched on when the automatic has grown past it: keeps the larger", g > 250, b);
  for (int hole = 0; hole < 2; hole++) {
    float during, later;
    press(hole, &during, &later);
    snprintf(b, sizeof b, "loudest %.3f, 1 s after it %.2f", during, later);
    ck(hole ? "...also pressed just after a dropout" : "the phone's mic open, 500 ms held back: the speaker is silent, and plays again after",
       during == 0 && later > 0.4f, b);
  }
  float mon_on, mon_off;
  mon(&mon_on, &mon_off);
  snprintf(b, sizeof b, "on %.2f, off %.3f", mon_on, mon_off);
  ck("MON on: heard with the mic open; off: silent again", mon_on > 0.4f && mon_off == 0, b);
  printf("SOUND: %d/%d\n", pass, pass + fail);
  return fail != 0;
}
