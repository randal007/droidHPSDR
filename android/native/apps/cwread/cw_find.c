/*
 * cw_find.c — see cw_find.h. A spectrum every 50 ms, averaged over a few seconds, shows the tones; one that isn't steady gets a
 * reader, which starts 8 s back so the first letters aren't lost. Only when it has read letters that both networks are sure of, and not just the
 * short ones that speech or a switched carrier make too, is it a station; else its place goes to the next tone and it's left alone for a while. GPL v3 or later.
 */
#include "cw_find.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "cw_code.h"
#include "fft/kiss_fftr.h"

#define NFFT 2048
#define BINHZ ((float)CWE_RATE / NFFT)
#define NB 513                  /* 0 .. 3000 Hz */
#define STEP (CWE_RATE / 20)
#define AGAIN (8L * CWE_RATE)
#define LOW 180
#define HIGH 2950
#define S(sec) ((long)((sec) * CWE_RATE))
#define HELD 80
#define KNOWN 32

typedef struct {
  int id, picked, heard, old;   /* heard: it has read sure letters, it's a station; old: its number was one's */
  cw_reader *r;
  long born, seen;              /* samples: found; its tone was last there */
  long from;                    /* what's before that was read already */
  float hz0, top;               /* where it was found; how strong it was while it sent */
  cw_letter held[HELD]; int nheld;      /* its guesses so far, until it's one */
} stn;

static int next_id = 1;           /* never the same again, also when a new finder is made: the screen keeps the text by it */

struct cw_find {
  cwf_text text; void *who;
  cw_ear *e;
  kiss_fftr_cfg fft;
  float win[NFFT], slow[NB];
  double wsum;
  int specs, most;
  long at;                      /* the next spectrum's end */
  float near;
  stn s[CWF_MAX];
  int main;                     /* id */
  struct { int id; float hz; long until, to; } was[KNOWN]; int wasat;   /* stations gone: the same number again if they come back; to: read up to there */
  struct { float hz; long until; } not[16]; int notat;                  /* tones that weren't Morse */
  long ever;                    /* samples in all; e->n begins again at every break */
};

cw_find *cwf_new(cwf_text text, void *who) {
  cw_find *f = calloc(1, sizeof *f);
  if (!f) return NULL;
  f->text = text;
  f->who = who;
  f->e = cwe_new();
  f->fft = kiss_fftr_alloc(NFFT, 0, NULL, NULL);
  cw_reader *r = f->e ? cwr_new(f->e, 700, 0) : NULL;          /* the networks are there? */
  if (!r || !f->fft) { cwr_free(r); cwf_free(f); return NULL; }
  cwr_free(r);
  for (int i = 0; i < NFFT; i++) { f->win[i] = (float)(0.5 - 0.5 * cos(2 * M_PI * i / NFFT)); f->wsum += f->win[i] * f->win[i]; }
  f->most = CWF_MAX;
  f->at = NFFT;
  return f;
}
static float idle(const cw_find *f, const stn *s) {
  long l = cwr_last(s->r);
  return (float)(f->e->n - (l < s->born ? s->born : l)) / CWE_RATE;
}
static long read_to(const stn *s) { long a = cwr_last(s->r), b = cwr_guess(s->r); a = (a > b ? a : b) + S(0.3); return a > s->from ? a : s->from; }
static void drop(cw_find *f, stn *s) {
  if (s->id && (s->heard || s->old)) {
    f->was[f->wasat].id = s->id;
    f->was[f->wasat].hz = cwr_hz(s->r);
    f->was[f->wasat].until = f->ever + S(600);
    f->was[f->wasat].to = f->ever - f->e->n + read_to(s);
    f->wasat = (f->wasat + 1) % KNOWN;
  }
  cwr_free(s->r);
  memset(s, 0, sizeof *s);
}
void cwf_free(cw_find *f) {
  if (!f) return;
  for (int i = 0; i < CWF_MAX; i++) cwr_free(f->s[i].r);
  if (f->e) cwe_free(f->e);
  kiss_fftr_free(f->fft);
  free(f);
}

