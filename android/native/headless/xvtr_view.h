/*
 * xvtr_view.h — put in front of old_protocol.c (CMakeLists.txt), which is
 * compiled unchanged: the VFOs as the packets to the radio see them.
 *
 * A transmission that began on a transverter band must not go on elsewhere,
 * with the HF power into the transverter; nor one that began on HF go on into
 * a transverter. Whoever moves the VFO (the screen, a program, a MIDI
 * controller, a memory, split), it has moved before anything can end the
 * transmission. So the radio isn't told until the transmission is over
 * (xvtr.c ends it): its packets go on with the VFOs as they were.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#ifndef XVTR_VIEW_H
#define XVTR_VIEW_H
#include <gtk/gtk.h>
#include "receiver.h"
#include "vfo.h"
struct _vfo *droid_vfo_view(void);
int droid_tx_vfo_view(void);
int droid_tx_mode_view(void);
#define vfo (droid_vfo_view())
#define vfo_get_tx_vfo droid_tx_vfo_view
#define vfo_get_tx_mode droid_tx_mode_view
#endif
