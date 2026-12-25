/* qso_test.c — the FT8 QSO logic (ft8_qso.c), the messages it packs and the sound it makes (ft8_tx.c's), on the PC:
 * tools/ft8/build.sh --qso. GPL v3 or later. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ft8_qso.h"
#include "ft8_tx.h"

static int good, bad;
static void ck(int ok, const char *name, const char *info) { ok ? good++ : bad++; printf("%s %s   [%s]\n", ok ? "PASS" : "FAIL", name, info); }
static ftq q;
static char t[40];
static const char *nx(void) { return ftq_next(&q, t, 0) ? t : "-"; }
static void is(const char *want, const char *name) { ck(!strcmp(nx(), want), name, nx()); }
static void start(const char *my, int autoseq) {
  memset(&q, 0, sizeof q);
  snprintf(q.my, sizeof q.my, "%s", my);
  strcpy(q.mygrid, "CN89");
  q.autoseq = autoseq;
}
/* time: slot n starts at n*15 */
static int rx(int n, int snr, const char *m) { return ftq_rx(&q, n * 15, 1200, snr, m, n * 15 + 13); }
static int sent(int n) { ftq_begin(&q); return ftq_sent(&q, n * 15 + 13); }

typedef struct { char text[40]; int snr; float dt, hz; int n; } found;
static void on(void *c, const ft8d_msg *m) { found *f = c; if (!f->n++) { strcpy(f->text, m->text); f->snr = m->snr; f->dt = m->dt; f->hz = m->freq; } }
/* the message as sound, from sample `from` on, with another one's tones up to `swap`; decoded again */
static found air(int mode, const char *msg, double hz, long from, const char *first, long swap) {
  static int16_t w[FT8D_SLOT_SAMPLES];
  uint8_t a[FT8D_MAX_SYMBOLS], b[FT8D_MAX_SYMBOLS];
  const ft8d_mode *M = &ft8d_modes[mode];
  const long at = lround(M->start * FT8D_RATE);
  found f = { 0 };
  if (!ft8d_encode(mode, msg, a)) return f;
  if (!first || !ft8d_encode(mode, first, b)) memcpy(b, a, sizeof b);
  double ph = 0, acc = 0;
  srand(7);
  for (int i = 0; i < M->samples; i++) w[i] = (int16_t)(30.0 * ((rand() % 2001) - 1000) / 577.0);
  for (long n = from; n < ft8_tx_len(mode); n++) {   /* 48 to 12 kHz: the mean of 4 is enough for a tone at 1500 */
    acc += ft8_tx_sample(mode, n < swap ? b : a, hz, n, &ph);
    if (n % 4 == 3) { if (at + n / 4 < M->samples) w[at + n / 4] += (int16_t)(acc * 10); acc = 0; }   /* -5 dB or so */
  }
  ft8d_opts o;
  ft8d_opts_default(&o);
  o.mode = mode;
  ft8d_decode_slot(w, M->samples, &o, on, &f);
  return f;
}

