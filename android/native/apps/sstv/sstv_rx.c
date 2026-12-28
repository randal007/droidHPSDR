/*
 * sstv_rx.c — see sstv_app.h: when a picture starts and ends, and its lines as they come. The rules and their numbers are those of
 * OpenX6100's dialog_sstv_rx.inc (Hany El Imam, LGPL-2.1-or-later): the header's score, a new header during a picture taken
 * only when its line syncs follow, "now" for a picture under way. Ours: it joins such a picture by itself, from as far back as
 * its syncs go (20 s are kept); a station off frequency is moved onto it before anything is decoded (their decoder measures it, but
 * decodes with the colours shifted); Robot 36 in colour as it comes; and the FSK ID after the picture. One thread. GPL v3 or later.
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "sstv_app.h"
#include "syncgrid.h"
#include "vis.h"

#define WIN SR                                 /* the header is looked for in a second of sound ... */
#define STEP (SR / 20)                         /* ... every 50 ms */
#define RETRY (SR / 40)
#define MIN_LISTEN 0.65f
#define MIN_RESTART 0.80f
#define MIN_LEADER 0.25f
#define MIN_UNSUPPORTED 0.80f                  /* theirs: 0.70: Morse after speech was "Robot 12" once */
#define CONFIRM (3 * SR)                       /* the line syncs after a header during a picture */
#define LOOK (10 * SR)                         /* "now": how long it looks */
#define KEEP (20L * SR)
#define SPAN 32                                /* sstv_shift()'s reach to either side */

static const sstv_out *out;
static float *hist;                            /* what the receiver gave: the last 20 to 40 s */
static long hn;
static uint64_t h0, total, floor_;             /* hist[0]; the newest + 1; nothing before this one belongs to a new picture */
static double utc_end;                         /* the time of total */
static int restart_ = 1, join_ = 1;
static uint64_t scan;                          /* the end of the next window */

static struct {
  int on;
  sstv_pic pic;
  float *x;                                    /* its sound, moved by pic.off */
  long n, room, target;
  uint64_t a0;                                 /* x[0] */
  double first;                                /* the first line's sync, in x */
  sstv_linesync_t ls;
  sstv_preview_t pv;
  double par;                                  /* Robot 36: which lines carry R-Y, > 0: the even ones */
} cap;
static struct { int on; sstv_mode_t mode; uint64_t since; } now_;
static sstv_linesync_t look;                   /* a picture under way, while nothing comes in */
static uint64_t look0;
static uint32_t looked;                        /* hits when it was last checked */
static int hold;                               /* the picture on the air was dropped: until its syncs are gone */
typedef struct { int used, confirmed; sstv_info_t info; uint64_t win_end; double vis_end; float start, off; } cand;
static cand cands[2];
static struct { int on; char id[16]; uint64_t end; double off; } who[3];
static int counted;

static const float *raw(uint64_t a) { return hist + (long)(a - h0); }
static void look_again(void) { sstv_linesync_init(&look, now_.on ? now_.mode : SSTV_MODE_UNKNOWN); look0 = total; looked = 0; }

/* ---- a station off frequency ---- */

static float hil[SPAN + 1];                    /* the odd half; the even ones are 0 */
static void hilbert(void) {
  if (hil[1] != 0) return;
  for (int k = SPAN - 1; k > 0; k--) if (k & 1) hil[k] = (float)(2 / (M_PI * k) * (0.54 + 0.46 * cos(M_PI * k / SPAN)));
}
/* x[lo..hi) of n, moved down; i0: the sample number of x[0], for the phase */
static void shift(const float *x, long n, long lo, long hi, double hz, uint64_t i0, float *o) {
  if (hz == 0) { memcpy(o, x + lo, sizeof *o * (size_t)(hi - lo)); return; }
  double w = 2 * M_PI * hz / SR, p = fmod(w * (double)(i0 + (uint64_t)lo), 2 * M_PI), c = cos(p), s = sin(p), dc = cos(w), ds = sin(w);
  for (long i = lo; i < hi; i++) {
    float q = 0;
    for (int k = 1; k < SPAN; k += 2) q += hil[k] * ((i >= k ? x[i - k] : 0) - (i + k < n ? x[i + k] : 0));
    *o++ = (float)(x[i] * c + q * s);
    double t = c * dc - s * ds;
    s = s * dc + c * ds;
    c = t;
  }
}
void sstv_shift(const float *x, long n, double hz, float *o) { hilbert(); shift(x, n, 0, n, hz, 0, o); }

