/*
 * xvtr_band.h — put in front of vfo.c (CMakeLists.txt), which is compiled
 * unchanged: which band a VFO is on once it is tuned out of the one it was on.
 *
 * vfo.c vfo_adjust_band() asks band.c, which says "GEN" for anything no band
 * has. GEN has no LO, and its own drive and PA: past the end of a transverter
 * band the radio would be asked for the transverter's frequency itself, and
 * transmit with the HF power. So a frequency the radio couldn't tune on the
 * new band doesn't change the band (xvtr_band.c).
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#ifndef XVTR_BAND_H
#define XVTR_BAND_H
#include <gtk/gtk.h>
#include "band.h"
int droid_band_for(int v, long long f);
/* a transmission into or out of a transverter band: see xvtr_view.h (all but moved: the loop thread) */
void droid_tx_begins(void);                 /* transmit.c: the radio goes to transmit */
void droid_tx_follow(void);                 /* it transmits, and hasn't moved */
int droid_tx_over(void);                    /* it receives; 1: the packets now see the VFOs as they are */
int droid_tx_moved(void);                   /* it began on a transverter band and is elsewhere now, or the other way round */
int droid_tx_past_edge(void);               /* ...but on the same band, past its edge */
int droid_band_tunes(int b, long long f);   /* the radio can tune a VFO at f on band b */
#define get_band_from_frequency(f) droid_band_for(v, f)   /* vfo.c's only call: vfo_adjust_band(int v, long long f) */
#endif
