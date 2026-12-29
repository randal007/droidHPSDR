/*
 * aprs_app.c: APRS packets over the air as VARA HF has them (500 Hz, no link), through Winlink's modem (../winlink/wl_radio.c).
 * What's in them is the phone's business: APRSdroid makes and reads them, AprsTnc.kt is the TNC it talks to and hands them on.
 *
 *   may 1 | 0      it may transmit, or not (any more: what waits is dropped). Off when the app opens.
 *   send ID HEX    a packet: an AX.25 frame. It goes when the channel is clear
 * and its lines:
 *   m 1 | m 0 WHY  the modem is there; it couldn't start
 *   k TIME SNR HEX a packet heard: KISS type and frame
 *   s ID 1 | 0     that one went out; it didn't
 *   q N            so many wait
 *   t 1 | 0        one is on the air, or not (any more)
 *   e WHY          it couldn't send, or was stopped (app_tx.h's numbers): it may not send any more, what waited is dropped
 *   v ...          how things are, as Winlink's (bridge/src/lib.rs)
 *
 * One packet at a time is with the modem, the others wait here: only here can they be dropped. One that still waits for a
 * clear channel is taken back from it; one that was cut off goes on in it to its end, silently, and the next has to wait for that.
 * GPL v3 or later.
 */
#include "aprs_app.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "droid_app.h"
#include "../common/app_tx.h"
#include "../winlink/wl_radio.h"
#include "../winlink/bridge/droid_verity.h"

#define MOST 8                                 /* more waiting than that: the band is busy, a new one is refused */
#define LONGEST 400                            /* bytes: 10 addresses, 256 of text */
#define OLD 180.0                              /* s: a position or message that waited this long isn't sent; APRSdroid sends again */

typedef struct { char id[24]; double at; int n; unsigned char x[LONGEST + 1]; } packet;
static packet waits[MOST];
static int count, may;
static int with_modem, theirs;                 /* the modem has one; it's the first here (or it was dropped) */
static int again;                              /* PTT or TUNE was in its way: once more after it */
static unsigned overs;                         /* on the air so often before it */

static double mono(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec + t.tv_nsec * 1e-9;
}

static void first_is(int went) {
  app_say("s\t%s\t%d", waits[0].id, went);
  droid_log("aprs: %s", went ? "sent a packet" : "a packet was not sent");
  memmove(waits, waits + 1, sizeof *waits * (size_t)--count);
  theirs = 0;
  app_say("q\t%d", count);
}
static void allow(int on) {
  may = on;
  if (on) { if (!with_modem) wl_may_send(1); return; }   /* else when the modem is done with the old one: tick() */
  wl_may_send(0);
  if (with_modem && wl_packet_back()) with_modem = 0;
  while (count) first_is(0);
}

static int unhex(const char *h, unsigned char *x, int most) {
  int n = 0;
  for (; h[0] && h[1]; h += 2) {
    char b[3] = { h[0], h[1], 0 }, *e;
    if (n == most) return -1;
    x[n++] = (unsigned char)strtol(b, &e, 16);
    if (*e) return -1;
  }
  return h[0] ? -1 : n;
}

static void send_(const char *id, const char *hex) {
  packet *p = &waits[count];
  if (!may || count == MOST) { app_say("s\t%s\t0", id); return; }
  p->x[0] = 0;                                 /* KISS: a data frame */
  int n = unhex(hex, p->x + 1, LONGEST);
  if (n < 0) { app_say("s\t%s\t0", id); return; }
  p->n = n + 1;
  p->at = mono();
  snprintf(p->id, sizeof p->id, "%s", id);
  count++;
  app_say("q\t%d", count);
}

static void open_(void) {
  char e[300] = "";
  count = may = with_modem = theirs = again = 0;
  if (wl_start(1, e, sizeof e)) app_say("m\t1");
  else app_say("m\t0\t%s", e);
}
static void cmd(int n, char **w) {
  (void)n;
  if (!strcmp(w[0], "may")) allow(atoi(w[1]) != 0);
  else if (!strcmp(w[0], "send")) send_(w[1], w[2]);
}
static void close_(void) {
  wl_stop();
  count = may = with_modem = theirs = again = 0;
}

static void tick(void) {
  static int round, was;
  char line[DV_LINE];
  int why = wl_trouble();
  if (why == FTS_BUSY && theirs) { again = 1; wl_may_send(1); }
  else if (why && !(why == FTS_ENDED && with_modem && !theirs)) {   /* that was one dropped here: Stop, then Allow at once */
    app_say("e\t%d", why);
    allow(0);
  }
  while (wl_news(line, sizeof line)) {
    if (line[0] == 'z') {
      if (theirs && !again) first_is(wl_overs() != overs);
      with_modem = theirs = again = 0;
      if (may) wl_may_send(1);
    }
    else if (line[0] == 'k') { app_say("%s", line); droid_log("aprs: heard a packet"); }
  }
  while (count && mono() - waits[0].at > OLD) {   /* also the one that waits in the modem, unless it's going out by now */
    if (theirs) { if (!wl_packet_back()) break; with_modem = 0; }
    first_is(0);
  }
  if (count && !with_modem && may) {
    overs = wl_overs();
    with_modem = theirs = wl_packet(waits[0].x, waits[0].n);
    if (!with_modem) first_is(0);
  }
  int keyed = droid_wl_keyed();
  if (keyed != was) app_say("t\t%d", keyed);
  if ((++round % 4 == 0 || keyed != was) && wl_state(line, sizeof line)) app_say("%s", line);
  was = keyed;
}

const droid_app droid_aprs_app = { .id = "aprs", .open = open_, .close = close_, .cmd = cmd, .tick = tick };
