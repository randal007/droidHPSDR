/*
 * ft8_qso.h — an FT8 QSO: which message goes out next, from what was heard (WSJT-X's auto sequence). No radio, no
 * clock and no threads in here: ft8_tx.c calls it and does the transmitting. Tested by tools/ft8/build.sh --qso.
 *
 *   you call:   (they) CQ K1ABC FN42 → 1 K1ABC VE7XYZ CN89 → (they) -10 → 3 R-08 → (they) RR73 → 5 73
 *   you CQ:     6 CQ VE7XYZ CN89 → (they) VE7XYZ K1ABC FN42 → 2 -10 → (they) R-08 → 4 RR73 → 6 CQ again
 *
 * GPL v3 or later.
 */
#pragma once
#include <stdint.h>

/* the messages, WSJT-X's Tx1..Tx6, and a free text */
enum { QS_NONE, QS_CALL, QS_REPORT, QS_RREPORT, QS_RR73, QS_73, QS_CQ, QS_TEXT };

/* what a message says (ftq_parse) */
enum { QK_OTHER, QK_CQ, QK_GRID, QK_REPORT, QK_RREPORT, QK_ROGER, QK_73 };
typedef struct {
  char from[13], to[13];   /* "" = nobody known */
  int kind;                /* QK_* */
  int val;                 /* the report */
  char grid[5];
} ftq_msg;
/* me: a Fox's "K1ABC RR73; W9XYZ <KH1/KH7Z> -08" says one thing to each: the half meant for me, if either is.
 * 0 = nobody known sent it. */
int ftq_parse(const char *text, const char *me, ftq_msg *m);

/* what a call did (bits) */
enum { QE_LOG = 1, QE_STOP = 2, QE_PROGRESS = 4 };
/* why it stopped by itself */
enum { QSTOP_DONE = 1, QSTOP_NO_ANSWER };

typedef struct {
  char call[13], grid[7];
  int snr, have_snr;       /* the report given */
  int rcvd, have_rcvd;     /* the report got */
  int64_t began, ended;    /* UTC seconds */
} ftq_log;

typedef struct {
  /* set by the operator */
  char my[13], mygrid[5];
  int autoseq;             /* follow the answers; else the picked message is repeated */
  char cq_mod[5];          /* CQ DX, CQ POTA, CQ 290; "" none */
  int rrr;                 /* RRR instead of RR73 */
  int max_calls;           /* a station called this often without an answer is given up; 0 = only the watchdog ends it.
                            * Not 0 = the phone's full auto runs, or waits for a station */
  char never[200];         /* full auto: calls it doesn't answer, spaces between */
  int cq_seq;              /* CQ goes out in: 0 = :00/:30, 1 = :15/:45 (FT8; FT4, FT2: every other slot from :00, or the ones between) */
  double period;           /* s, a slot; 0 = FT8's 15 */
  /* now */
  int armed;               /* may go out ("Enable TX") */
  int step;                /* QS_* */
  int run;                 /* calling CQ: back to CQ after each QSO */
  int tx_seq;              /* 0 / 1 as cq_seq */
  ftq_log dx;              /* the QSO; dx.call "" = none */
  int dx_hz;               /* where they were heard last */
  int tries;               /* this message sent, with no answer */
  int hold;                /* you call them, but they're working someone: wait */
  int closing;             /* nothing more to send, but this many own slots more for what they may still say: a 73 or a
                            * repeated R-report after RR73, the answer to the last try of a report */
  int closing_why;         /* QSTOP_* when it runs out */
  int logged;
  char text[14];
  /* the last QSO: they may not have heard its end */
  ftq_log last;
  int last_step, last_again;
  /* callers in one slot: the strongest, until its answer has gone on the air */
  int64_t pick_slot;
  int pick_snr, committed;
  /* the over on the air (ftq_begin): who it's for, whatever is picked meanwhile */
  ftq_log over;
  int over_step, over_logged;
  /* results */
  ftq_log log;             /* QE_LOG: the QSO to write down */
  int stop;                /* QE_STOP: QSTOP_* */
} ftq;

/* which of the two halves the slot starting at slot (UTC s, or s of a minute; whole ones: FT4's 7.5 is 7) is in */
int ftq_half(const ftq *q, int64_t slot);
void ftq_cq(ftq *q, int64_t now);
/* call (or answer) the station that sent text in the slot starting at slot (UTC s); 0 = nobody to call in it */
int ftq_call(ftq *q, int64_t slot, int hz, int snr, const char *text, int64_t now);
int ftq_pick(ftq *q, int step);              /* this message next (Tx1..Tx6); 0 = there's nobody to send it to */
void ftq_free_text(ftq *q, const char *text);
void ftq_clear(ftq *q);                      /* nobody, nothing to send */

/* a decode, from the slot starting at slot */
int ftq_rx(ftq *q, int64_t slot, int hz, int snr, const char *text, int64_t now);
/* what's to go out in the next own slot: 1 = yes, in out (40 bytes). any: also while not armed (the screen's "next") */
int ftq_next(const ftq *q, char *out, int any);
/* the message goes on the air now, or takes the place of the one that had just begun */
void ftq_begin(ftq *q);
/* ... and has gone out whole */
int ftq_sent(ftq *q, int64_t now);
/* an own slot went by with nothing to send */
int ftq_idle(ftq *q);