double sstv_sync_off(const float *x, long n, double first, double period, double len) {
  enum { K = 41 };                             /* -200 .. 200 Hz */
  double pw[K] = { 0 };
  long m = lround(len * SR);
  int lines = 0;
  float win[256];
  if (m > 256) m = 256;
  if (m < 24) return 999;
  for (long i = 0; i < m; i++) win[i] = (float)(0.5 - 0.5 * cos(2 * M_PI * (i + 0.5) / m));
  static float cs[K][256], sn[K][256];
  for (int k = 0; k < K; k++) for (long i = 0; i < m; i++) { double a = 2 * M_PI * (1000 + 10 * k) * i / SR; cs[k][i] = win[i] * cosf(a); sn[k][i] = win[i] * sinf(a); }
  for (double t = first; t + m < n; t += period) {
    long a = lround(t);
    if (a < 0) continue;
    double e = 1e-12, p[K];
    for (long i = 0; i < m; i++) e += x[a + i] * x[a + i];
    for (int k = 0; k < K; k++) {
      double c = 0, s = 0;
      for (long i = 0; i < m; i++) { c += x[a + i] * cs[k][i]; s += x[a + i] * sn[k][i]; }
      p[k] = c * c + s * s;
    }
    for (int k = 0; k < K; k++) pw[k] += p[k] / e;     /* every line counts the same, a strong burst no more */
    lines++;
  }
  if (lines < 4) return 999;
  int b = 1;
  for (int k = 1; k < K - 1; k++) if (pw[k] > pw[b]) b = k;
  double y0 = pw[b - 1], y1 = pw[b], y2 = pw[b + 1], d = y0 - 2 * y1 + y2;
  return -200 + 10 * (b + (d < 0 ? (y0 - y2) / (2 * d) : 0));
}

/* ---- the lines as they come ---- */

static void rows(void) {
  static float f[4 * SR];
  uint8_t rgb[320 * 3];
  long a, b;
  while (sstv_preview_need(&cap.pv, cap.n, sstv_linesync_status(&cap.ls), &a, &b)) {
    if (b - a > (long)(sizeof f / sizeof f[0])) return;
    int row = cap.pv.next_row;
    if (cap.pv.mode != SSTV_MODE_ROBOT36) row = sstv_preview_render(&cap.pv, cap.x + a, rgb);
    else {
      /* The tone between brightness and colour says which colour difference it is. One line's can be wrong in noise, all of
       * them together aren't: the decoder is shown what they say. */
      cap.pv.next_row++;
      float *q = sstv_fm_demod(cap.x + a, b - a);
      if (!q) continue;
      long base = lround(cap.pv.pend_anchor) - a;
      double sc = cap.pv.pend_scale, m = 0;
      long s0 = base + lround(0.1000 * SR * sc), s1 = base + lround(0.1045 * SR * sc);
      if (s0 >= 0 && s1 < b - a) {
        for (long i = s0 + 6; i < s1 - 4; i++) m += q[i];
        m = 1900 - m / (double)(s1 - s0 - 10);
        cap.par += (row & 1 ? -1 : 1) * (m > 400 ? 400 : m < -400 ? -400 : m);
        int ry = (cap.par > 0) == !(row & 1);
        for (long i = s0; i < s1; i++) q[i] = ry ? 1500 : 2300;
      }
      if (sstv_render_row(cap.pv.mode, q, b - a, base, sc, &cap.pv.st, rgb) < 0) row = -1;
      free(q);
    }
    if (row >= 0) { sstv_edge(cap.pv.mode, rgb); out->row(&cap.pic, row, rgb); }
  }
}

/* ---- the picture coming in ---- */