/* four of the last ten sure letters have three dots and dashes or more */
static int morse(const stn *s) {
  cw_letter t[256];
  int n = cwr_tail(s->r, t, 256), sure = 0, big = 0;
  for (int i = n + s->nheld - 1; i >= 0 && sure < 10; i--) {
    cw_letter l = i >= s->nheld ? t[i - s->nheld] : s->held[i];
    if (!l.sure || l.sym == ' ') continue;
    const char *c = cwc_code(cwr_text(l.sym));
    sure++;
    big += c && strlen(c) >= 3;
  }
  return big >= 4;
}
static void take(cw_find *f, stn *s) {
  cw_letter l[256];
  int n;
  while ((n = cwr_take(s->r, l, 256))) {
    if (!s->heard && !s->picked) {
      for (int i = 0; i < n; i++) { if (s->nheld == HELD) memmove(s->held, s->held + 1, sizeof s->held - sizeof s->held[0]), s->nheld--; s->held[s->nheld++] = l[i]; }
      if (!morse(s)) continue;
      n = 0;
      s->heard = 1;
    }
    if (s->nheld) f->text(f->who, s->id, s->held, s->nheld);
    s->nheld = 0;
    if (n) f->text(f->who, s->id, l, n);
  }
  if (!s->heard) s->heard = morse(s);
}

/* the same number as a station that was there; else a new one */
static int number(cw_find *f, float hz, long *from) {
  int b = -1;
  for (int i = 0; i < KNOWN; i++) if (f->was[i].id && f->was[i].until > f->ever && fabsf(f->was[i].hz - hz) < 25 && (b < 0 || fabsf(f->was[i].hz - hz) < fabsf(f->was[b].hz - hz))) b = i;
  if (b < 0) return next_id++;
  int id = f->was[b].id;
  long to = f->was[b].to - f->ever + f->e->n;
  if (to > *from) *from = to;
  for (int i = 0; i < KNOWN; i++) if (f->was[i].id == id) f->was[i].id = 0;
  for (int i = 0; i < CWF_MAX; i++) if (f->s[i].id == id) return next_id++;
  return id;
}
static stn *begin(cw_find *f, stn *s, float hz, long from) {
  drop(f, s);
  int k = next_id, id = number(f, hz, &from);
  if (!(s->r = cwr_new(f->e, hz, from))) return NULL;
  s->id = id;
  s->hz0 = hz;
  s->from = from > 0 ? from : 0;
  s->old = s->id != k;
  s->born = s->seen = f->e->n;
  return s;
}

void cwf_break(cw_find *f, float by) {
  float hz = 0;
  int id = 0, old = 0;
  for (int i = 0; i < CWF_MAX; i++) {
    stn *s = &f->s[i];
    if (!s->id) continue;
    if (s->heard || s->picked) { cwr_run(s->r, 1); take(f, s); }
    if (s->picked) { hz = cwr_hz(s->r) + by; id = s->id; old = s->heard || s->old; }
    drop(f, s);
  }
  cwe_reset(f->e);
  f->at = NFFT;
  f->specs = 0;
  memset(f->slow, 0, sizeof f->slow);
  memset(f->not, 0, sizeof f->not);
  for (int i = 0; i < KNOWN; i++) f->was[i].hz += by;
  if (hz <= LOW || hz >= HIGH) return;
  stn *s = begin(f, &f->s[0], hz, 0);                             /* the one picked goes on, whatever is there now */
  if (!s) return;
  s->id = id; s->picked = 1; s->old = old;
  for (int i = 0; i < KNOWN; i++) if (f->was[i].id == id) f->was[i].id = 0;
}
void cwf_forget(cw_find *f) {
  for (int i = 0; i < CWF_MAX; i++) { f->s[i].picked = f->s[i].heard = f->s[i].old = 0; drop(f, &f->s[i]); }
  cwf_break(f, 0);
  memset(f->was, 0, sizeof f->was);
  f->main = 0;
}

