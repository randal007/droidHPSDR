/* theirs.cpp — the reader under test: OpenX6100's (built from its own tree, only to compare). GPL v3 or later. */
#include <cmath>
#include <cstring>
#include <string>
#include <vector>

#include "cw_receiver.h"

static std::string text;
extern "C" void read_it(const float *x, int n, float hz, char *out, char *guess, int cap) {
  text.clear();
  cw::CwReceiver r([](const char *t) { text += t; }, [](bool) {});
  r.change_threshold(8.0f);                                   /* its setting as it comes */
  float at = hz > 0 ? hz : 700;                                 /* it listens in the radio's CW filter: 500 Hz */
  r.change_hpf_hz(at - 250);
  r.change_lpf_hz(at + 250);
  const int L = 121;
  std::vector<float> h(L), y;
  double sum = 0;
  for (int i = 0; i < L; i++) { double k = i - L / 2, fc = 1700.0 / 12000; h[i] = (float)((k == 0 ? 2 * fc : std::sin(2 * M_PI * fc * k) / (M_PI * k)) * (0.5 - 0.5 * std::cos(2 * M_PI * (i + 0.5) / L))); sum += h[i]; }
  for (int i = L; i < n; i += 3) { float a = 0; for (int j = 0; j < L; j++) a += h[j] * x[i - j]; y.push_back(a / (float)sum); }
  for (size_t i = 0; i < y.size(); i += 256) r.process_audio_frame(std::min<size_t>(256, y.size() - i), &y[i]);
  while (!text.empty() && text.back() == ' ') text.pop_back();
  size_t k = 0;
  while (k < text.size() && text[k] == ' ') k++;
  std::strncpy(out, text.c_str() + k, (size_t)cap - 1);
  out[cap - 1] = 0;
  std::strcpy(guess, out);
}