static int begin(const sstv_kind *k, uint64_t a0, double first, double off, int joined, int forced, long target) {
  if (!(cap.x = malloc(sizeof(float) * (size_t)target))) return 0;
  sstv_pic *p = &cap.pic;
  memset(p, 0, sizeof *p);
  cap.on = 1;
  cap.n = 0;
  cap.room = cap.target = target;
  cap.a0 = a0;
  cap.first = first;
  cap.par = 0;
  p->kind = k;
  p->off = fabs(off) < 2 || off > 900 ? 0 : off;
  p->joined = joined;
  p->forced = forced;
  p->utc = utc_end - (double)(total - a0) / SR;
  long u = (long)p->utc;
  char d[12];
  int n = 0;
  for (; u > 0 && n < 8; u /= 36) d[n++] = "0123456789abcdefghijklmnopqrstuvwxyz"[u % 36];
  for (int i = 0; i < n; i++) p->id[i] = d[n - 1 - i];
  p->id[n] = "abcdefghijklmnopqrstuvwxyz"[counted++ % 26];
  sstv_linesync_init(&cap.ls, k->mode);
  sstv_preview_init(&cap.pv, k->mode, first);
  now_.on = 0;
  hold = 0;
  out->start(p);
  return 1;
}

static void take(void) {                       /* what has come since */
  long have = (long)(total - cap.a0) - SPAN, m = have < cap.target ? have : cap.target;
  if (m <= cap.n) return;
  uint64_t from = cap.a0 + (uint64_t)cap.n;
  shift(hist, hn, (long)(from - h0), (long)(from - h0) + m - cap.n, cap.pic.off, h0, cap.x + cap.n);
  sstv_linesync_process(&cap.ls, cap.x + cap.n, (size_t)(m - cap.n));
  cap.n = m;
}

/* its lines so far: how many are whole, and the last one's end */
static int whole(double *end) {
  const sstv_ls_status_t *s = sstv_linesync_status(&cap.ls);
  int locked = s->state != SSTV_LS_SEARCH && s->hits >= 3;
  double per = locked ? s->period : cap.pic.kind->line * SR, tail = cap.pic.kind->head > 0.91 ? 0.33 : 1;   /* Scottie: the sync is in the line */
  double last = cap.n;
  if (cap.pic.joined && locked && last - (double)s->last_sync > 5 * SR) last = (double)s->last_sync + (tail + 0.05) * per;
  int k = (int)floor((last - cap.first) / per + 1 - tail);
  if (k < 0) k = 0;
  if (k > cap.pic.kind->h) k = cap.pic.kind->h;
  *end = cap.first + (k - 1 + tail) * per;
  return k;
}

static cand *winner(void) {                    /* all checked: the newest confirmed one */
  cand *w = NULL;
  for (int i = 0; i < 2; i++) {
    if (!cands[i].used) continue;
    if (!cands[i].confirmed) return NULL;
    if (!w || cands[i].vis_end > w->vis_end) w = &cands[i];
  }
  return w;
}
static int check(const cand *c, double span, float *share) {
  sstv_syncgrid_verdict_t v;
  int ok = sstv_syncgrid_restart_check(hist, hn, (c->vis_end - (double)h0) / SR, span, c->info.mode, c->off, cap.pic.kind->mode, (float)cap.pic.off, &v);
  *share = v.new_share;
  return ok;
}

static void header(const sstv_info_t *in, uint64_t win_end, float start, float off) {
  const sstv_kind *k = sstv_kind_of(in->mode);
  uint64_t a0 = win_end > 2 * SR ? win_end - 2 * SR : 0;
  if (a0 < h0) a0 = h0;
  double ve = (double)(win_end - WIN - a0) + (start + 0.910) * SR;
  begin(k, a0, ve + sstv_row0_anchor_after_vis(in->mode) * SR, off, 0, 0, (long)(ve + (k->line * k->h * 1.0007 + 0.6) * SR));
}

static double share(double first, double per, double len, int n, float off);