int main(void) {
  char in[160];
  /* you call someone */
  start("VE7XYZ", 1);
  ck(ftq_call(&q, 30, 900, -7, "CQ K1ABC FN42", 40) == 1 && q.tx_seq == 1, "call a CQ: TX in the other half", "");
  is("K1ABC VE7XYZ CN89", "...the first message has your grid");
  sent(3); is("K1ABC VE7XYZ CN89", "...again until answered");
  rx(4, -9, "VE7XYZ K1ABC -12"); is("K1ABC VE7XYZ R-07", "a report: R and the first report heard");
  sent(5); int e = rx(6, -9, "VE7XYZ K1ABC RR73"); is("K1ABC VE7XYZ 73", "RR73: 73");
  ck((e & QE_LOG) && !strcmp(q.log.call, "K1ABC") && !strcmp(q.log.grid, "FN42") && q.log.rcvd == -12 && q.log.snr == -7 && q.log.began == 40, "...and it's logged", q.log.call);
  e = sent(7); ck((e & QE_STOP) && !(e & QE_LOG) && !q.armed && q.stop == QSTOP_DONE, "...73 sent: done, TX off, logged once", nx());
  ck(rx(8, -9, "VE7XYZ K1ABC RR73") == 0 && !q.armed, "...what comes later starts nothing", nx());
  /* they answer someone else first */
  ftq_call(&q, 0, 900, 3, "CQ DX K1ABC FN42", 10); sent(1);
  rx(2, 3, "W9ZZZ K1ABC -05"); is("-", "they answer someone else: wait");
  rx(4, 3, "W9ZZZ K1ABC RR73"); is("K1ABC VE7XYZ CN89", "...till that's over");
  rx(6, 3, "VE7XYZ K1ABC +02"); is("K1ABC VE7XYZ R+03", "...a report with a plus");
  for (int i = 0; i < 5; i++) sent(7 + 2 * i);
  ck(q.armed, "a report 5 times without an answer: still on", nx()); e = sent(17);
  ftq w = q; ck(!e && w.armed, "...the 6th: nothing more goes out, but their answer to it still counts", nx()); rx(18, 3, "VE7XYZ K1ABC RR73"); is("K1ABC VE7XYZ 73", "...if it comes: 73");
  q = w; is("-", "...else nothing"); e = ftq_idle(&q);
  ck((e & QE_STOP) && q.stop == QSTOP_NO_ANSWER && !q.armed && !q.logged, "...given up a slot later, not logged", nx());
  /* full auto: a station is given up after so many calls */
  start("VE7XYZ", 1); q.max_calls = 3; ftq_call(&q, 0, 900, 3, "CQ K1ABC FN42", 10); sent(1); sent(3); ck(q.armed && !q.closing, "full auto, 2 calls of 3: goes on", nx());
  sent(5); is("-", "...the 3rd: no more calls"); w = q; rx(6, 3, "VE7XYZ K1ABC +02"); is("K1ABC VE7XYZ R+03", "...an answer to it still counts"); q = w; e = ftq_idle(&q);
  ck((e & QE_STOP) && q.stop == QSTOP_NO_ANSWER && !q.armed, "...none: given up a slot later", nx()); q.max_calls = 0; ftq_call(&q, 0, 900, 3, "CQ K1ABC FN42", 10); for (int i = 0; i < 9; i++) sent(1 + 2 * i);
  ck(q.armed && !q.closing, "...without a limit it goes on", nx());
  start("VE7XYZ", 1); for (int i = 0; i < 100; i++) sprintf(q.never + strlen(q.never), "W%dXYZ ", 100 + i); strcat(q.never, "K1ABC"); ftq_cq(&q, 0); sent(0); rx(1, 3, "VE7XYZ PJ4/K1ABC"); is("CQ VE7XYZ CN89", "a station never to call answers the CQ: not worked");
  rx(1, -9, "VE7XYZ K1AB FN42"); is("K1AB VE7XYZ -09", "...another one is"); q.never[0] = 0;
  /* you call CQ */
  start("VE7XYZ", 1); q.cq_seq = 1; ftq_cq(&q, 0); is("CQ VE7XYZ CN89", "CQ"); ck(q.tx_seq == 1, "...in the half you chose", "");
  strcpy(q.cq_mod, "DX"); is("CQ DX VE7XYZ CN89", "CQ DX"); q.cq_mod[0] = 0;
  sent(1); rx(2, -15, "VE7XYZ K1ABC FN42"); is("K1ABC VE7XYZ -15", "an answer: their report");
  rx(2, -3, "VE7XYZ W9ZZZ EN52"); is("W9ZZZ VE7XYZ -03", "...a stronger one in the same slot: that one");
  rx(2, -8, "VE7XYZ N0AAA EN10"); is("W9ZZZ VE7XYZ -03", "...a weaker one: not");
  ftq_begin(&q); rx(2, 9, "VE7XYZ N0BBB EN10"); is("W9ZZZ VE7XYZ -03", "...on the air already: nobody else");
  sent(3); rx(4, -3, "VE7XYZ W9ZZZ R-10"); is("W9ZZZ VE7XYZ RR73", "R-report: RR73"); q.rrr = 1; is("W9ZZZ VE7XYZ RRR", "...or RRR"); q.rrr = 0;
  e = sent(5); is("CQ VE7XYZ CN89", "RR73 sent: CQ again"); ck((e & QE_LOG) && q.log.rcvd == -10 && q.log.snr == -3 && !(e & QE_STOP), "...and logged", q.log.call);
  rx(6, -3, "VE7XYZ W9ZZZ R-10"); is("W9ZZZ VE7XYZ RR73", "they missed it: RR73 again"); e = sent(7); ck(!(e & QE_LOG), "...not logged twice", nx());
  rx(8, -3, "VE7XYZ W9ZZZ 73"); is("CQ VE7XYZ CN89", "their 73: CQ goes on");
  rx(8, -3, "VE7XYZ W9ZZZ R-10"); sent(9); rx(10, -3, "VE7XYZ W9ZZZ R-10"); is("CQ VE7XYZ CN89", "...asked a third time: enough");
  rx(12, -20, "VE7XYZ K1ABC -18"); is("K1ABC VE7XYZ R-20", "an answer that starts with a report");
  sent(13); e = rx(14, -20, "VE7XYZ K1ABC RR73"); ck(e & QE_LOG, "...RR73: logged", nx()); sent(15); is("CQ VE7XYZ CN89", "...73 sent: CQ");
  rx(16, -20, "VE7XYZ K1ABC RR73"); is("K1ABC VE7XYZ 73", "...they missed the 73: once more");
  /* RR73 when you had called them: wait for a repeat, then done */
  start("VE7XYZ", 1); ftq_call(&q, 0, 900, 3, "VE7XYZ K1ABC R-05", 10); is("K1ABC VE7XYZ RR73", "tap an R-report to you: RR73");
  e = sent(1); ck((e & QE_LOG) && q.armed, "...logged", ""); is("-", "...then quiet"); ftq_idle(&q); rx(4, 3, "VE7XYZ K1ABC R-05"); is("K1ABC VE7XYZ RR73", "...unless they ask again");
  sent(5); ftq_idle(&q); e = ftq_idle(&q); ck((e & QE_STOP) && !q.armed, "...and done", "");
  /* what's picked while an over goes out (code review) */
  start("VE7XYZ", 1); ftq_call(&q, 0, 900, 3, "VE7XYZ K1ABC R-05", 10); ftq_begin(&q); ftq_cq(&q, 0); e = ftq_sent(&q, 28);
  ck((e & QE_LOG) && !strcmp(q.log.call, "K1ABC") && q.step == QS_CQ && q.armed, "CQ pressed while RR73 goes out: the QSO is logged", q.log.call);
  start("VE7XYZ", 1); ftq_call(&q, 0, 900, 3, "VE7XYZ K1ABC R-05", 10); ftq_begin(&q); ftq_call(&q, 0, 900, 3, "VE7XYZ W9ZZZ R-07", 10); e = ftq_sent(&q, 28);
  ck((e & QE_LOG) && !strcmp(q.log.call, "K1ABC") && !q.logged && q.tries == 0, "...someone else at the same step: the one it was sent to, only", q.log.call);
  e = sent(3); ck((e & QE_LOG) && !strcmp(q.log.call, "W9ZZZ"), "...the other after its own RR73", q.log.call);
  start("VE7XYZ", 1); ftq_cq(&q, 0); rx(2, 3, "VE7XYZ K1ABC FN42"); sent(3); rx(4, 3, "VE7XYZ K1ABC R-05"); ftq_begin(&q); e = rx(4, 3, "VE7XYZ K1ABC 73"); int e2 = ftq_sent(&q, 88);
  ck((e & QE_LOG) && !(e2 & QE_LOG), "their 73 while RR73 goes out: logged once", "");
  start("VE7XYZ", 1); ftq_call(&q, 0, 900, 3, "VE7XYZ K1ABC -05", 10); sent(1); e = rx(2, 3, "VE7XYZ K1ABC 73"); is("K1ABC VE7XYZ 73", "a plain 73 after R-report: 73"); ck(e & QE_LOG, "...and logged", "");
  /* without Auto */
  start("VE7XYZ", 0); ftq_call(&q, 0, 900, 3, "CQ K1ABC FN42", 10); rx(2, 3, "VE7XYZ K1ABC -05"); is("K1ABC VE7XYZ CN89", "Auto off: the message stays");
  ftq_pick(&q, QS_RREPORT); is("K1ABC VE7XYZ R+03", "...until you pick another"); ck(q.dx.rcvd == -5, "...their report is kept", "");
  e = (ftq_pick(&q, QS_73), sent(5)); ck((e & QE_LOG) && (e & QE_STOP), "...73 ends and logs it", "");
  start("VE7XYZ", 1); ck(!ftq_pick(&q, QS_REPORT) && ftq_pick(&q, QS_CQ) && !q.armed, "nobody to send a report to; picking a message doesn't transmit", "");
  ftq_free_text(&q, "TNX 73 GL"); q.armed = 1; is("TNX 73 GL", "free text"); e = sent(1); ck(e & QE_STOP, "...goes out once", nx());
  /* a Fox, hashed calls, nobody */
  start("VE7XYZ", 1); ftq_call(&q, 0, 900, 3, "CQ KH1/KH7Z", 10); is("KH1/KH7Z VE7XYZ CN89", "a long call");
  rx(2, 3, "K1ABC RR73; VE7XYZ <KH1/KH7Z> -08"); is("KH1/KH7Z VE7XYZ R+03", "a Fox's report"); e = rx(4, 3, "VE7XYZ RR73; W9ZZZ <KH1/KH7Z> -08"); ck(e & QE_LOG, "...and its RR73", nx());
  start("VE7XYZ", 1); ftq_cq(&q, 0); rx(2, 3, "VE7XYZ <...> -08"); is("CQ VE7XYZ CN89", "someone unknown: not answered");
  rx(2, 3, "TNX BOB 73 GL"); rx(2, 3, "CQ VE7XYZ CN89"); rx(2, 3, "W9ZZZ K1ABC FN42"); rx(2, 3, "VE7XYZ K1ABC 73"); is("CQ VE7XYZ CN89", "nor what isn't an answer");
  start("", 1); ftq_cq(&q, 0); is("-", "no callsign: nothing goes out");
  ftq_msg m; ck(!ftq_parse("", "", &m) && !ftq_parse("CQ", "", &m) && !ftq_parse("73", "", &m), "short ones", "");

  /* every message it can make is packed as it's written */
  start("VE7XYZ", 1);
  static const char *DX[] = { "K1ABC", "PJ4/K1ABC", "7K1ABC", "3DA0RU", "W9ZZZ/P", "LZ100XX" };
  for (int d = 0; d < 6; d++) {
    int all = 1;
    strcpy(in, "");
    for (int s = QS_CALL; s <= QS_73; s++) {
      strcpy(q.dx.call, DX[d]); q.dx.snr = s == QS_REPORT ? -24 : 12; q.step = s; q.armed = 1;
      uint8_t tones[FT8D_MAX_SYMBOLS];
      if (!ftq_next(&q, t, 0) || !ft8d_encode(FT8D_FT8, t, tones)) { all = 0; strcat(in, t); strcat(in, "; "); }
    }
    ck(all, DX[d], in);
  }
  uint8_t to[FT8D_MAX_SYMBOLS];
  int ok = 1; for (int r = -30; r <= 49; r++) { q.step = QS_RREPORT; q.dx.snr = r; strcpy(q.dx.call, "K1ABC"); ftq_next(&q, t, 0); if (!ft8d_encode(FT8D_FT8, t, to)) { ok = 0; strcpy(in, t); break; } }
  ck(ok, "every report from -30 to +49", ok ? "" : in);
  ck(ft8d_encode(FT8D_FT8, "CQ DX VE7XYZ CN89", to) && ft8d_encode(FT8D_FT8, "CQ POTA VE7XYZ CN89", to) && ft8d_encode(FT8D_FT8, "CQ 290 VE7XYZ CN89", to) && ft8d_encode(FT8D_FT8, "CQ VE7XYZ", to), "CQs", "");
  ck(ft8d_encode(FT8D_FT8, "TNX 73 GL", to) && !ft8d_encode(FT8D_FT8, "THIS IS FAR TOO LONG", to) && !ft8d_encode(FT8D_FT8, "", to) && !ft8d_encode(FT8D_FT8, "K1ABC VE7XYZ ZZ99", to), "free text: 13 characters, else refused", "");

  /* the sound, decoded */
  found f = air(FT8D_FT8, "K1ABC VE7XYZ R-11", 1500, 0, NULL, 0);
  snprintf(in, sizeof in, "%s  %d dB dt %.2f %.1f Hz, %d", f.text, f.snr, f.dt, f.hz, f.n);
  ck(!strcmp(f.text, "K1ABC VE7XYZ R-11") && fabsf(f.hz - 1500) < 1.5 && fabsf(f.dt) < 0.05 && f.n == 1, "the tones decode: text, frequency, time", in);
  f = air(FT8D_FT8, "CQ VE7XYZ CN89", 2731, 0, NULL, 0); snprintf(in, sizeof in, "%s %.1f", f.text, f.hz); ck(!strcmp(f.text, "CQ VE7XYZ CN89") && fabsf(f.hz - 2731) < 1.5, "...at another frequency", in);
  f = air(FT8D_FT8, "K1ABC VE7XYZ RR73", 1500, 2 * 48000L, NULL, 0); snprintf(in, sizeof in, "%s %d dB dt %.2f", f.text, f.snr, f.dt); ck(!strcmp(f.text, "K1ABC VE7XYZ RR73"), "...begun 2 s late", in);
  f = air(FT8D_FT8, "K1ABC VE7XYZ RR73", 1500, 0, "K1ABC VE7XYZ R-11", 2 * 48000L); snprintf(in, sizeof in, "%s %d dB, %d", f.text, f.snr, f.n); ck(!strcmp(f.text, "K1ABC VE7XYZ RR73") && f.n == 1, "...changed after 2 s", in);
  /* FT4 and FT2: the same, and how late one can still begin */
  for (int m = FT8D_FT4; m <= FT8D_FT2; m++) {
    char n[60];
    const char *N = ft8d_modes[m].name;
    f = air(m, "K1ABC VE7XYZ R-11", 1500, 0, NULL, 0); snprintf(in, sizeof in, "%s  %d dB dt %.2f %.1f Hz, %d", f.text, f.snr, f.dt, f.hz, f.n);
    snprintf(n, sizeof n, "%s: the tones decode", N); ck(!strcmp(f.text, "K1ABC VE7XYZ R-11") && fabsf(f.hz - 1500) < 4 && fabsf(f.dt) < 0.1 && f.n == 1, n, in);
    long late = (long)((ft8d_modes[m].late - ft8d_modes[m].start + 0.15) * 48000);
    f = air(m, "K1ABC VE7XYZ RR73", 1500, late, NULL, 0); snprintf(in, sizeof in, "%s %d dB dt %.2f, %.2f s missing", f.text, f.snr, f.dt, late / 48000.0);
    snprintf(n, sizeof n, "...%s begun as late as it can", N); ck(!strcmp(f.text, "K1ABC VE7XYZ RR73"), n, in);
    f = air(m, "K1ABC VE7XYZ RR73", 1500, 0, "K1ABC VE7XYZ R-11", late); snprintf(in, sizeof in, "%s %d dB, %d", f.text, f.snr, f.n);
    snprintf(n, sizeof n, "...%s changed as late as it can", N); ck(!strcmp(f.text, "K1ABC VE7XYZ RR73") && f.n == 1, n, in);
  }
  /* which half a slot is in: by its whole second */
  static const int P[] = { 0, 3, 7, 11, 15, 18, 22, 26, 30, 33, 37, 41, 45, 48, 52, 56 };
  ok = 1; q.period = 3.75; for (int i = 0; i < 16; i++) ok &= ftq_half(&q, P[i]) == (i & 1) && ftq_half(&q, 1766500020LL / 60 * 60 + P[i]) == (i & 1);
  q.period = 7.5; for (int i = 0; i < 16; i += 2) ok &= ftq_half(&q, P[i]) == (i / 2 & 1); q.period = 0; for (int i = 0; i < 16; i += 4) ok &= ftq_half(&q, P[i]) == (i / 4 & 1);
  ck(ok, "the halves of a minute in all three modes", "");
  printf("QSO: %d/%d\n", good, good + bad);
  return bad != 0;
}
/* ft8_tx.c's other half needs the radio: not used here */
