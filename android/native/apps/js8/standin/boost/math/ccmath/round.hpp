/* round.hpp — stands in for Boost.Math's constexpr round (see ../../crc.hpp). GPL v3 or later. */
#pragma once
namespace boost::math::ccmath {
constexpr double round(double x) { return x < 0 ? -static_cast<double>(static_cast<long long>(0.5 - x)) : static_cast<double>(static_cast<long long>(x + 0.5)); }
} // namespace boost::math::ccmath