#define BY_ITSELF 2                            /* keep: it ended, nobody asked for it */
static void done(int keep, int lost) {
  if (!cap.on) return;
  cap.on = 0;
  double end;
  int k = whole(&end);
  if (cap.pic.joined && lost) {                /* weak at its end: the lines after the last sync that was heard */
    const sstv_ls_status_t *s = sstv_linesync_status(&cap.ls);
    double len = sstv_syncgrid_sync_s(cap.pic.kind->mode), at = (double)cap.a0 + (double)s->last_sync - (double)h0;
    for (int i = 1; k + 2 <= cap.pic.kind->h && share(at + i * s->period, s->period, len, 2, (float)cap.pic.off) > 0.5; i += 2) { k += 2; end += 2 * s->period; }
  }
  floor_ = cap.a0 + (uint64_t)(end > 0 ? fmin(end, cap.n) : 0);
  cand *w = NULL, c;
  if (keep && k >= cap.pic.kind->h - 1) {      /* over: a header at its very end needs only its own syncs, or none yet */
    for (int i = 0; i < 2; i++) if (cands[i].used && !cands[i].confirmed) {
      double after = ((double)total - cands[i].vis_end) / SR;
      float share = 1;
      if (after >= 1) check(&cands[i], after < 3 ? after : 3, &share);
      if (share >= 0.45f) cands[i].confirmed = 1; else cands[i].used = 0;
    }
  }
  if ((w = winner())) c = *w;
  memset(cands, 0, sizeof cands);
  sstv_pic *p = &cap.pic;
  const sstv_ls_status_t *s = sstv_linesync_status(&cap.ls);
  p->rows = k;
  p->ppm = s->hits >= 3 ? s->clock_ppm : 0;
  p->nosync = s->state == SSTV_LS_SEARCH;
  if (keep && k >= (keep == SSTV_KEEP_ASKED ? 4 : p->kind->h / 8)) {     /* less than that would be a black picture among the others */
    for (int i = 0; i < 3; i++) if (!who[i].on || i == 2) {
      who[i].on = 1;
      snprintf(who[i].id, sizeof who[i].id, "%s", p->id);
      who[i].end = floor_;
      who[i].off = p->off;
      break;
    }
    if (p->joined && lost) cap.n = (long)fmin(cap.n, end + 0.12 * SR);
    out->finish(p, cap.x, cap.n);
  } else { free(cap.x); out->gone(p); }
  cap.x = NULL;
  look_again();
  if (w && restart_) header(&c.info, c.win_end, c.start, c.off);
}

/* ---- the header ---- */

static int detect(uint64_t end, float min, sstv_info_t *in, sstv_vis_result_t *r) {
  int found = sstv_vis_detect(raw(end - WIN), WIN, in, r);
  if (!found && r->unsupported_vis >= 0 && r->score >= MIN_UNSUPPORTED && r->leader_q >= MIN_LEADER) {
    static const struct { int vis; const char *name; } T[] = { { 0, "Robot 12 colour" }, { 1, "Robot 8 B&W" }, { 3, "Robot 8 B&W" }, { 4, "Robot 24 colour" }, { 5, "Robot 12 B&W" }, { 6, "Robot 12 B&W" }, { 7, "Robot 12 B&W" },
      { 9, "Robot 24 B&W" }, { 10, "Robot 24 B&W" }, { 11, "Robot 24 B&W" }, { 13, "Robot 36 B&W" }, { 14, "Robot 36 B&W" }, { 15, "Robot 36 B&W" }, { 48, "Scottie S4" }, { 51, "SC2-30" }, { 52, "Scottie S3" }, { 55, "SC2-180" },
      { 59, "SC2-60" }, { 63, "SC2-120" }, { 93, "PD 50" }, { 94, "PD 290" }, { 95, "PD 120" }, { 96, "PD 180" }, { 97, "PD 240" }, { 98, "PD 160" }, { 99, "PD 90" }, { 100, "Proskan J120" }, { 104, "MSCAN TV-1" },
      { 105, "MSCAN TV-2" }, { 113, "Pasokon P3" }, { 114, "Pasokon P5" }, { 115, "Pasokon P7" } };
    static uint64_t said;
    static int which = -1;
    if (!cap.on) for (size_t i = 0; i < sizeof T / sizeof T[0]; i++) if (T[i].vis == r->unsupported_vis && (which != T[i].vis || total - said > 10 * SR || total < said)) {
      which = T[i].vis;
      said = total;
      out->unsupported(T[i].name);
      break;
    }
  }
  return found && r->score >= min;
}

static void candidate(const sstv_info_t *in, uint64_t win_end, float start, float off) {
  double ve = (double)(win_end - WIN) + (start + 0.910) * SR;
  int slot = -1;
  for (int i = 0; i < 2; i++) if (cands[i].used && fabs(cands[i].vis_end - ve) < 0.5 * SR) return;     /* the same one, found again */
  for (int i = 0; i < 2 && slot < 0; i++) if (!cands[i].used) slot = i;
  for (int i = 0; i < 2 && slot < 0; i++) if (!cands[i].confirmed && !(cands[!i].used && !cands[!i].confirmed && cands[!i].vis_end < cands[i].vis_end)) slot = i;
  if (slot >= 0) cands[slot] = (cand){ 1, 0, *in, win_end, ve, start, off };
}

