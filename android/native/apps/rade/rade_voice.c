/*
 * rade_voice.c: see rade_voice.h.
 *
 * One thread does all of RADE's work: the audio threads put samples into rings and take samples out, no locks.
 *  - Receive: 48 kHz to 8 kHz, the modem, its features, the voice coder (16 kHz), up to 48 kHz. A modem frame is 120 ms
 *    (V1) or 40 ms (V2) and its voice comes all at once, so 30 ms of silence go before the first of it: the next frame
 *    may be that late.
 *  - Transmit: 48 kHz to 16 kHz, the voice coder, the modem, its real part up to 48 kHz; the same 30 ms before the first.
 *  - The library has one transmitter and one receiver in one context; it's opened afresh (under 1 ms) for every over
 *    of ours and for the receiver after it.
 * GPL v3 or later.
 */
#include "rade_voice.h"

#include <math.h>
#include <pthread.h>
#include <semaphore.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>

#include "rade_api.h"
#include "rade_speech.h"
#include "rade_text.h"

/* rade_c's own prints (build-rade.sh) */
int rv_quiet(FILE *f, ...) { (void)f; return 0; }
int rv_quiet_chk(FILE *f, ...) { (void)f; return 0; }
int rv_quiet_c(int c, FILE *f) { (void)f; return c; }

/* ---- rings: one writer, one reader ---- */
#define RING 65536                     /* 1.4 s at 48 kHz */
typedef struct { float x[RING]; atomic_uint in, out; } ring;
static unsigned have(ring *r) { return atomic_load(&r->in) - atomic_load(&r->out); }
static void put(ring *r, float v) {    /* full: the newest is lost */
  unsigned i = atomic_load_explicit(&r->in, memory_order_relaxed);
  if (i - atomic_load(&r->out) >= RING) return;
  r->x[i % RING] = v;
  atomic_store(&r->in, i + 1);
}
static float take(ring *r) {
  unsigned o = atomic_load_explicit(&r->out, memory_order_relaxed);
  if (o == atomic_load(&r->in)) return 0;
  float v = r->x[o % RING];
  atomic_store(&r->out, o + 1);
  return v;
}
static void drop(ring *r) { atomic_store(&r->out, atomic_load(&r->in)); }   /* the reader */

static ring rx_in, rx_out, tx_in, tx_out;      /* 8 k, 48 k, 16 k, 48 k */

/* ---- filters: Blackman-windowed sincs ---- */
#define T6 120                         /* 48 <-> 8 kHz: to 2.5 kHz whole, from 4.8 kHz nothing */
#define T3 144                         /* 48 <-> 16 kHz: to 6.6 kHz whole, from 8.6 kHz nothing */
static float h6[T6], h3[T3];
static void design(float *h, int n, double fc) {
  double sum = 0;
  for (int i = 0; i < n; i++) {
    double k = i - (n - 1) / 2.0;
    double w = 0.42 - 0.5 * cos(2 * M_PI * i / (n - 1)) + 0.08 * cos(4 * M_PI * i / (n - 1));
    double v = (k == 0 ? 2 * fc : sin(2 * M_PI * fc * k) / (M_PI * k)) * w;
    h[i] = (float)v;
    sum += v;
  }
  for (int i = 0; i < n; i++) h[i] = (float)(h[i] / sum);
}
typedef struct { float z[T3]; int at, phase; } fir;
static int down(fir *f, const float *h, int n, int by, float in, float *out) {   /* 1 = a sample came out */
  f->z[f->at] = in;
  f->at = (f->at + 1) % n;
  if (++f->phase < by) return 0;
  f->phase = 0;
  float a = 0;
  for (int k = 0, i = f->at; k < n; k++) { a += h[k] * f->z[i]; if (++i == n) i = 0; }
  *out = a;
  return 1;
}
static void up(fir *f, const float *h, int n, int by, float in, float *out) {    /* `by` samples come out */
  int m = n / by;
  f->z[f->at] = in;
  for (int p = 0; p < by; p++) {
    float a = 0;
    for (int k = 0, i = f->at; k < m; k++) { a += h[k * by + p] * f->z[i]; if (--i < 0) i = m - 1; }
    out[p] = a * by;
  }
  f->at = (f->at + 1) % m;
}

