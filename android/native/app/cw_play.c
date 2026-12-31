/*
 * cw_play.c — a MIDI keyer's key presses, each at its own time (REMOTE-PLAN section 9 B; GitHub issue 1).
 *
 * The keyer (an RP2350 board, a contest logger...) sends two notes: PTT and the key. Handled the moment they arrive, the
 * dits are as uneven as the way here: in Remote the network, in Direct the loop thread's 4 ms rounds. So each one comes
 * here with the time it is due (CLOCK_MONOTONIC, us), a fixed while after it was pressed:
 *   - PTT down goes out at once, before its turn: the relays and the amplifier get the delay as a head start;
 *   - the key and PTT up go out when they are due. A PTT up still waiting when PTT goes down again is forgotten: one over;
 *   - a press whose release is due by now too was too late: nothing goes out, never a longer key-down;
 *   - the horizon (server only): how far we know what the key did. A key still down GRACE after it goes up by itself, and
 *     stays up until the next press: the phone may be gone.
 * The times come from midi_app.c in Direct and server/key_net.c in Remote.
 *
 * What is due is looked at once for every sample transmitter.c makes (the linker sends tx_add_mic_sample() here first), on a
 * clock that counts those samples: they may come in bursts, a dit is as many of them as it should be all the same. That
 * clock follows the computer's: quickly before an over's first press (the samples pause as the radio goes to transmit), by
 * 0.5 % at most once it keys, or the first dits come out short. And the key is set by the thread that counts it: set from another one,
 * upstream's count (cw_key_down) can lose a release now and then, 20 s of carrier. The key goes down only while the keyer's
 * PTT has the radio (midi_app.c, with all of transmit.c's checks), for 20 s at most as in actions.c.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <string.h>
#include <time.h>
#include <gtk/gtk.h>

#include "radio.h"
#include "transmitter.h"
#include "droid_app.h"

#define N 64
#define GRACE 40000         /* us past the horizon a key may stay down */
#define DOWN_MAX 960000     /* samples: actions.c CW_KEYER_KEYDOWN */
#define FAR_OFF 200000      /* us between the two clocks: the samples had stopped, start afresh */
#define NO_SAMPLES 300000

static struct { long long due; int kind, down; } q[N];
static int q_n;
static int held;            /* the keyer holds PTT */
static int want, on;        /* the key as it should be, and as it is */
static long long horizon;
static unsigned pressed, cut, missed;
static atomic_int busy;     /* there is something to look at */
static double clk;          /* the samples' clock (us): the transmitter's thread only */
static int keying;          /* the over's first press is out: the same thread's */
#define STEP (1e6 / 48000)
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;

long long droid_cwp_now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1000000LL + t.tv_nsec / 1000;
}

/* under lock: what is due by t */
static void play(long long t) {
  while (q_n && q[0].due <= t) {
    if (q[0].kind == CWP_PTT) {   /* up: down never waits here */
      held = want = 0;
      droid_midi_cw_ptt(0);
    } else if (q[0].down) want = held;
    else {
      if (want && !on) missed++;
      want = 0;
    }
    memmove(q, q + 1, sizeof q[0] * (size_t)--q_n);
  }
}

static void sample(void) {
  long long now = droid_cwp_now();
  double off = now - clk;
  if (off > FAR_OFF || off < -FAR_OFF) clk = now;
  else if (keying) clk += STEP + fmax(-STEP * 0.005, fmin(STEP * 0.005, off / 48000));
  else clk = fmin(now, clk + STEP + off / 4800);   /* never ahead: the rest of a burst would push it further */
  if (!atomic_load(&busy)) { keying = 0; return; }
  pthread_mutex_lock(&lock);
  play((long long)clk);
  if (want && horizon && now > horizon + GRACE) { want = 0; cut++; }
  int cw = droid_midi_cw_on();
  if (on && !cw) want = 0;   /* the over was ended: not on again with the next one */
  /* the last part: actions.c CW_KEYER_KEYDOWN; the paddle at the radio took over */
  if (want && !on && cw && radio_is_transmitting() && (!cw_keyer_internal || atomic_load(&MIDI_cw_is_active))) {
    on = keying = 1;
    pressed++;
    cw_key_up = 0;
    cw_key_down = DOWN_MAX;
  } else if (!want) {
    int was = on;
    on = 0;
    if (was || cw || !radio_is_transmitting()) cw_key_down = 0;   /* else somebody else may be keying by now */
  }
  if (!q_n && !want && !held) atomic_store(&busy, 0);
  pthread_mutex_unlock(&lock);
}

void __real_tx_add_mic_sample(TRANSMITTER *tx, float mic_sample);
void __wrap_tx_add_mic_sample(TRANSMITTER *tx, float mic_sample) {
  sample();
  __real_tx_add_mic_sample(tx, mic_sample);
}

/* the loop thread: a PTT up that waits though no samples come (the radio's data stopped) */
void droid_cwp_poll(void) {
  if (!atomic_load(&busy)) return;
  pthread_mutex_lock(&lock);
  play(droid_cwp_now() - NO_SAMPLES);
  pthread_mutex_unlock(&lock);
}

void droid_cwp_event(long long due, int kind, int down) {
  if (!droid_radio_running() || droid_midi_learning()) return;
  pthread_mutex_lock(&lock);
  if (kind == CWP_PTT && down) {
    int k = 0;
    for (int i = 0; i < q_n; i++) if (q[i].kind != CWP_PTT) q[k++] = q[i];
    if (k < q_n) droid_midi_cw_ptt(2);   /* that release still counts where an over was ended for it (TX timeout) */
    q_n = k;
    if (!held) want = 0;
    held = 1;
    droid_midi_cw_ptt(1);
  } else {
    if (q_n == N) {   /* nobody keys that fast: something is wrong */
      q_n = 0;
      want = 0;
    }
    if (q_n && due < q[q_n - 1].due) due = q[q_n - 1].due;   /* never out of order */
    q[q_n].due = due; q[q_n].kind = kind; q[q_n++].down = down;
  }
  atomic_store(&busy, 1);
  pthread_mutex_unlock(&lock);
}

void droid_cwp_horizon(long long us) {
  pthread_mutex_lock(&lock);
  horizon = us;
  pthread_mutex_unlock(&lock);
}

void droid_cwp_drop(int all) {   /* the key goes up with the next sample: busy stays until then */
  pthread_mutex_lock(&lock);
  want = 0;
  if (all || !droid_midi_cw_begins()) {   /* else a new over's PTT is on its way to the loop thread: what waits is that one's */
    int let_go = 0;
    for (int i = 0; i < q_n; i++) let_go |= q[i].kind == CWP_PTT;
    if (let_go) droid_midi_cw_ptt(2);     /* its release did come */
    q_n = held = 0;
  }
  pthread_mutex_unlock(&lock);
}

int droid_cwp_idle(void) {
  pthread_mutex_lock(&lock);
  int r = !q_n && !want;
  pthread_mutex_unlock(&lock);
  return r;
}

void droid_cwp_counts(unsigned *p, unsigned *c, unsigned *m) {
  pthread_mutex_lock(&lock);
  *p = pressed; *c = cut; *m = missed;
  pthread_mutex_unlock(&lock);
}