static void headers(void) {
  if (scan < h0 + WIN) scan = h0 + WIN;
  if (scan < floor_ + WIN / 2) scan = floor_ + WIN / 2;
  for (; scan <= total; scan += STEP) {
    if (cap.on && !restart_) continue;
    sstv_info_t in;
    sstv_vis_result_t r;
    uint64_t end = scan;
    float min = cap.on ? MIN_RESTART : MIN_LISTEN;
    int ok = detect(end, min, &in, &r);
    if (!ok && r.near_miss && end - RETRY >= h0 + WIN) { end -= RETRY; ok = detect(end, min, &in, &r); }
    if (!ok) continue;
    if (!cap.on) { header(&in, end, r.start_s + r.slip_s, r.offset_hz); scan = end + WIN - STEP; }     /* not the same one again */
    else if (r.leader_q >= MIN_LEADER) candidate(&in, end, r.start_s + r.slip_s, r.offset_hz);
  }
}

static void candidates(void) {
  int any = 0;
  for (int i = 0; i < 2; i++) if (cands[i].used && !cands[i].confirmed && (double)total >= cands[i].vis_end + CONFIRM) {
    float share;
    any = 1;
    if (check(&cands[i], 3, &share)) cands[i].confirmed = 1; else cands[i].used = 0;
  }
  cand *w = any ? winner() : NULL;
  if (!w) return;
  cand c = *w;
  memset(cands, 0, sizeof cands);
  /* what came in of the old one is kept when it's a joined one or most of it; else it's gone (OpenX6100: always) */
  double end;
  int k = whole(&end);
  if (cap.pic.joined || k >= cap.pic.kind->h / 4) {
    cap.n = (long)fmin(cap.n, c.vis_end - 0.910 * SR - (double)cap.a0);
    done(BY_ITSELF, 0);
  } else done(0, 0);
  header(&c.info, c.win_end, c.start, c.off);
}

/* ---- a picture under way ---- */

static double share(double first, double per, double len, int n, float off) {   /* the syncs of n lines from first on (a sample of hist) */
  double lead = 0.004 * SR;
  long a = (long)(first - lead), m = (long)(n * per + len * SR + 2 * lead);
  if (a < 0 || a + m > hn) return 0;
  return sstv_syncgrid_measure(hist + a, m, (first - a) / SR, per / SR, len, (double)m / SR, 0.003, off, NULL);
}

/* the syncs lead back from here; 0: that's no picture */
static int join(const sstv_kind *k, int forced, double least) {
  const sstv_ls_status_t *s = sstv_linesync_status(&look);
  double per = s->period, len = sstv_syncgrid_sync_s(k->mode), last = (double)(look0 + s->last_sync) - (double)h0, lowest = floor_ > h0 ? (double)(floor_ - h0) : 0;
  int n = (int)fmin(12, (last - lowest) / per);
  double off = n >= 4 ? sstv_sync_off(hist, hn, last - n * per, per, len) : 999;
  if (off > 900) off = 0;
  double good = n > 0 ? share(last - n * per, per, len, n, (float)off) : 0;
  if (good < least) return 0;
  double first = last;
  const int B = k->mode == SSTV_MODE_ROBOT8_BW ? 8 : 4;
  while (first - B * per > lowest + 0.005 * SR && share(first - B * per, per, len, B - 1, (float)off) > 0.45) first -= B * per;
  while (first - per > lowest + 0.005 * SR && share(first - per, per, len, 1, (float)off) > 0.6) first -= per;
  double lead = fmin(first, (k->head > 0.91 ? 0.70 : 0.02) * per + 0.02 * SR);
  if (first - lead < lowest) lead = first - lowest;
  uint64_t a0 = h0 + (uint64_t)(first - lead);
  return begin(k, a0, first - (double)(a0 - h0) - SSTV_PREVIEW_VIS_BIAS + SSTV_PREVIEW_SYNC_BIAS, off, 1, forced, (long)((k->line * k->h + 5) * SR));
}

