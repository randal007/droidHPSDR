/* ft8_qso.c — see ft8_qso.h. GPL v3 or later, like the rest of droidHPSDR. */
#include "ft8_qso.h"

#include <ctype.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define TRIES 6            /* a report with no answer: 3 minutes of FT8, then give up */
#define LAST_FOR 180       /* s: the last QSO's end can be asked for again */

/* ---- what a message says ---- */

static int is_call(const char *w) {   /* a letter and a digit, and nothing a call hasn't: K1ABC, PJ4/K1ABC, not RR73 or a grid */
  int n = (int)strlen(w), al = 0, di = 0;
  if (n < 3 || n > 11 || !strcmp(w, "RR73")) return 0;
  for (const char *c = w; *c; c++) {
    if (isdigit((unsigned char)*c)) di++;
    else if (*c >= 'A' && *c <= 'Z') al++;
    else if (*c != '/') return 0;
  }
  if (n == 4 && isalpha((unsigned char)w[0]) && isalpha((unsigned char)w[1]) && isdigit((unsigned char)w[2]) && isdigit((unsigned char)w[3])) return 0;
  return al > 0 && di > 0;
}

static int is_grid(const char *w) {
  return strlen(w) == 4 && w[0] >= 'A' && w[0] <= 'R' && w[1] >= 'A' && w[1] <= 'R' && isdigit((unsigned char)w[2]) &&
         isdigit((unsigned char)w[3]) && strcmp(w, "RR73");
}

static int is_report(const char *w, int *v) {
  if ((w[0] != '-' && w[0] != '+') || !isdigit((unsigned char)w[1]) || strlen(w) > 3) return 0;
  if (w[2] && !isdigit((unsigned char)w[2])) return 0;
  *v = atoi(w);
  return 1;
}

static void word_kind(const char *w, const char *w2, ftq_msg *m) {
  m->kind = QK_OTHER;
  if (!w[0]) m->kind = QK_GRID;                      /* only the two calls: a call, without a grid */
  else if (is_grid(w)) { m->kind = QK_GRID; snprintf(m->grid, sizeof m->grid, "%s", w); }
  else if (is_report(w, &m->val)) m->kind = QK_REPORT;
  else if (w[0] == 'R' && is_report(w + 1, &m->val)) m->kind = QK_RREPORT;
  else if (!strcmp(w, "RRR") || !strcmp(w, "RR73")) m->kind = QK_ROGER;
  else if (!strcmp(w, "73")) m->kind = QK_73;
  else if (!strcmp(w, "R") && is_grid(w2)) snprintf(m->grid, sizeof m->grid, "%s", w2);   /* a contest's */
}

int ftq_parse(const char *text, const char *me, ftq_msg *m) {
  char w[6][16];
  int n = 0;
  memset(m, 0, sizeof *m);
  memset(w, 0, sizeof w);
  for (const char *p = text; *p && n < 6;) {
    while (*p == ' ') p++;
    int k = 0;
    while (*p && *p != ' ') {
      if (*p != '<' && *p != '>' && k < 15) w[n][k++] = *p;   /* <K1ABC>: a hashed call */
      p++;
    }
    if (k) n++;
  }
  if (n < 2) return 0;
  if (!strcmp(w[0], "CQ")) {
    int i = is_call(w[1]) ? 1 : n > 2 && is_call(w[2]) ? 2 : 0;
    if (!i) return 0;
    m->kind = QK_CQ;
    snprintf(m->from, sizeof m->from, "%.12s", w[i]);
    if (i + 1 < n && is_grid(w[i + 1])) snprintf(m->grid, sizeof m->grid, "%s", w[i + 1]);
    return 1;
  }
  if (n >= 5 && !strcmp(w[1], "RR73;")) {   /* a Fox: K1ABC RR73; W9XYZ <KH1/KH7Z> -08 */
    if (!is_call(w[3])) return 0;
    snprintf(m->from, sizeof m->from, "%.12s", w[3]);
    if (me[0] && !strcmp(w[0], me)) { snprintf(m->to, sizeof m->to, "%.12s", w[0]); m->kind = QK_ROGER; return 1; }
    snprintf(m->to, sizeof m->to, "%.12s", w[2]);
    word_kind(w[4], "", m);
    return 1;
  }
  if (!is_call(w[1])) return 0;
  snprintf(m->from, sizeof m->from, "%.12s", w[1]);
  if (is_call(w[0])) snprintf(m->to, sizeof m->to, "%.12s", w[0]);
  word_kind(w[2], w[3], m);
  return 1;
}

