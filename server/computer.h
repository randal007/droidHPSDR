/*
 * computer.h — start by itself, stay awake (remote section 8c): computer.c.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#pragma once
#include <stddef.h>

extern int computer_stay_awake;                /* server.conf stay_awake (default 1) */
void computer_init(const char *config_home);   /* $XDG_CONFIG_HOME (~/.config) */
int computer_autostart(void);                  /* -1 not installed, 0 off, 1 on (from the next login) */
int computer_set_autostart(int on, char *err, size_t n);   /* 0 = done */
int computer_tick(int phone_connected);        /* often; -1 when the hold just failed (say so once) */
int computer_awake_held(void);
void computer_quit(void);