/* ---- what the threads tell each other ---- */
static sem_t work;
static atomic_int version;
static atomic_uint rx_epoch, tx_epoch;         /* counts receiver starts and overs of ours */
static atomic_int keyed;                       /* an over is on */
static atomic_uint ending, tx_out_all;         /* the number of the over that's to end; of the one whose last sample is in tx_out */
static atomic_int in_sync, snr10, off10, mistuned, overs, calls;
static _Atomic float mic_peak;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;   /* the two texts */
static char my_text[36], got_text[36];
static atomic_int text_new;

/* ---- the thread ---- */
#define MADE_AT 0.48f                          /* RMS of what rade_tx() gives, its real part */
#define V1_GAIN 0.82f                          /* V1 is cut off at 1 at its 8 kHz: between those samples it goes to 1.2 */
#define LEAD 1440                              /* 30 ms */
static struct rade *r;
static rade_speech_enc *enc;
static rade_speech_dec *dec;
static rade_text_t text;
static float power;                            /* the receiver's sound at 8 kHz, its mean */
static int is_open, was_sync;                  /* the version it's open for */
static fir f_voice, f_signal;                  /* 16 to 48 kHz; 8 to 48 kHz */

static void got(rade_text_t t, const char *s, int n, void *x) {
  (void)t; (void)x;
  char c[36];
  int k = 0;
  for (int i = 0; i < n && k < 32; i++) if (s[i] > ' ' && s[i] < 127) c[k++] = s[i];   /* no spaces: it's one word of our state line */
  c[k] = 0;
  if (!k) return;
  pthread_mutex_lock(&lock);
  strcpy(got_text, c);
  pthread_mutex_unlock(&lock);
  atomic_fetch_add(&calls, 1);
}

static void afresh(int v) {
  if (r) rade_close(r);
  r = NULL;
  is_open = 0;
  atomic_store(&in_sync, 0);
  atomic_store(&mistuned, 0);
  was_sync = 0;
  power = 0;
  if (!v) return;
  r = rade_open((char *)"", RADE_VERBOSE_0 | (v == RV_V2 ? RADE_MODE_V2 : 0));
  if (!r) return;
  is_open = v;
  rade_speech_dec_reset(dec);
  rade_speech_enc_reset(enc);
  rade_text_rx_reset(text);
}

static void say(float x) {                     /* 16 kHz voice */
  float o[3];
  up(&f_voice, h3, T3, 3, x, o);
  for (int i = 0; i < 3; i++) put(&rx_out, o[i]);
}

static void receive(void) {
  static float feat[4096], eoo[1024];
  static RADE_COMP in[4096];
  static float left[RADE_SPEECH_NB_FEATURES];
  static int n_left;
  int n;
  while (r && (int)have(&rx_in) >= (n = rade_nin(r))) {
    /* to the level it was made at: the voice doesn't mind any, but the callsign is lost at a hundredth of it */
    float p = 1e-12f;
    for (int i = 0; i < n; i++) { in[i].real = take(&rx_in); in[i].imag = 0; p += in[i].real * in[i].real / n; }
    power += (p - power) * (power == 0 ? 1 : p > power ? 0.2f : 0.02f);
    float g = 2 * MADE_AT / sqrtf(power);
    for (int i = 0; i < n; i++) in[i].real *= g;
    int end = 0;
    int k = rade_rx(r, feat, &end, eoo, in);
    int s = rade_sync(r) != 0;
    if (s) {
      atomic_store(&snr10, (int)lrintf(10 * rade_snrdB_3k_est(r)));
      atomic_store(&off10, (int)lrintf(10 * rade_freq_offset(r)));
    }
    atomic_store(&mistuned, rade_mistune(r));
    if (end) atomic_fetch_add(&overs, 1);
    if (k > 0 && is_open == RV_V2) rade_text_rx_symbol(text, rade_rx_get_data_symbol(r));
    if (k > 0 && !end) {
      if (have(&rx_out) == 0) for (int i = 0; i < LEAD; i++) put(&rx_out, 0);
      if (have(&rx_out) < RING / 2)            /* the sound isn't taken: don't fall behind */
        for (int i = 0; i < k; i++) {
          left[n_left++] = feat[i];
          if (n_left < RADE_SPEECH_NB_FEATURES) continue;
          n_left = 0;
          float pcm[RADE_SPEECH_FRAME_SAMPLES];
          rade_speech_dec_frame(dec, left, pcm);
          for (int j = 0; j < RADE_SPEECH_FRAME_SAMPLES; j++) say(pcm[j]);
        }
    }
    if (was_sync && !s) { rade_text_rx_reset(text); n_left = 0; }
    was_sync = s;
    atomic_store(&in_sync, s);
  }
}

