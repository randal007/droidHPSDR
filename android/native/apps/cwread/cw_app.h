/*
 * cw_app.h — the CW reader in the apps' frame (apps.h): what every Morse station in the passband sends, as text. Receive only, and in
 * whatever mode the radio is in: CWU, CWL, USB... It rests while the radio transmits (cw_app.c). GPL v3 or later.
 *
 * To the screen, words separated by tabs. A letter is one sign, as in cw_read.h (k <SK>, n <KN>, a <AS>), with 1 (sure) or 0 (a
 * guess) in the same place of the next word.
 *   t  run  nr  station  ms  hz  letters  sure   text that won't change any more; nr counts them since the program's start (run), so
 *                                                after a break in the link the screen can ask for what it hasn't got; hz: on the air
 *   l  station  letters  sure                    what follows it and may still change: replaces the last one
 *   n  run  nr                                   after "all": that was all, the next is nr
 *   s  muted  sending  load  hz  pitch  lsb  stations     twice a second; load: % of one core; hz: the dial; pitch: 0 = not in CW;
 *                                                stations: number,main,picked,tone,wpm,dB,idle joined by ;
 * From it:
 *   all  run nr ...     every piece from there on (run 0: all it has)
 *   pick  tone          listen to the station there; 0: to whichever comes
 *   clear               forget the stations
 */
#pragma once
#include "apps.h"
extern const droid_app app_cw;
