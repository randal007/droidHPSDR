/*
 * js8_key.cpp — see js8_key.hpp. Keyed as FT8 is (apps/ft8/ft8_tx.c): through droid_mox_request() like PTT, so Transmit
 * enabled, the band edges, TX inhibit, the TX timeout and the remote link's watch all hold.
 * Threads: play() on JS8's transmitter thread; the poll, tx_end, operator on the loop thread; mic on the protocol's.
 * GPL v3 or later.
 */
#include "js8_key.hpp"
#include "js8_app.h"
#include "app_tx.h"

#include <cmath>
#include <cstdlib>
#include <ctime>
#include <mutex>
#include <unistd.h>

extern "C" {
#include "js8_radio.h"
}

namespace {

constexpr double LEAD = 0.15;      // s: the sound's way through WDSP to the radio (as FT8: measured)
constexpr double FIFO = 0.05;      // s: and the radio's own buffer
constexpr double LEVEL = 0.95;     // just under full scale: WDSP's ALC has nothing to do
constexpr double SWR_MAX = 3.0;    // OpenX6100's guard: over this for SWR_FOR while sending, and nothing goes out by itself any more
constexpr double SWR_FOR = 0.5;

enum { K_OFF, K_ON, K_TAIL };      // TAIL: MOX is on its way off: silence, never the microphone
std::atomic<int> keyed{K_OFF};

struct Sound { std::vector<float> x; };
Sound sounds[2];                   // the one playing and the last: mic may still be reading that one's last sample
std::atomic<int> now{0}, fresh{0};
std::atomic<double> t0{0};         // when its first sample goes in, wall clock

std::mutex lock;                   // what's asked and how it went
bool asked = false, finished = false;
int result = 0, ask_hz = 0, ask_width = 0;
double ask_at = 0, ask_late = 0;
long long ask_dial = 0;
int waited_for = 0;                // why it couldn't be keyed yet
double swr_since = 0;
std::atomic<int> halt{0};
std::atomic<long long> dial_seen{0};

double wall() {
  struct timespec t;
  clock_gettime(CLOCK_REALTIME, &t);
  return (double)t.tv_sec + (double)t.tv_nsec * 1e-9;
}

void finish(int why) {
  std::lock_guard<std::mutex> l(lock);
  asked = false;
  finished = true;
  result = why;
}

void unkey() {
  if (keyed.load() != K_ON) return;
  if (js8_radio_operator()) { keyed = K_OFF; return; }   // the operator has it now
  js8_radio_mox(0);                                      // first: from here transmitter.c takes no new sample
  keyed = K_TAIL;
}

} // namespace

std::atomic<void (*)(int)> js8key::ended{nullptr};
std::atomic<void (*)(double)> js8key::high_swr{nullptr};
long long js8key::dial() { return dial_seen; }

int js8key::play(const std::vector<float> &sound, double at, double late, int hz, int width, long long dial, const std::atomic<bool> &stop) {
  int g = 1 - now.load();
  sounds[g].x = sound;
  {
    std::lock_guard<std::mutex> l(lock);
    now = g;
    t0 = at - LEAD;
    halt = 0;
    asked = true;
    finished = false;
    result = 0;
    waited_for = 0;
    ask_hz = hz; ask_width = width; ask_at = at; ask_late = late; ask_dial = dial;
  }
  for (;;) {
    usleep(10000);
    std::unique_lock<std::mutex> l(lock);
    if (finished && keyed.load() != K_ON) return result;
    if (stop.load() && !finished) {
      if (keyed.load() == K_OFF && asked) { asked = false; finished = true; return FTS_ENDED; }   // not keyed yet
      halt = 1;
    }
    // the radio was stopped while this waited: nobody polls. Its time is long over
    if (!finished && wall() > at + (double)sounds[g].x.size() / RATE + 3.0) { asked = false; finished = true; halt = 1; return FTS_ENDED; }
  }
}

int droid_js8_keyed(void) { return keyed.load() != K_OFF; }

