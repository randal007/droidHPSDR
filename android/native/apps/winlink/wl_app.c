/*
 * wl_app.c: the Winlink app's commands.
 *
 *   may 1 | 0      it may transmit, or not (any more: a link ends at once). Off when the app opens.
 *   width HZ       500, 2300 or 2750: what the next link will be
 *   abort          the link or the call ends now
 * and its lines:
 *   m 1 | m 0 WHY  the modem is there; it couldn't start
 *   e WHY          it couldn't send, or was stopped (app_tx.h's numbers): the link has been ended, and it may not send any more
 *
 * GPL v3 or later.
 */
#include "wl_app.h"

#include <stdlib.h>
#include <string.h>

#include "wl_radio.h"

static void open_(void) {
  char e[300] = "";
  if (wl_start(e, sizeof e)) app_say("m\t1");
  else app_say("m\t0\t%s", e);
}
static void cmd(int n, char **w) {
  (void)n;
  if (!strcmp(w[0], "may")) {
    int on = atoi(w[1]);
    wl_may_send(on);
    if (!on) wl_abort();
  } else if (!strcmp(w[0], "width")) wl_width(atoi(w[1]));
  else if (!strcmp(w[0], "abort")) wl_abort();
}
static void tick(void) {
  int why = wl_trouble();
  if (!why) return;
  wl_may_send(0);
  wl_abort();
  app_say("e\t%d", why);
}

const droid_app droid_winlink_app = { .id = "wl", .open = open_, .close = wl_stop, .cmd = cmd, .tick = tick };