/* the noise beside hz: the middle one of the bins from..to away */
static float around(const float *sp, float hz, float from, float to) {
  float v[64];
  int n = 0;
  for (int i = (int)((hz - to) / BINHZ); i <= (hz + to) / BINHZ && n < 64; i++) {
    float o = fabsf(i * BINHZ - hz);
    if (i >= 3 && i < NB && o >= from && o <= to) v[n++] = sp[i];
  }
  return n ? cwe_nth(v, n, n / 2) : 1e-20f;
}
static float peak(const cw_find *f, float hz) {
  int k = (int)(hz / BINHZ + 0.5f);
  return k > 1 && k < NB - 1 ? fmaxf(f->slow[k], fmaxf(f->slow[k - 1], f->slow[k + 1])) : 0;
}

/* the last 4 s at a tone, every 10 ms, in dB */
#define ROWS 400
static int level(const cw_find *f, float hz, float *v) {
  int n = f->e->rows < ROWS ? (int)f->e->rows : ROWS, k = (int)(hz / CWE_BINHZ + 0.5f);
  for (int i = 0; i < n; i++) v[i] = f->e->db[(f->e->rows - n + i) % CWE_ROWS][k];
  return n;
}
/* a carrier, FT8, PSK: always there. Morse has gaps */
static int steady(const cw_find *f, float hz) {
  float v[ROWS], w[ROWS];
  int n = level(f, hz, v);
  memcpy(w, v, sizeof w);
  return n > 200 && cwe_nth(v, n, n * 85 / 100) - cwe_nth(w, n, n * 20 / 100) < 6;
}
/* the clicks, a hum line or an overtone of a much stronger one: it goes on and off with that */
static float echo(const cw_find *f, float hz, float loud) {
  float a[ROWS], b[ROWS], ma = 0, mb = 0, sa = 1e-6f, sb = 1e-6f, sab = 0;
  int n = level(f, hz, a);
  level(f, loud, b);
  for (int i = 0; i < n; i++) { ma += a[i] / n; mb += b[i] / n; }
  for (int i = 0; i < n; i++) { float x = a[i] - ma, y = b[i] - mb; sa += x * x; sb += y * y; sab += x * y; }
  return n > 200 ? sab / sqrtf(sa * sb) : 0;
}
static int shadow(const cw_find *f, float hz, float p, const stn *not) {
  for (int i = 0; i < CWF_MAX; i++) {
    const stn *s = &f->s[i];
    if (!s->id || s == not) continue;
    float o = cwr_hz(s->r), q = peak(f, o), d = fabsf(o - hz);
    if (p > 0.5f * q) continue;
    if (d < 120 && p < 0.003f * q) return 1;
    if (echo(f, hz, o) > (fabsf(hz - 2 * o) < 15 || fabsf(hz - 3 * o) < 20 ? 0.45f : 0.7f)) return 1;
  }
  return 0;
}

static void choose(cw_find *f) {
  stn *m = NULL, *b = NULL;
  for (int i = 0; i < CWF_MAX; i++) if (f->s[i].picked) { f->main = f->s[i].id; goto done; }
  for (int i = 0; i < CWF_MAX; i++) {
    stn *s = &f->s[i];
    if (!s->id || !s->heard) continue;
    if (s->id == f->main) m = s;
    if (idle(f, s) > 15) continue;
    if (!b || (f->near > 0 ? fabsf(cwr_hz(s->r) - f->near) < fabsf(cwr_hz(b->r) - f->near) : cwr_last(s->r) > cwr_last(b->r))) b = s;
  }
  /* the pitch: whoever is on it now. Else it stays until that one has been silent for a while */
  if (b && (!m || idle(f, m) > 15 || (f->near > 0 && fabsf(cwr_hz(b->r) - f->near) < 40 && fabsf(cwr_hz(m->r) - f->near) > 80))) f->main = b->id;
done:
  for (int i = 0; i < CWF_MAX; i++) if (f->s[i].id) cwr_slow(f->s[i].r, f->s[i].id != f->main);
}