/* ---- the QSO ---- */

static void nobody(ftq *q) {
  memset(&q->dx, 0, sizeof q->dx);
  q->dx_hz = q->tries = q->hold = q->closing = q->logged = q->committed = 0;
  q->pick_slot = 0;
}

static void go(ftq *q, int step) {
  if (q->step != step) q->tries = 0;
  q->step = step;
  q->closing = 0;
  q->hold = 0;
}

int ftq_half(const ftq *q, int64_t slot) {
  double p = q->period > 0 ? q->period : 15;
  return (int)((int64_t)ceil((double)slot / p - 1e-6) & 1);
}

void ftq_clear(ftq *q) {
  nobody(q);
  q->armed = q->run = 0;
  q->step = QS_NONE;
}

void ftq_cq(ftq *q, int64_t now) {
  (void)now;
  nobody(q);
  go(q, QS_CQ);
  q->tries = 0;
  q->run = 1;
  q->armed = 1;
  q->tx_seq = q->cq_seq & 1;
}

/* their message to me: what answers it */
static int answer_to(int kind) {
  switch (kind) {
  case QK_REPORT: return QS_RREPORT;
  case QK_RREPORT: return QS_RR73;
  case QK_ROGER: case QK_73: return QS_73;
  default: return QS_REPORT;
  }
}

static void meet(ftq *q, const ftq_msg *m, int hz, int snr, int64_t now) {   /* a new QSO */
  nobody(q);
  snprintf(q->dx.call, sizeof q->dx.call, "%s", m->from);
  snprintf(q->dx.grid, sizeof q->dx.grid, "%s", m->grid);
  q->dx.snr = snr;
  q->dx.have_snr = 1;
  q->dx.began = now;
  q->dx_hz = hz;
  if (m->kind == QK_REPORT || m->kind == QK_RREPORT) { q->dx.rcvd = m->val; q->dx.have_rcvd = 1; }
}

int ftq_call(ftq *q, int64_t slot, int hz, int snr, const char *text, int64_t now) {
  ftq_msg m;
  if (!ftq_parse(text, q->my, &m) || !strcmp(m.from, q->my)) return 0;
  int tome = q->my[0] && !strcmp(m.to, q->my);
  if (strcmp(q->dx.call, m.from)) {
    if (tome && q->last.call[0] && !strcmp(q->last.call, m.from) && now - q->last.ended < LAST_FOR && m.kind != QK_GRID) {
      nobody(q);            /* the end of the last one again */
      q->dx = q->last;
      q->logged = 1;
    } else {
      meet(q, &m, hz, snr, now);
    }
  } else if (tome && (m.kind == QK_REPORT || m.kind == QK_RREPORT)) {
    q->dx.rcvd = m.val;
    q->dx.have_rcvd = 1;
  }
  q->dx_hz = hz;
  go(q, tome ? answer_to(m.kind) : QS_CALL);
  q->tries = 0;
  q->run = 0;
  q->armed = 1;
  q->tx_seq = 1 - ftq_half(q, slot);
  return 1;
}

int ftq_pick(ftq *q, int step) {
  if (step == QS_CQ) {
    int armed = q->armed;
    ftq_cq(q, 0);
    q->armed = armed;
    return 1;
  }
  if (step < QS_CALL || step > QS_73 || !q->dx.call[0]) return 0;
  go(q, step);
  q->tries = 0;
  return 1;
}

void ftq_free_text(ftq *q, const char *text) {
  snprintf(q->text, sizeof q->text, "%s", text);
  go(q, QS_TEXT);
  q->tries = 0;
  q->run = 0;
}

/* the QSO's end: written down once */
static int log_it(ftq *q, int64_t now) {
  if (q->logged || !q->dx.call[0]) return 0;
  q->logged = 1;
  q->dx.ended = now;
  q->log = q->dx;
  return QE_LOG;
}

