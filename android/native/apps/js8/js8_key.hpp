/*
 * js8_key.hpp — JS8's way to the transmitter (js8_key.cpp): js8_app.cpp gives a frame's sound, the loop thread keys it.
 * GPL v3 or later.
 */
#pragma once

#include <atomic>
#include <cstdint>
#include <vector>

namespace js8key {

constexpr int RATE = 48000;
constexpr int EARLY_MS = 350;      ///< play() wants to be called this long before the first tone

/// One frame, whose first tone is due at `at` (seconds, the wall clock). Blocks until it's out, or couldn't be.
/// hz, width: its audio frequencies; dial: what it was queued on. Returns 0, or why not (app_tx.h). stop: given up.
int play(const std::vector<float> &sound, double at, double late, int hz, int width, long long dial, const std::atomic<bool> &stop);

long long dial();                  ///< the frequency heard, as the loop thread last saw it; 0 = the radio hasn't run
extern std::atomic<void (*)(double swr)> high_swr;   ///< over 3:1 for half a second while sending: the loop thread
extern std::atomic<void (*)(int why)> ended;   ///< transmit was ended from outside (transmit.c, PTT, SWR...): any thread

} // namespace js8key
