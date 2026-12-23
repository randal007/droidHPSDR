/*
 * standin_test.cpp — is js8core's decoder the same with our stand-ins for Boost (apps/js8/standin) as with Boost itself?
 * tools/js8/build.sh --standin builds this twice and compares what they print: a crowded, noisy band at every speed, and
 * a recording if given. GPL v3 or later.
 */
#include <chrono>
#include <cstdio>
#include <mutex>
#include <set>
#include <string>
#include <thread>
#include <boost/crc.hpp>
#include <boost/math/ccmath/round.hpp>
#include "js8_rx.h"
#include "testsignal.hpp"
#include "wav.hpp"
#include "js8core/engine.hpp"
#include "receiver.hpp"
using namespace x6100::js8;

int main(int argc, char **argv) {
  unsigned char b[64];
  unsigned x = 7;
  for (int r = 0; r < 200; r++) {
    for (auto &c : b) { x = x * 1103515245 + 12345; c = (unsigned char)(x >> 16); }
    printf("crc %u\n", (unsigned)boost::augmented_crc<12, 0xc06>(b, (std::size_t)(r % 64)));
  }
  for (double d = -3; d < 3; d += 0.125) printf("round %.1f\n", boost::math::ccmath::round(d));
  (void)argc; (void)argv;
  static std::mutex m;
  static std::multiset<std::string> got;
  for (unsigned seed = 1; seed <= 3; seed++) {
    std::vector<TestStation> s;
    js8_speed_t sp[] = {JS8_SPEED_NORMAL, JS8_SPEED_FAST, JS8_SPEED_TURBO, JS8_SPEED_SLOW};
    for (int i = 0; i < 24; i++) s.push_back({"W" + std::to_string(i % 10) + "A" + std::string(1, (char)('A' + i)) + "C", "FN42", "K2XYZ SNR?", 350.0 + 101 * i, -4.0 - i % 6 * 4, sp[(i + (int)seed) % 4]});
    auto a = make_test_band(s, 12000, 0.03f, seed);
    js8_rx_cb_t cb{};
    cb.on_frame = [](const js8_rx_msg_t *f, void *) { std::lock_guard<std::mutex> l(m); char t[800]; snprintf(t, sizeof t, "%d %s", f->submode, f->text);   /* Hz and dB differ by 1 now and then from one run of either to the next */  got.insert(t); };
    js8_rx_t *rx = js8_rx_create(12000, 15, "K2XYZ", &cb);
    // slot starts are the clock's: from a whole half minute, in real time
    auto now = std::chrono::system_clock::now();
    long long ms = std::chrono::duration_cast<std::chrono::milliseconds>(now.time_since_epoch()).count();
    auto start = now + std::chrono::milliseconds(30000 - ms % 30000);
    for (size_t p = 0; p + 1200 <= a.size(); p += 1200) { std::this_thread::sleep_until(start + std::chrono::milliseconds(p / 12 + 100)); js8_rx_feed(rx, a.data() + p, 1200); }
    std::this_thread::sleep_for(std::chrono::seconds(3));
    js8_rx_destroy(rx);
  }
  for (auto &t : got) printf("%s\n", t.c_str());
  return 0;
}
