/*
 * dsc_app.h — the DSC app: ships' and coast stations' digital selective calls on MF and HF (docs/APPS-PLAN.md), after OpenX6100's.
 * It only listens. All the channels within the receiver's 3 kHz are read at once.
 *
 * Commands (droid_app_cmd("dsc", ...), words separated by tabs):
 *   chan <Hz,Hz,...>        the channels there are, on the air
 * Lines (droid_app_take):
 *   call <ms UTC> <channel, Hz> <Hz off it> <dB> <1: as it was sent, error check included> <how much of it is clear, %> <the characters, a comma between, - = unreadable>
 *        the format once, the message, its end, the error check; the time: when it began
 *   s <channel with a call coming in, 0 = none> <1: the AF is at its bottom: nothing to hear> <the dial> <the channels read, a comma between>
 * GPL v3 or later.
 */
#pragma once
#include "apps.h"
extern const droid_app app_dsc;
