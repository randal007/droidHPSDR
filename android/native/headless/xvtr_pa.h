/*
 * xvtr_pa.h — put in front of old_protocol.c (CMakeLists.txt), which is
 * compiled unchanged: the PA bit of every packet to the radio.
 *
 * When a transmission began on a transverter band and the TX VFO is now on
 * another band, or the other way round, there is no PA: the HF power must not
 * reach a transverter, or a transverter's drive the amplifier, in the moment
 * until xvtr.c has ended the transmission. Here, so that it doesn't matter who
 * moved it or how (the screen, a program, a MIDI controller, a memory, split).
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#ifndef XVTR_PA_H
#define XVTR_PA_H
#include <gtk/gtk.h>
#include "band.h"
#include "bandstack.h"
#include "adc.h"
#include "dac.h"
#include "receiver.h"
#include "transmitter.h"
#include "radio.h"
int droid_pa_now(void);
#define pa_enabled (droid_pa_now())
#endif