static int over(ftq *q, int why) {   /* this QSO is over: back to CQ, or stop */
  if (q->dx.call[0] && q->logged) {
    if (strcmp(q->last.call, q->dx.call)) q->last_again = 0;
    q->last = q->dx;
    q->last_step = q->step;
  }
  nobody(q);
  if (q->run) {
    go(q, QS_CQ);
    q->tx_seq = q->cq_seq & 1;
    return QE_PROGRESS;
  }
  q->step = QS_NONE;
  q->armed = 0;
  q->stop = why;
  return QE_STOP;
}

/* one of the calls full auto leaves alone (PJ4/K1ABC is K1ABC too) */
static int is_never(const ftq *q, const char *call) {
  char a[16], b[sizeof q->never + 2];
  char *sa;
  if (!q->never[0]) return 0;
  snprintf(b, sizeof b, " %s ", q->never);
  snprintf(a, sizeof a, "%s", call);
  char w[20];
  snprintf(w, sizeof w, " %s ", call);
  if (strstr(b, w)) return 1;
  for (char *p = strtok_r(a, "/", &sa); p; p = strtok_r(NULL, "/", &sa)) {
    snprintf(w, sizeof w, " %s ", p);
    if (strstr(b, w)) return 1;
  }
  return 0;
}

int ftq_rx(ftq *q, int64_t slot, int hz, int snr, const char *text, int64_t now) {
  ftq_msg m;
  if (!q->my[0] || !ftq_parse(text, q->my, &m) || !strcmp(m.from, q->my)) return 0;
  int mine = q->dx.call[0] && !strcmp(m.from, q->dx.call);
  if (mine) {
    q->dx_hz = hz;
    if (m.grid[0]) snprintf(q->dx.grid, sizeof q->dx.grid, "%s", m.grid);
  }
  if (strcmp(m.to, q->my)) {
    /* you call them and they answer someone else: wait till that's over (WSJT-X stops there) */
    if (mine && q->step == QS_CALL && q->autoseq) q->hold = m.to[0] && m.kind != QK_ROGER && m.kind != QK_73;
    return 0;
  }
  if (mine) {
    /* only what the answers can be of use to: also with TX off, so "next" is right when it's switched on */
    if (m.kind == QK_REPORT || m.kind == QK_RREPORT) { q->dx.rcvd = m.val; q->dx.have_rcvd = 1; }
    if (!q->autoseq || m.kind == QK_OTHER || q->step == QS_TEXT || q->step == QS_NONE) return QE_PROGRESS;
    if (m.kind == QK_73 && q->step != QS_RREPORT) {   /* after R-report a plain 73 rogers it, as RR73 does */
      if (q->step != QS_RR73 && q->step != QS_73) return QE_PROGRESS;   /* a 73 too early: they gave up, or it's for the last one */
      return QE_PROGRESS | log_it(q, now) | over(q, QSTOP_DONE);
    }
    int step = answer_to(m.kind);
    if (m.kind == QK_ROGER && q->step != QS_RREPORT && q->step != QS_73 && q->step != QS_RR73) return QE_PROGRESS;   /* roger of nothing sent yet */
    if (q->step == step) q->tries = 0;   /* they ask again */
    go(q, step);
    return QE_PROGRESS | (step == QS_73 ? log_it(q, now) : 0);
  }
  if (!q->autoseq || !q->run || !q->armed || is_never(q, m.from)) return 0;
  /* someone answers the CQ. Several in one slot: the strongest, until its answer has gone on the air */
  int better = q->step != QS_CQ && q->pick_slot == slot && !q->committed && snr > q->pick_snr;
  if (q->step != QS_CQ && !better) return 0;
  if (m.kind != QK_GRID && m.kind != QK_REPORT) {
    /* the last QSO's end wasn't heard: say it again, twice at most (or two programs could go on for ever) */
    if (q->step != QS_CQ || strcmp(q->last.call, m.from) || now - q->last.ended > LAST_FOR || q->last_again >= 2) return 0;
    if (m.kind != QK_RREPORT && (m.kind != QK_ROGER || q->last_step != QS_73)) return 0;
    int again = q->last_again + 1;
    nobody(q);
    q->dx = q->last;
    q->logged = 1;
    q->last_again = again;
    go(q, answer_to(m.kind));
  } else {
    meet(q, &m, hz, snr, now);
    go(q, answer_to(m.kind));
    q->tries = 0;
  }
  q->dx_hz = hz;
  q->tx_seq = 1 - ftq_half(q, slot);
  q->pick_slot = slot;
  q->pick_snr = snr;
  return QE_PROGRESS;
}

