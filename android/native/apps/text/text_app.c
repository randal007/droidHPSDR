/*
 * text_app.c — see text_app.h. The squelch, snap and averages are those of OpenX6100's dialog_psk.c (Kris SP2KMO,
 * LGPL-2.1-or-later), with its measured numbers. GPL v3 or later.
 */
#include "text_app.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "app_tap.h"
#include "app_tx.h"
#include "apps.h"
#include "psk_spec.h"

digi_txq_t text_txq = DIGI_TXQ_INITIALIZER;
int text_hz = 1000;

static const text_mode *m;
static psk_spec_t spec;
static int spec_ok;
static float avg[PSK_SPEC_MAXBIN], lin[PSK_SPEC_MAXBIN];
static int avg_lines;
#define AVG_ALPHA 0.05f                        /* dialog_psk.c: an idle station at -12 dB is found within 5 Hz */
#define AVG_MIN 20
#define SQL_HYST 2.0f
#define SQL_ALPHA 0.2f
static int sql = 4, sql_open, sql_primed;
static float sql_lin = 1;
static int snap_wait;                          /* ticks until it snaps; 0 = it doesn't */
static int quiet, deaf;                        /* ticks since you tuned or sent; ticks our own signal is still coming out of the receiver */
static char last[160];
static int last_at;
static char rbuf[512], obuf[512];
static int rn, on;

int text_open(void) { return sql_open; }
int text_quiet(void) { return quiet * 100; }
float text_window_db(void) { return 10 * log10f(sql_lin + 1e-6f); }

/* ---- text out, a piece at a time ---- */

static void flush(char *b, int *n, const char *head) {
  if (!*n) return;
  b[*n] = 0;
  app_say("%s\t%s", head, b);
  *n = 0;
}
static void keep(char *b, int *n, const char *head, int c) {
  if (*n > (int)sizeof rbuf - 4) flush(b, n, head);
  if (c == '\n') { b[(*n)++] = '\\'; b[(*n)++] = 'n'; }
  else if (c == '\\') { b[(*n)++] = '\\'; b[(*n)++] = '\\'; }
  else if ((c >= 32 && c < 127) || (c >= 14 && c < 32 && *head == 'o')) b[(*n)++] = (char)c;     /* 14..31: signs of the phone's own, sent in Hell */
      /* the rest is a decoder's noise */
}

void text_rx(int c) {
  if (sql_open) text_rx_late(c);               /* noise */
}
void text_rx_late(int c) { if (!app_sending() && !deaf) keep(rbuf, &rn, "r", c); }     /* not our own signal */
int text_tx_get(void) {
  int c = digi_txq_get(&text_txq);
  if (c >= 0) keep(obuf, &on, "o", c);
  return c;
}

/* ---- the spectrum: squelch and snap ---- */

int text_snap(float hz, float range, float *found) {
  if (avg_lines < AVG_MIN) return 0;
  return psk_spec_snap(avg, psk_spec_bins(&spec), psk_spec_bin0_hz(&spec), psk_spec_df(&spec), hz, range, found);
}

static void on_line(const float *db, int n, void *x) {
  (void)x;
  float hz0 = psk_spec_bin0_hz(&spec), df = psk_spec_df(&spec);
  for (int i = 0; i < n; i++) lin[i] = powf(10, db[i] * 0.1f);
  float half = m->width() * 0.4f;              /* PSK31: 25 Hz, as there */
  float w = psk_spec_window_lin(lin, n, hz0, df, (float)text_hz, half < 25 ? 25 : half);
  sql_lin = sql_primed ? sql_lin + SQL_ALPHA * (w - sql_lin) : w;
  sql_primed = 1;
  float now = text_window_db();
  if (sql == 0) sql_open = 1;
  else if (!sql_open) sql_open = now > sql;
  else sql_open = now >= sql - SQL_HYST;
  for (int i = 0; i < n; i++) avg[i] = avg_lines ? avg[i] + AVG_ALPHA * (lin[i] - avg[i]) : lin[i];
  avg_lines++;
  if (m->line) m->line(lin, n, hz0, df);
}

static void afresh(int all) {                  /* all: the band or the sound changed, the averages too */
  if (all) {
    avg_lines = 0;
    sql_primed = 0;
    sql_open = sql == 0;
    if (spec_ok) psk_spec_reset(&spec);
  }
  m->tune(text_hz);
}

static void limits(int *lo, int *hi) { *lo = 200 + m->width() / 2 - 30; *hi = 2830 - m->width() / 2; }
void text_move(int hz) {
  int lo, hi;
  limits(&lo, &hi);
  text_hz = hz < lo ? lo : hz > hi ? hi : hz;
}

/* ---- the app ---- */

static void open_mode(const text_mode *mode) {
  m = mode;
  spec_ok = psk_spec_init(&spec, 12000) == 0;
  if (spec_ok) psk_spec_set_range(&spec, 100, 2950);
  digi_txq_abort(&text_txq);
  digi_txq_finish(&text_txq);
  rn = on = 0;
  last[0] = 0;
  snap_wait = 0;
  quiet = deaf = 0;
  m->open();
  text_move(text_hz);
  afresh(1);
}
static void text_close(void) {
  digi_txq_abort(&text_txq);
  digi_txq_finish(&text_txq);
  m->close();
  if (spec_ok) psk_spec_free(&spec);
  spec_ok = 0;
}

