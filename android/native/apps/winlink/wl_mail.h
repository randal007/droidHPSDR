/*
 * wl_mail.h: Winlink's mail: Pat, as a program of its own beside this one (mail/main.go, which says what's understood and answered: a JSON
 * object a line). Its own, because it's Go: what goes wrong there ends a link, not the radio. It starts with the first line for it.
 * All on the app's thread. GPL v3 or later.
 */
#pragma once
void wl_mail_say(const char *line);            /* to it */
void wl_mail_poll(void (*got)(const char *line));   /* what it said since the last time */
void wl_mail_stop(void);
