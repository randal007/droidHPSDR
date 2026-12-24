/*
 * navtex_app.h — NAVTEX, sea warnings and weather in SITOR-B (docs/APPS-PLAN.md): what OpenX6100's app does (Hany El Imam's), for the
 * phone, with a receiver of our own (sitor_rx.c). It only listens. Here a station's signal becomes text; messages, their repeats, the
 * stations and the timetable are the screen's (NavtexText.kt).
 *
 * The text is said in numbered pieces, and the last hours of them are kept, also while the app is closed: a screen that comes back
 * (the link in Remote was gone) asks for them from where it was, and has nothing missing and nothing twice.
 *
 * The screen's commands (words separated by tabs):
 *   all [<run> <number>]...   say the pieces again from this one on, by the pair of this run; none of this run: all there are
 * What it says:
 *   s  <state> <dB> <Hz off> <near> <muted> <Hz> <secs>     twice a second. state: 0 nothing, 1 a station's rhythm; dB in 2500 Hz, -99 none; Hz off:
 *                         the station against the frequency; near: 0..100, how near to finding one; Hz: the frequency listened to (halfway
 *                         between the tones); secs: heard on it since the dial was turned
 *   t  <run> <number> <UTC ms> <Hz> <what> <text> <sure>     a piece: up to PIECE characters, or fewer where a line, a station or two seconds end.
 *                         what: + a station found here, - it has gone after this, = in between. text: ~ is the end of a line. sure: a
 *                         digit for each, -3 log10 of the chance that it's wrong; 0: worse than even, only the best guess ('*': none)
 *   n  <run> <number>     the next piece will be this one: all has been said
 */
#pragma once
#define NAVTEX_CENTRE 1500                      /* the audio halfway between the tones: the dial is 1500 Hz below the station */