static void leave(cw_find *f, float hz) { f->not[f->notat].hz = hz; f->not[f->notat].until = f->ever + S(20); f->notat = (f->notat + 1) % 16; }
static void look(cw_find *f) {
  long now = f->e->n;
  int used = 0, tries = 0;
  for (int i = 0; i < CWF_MAX; i++) {
    stn *s = &f->s[i];
    if (!s->id) continue;
    float hz = cwr_hz(s->r), p = peak(f, hz);
    if (p > 1.6f * around(f->slow, hz, 18, 100)) s->seen = now;
    if (idle(f, s) < 3) s->top = p;
    if (s->picked) { used++; continue; }
    int out = 0, none = !s->heard;
    if (none) {                                                /* no Morse in it: a little longer if there's something like it */
      out = now - s->born > S(cwr_guess(s->r) < 0 ? 10 : cwr_last(s->r) < 0 ? 18 : 25);
      if (out) leave(f, hz);
    } else out = idle(f, s) > 60 && now - s->seen > S(20);
    if (hz < LOW - 30 || hz > HIGH + 20 || (now - s->born > S(2) && shadow(f, hz, p, s))) out = 1;
    for (int j = 0; j < CWF_MAX && !out; j++) {                /* two on one tone: the one that reads stays, or the older */
      stn *o = &f->s[j];
      if (j == i || !o->id || fabsf(cwr_hz(o->r) - hz) > 22) continue;
      int on = !o->heard;
      out = o->picked || (on == none ? o->id < s->id : none);
      if (out && !none && fabsf(s->hz0 - hz) > 8) leave(f, s->hz0);        /* pulled over to a neighbour: not again at once */
    }
    if (out) drop(f, s); else { used++; tries += none; }
  }
  if (used > f->most) {                                        /* fewer at once now: the longest silent one goes */
    stn *w = NULL;
    for (int i = 0; i < CWF_MAX; i++) { stn *s = &f->s[i]; if (s->id && !s->picked && s->id != f->main && (!w || !s->heard || (w->heard && idle(f, s) > idle(f, w)))) w = s; }
    if (w) drop(f, w);
    return;
  }
  if (tries > 3) return;                                       /* on a band of something else: not everything at once */
  int kb = 0;
  stn *astray = NULL;
  float hb = 0, vb = 0;
  for (int k = LOW / BINHZ + 1; k < HIGH / BINHZ && k < NB - 4; k++) {
    const float *a = &f->slow[k];
    float p = *a;
    if (p < a[-1] || p <= a[1] || p < a[-2] || p < a[2] || p < a[-3] || p < a[3]) continue;
    float hz = k * BINHZ, over = p / around(f->slow, hz, 18, 150);
    if (over < 2.2f || over < vb || p < 1.6f * around(f->slow, hz, 18, 45)) continue;
    float l = logf(a[-1] + 1e-30f), m = logf(p + 1e-30f), r = logf(a[1] + 1e-30f), den = l - 2 * m + r;
    if (den < -1e-3f) hz += 0.5f * (l - r) / den * BINHZ;
    int old = 0;
    stn *off = NULL;
    for (int i = 0; i < CWF_MAX; i++) {
      stn *s = &f->s[i];
      float d = s->id ? fabsf(cwr_hz(s->r) - hz) : 99;
      if (d >= 30) continue;
      /* beside the tone it was meant for, or the other station of a contact answers there: too far off for it to follow */
      float own = s->id ? f->slow[(int)(cwr_hz(s->r) / BINHZ + 0.5f)] : 0;
      if (d > 14 && !s->picked && p > (!s->heard || idle(f, s) > 3 ? 4 : 10) * own && (!s->heard || idle(f, s) > 15 || p > 0.05f * s->top)) off = s; else old = 1;
    }
    for (int i = 0; i < 16; i++) old |= f->not[i].until > f->ever && fabsf(f->not[i].hz - hz) < 12;
    if (old || steady(f, hz) || shadow(f, hz, p, NULL)) continue;
    kb = k; hb = hz; vb = over; astray = off;
  }
  if (!kb) return;
  if (astray) {
    int id = astray->id, was = astray->heard || astray->old;
    long from = f->e->n - AGAIN;
    if (was) { cwr_run(astray->r, 1); take(f, astray); if (read_to(astray) > from) from = read_to(astray); }
    astray->heard = astray->old = 0;
    if (begin(f, astray, hb, from) && was) { astray->id = id; astray->old = 1; }
    return;
  }
  stn *to = NULL;
  float w = 14;
  for (int i = 0; i < CWF_MAX; i++) {
    stn *s = &f->s[i];
    if (!s->id) { if (used < f->most) { to = s; break; } continue; }
    float v = s->picked ? 0 : idle(f, s);
    if (v > w && s->id != f->main) { w = v; to = s; }          /* the longest silent one makes room */
  }
  if (to) begin(f, to, hb, f->e->n - AGAIN);
}

