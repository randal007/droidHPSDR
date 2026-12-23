/*
 * crc.hpp — stands in for Boost.CRC: js8core's decoder needs one function of it, and Boost isn't a dependency of
 * droidHPSDR. Checked against Boost's own by tools/js8/standin_test.cpp. GPL v3 or later.
 */
#pragma once
#include <cstddef>
#include <cstdint>

namespace boost {
/// The remainder of `len` bytes, the highest bit first, by a polynomial of `Bits` bits (the message brings its own zeros).
template <std::size_t Bits, std::uint32_t Poly>
std::uint32_t augmented_crc(void const *data, std::size_t len, std::uint32_t rem = 0) {
  constexpr std::uint32_t top = 1u << (Bits - 1), mask = top | (top - 1);
  for (auto p = static_cast<unsigned char const *>(data); len--; p++)
    for (int b = 7; b >= 0; b--) {
      bool out = (rem & top) != 0;
      rem = ((rem << 1) | ((*p >> b) & 1u)) & mask;
      if (out) rem ^= Poly;
    }
  return rem;
}
} // namespace boost