static void under_way(const float *x, int n) {
  sstv_linesync_process(&look, x, (size_t)n);
  const sstv_ls_status_t *s = sstv_linesync_status(&look);
  if (s->state == SSTV_LS_LOST) { hold = 0; look_again(); return; }
  if (hold && s->state == SSTV_LS_SEARCH && total - look0 > 8 * SR) hold = 0;
  /* the last sync has to be in whole before the lines are measured by it (found in the lab: with the receiver's small blocks it never was) */
  int in = total > look0 + s->last_sync + (uint64_t)((sstv_syncgrid_sync_s(s->mode) + 0.008) * SR);
  if (now_.on) {
    if (in && s->state == SSTV_LS_LOCKED && s->hits != looked) {
      looked = s->hits;
      if (join(sstv_kind_of(now_.mode ? now_.mode : s->mode), now_.mode != 0, now_.mode ? 0.4 : 0.5)) return;
    }
    if (total - now_.since < LOOK) return;
    sstv_mode_t m = now_.mode;
    if (!m) {
      uint64_t a = now_.since - h0 > KEEP / 2 ? now_.since - KEEP / 2 : h0;
      if (a < floor_) a = floor_;
      long ev = 0;
      if (a < total) m = sstv_linesync_classify(raw(a), (long)(total - a), SSTV_MODE_UNKNOWN, &ev);
    }
    int forced = now_.mode != 0;
    uint64_t since = now_.since < h0 ? h0 : now_.since;
    now_.on = 0;
    look_again();
    const sstv_kind *k = sstv_kind_of(m);
    if (!k->mode) out->nothing();
    else begin(k, since, -1, 0, 1, forced, (long)((k->line * k->h + 5) * SR));   /* its lines from the first sync that's found */
    return;
  }
  if (!in || !join_ || hold || s->state != SSTV_LS_LOCKED || s->hits < looked + 4 || s->hits < 8) return;
  looked = s->hits;
  if (s->hits * s->period < 2.0 * SR || s->band_ratio < 0.5f) return;
  uint64_t a = look0 > floor_ ? look0 : floor_;
  if (a < h0) a = h0;
  long ev = 0;
  if (sstv_linesync_classify(raw(a), (long)(total - a), s->mode, &ev) != s->mode || ev < 6) return;
  join(sstv_kind_of(s->mode), 0, 0.6);
}

/* ---- who sent it: MMSSTV's FSK ID (its CSSTVDEM::DecodeFSK), 6 bits a character ---- */

static double bit(const float *x, double off) {  /* 22 ms: > 0 the 1900 Hz tone, < 0 2100 Hz; -1..1 */
  double c0 = 0, s0 = 0, c1 = 0, s1 = 0;
  static float t[4][264];
  static double for_ = 1e9;
  if (for_ != off) {
    for_ = off;
    for (int i = 0; i < 264; i++) for (int k = 0; k < 2; k++) { double a = 2 * M_PI * ((k ? 2100 : 1900) + off) * i / SR; t[2 * k][i] = cosf(a); t[2 * k + 1][i] = sinf(a); }
  }
  for (int i = 14; i < 250; i++) { c0 += x[i] * t[0][i]; s0 += x[i] * t[1][i]; c1 += x[i] * t[2][i]; s1 += x[i] * t[3][i]; }
  double a = c0 * c0 + s0 * s0, b = c1 * c1 + s1 * s1;
  return (a - b) / (a + b + 1e-20);
}
static int sixbits(const float *x, double off) {
  int v = 0;
  for (int i = 0; i < 6; i++) v |= (bit(x + 264 * i, off) > 0) << i;
  return v;
}
static void whose(int w) {
  uint64_t from = who[w].end > h0 + SR / 2 ? who[w].end - SR / 2 : h0;
  for (uint64_t a = from; a + 264 * 6 * 5 < total && a < who[w].end + SR; a += 24) {
    const float *x = raw(a);
    long left = (long)(total - a);
    if (bit(x, who[w].off) < 0.5 || sixbits(x + 264, who[w].off) != 0x2a) continue;
    char t[18];
    int n = 0, sum = 0, c = 0;
    const float *p = x + 264 * 7;
    for (; n < 17 && (p - x) + 264 * 12 <= left; p += 264 * 6) {
      if ((c = sixbits(p, who[w].off)) == 1) break;
      sum ^= c;
      t[n++] = (char)(c + 0x20);
    }
    t[n] = 0;
    if (c != 1 || n < 3 || sixbits(p + 264 * 6, who[w].off) != (sum & 0x3f)) continue;
    if (strspn(t, "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/- ") != (size_t)n || !strpbrk(t, "0123456789")) continue;
    char *b = t + strspn(t, " ");
    while (n && t[n - 1] == ' ') t[--n] = 0;
    if (*b) out->who(who[w].id, b);
    return;
  }
}

