/*
 * js8_radio.h — the little JS8 (C++) needs of the radio's C headers, which don't compile as C++. GPL v3 or later.
 */
#pragma once
int js8_radio_sending(void);       /* radio_is_transmitting() */
int js8_radio_operator(void);      /* PTT is held, or TUNE is on */
void js8_radio_mox(int on);        /* droid_mox_request(), as PTT */
double js8_radio_swr(void);        /* 1.0 when there's no power to measure it by */
int js8_radio_high_swr(void);      /* deskHPSDR's SWR protection has taken the drive away */
int js8_radio_link_quiet(void);    /* the TXR_* of a phone that was quiet for a moment (Remote) */
void js8_log(const char *line);
