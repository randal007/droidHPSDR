/*
 * classify.hpp — stands in for OpenX6100's src/js8/classify.hpp (JS8's message classifier), of which
 * third_party/openx6100-map/callsign_place.cpp needs only this one function (copied from its classify.cpp).
 *
 *  SPDX-License-Identifier: LGPL-2.1-or-later
 */
#pragma once

#include "strutil.hpp"

#include <cctype>
#include <sstream>
#include <string>

namespace x6100::js8 {

/// The longest part of a call that has a digit ("KG4AB/P" -> "KG4AB").
inline std::string base_callsign(const std::string &call) {
    std::string        best;
    std::istringstream in(upper(call));
    for (std::string part; std::getline(in, part, '/');) {
        bool has_digit = false;
        for (char c : part) has_digit |= std::isdigit((unsigned char)c) != 0;
        if (has_digit && part.size() > best.size()) best = part;
    }
    return best.empty() ? upper(call) : best;
}

} // namespace x6100::js8