int ftq_next(const ftq *q, char *out, int any) {
  const char *d = q->dx.call, *m = q->my;
  int r = q->dx.snr < -30 ? -30 : q->dx.snr > 49 ? 49 : q->dx.snr;
  out[0] = 0;
  if (!m[0] || (!any && (!q->armed || q->hold || q->closing))) return 0;
  switch (q->step) {
  case QS_CALL: snprintf(out, 40, "%s %s%s%s", d, m, q->mygrid[0] ? " " : "", q->mygrid); break;
  case QS_REPORT: snprintf(out, 40, "%s %s %+03d", d, m, r); break;
  case QS_RREPORT: snprintf(out, 40, "%s %s R%+03d", d, m, r); break;
  case QS_RR73: snprintf(out, 40, "%s %s %s", d, m, q->rrr ? "RRR" : "RR73"); break;
  case QS_73: snprintf(out, 40, "%s %s 73", d, m); break;
  case QS_CQ: snprintf(out, 40, "CQ %s%s%s%s%s", q->cq_mod, q->cq_mod[0] ? " " : "", m, q->mygrid[0] ? " " : "", q->mygrid); break;
  case QS_TEXT: snprintf(out, 40, "%s", q->text); break;
  default: return 0;
  }
  return out[0] != 0;
}

void ftq_begin(ftq *q) {
  q->over = q->dx;
  q->over_step = q->step;
  q->over_logged = q->logged;
  q->committed = 1;
}

int ftq_sent(ftq *q, int64_t now) {
  int step = q->over_step;
  if (strcmp(q->over.call, q->dx.call)) {
    /* CQ or someone else was picked while it went out: the QSO that RR73 or 73 ended is still one */
    if ((step != QS_RR73 && step != QS_73) || !q->over.call[0] || q->over_logged) return 0;
    if (!strcmp(q->last.call, q->over.call) && q->last.began == q->over.began) return 0;   /* their 73 came meanwhile: it's logged */
    q->over_logged = 1;
    q->over.ended = now;
    q->log = q->last = q->over;
    q->last_step = step;
    q->last_again = 0;
    return QE_LOG;
  }
  if (step != q->step) return step == QS_RR73 || step == QS_73 ? log_it(q, now) : 0;   /* another message was picked for them */
  q->tries++;
  switch (step) {
  case QS_REPORT: case QS_RREPORT:
    if (q->autoseq && q->tries >= TRIES) { q->closing = 1; q->closing_why = QSTOP_NO_ANSWER; }   /* the last one may still be answered */
    return 0;
  case QS_RR73: {
    int e = log_it(q, now);
    if (!q->autoseq) return e;
    if (q->run) return e | over(q, QSTOP_DONE);
    q->closing = 2;
    q->closing_why = QSTOP_DONE;
    return e;
  }
  case QS_73: { int e = log_it(q, now); return e | over(q, QSTOP_DONE); }
  case QS_TEXT: {   /* "TNX BOB 73 GL" in the place of 73 ends a QSO too */
    int e = q->dx.have_rcvd ? log_it(q, now) : 0;
    return e | over(q, QSTOP_DONE);
  }
  case QS_CALL:
    if (q->autoseq && q->max_calls && q->tries >= q->max_calls) { q->closing = 1; q->closing_why = QSTOP_NO_ANSWER; }   /* the last one may still be answered */
    return 0;
  default: return 0;
  }
}

int ftq_idle(ftq *q) {
  if (!q->closing) return 0;
  return --q->closing == 0 ? over(q, q->closing_why) : 0;
}
