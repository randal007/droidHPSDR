/*
 * tray.h — the server's icon in the desktop's tray (remote section 8e): tray.c.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#pragma once

int tray_init(int page_port);   /* 0 = the icon is offered; -1 = no session bus (no icon, nothing else changes) */
int tray_fd(void);              /* to wait on; -1 none */
void tray_io(void);             /* each pass of the main loop */
int tray_opened(void);          /* times the page was opened from the icon */
void tray_quit(void);
