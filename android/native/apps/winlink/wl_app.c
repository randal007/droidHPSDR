/*
 * wl_app.c: the Winlink app's commands.
 *
 *   may 1 | 0      it may transmit, or not (any more: a link ends at once). Off when the app opens.
 *   width HZ       500, 2300 or 2750: what the next link will be
 *   abort          the link or the call ends now
 *   mail 1 | 0 TEXT   to the mail part (wl_mail.h): a JSON object, in pieces when it's long: 1 = more to come
 * and its lines:
 *   m 1 | m 0 WHY  the modem is there; it couldn't start
 *   e WHY          it couldn't send, or was stopped (app_tx.h's numbers): the link has been ended, and it may not send any more
 *   p JSON         what the mail part says
 *   v ...  l ...  a ...  g ...   the modem's own: how things are, five times a second; a signal began; an event; the points (bridge/src/lib.rs)
 *
 * GPL v3 or later.
 */
#include "wl_app.h"

#include <stdlib.h>
#include <string.h>

#include "wl_mail.h"
#include "wl_radio.h"
#include "bridge/droid_verity.h"

#define LONGEST (8u << 20)                     /* a message with its files, as text: Winlink takes 120 kB */
static char *order;                            /* the pieces so far */
static size_t order_n;
static void forget(void) { free(order); order = NULL; order_n = 0; }

static void mail(int more, const char *t) {
  size_t n = strlen(t);
  char *b = order_n + n < LONGEST ? realloc(order, order_n + n + 1) : NULL;
  if (!b) { forget(); return; }
  order = b;
  memcpy(order + order_n, t, n + 1);
  order_n += n;
  if (more) return;
  wl_mail_say(order);
  forget();
}
static void said(const char *line) { app_say_long("p\t", line); }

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
  else if (!strcmp(w[0], "mail")) mail(atoi(w[1]), w[2]);
}
static void close_(void) {
  wl_stop();                                   /* first: off the air */
  wl_mail_stop();
  forget();
}
static void tick(void) {
  static int round, was;
  char line[DV_LINE];
  wl_mail_poll(said);
  while (wl_news(line, sizeof line)) app_say("%s", line);
  int keyed = droid_wl_keyed();                 /* at once, for the PTT lamp */
  if ((++round % 2 == 0 || keyed != was) && wl_state(line, sizeof line)) app_say("%s", line);
  was = keyed;
  int why = wl_trouble();
  if (!why) return;
  wl_may_send(0);
  wl_abort();
  app_say("e\t%d", why);
}

const droid_app droid_winlink_app = { .id = "wl", .open = open_, .close = close_, .cmd = cmd, .tick = tick };