static void start_over(void) {
  snap_wait = 0;                               /* a tap's search would move us when the over has ended, away from who answers (code review) */
  if (m->set) m->set("snap", "0");
  int half = m->width() / 2;
  m->begin(text_hz);
  if (!app_send(text_hz - half, text_hz + half, 0)) {   /* can't be: one is still going */
    digi_txq_abort(&text_txq);
    digi_txq_finish(&text_txq);
    app_say("e\t%d", FTS_BUSY);
  }
}

static void unescape(char *s) {
  char *o = s;
  for (; *s; s++) {
    if (*s == '\\' && s[1]) { s++; *o++ = *s == 'n' ? '\n' : *s; }
    else *o++ = *s;
  }
  *o = 0;
}

static void text_cmd(int n, char **w) {
  if (!strcmp(w[0], "hz") && n >= 2) {
    if (digi_txq_running(&text_txq)) return;   /* an over stays where it is */
    text_move(atoi(w[1]));
    quiet = 0;
    snap_wait = !strcmp(w[2], "snap") ? 4 : 0;
    sql_primed = 0;
    if (m->set) m->set("snap", "0");          /* moved by hand: a tap's search that is still going on is over */
    m->tune(text_hz);
  } else if (!strcmp(w[0], "sql") && n >= 2) {
    int v = atoi(w[1]);
    sql = v < 0 ? 0 : v > 30 ? 30 : v;
  } else if (!strcmp(w[0], "send") && n >= 2) {
    unescape(w[1]);
    if (!w[1][0]) return;
    digi_txq_put_t r = digi_txq_put(&text_txq, w[1]);
    if (r == DIGI_TXQ_FULL) app_say("q\tfull");
    else if (r == DIGI_TXQ_STARTED) start_over();
  } else if (!strcmp(w[0], "stop")) {
    digi_txq_abort(&text_txq);
  } else if (!strcmp(w[0], "hold") && n >= 2) {
    digi_txq_hold(&text_txq, atoi(w[1]) != 0);
  } else if (!strcmp(w[0], "resync")) {
    afresh(1);
  } else if (!strcmp(w[0], "set") && n >= 3) {
    int any = !strcmp(w[1], "afc") || !strcmp(w[1], "usos") || !strcmp(w[1], "glyph") || !strcmp(w[1], "look");      /* not about what's going out: while it sends too */
    if (m->set && (any || !digi_txq_running(&text_txq)) && m->set(w[1], w[2])) { text_move(text_hz); m->tune(text_hz); }
  }
}

static void text_audio(const float *x, int n, double t0, int fresh) {
  (void)t0;
  if (fresh) afresh(1);
  if (app_sending()) return;
  if (spec_ok) psk_spec_process(&spec, x, (unsigned)n, on_line, NULL);
  m->audio(x, n);
}

static void text_tick(void) {
  int busy = app_sending();
  if (quiet < 1000000) quiet++;
  if (deaf) deaf--;
  if (snap_wait && !busy && avg_lines >= AVG_MIN && --snap_wait == 0) {
    float hz;
    if (text_snap((float)text_hz, 45, &hz)) { text_move((int)lroundf(hz)); m->tune(text_hz); }
    quiet = 0;
  }
  if (m->tick && !busy) m->tick();
  flush(rbuf, &rn, "r");
  flush(obuf, &on, "o");
  int quality = 0, lock = -1;
  float error = 0;
  m->state(&quality, &lock, &error);
  char s[160];
  snprintf(s, sizeof s, "s\t%d\t%d\t%.0f\t%d\t%d\t%d\t%.1f\t%d\t%d", !busy ? 0 : app_on_air() ? 2 : 1, text_hz, sql_primed ? text_window_db() : 0.f, sql_open,
           quality, lock, error, (int)digi_txq_pending(&text_txq), app_tap_muted());
  if (last_at < 100) last_at++;
  if (strcmp(s, last) && last_at >= 2) { app_say("%s", s); snprintf(last, sizeof last, "%s", s); last_at = 0; }
}

static int text_tx(float *x, int n) { return m->tx(x, n); }

static void text_tx_end(int why) {
  flush(obuf, &on, "o");
  deaf = 5;
  quiet = 0;
  if (why != FTS_DONE) digi_txq_abort(&text_txq);
  if (digi_txq_finish(&text_txq)) { start_over(); return; }   /* came in as it ended: one more */
  app_say("e\t%d", why);
  afresh(1);
}

#define APP(NAME, ID, MODE) \
  static void NAME##_open(void) { open_mode(&MODE); } \
  const droid_app app_##NAME = { ID, NAME##_open, text_close, text_cmd, text_audio, text_tick, text_tx, text_tx_end };
APP(psk, "psk", text_psk)
APP(rtty, "rtty", text_rtty)
APP(olivia, "oli", text_olivia)
APP(hell, "hell", text_hell)
