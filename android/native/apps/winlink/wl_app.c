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

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "droid_app.h"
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
  if (wl_start(0, e, sizeof e)) app_say("m\t1");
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
/* What the modem did, into the log as well (the server's journal, the phone's logcat): why a call paused, what was
 * heard, when the channel was busy. Its activity lines, the bursts heard from the other station, and the state line's
 * link state and BUSY when they change, with the level heard. */
static void journal(const char *l) {
  if (!strncmp(l, "a\t", 2)) {               /* a, time, kind, text */
    const char *t = strchr(l + 2, '\t');
    const char *x = t ? strchr(t + 1, '\t') : NULL;
    droid_log("winlink: %s", x ? x + 1 : l + 2);
  } else if (!strncmp(l, "l\t", 2)) {        /* l, time, sent, light, secs, red */
    double t, secs;
    int tx, red;
    char light[16];
    if (sscanf(l, "l\t%lf\t%d\t%15s\t%lf\t%d", &t, &tx, light, &secs, &red) == 5 && !tx)
      droid_log("winlink: heard %s%s, %.1f s", light, red ? " (red)" : "", secs);
  } else if (!strncmp(l, "v\t", 2)) {        /* v, time, state, with, PTT, BUSY, ... the level and the floor 16th and 17th */
    static char last[64];
    char f[20][48] = { { 0 } };
    int n = 0;
    for (const char *p = l; n < 20; n++) {
      const char *e = strchr(p, '\t');
      size_t k = e ? (size_t)(e - p) : strlen(p);
      snprintf(f[n], sizeof f[n], "%.*s", (int)(k < sizeof f[n] ? k : sizeof f[n] - 1), p);
      if (!e) { n++; break; }
      p = e + 1;
    }
    if (n < 6) return;
    char now[64];
    snprintf(now, sizeof now, "%s %s busy %s", f[2], f[3], f[5]);
    if (strcmp(now, last)) {
      snprintf(last, sizeof last, "%s", now);
      droid_log("winlink: %s %s, BUSY %s, level %s dB, floor %s dB", f[2], f[3], f[5][0] == '1' ? "on" : "off", n > 16 ? f[16] : "?", n > 17 ? f[17] : "?");
    }
  }
}

static void tick(void) {
  static int round, was;
  char line[DV_LINE];
  wl_mail_poll(said);
  while (wl_news(line, sizeof line)) { journal(line); app_say("%s", line); }
  int keyed = droid_wl_keyed();                 /* at once, for the PTT lamp */
  if ((++round % 2 == 0 || keyed != was) && wl_state(line, sizeof line)) { journal(line); app_say("%s", line); }
  was = keyed;
  int why = wl_trouble();
  if (!why) return;
  wl_may_send(0);
  wl_abort();
  app_say("e\t%d", why);
}

const droid_app droid_winlink_app = { .id = "wl", .open = open_, .close = close_, .cmd = cmd, .tick = tick };