int droid_js8_mic(double *sample) {
  static long n;                               // this thread's: the sample of the frame; -1 = not begun
  static long since;
  int k = keyed.load();
  if (k == K_OFF) return 0;
  *sample = 0;
  if (k == K_TAIL || !js8_radio_sending()) return 1;
  if (fresh.exchange(0)) { n = -1; since = 0; }
  if (n < 0) {
    double t = wall() - t0.load();
    if (t < 0) return 1;
    n = (long)(t * js8key::RATE);
  }
  const std::vector<float> &x = sounds[now.load()].x;
  if (n >= (long)x.size()) return 1;
  double v = x[(size_t)n++] * LEVEL;
  if (since < 960) v *= 0.5 * (1 - cos(M_PI * (double)since++ / 960));   // a late start doesn't click
  *sample = v;
  return 1;
}

static void end(int why) {
  if (auto f = js8key::ended.load()) f(why);
}

void droid_js8_tx_end(int why) {
  end(why);
  bool was;
  { std::lock_guard<std::mutex> l(lock); was = asked || keyed.load() == K_ON; }
  if (was) finish(why);
  if (keyed.load() == K_ON) keyed = K_TAIL;    // transmit.c takes MOX off
}

void droid_js8_tx_stop(void) {
  droid_js8_tx_end(FTS_ENDED);
  keyed = K_OFF;
}

void droid_js8_operator(void) {
  droid_js8_tx_end(FTS_OPERATOR);
  keyed = K_OFF;                               // the microphone is theirs
}

void droid_js8_tx_poll(void) {
  long long d = app_heard_on();
  dial_seen = d;
  int k = keyed.load();
  if (k == K_TAIL && !js8_radio_sending()) { keyed = K_OFF; k = K_OFF; }
  if (halt.exchange(0) && k == K_ON) { finish(FTS_ENDED); unkey(); return; }
  double t = wall();
  if (k == K_ON) {
    double swr = js8_radio_swr();
    if (swr <= SWR_MAX) { if (swr_since > 0) swr_since = 0; }
    else if (swr_since == 0) swr_since = t;
    long long on;
    { std::lock_guard<std::mutex> l(lock); on = ask_dial; }
    int why = -1;
    if (!js8_radio_sending()) { finish(FTS_ENDED); keyed = K_OFF; return; }   // something else ended it
    if (swr_since > 0 && t - swr_since > SWR_FOR) { swr_since = -1; if (auto f = js8key::high_swr.load()) f(swr); }   // once an over; this one goes on
    if (js8_radio_high_swr()) why = FTS_SWR;                                 // deskHPSDR's own SWR protection
    else if (std::llabs(d - on) > 20) why = FTS_MOVED;
    else if (t >= t0.load() + (double)sounds[now.load()].x.size() / js8key::RATE + LEAD + FIFO) why = 0;
    if (why < 0) return;
    if (why > 0) end(why);
    finish(why);
    unkey();
    return;
  }
  if (k != K_OFF) return;
  int hz, width;
  double at, late;
  long long on;
  {
    std::lock_guard<std::mutex> l(lock);
    if (!asked) return;
    hz = ask_hz; width = ask_width; at = ask_at; late = ask_late; on = ask_dial;
  }
  if (t > at + late) { finish(waited_for ? waited_for : FTS_BUSY); return; }
  if (std::llabs(d - on) > 20) { finish(FTS_MOVED); return; }
  int why = app_tx_why_not(hz, hz + width);
  if (why == FTS_BUSY || why == js8_radio_link_quiet()) { waited_for = why; return; }   // for a moment: try on
  if (why) { finish(why); return; }
  swr_since = 0;
  {
    std::lock_guard<std::mutex> l(lock);
    if (!asked) return;                        // stopped meanwhile: play() has gone, nobody would end it
    fresh = 1;
    keyed = K_ON;                              // before MOX: not one sample of the microphone
  }
  js8_radio_mox(1);
  if (!js8_radio_sending()) { keyed = K_OFF; finish(FTS_ENDED); }
}