static void signal_out(const RADE_COMP *o, int n) {
  if (have(&tx_out) == 0) for (int i = 0; i < LEAD; i++) put(&tx_out, 0);
  float g = is_open == RV_V1 ? V1_GAIN : 1;
  for (int i = 0; i < n; i++) {
    float x[6];
    up(&f_signal, h6, T6, 6, o ? g * o[i].real : 0, x);
    for (int j = 0; j < 6; j++) put(&tx_out, x[j]);
  }
}

static void transmit(void) {
  static RADE_COMP o[8192];
  static float feat[4096];
  static int frames;                           /* 10 ms ones in feat */
  static unsigned over;
  unsigned e = atomic_load(&tx_epoch);
  if (e != over) {                             /* a new one */
    over = e;
    frames = 0;
    afresh(atomic_load(&version));
    memset(&f_signal, 0, sizeof f_signal);
  }
  if (!r || atomic_load(&tx_out_all) == over) { drop(&tx_in); return; }
  int need = rade_n_features_in_out(r) / RADE_SPEECH_NB_FEATURES;
  int last = atomic_load(&ending) == over;           /* read before the ring: all that was said is in it */
  for (;;) {
    int n = (int)have(&tx_in);
    if (n < RADE_SPEECH_FRAME_SAMPLES && !(last && (n || frames))) break;
    int16_t pcm[RADE_SPEECH_FRAME_SAMPLES];
    for (int i = 0; i < RADE_SPEECH_FRAME_SAMPLES; i++) pcm[i] = (int16_t)lrintf(32767 * take(&tx_in));   /* the end: silence */
    rade_speech_enc_frame(enc, pcm, feat + RADE_SPEECH_NB_FEATURES * frames);
    if (++frames < need) continue;
    frames = 0;
    if (is_open == RV_V2 && atomic_load(&text_new) > 0) rade_tx_set_data_symbol(r, rade_text_tx_next_symbol(text));
    signal_out(o, rade_tx(r, o, feat));
  }
  if (!last) return;
  signal_out(o, rade_tx_eoo(r, o));
  signal_out(NULL, T6 / 6);                    /* the filter's own end */
  atomic_store(&tx_out_all, over);
}

static void *run(void *x) {
  (void)x;
  unsigned heard = 0;
  int transmitting = 0, texted = 0;
  rade_initialize();
  enc = rade_speech_enc_open();
  dec = rade_speech_dec_open();
  text = rade_text_create();
  rade_text_set_rx_callback(text, got, NULL);
  rade_text_enable_rx_combine_confirm(text, 1);   /* a wrong callsign is worse than a late one (5 s on a good signal, 10 s at 0 dB) */
  if (!enc || !dec) return NULL;
  for (;;) {
    while (sem_wait(&work) != 0) { }
    while (sem_trywait(&work) == 0) { }        /* one round does for all of them */
    int v = atomic_load(&version);
    int t = atomic_load(&text_new);
    if (t != texted) {
      char s[36];
      pthread_mutex_lock(&lock);
      strcpy(s, my_text);
      pthread_mutex_unlock(&lock);
      if (s[0]) rade_text_generate_tx_string(text, s, (int)strlen(s));
      texted = t;
    }
    if (v && atomic_load(&keyed)) { transmitting = 1; transmit(); continue; }
    unsigned e = atomic_load(&rx_epoch);
    if (transmitting || v != is_open || e != heard) {
      transmitting = 0;
      heard = e;
      drop(&tx_in);
      drop(&rx_in);
      afresh(v);
      memset(&f_voice, 0, sizeof f_voice);
    }
    if (v) receive();
  }
  return NULL;
}

/* ---- from outside ---- */
static pthread_once_t once = PTHREAD_ONCE_INIT;
static void start(void) {
  design(h6, T6, 3650.0 / 48000);
  design(h3, T3, 7600.0 / 48000);
  sem_init(&work, 0, 0);
  pthread_t t;
  if (pthread_create(&t, NULL, run, NULL) == 0) pthread_detach(t);
}

