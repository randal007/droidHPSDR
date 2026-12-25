/*
 * ft8_app.h — the FT8 app's native side (docs/APPS-PLAN.md), FT4 and FT2 too: the receiver's sound, cut into slots on the clock,
 * decoded on its own thread (ft8_decode.h). The same code on the phone (Direct) and on the server (Remote).
 * GPL v3 or later.
 */
#pragma once
#include <stdint.h>

/* on: the receiver's sound starts going to the slots (from the next block); off: stops, the queue stays */
void droid_ft8_on(int on);
int droid_ft8_is_on(void);

/* FT8D_FT8, FT8D_FT4 or FT8D_FT2 (ft8_decode.h): from the next slot. Set by the command "mode" (ft8_tx.h) */
void droid_ft8_set_mode(int mode);
int droid_ft8_mode(void);

/* the decoder's settings: depth 1..3, search band and RX frequency in Hz, the calls for a priori decoding ("" none) */
void droid_ft8_settings(int depth, int fmin, int fmax, int rx_hz, const char *mycall, const char *hiscall,
                        const char *hisgrid);

/* each slot also saved as a WAV (12 kHz mono, WSJT-X's yymmdd_hhmmss.wav) into dir; NULL or "" stops */
void droid_ft8_save_slots(const char *dir);

/* The decodes after `after` (0 = all kept), one per line: "<n>\t<slot hhmmss>\t<snr>\t<dt>\t<freq>\t<text>\t<ap>\t<FT8|FT4|FT2>\n",
 * as many whole lines as fit in buf. Returns the last n written (after, if none). */
uint64_t droid_ft8_lines(uint64_t after, char *buf, int size);

/* The transmitter's own lines (ft8_tx.c) come among the decodes, with these in the place of ap: SENT: a message it sends
 * (slot = its own, text = the message). QSO: one to log: slot = when it ended, freq = TX Hz, text = "call|grid|report
 * given|report got|began|ended|frequency sent on, Hz|FT8, FT4 or FT2", times in UTC seconds. */
enum { FT8_NOTE_SENT = -1, FT8_NOTE_QSO = -2 };
void droid_ft8_note(int what, int64_t utc, int hz, const char *text);
/* the QSO lines of the last secs seconds (a phone that connects to the server again may have missed one) */
int droid_ft8_qsos(double secs, char *buf, int size);

/* the number before the first decode of the last secs seconds (a new remote connection starts there: code review) */
uint64_t droid_ft8_recent(double secs);

/* "on,slots,last_count,last_ms,level_db,muted,FT8|FT4|FT2,the last slot decoded (when it began, ms UTC)": the screen's status line */
void droid_ft8_status(char *buf, int size);
