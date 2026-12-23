/*
 * band.cpp — a JS8 band for looking at the app: linked with deskHPSDR's radio simulator (tools/js8/build.sh --band makes
 * build-android/js8/bandsim, run like hpsdrsim -hermeslite2), it puts made-up stations into the received samples: a
 * conversation, heartbeats, calls to $ME, all speeds, four minutes and again. It doesn't answer. Old protocol, UDP. Run it
 * in its own network (unshare -rn): it answers discovery like a radio. GPL v3 or later.
 */
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <string>
#include <sys/socket.h>
#include <thread>
#include <time.h>
#include <vector>
#include "testsignal.hpp"
using namespace x6100::js8;

static const int RATE = 48000;
static std::vector<float> band;
static std::atomic<bool> ready{false};
static double wall() { timespec t; clock_gettime(CLOCK_REALTIME, &t); return (double)t.tv_sec + (double)t.tv_nsec * 1e-9; }

static void make() {
  std::this_thread::sleep_for(std::chrono::milliseconds(500));   // started before main(): the encoder's tables have to be there
  std::string me = getenv("ME") ? getenv("ME") : "VE7XYZ";
  const js8_speed_t N = JS8_SPEED_NORMAL, F = JS8_SPEED_FAST, T = JS8_SPEED_TURBO, S = JS8_SPEED_SLOW;
  std::vector<std::vector<TestStation>> scenes = {
    {{"W9XYZ", "EN52", "CQ CQ CQ EN52", 1180, -8, N}, {"K1ABC", "FN42", "@HB HEARTBEAT FN42", 620, -14, N}, {"N5ABC", "EM12", "KH6XYZ HOW IS THE WX IN HILO", 1900, -11, F}, {"JA1XYZ", "PM95", "CQ CQ CQ PM95", 2300, -19, S}},
    {{"W9XYZ", "EN52", me + " SNR -08", 1180, -8, N}, {"KH6XYZ", "BL11", "N5ABC SUNNY AND 28C", 1900, -16, F}, {"VE3XYZ", "FN03", "@HB HEARTBEAT FN03", 780, -17, N}, {"G4XYZ", "IO91", "@ALLCALL CQ CQ CQ IO91", 1450, -21, N}},
    {{"W9XYZ", "EN52", me + " GOOD COPY NAME IS BOB MADISON WI", 1180, -7, N}, {"DL1ABC", "JO62", "G4XYZ SNR?", 1450, -15, N}, {"ZL2ABC", "RE78", "@HB HEARTBEAT RE78", 560, -22, N}, {"K7XYZ", "DN40", me + " HW CPY?", 2100, -5, T}},
    {{"W9XYZ", "EN52", me + " A PHONE? WOW. WHAT ANTENNA", 1180, -8, N}, {"PY2ABC", "GG66", "@HB HEARTBEAT GG66", 860, -18, N}, {"N5ABC", "EM12", "KH6XYZ TNX 73", 1900, -10, F}},
  };
  unsigned seed = 1;
  for (auto &s : scenes) {
    auto a = make_test_band(s, RATE, 0.02f, seed++);
    a.resize((size_t)RATE * 60, 0.f);                   // each a minute; a quiet end still has its noise
    for (size_t i = (size_t)RATE * 60; i-- > 0 && a[i] == 0.f;) a[i] = 0.05f * ((float)rand() / (float)RAND_MAX - .5f);
    band.insert(band.end(), a.begin(), a.end());
  }
  ready = true;
}
__attribute__((constructor)) static void begin() { std::thread(make).detach(); }

static int rate = 48000, nrx = 1;
extern "C" {
ssize_t __real_recvfrom(int, void *, size_t, int, struct sockaddr *, socklen_t *);
ssize_t __wrap_recvfrom(int s, void *b, size_t n, int f, struct sockaddr *a, socklen_t *l) {
  ssize_t r = __real_recvfrom(s, b, n, f, a, l);
  const uint8_t *p = (const uint8_t *)b;
  if (r == 1032 && p[0] == 0xEF && p[1] == 0xFE && p[2] == 1 && p[3] == 2)
    for (int k = 0; k < 2; k++) { const uint8_t *c = p + 8 + k * 512; if (c[3] >> 1 == 0) { nrx = ((c[7] >> 3) & 7) + 1; rate = 48000 << (c[4] & 3); } }
  return r;
}
ssize_t __real_sendto(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
ssize_t __wrap_sendto(int s, const void *b, size_t n, int f, const struct sockaddr *a, socklen_t l) {
  static double t;                                      // the samples' own clock, near the wall's
  uint8_t *p = (uint8_t *)b;
  if (n != 1032 || p[0] != 0xEF || p[1] != 0xFE || p[3] != 6 || !ready) return __real_sendto(s, b, n, f, a, l);
  if (fabs(wall() - t) > 0.1) t = wall();
  // a matched antenna: the simulator's reverse power reads as SWR 7
  for (int fr = 0; fr < 2; fr++) { uint8_t *c = p + 8 + 512 * fr + 3; if ((c[0] & 0xF8) == 0x10) { int v = (c[1] << 8 | c[2]) / 8; c[1] = (uint8_t)(v >> 8); c[2] = (uint8_t)v; } }
  int sz = 6 * nrx + 2;
  for (int fr = 0; fr < 2; fr++) for (int i = 0; i < 504 / sz; i++, t += 1.0 / rate) {
    float v = band[(size_t)(fmod(t, (double)band.size() / RATE) * RATE) % band.size()] * 2e-3f;    // as audio on the carrier: USB hears it
    uint8_t *q = p + 8 + 512 * fr + 8 + i * sz + 3;     // HPSDR's order: Q, I
    int x = (int32_t)((uint32_t)q[0] << 24 | q[1] << 16 | q[2] << 8) >> 8;
    x += (int)lrintf(v * 8388607);
    q[0] = (uint8_t)(x >> 16); q[1] = (uint8_t)(x >> 8); q[2] = (uint8_t)x;
  }
  return __real_sendto(s, b, n, f, a, l);
}
}