void rv_set(int v) {
  if (v < RV_OFF || v > RV_V2) return;
  if (v) pthread_once(&once, start);
  if (atomic_exchange(&version, v) == v) return;
  atomic_fetch_add(&rx_epoch, 1);
  pthread_mutex_lock(&lock);
  got_text[0] = 0;
  pthread_mutex_unlock(&lock);
  if (!v) { atomic_store(&in_sync, 0); atomic_store(&mistuned, 0); }
  pthread_once(&once, start);
  sem_post(&work);
}
int rv_get(void) { return atomic_load(&version); }

void rv_call(const char *t) {
  char c[36];
  int k = 0;
  for (; t && *t && k < 32; t++) if (*t > ' ' && *t < 127) c[k++] = *t;
  c[k] = 0;
  pthread_mutex_lock(&lock);
  int same = !strcmp(c, my_text);
  strcpy(my_text, c);
  pthread_mutex_unlock(&lock);
  if (same) return;
  int n = atomic_load(&text_new);              /* its sign: there is one to send */
  n = (n < 0 ? -n : n) + 1;
  atomic_store(&text_new, c[0] ? n : -n);
}

void rv_rx_gap(void) { atomic_fetch_add(&rx_epoch, 1); }

void rv_rx(const float *in, float *out, int n, float between) {
  static fir f;
  static unsigned epoch;
  static float mix;                            /* 1 = the voice, 0 = the receiver */
  unsigned e = atomic_load(&rx_epoch);
  if (e != epoch) { epoch = e; drop(&rx_out); memset(&f, 0, sizeof f); mix = 0; }
  int s = atomic_load(&in_sync);
  for (int i = 0; i < n; i++) {
    float x, own = in[i];
    if (down(&f, h6, T6, 6, own, &x)) put(&rx_in, x);
    int voice = have(&rx_out) > 0;
    mix += ((s || voice ? 1.0f : 0.0f) - mix) * (1.0f / 240);   /* 5 ms */
    out[i] = (voice ? take(&rx_out) : 0) + (1 - mix) * between * own;
  }
  sem_post(&work);
}

float rv_tx(float mic) {
  static fir f;
  static int posted;
  if (!atomic_load(&keyed)) {
    drop(&tx_out);
    memset(&f, 0, sizeof f);
    atomic_fetch_add(&tx_epoch, 1);
    atomic_store(&keyed, 1);
  }
  float a = fabsf(mic), p = atomic_load(&mic_peak), x;
  while (a > p && !atomic_compare_exchange_weak(&mic_peak, &p, a)) { }
  if (mic > 1) mic = 1;
  if (mic < -1) mic = -1;
  if (atomic_load(&ending) != atomic_load(&tx_epoch) && down(&f, h3, T3, 3, mic, &x)) put(&tx_in, x > 1 ? 1 : x < -1 ? -1 : x);
  if (++posted >= 240) { posted = 0; sem_post(&work); }
  return take(&tx_out);
}
void rv_tx_end(void) { atomic_store(&ending, atomic_load(&tx_epoch)); sem_post(&work); }
int rv_tx_done(void) { return !atomic_load(&keyed) || (atomic_load(&tx_out_all) == atomic_load(&tx_epoch) && have(&tx_out) == 0); }
void rv_tx_stop(void) {
  if (!atomic_exchange(&keyed, 0)) return;
  atomic_fetch_add(&rx_epoch, 1);
  sem_post(&work);
}
int rv_tx_on(void) { return atomic_load(&keyed); }

void rv_get_state(rv_state *s) {
  memset(s, 0, sizeof *s);
  s->version = atomic_load(&version);
  s->sync = atomic_load(&in_sync);
  s->snr = s->sync ? atomic_load(&snr10) / 10.0f : 0;
  s->offset = s->sync ? atomic_load(&off10) / 10.0f : 0;
  s->mistune = s->sync ? 0 : atomic_load(&mistuned);
  s->overs = atomic_load(&overs);
  s->mic = atomic_exchange(&mic_peak, 0.0f);
  s->calls = atomic_load(&calls);
  pthread_mutex_lock(&lock);
  strcpy(s->call, got_text);
  pthread_mutex_unlock(&lock);
}