static void spectrum(cw_find *f) {
  float x[NFFT];
  kiss_fft_cpx o[NFFT / 2 + 1];
  for (int i = 0; i < NFFT; i++) x[i] = f->e->x[(f->at - NFFT + i) % CWE_KEEP] * f->win[i];
  kiss_fftr(f->fft, x, o);
  float a = fmaxf(1.0f / (float)++f->specs, 0.02f);
  for (int i = 0; i < NB; i++) f->slow[i] += a * ((float)((o[i].r * o[i].r + o[i].i * o[i].i) / f->wsum / CWE_RATE) - f->slow[i]);
}

void cwf_audio(cw_find *f, const float *x, int n) {
  while (n > 0) {
    int k = f->at - f->e->n < n ? (int)(f->at - f->e->n) : n;
    cwe_add(f->e, x, k);
    f->ever += k;
    x += k;
    n -= k;
    if (f->e->n < f->at) return;
    spectrum(f);
    f->at += STEP;
    if (f->specs > 24 && f->specs % 5 == 0) look(f);
    for (int i = 0; i < CWF_MAX; i++) if (f->s[i].id && cwr_run(f->s[i].r, 0)) take(f, &f->s[i]);
    if (f->specs % 5 == 0) choose(f);
  }
}

int cwf_pick(cw_find *f, float hz) {
  stn *to = NULL;
  for (int i = 0; i < CWF_MAX; i++) f->s[i].picked = 0;
  if (!(hz > LOW - 60 && hz < HIGH + 60)) { choose(f); return 0; }
  float best = 20;
  for (int i = 0; i < CWF_MAX; i++) if (f->s[i].id) { float d = fabsf(cwr_hz(f->s[i].r) - hz); if (d < best) { best = d; to = &f->s[i]; } }
  if (!to) {
    float w = -1;
    int used = 0;
    for (int i = 0; i < CWF_MAX; i++) used += f->s[i].id > 0;
    for (int i = 0; i < CWF_MAX; i++) {
      float v = !f->s[i].id ? (used < f->most ? 1e9f : -2) : idle(f, &f->s[i]) + (f->s[i].heard ? 0 : 1000);
      if (v > w) { w = v; to = &f->s[i]; }
    }
    if (!to || !begin(f, to, hz, f->e->n - AGAIN)) return 0;
  }
  to->picked = 1;
  choose(f);
  return to->id;
}
void cwf_near(cw_find *f, float hz) { f->near = hz; }
void cwf_most(cw_find *f, int n) { f->most = n < 1 ? 1 : n > CWF_MAX ? CWF_MAX : n; }

int cwf_list(const cw_find *f, cwf_info *to) {
  int n = 0;
  for (int i = 0; i < CWF_MAX; i++) {
    const stn *s = &f->s[i];
    if (!s->id || !(s->heard || s->picked)) continue;
    float hz = cwr_hz(s->r), snr = 2 * peak(f, hz) / (around(f->slow, hz, 18, 150) + 1e-30f) - 1;      /* on for about half the time */
    to[n++] = (cwf_info){.id = s->id, .main = s->id == f->main, .picked = s->picked, .hz = hz, .wpm = cwr_wpm(s->r),
                         .db = 10 * log10f(fmaxf(snr, 0.01f) * 1.5f * BINHZ / 2500), .idle = idle(f, s)};
  }
  return n;
}
int cwf_tail(const cw_find *f, int id, cw_letter *to, int cap) {
  for (int i = 0; i < CWF_MAX; i++) if (f->s[i].id == id && (f->s[i].heard || f->s[i].picked)) return cwr_tail(f->s[i].r, to, cap);
  return 0;
}