/* ---- */

void sstv_rx_open(const sstv_out *o) {
  out = o;
  hilbert();
  if (!hist) hist = malloc(sizeof(float) * 2 * KEEP);
  now_.on = hold = 0;
  cap.on = 0;
  sstv_rx_reset();
}
void sstv_rx_reset(void) {
  if (cap.on) sstv_rx_end(1);                  /* its places are counted from here: it can't go on over a reset */
  hn = 0;
  h0 = total = floor_ = scan = 0;
  memset(cands, 0, sizeof cands);
  memset(who, 0, sizeof who);
  if (now_.on) now_.since = 0;
  hold = 0;
  look_again();
}
void sstv_rx_close(void) {
  if (cap.on) { free(cap.x); cap.x = NULL; cap.on = 0; }
  free(hist);
  hist = NULL;
}
void sstv_rx_set(int restart, int j) { restart_ = restart; join_ = j; }

void sstv_rx_now(sstv_mode_t m) {
  if (cap.on) sstv_rx_end(0);
  now_.on = 1;
  now_.mode = m;
  now_.since = total;
  look_again();
  /* what has been heard already counts: the last 20 s */
  uint64_t a = floor_ > h0 ? floor_ : h0;
  if (!hist || a >= total) return;
  look0 = a;
  sstv_linesync_process(&look, raw(a), (size_t)(total - a));
}

void sstv_rx_end(int keep) {
  if (now_.on) { now_.on = 0; look_again(); return; }
  if (!cap.on) return;
  sstv_mode_t m = cap.pic.kind->mode;
  memset(cands, 0, sizeof cands);
  done(keep, 0);
  hold = 1;                                    /* it goes on: that isn't another one */
  sstv_linesync_init(&look, m);
}

void sstv_rx_feed(const float *x, int n, double utc) {
  if (!hist) return;
  if (hn + n > 2 * KEEP) {
    long cut = hn - KEEP;
    memmove(hist, hist + cut, sizeof(float) * (size_t)(hn - cut));
    hn -= cut;
    h0 += (uint64_t)cut;
  }
  memcpy(hist + hn, x, sizeof(float) * (size_t)n);
  hn += n;
  total += (uint64_t)n;
  utc_end = utc + (double)n / SR;
  headers();
  for (int i = 0; i < 3; i++) if (who[i].on && total > who[i].end + (uint64_t)(3.4 * SR)) { whose(i); who[i].on = 0; }
  if (!cap.on) under_way(x, n);
  if (!cap.on) return;
  candidates();
  take();
  rows();
  const sstv_ls_status_t *s = sstv_linesync_status(&cap.ls);
  int lost = cap.pic.joined && s->hits >= 3 && (double)cap.n - (double)s->last_sync > fmax(6 * SR, 6 * s->period);   /* its end, not known otherwise */
  if (lost || cap.n >= cap.target) done(BY_ITSELF, lost);
}

void sstv_rx_status(sstv_rx_state *s) {
  memset(s, 0, sizeof *s);
  s->kind = sstv_kind_of(now_.on ? now_.mode : SSTV_MODE_UNKNOWN);
  s->state = now_.on ? 2 : 0;
  if (!cap.on) return;
  const sstv_ls_status_t *l = sstv_linesync_status(&cap.ls);
  s->state = 1;
  s->pic = &cap.pic;
  s->kind = cap.pic.kind;
  s->part = (double)cap.pv.next_row / s->kind->h;
  s->off = cap.pic.off;
  s->ppm = l->hits >= 3 ? l->clock_ppm : 0;
  if (l->state != SSTV_LS_SEARCH) {
    double per = l->period, last = (double)cap.a0 + (double)cap.n - per - 600 - (double)h0, sync = (double)cap.a0 + (double)l->last_sync - (double)h0;
    int m = per > 9000 ? 3 : 8;
    double at = sync - per * ceil((sync - last) / per);
    double q = share(at - (m - 1) * per, per, sstv_syncgrid_sync_s(s->kind->mode), m, (float)cap.pic.off);
    s->syncs = q < 0 ? 0 : q > 1 ? 1 : q;
  }
}
