/*
 * netcheck.c — is the link to the HL2 steady enough for PureSignal?
 *
 * Randal, 2026-12-13, after advice from Heiko Amft DL1BZ: WiFi (and, on his iPhone, even a USB-C
 * Ethernet adapter) hands packets over in bursts instead of a steady stream, and PureSignal on the
 * phone needs the steady stream. So:
 *
 *   1. PureSignal may only be switched on when the phone runs the radio over the USB Ethernet link
 *      (droid_netcheck_set_link(1), RadioService.kt). On WiFi, with an IQ recording, and in remote
 *      (droidhpsdr-server never calls it) it stays locked: the default is locked.
 *   2. Every packet from the radio is timed here, so we can see whether Android delivers bursts too.
 *
 * How: the linker sends old_protocol.c's recvfrom() through __wrap_recvfrom (CMakeLists.txt), so
 * upstream stays unchanged. For each EP6 packet (the radio's 1032-byte data packets) it notes the
 * arrival time and sequence number, and reads the HL2's own report of its TX buffer (C3 of the
 * address-0 reply, as old_protocol.c does: bit 7 under/overflow, bits 6..0 the count in 32 samples).
 *
 * Every second it closes a "window": packets per second, the biggest gap between two packets, how
 * bunched up they came (the "burst depth": how far the packets drifted ahead of and behind a steady
 * clock, i.e. how much buffer it takes to even them out), lost and out-of-order packets, and while
 * transmitting the HL2's TX buffer at its lowest and its under/overflows. The loop thread
 * (droid_netcheck_poll, from droid_ps_poll) writes the windows to <files>/netcheck.log and keeps a
 * summary for the PureSignal drawer.
 *
 * Verdict per window (first guesses, to be tuned from real measurements; docs/HARDWARE.md):
 *   bad:      a lost or out-of-order packet, a TX buffer under/overflow, or a gap or burst depth
 *             over 30 ms (deskHPSDR gives the HL2 40 ms of TX buffer when PureSignal is on);
 *   marginal: a gap or burst depth over 10 ms, or the TX buffer down to under 10 ms;
 *   good:     everything else.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <errno.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>

#include "discovered.h"
#include "droid_app.h"

int radio_is_transmitting(void);   /* radio.h: pulls in GTK types we don't need here */
extern int device;

/* ---- the gate ---- */

static atomic_int link_ok;          /* 1: the phone runs the radio over USB Ethernet */

int droid_ps_link_ok(void) { return atomic_load(&link_ok); }

/* ---- the receive thread's side ---- */

#define NC_MAX 65536                /* packets per window, at most (384 kHz with PS: about 10000/s) */
#define NC_RING 16                  /* finished windows waiting for the loop thread */

typedef struct {
  double start, secs;               /* CLOCK_MONOTONIC, length */
  int packets, lost, misorder, restarts;
  double rate, mean_ms, max_gap_ms, burst_ms;
  int tx, ps;                       /* some of it while transmitting / with PureSignal on */
  double fifo_min_ms;               /* the HL2's TX buffer at its lowest while transmitting; -1: no report */
  int underruns, overruns;
  int level;                        /* 0 good, 1 marginal, 2 bad */
  int gen;                          /* the check it belongs to: one from before a reset is dropped */
} nc_window;

static double ts[NC_MAX];           /* arrival times of this window's packets */
static uint32_t sq[NC_MAX];         /* their sequence numbers, from the window's first */
static int nts;
static uint32_t seq0, next_seq;
static int have_seq;
static nc_window cur;
static int tx_seen_ok;              /* old_protocol.c's tx_fifo_flag: "underflow" counts only once it went away */
static int last_flag;

static nc_window ring[NC_RING];
static atomic_int ring_head, ring_tail;
static atomic_int gen;              /* grows with each reset (a start, "New check"); both threads follow it */
static int rx_gen;                  /* the receive thread's */

static double now_s(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec + t.tv_nsec * 1e-9;
}

static void win_open(double t) {
  memset(&cur, 0, sizeof cur);
  cur.start = t;
  cur.fifo_min_ms = -1;
  cur.gen = rx_gen;
  nts = 0;   /* the sequence check carries on across windows: a packet lost at the boundary still counts */
}

static void win_close(double t) {
  cur.secs = t - cur.start;
  cur.packets = nts;
  if (nts >= 2 && sq[nts - 1] > 0) {
    /* the steady clock: the packets' own average spacing, by sequence number (a lost packet leaves a gap) */
    double per = (ts[nts - 1] - ts[0]) / sq[nts - 1];
    double lo = 0, hi = 0, mg = 0;
    for (int i = 0; i < nts; i++) {
      double d = ts[i] - ts[0] - sq[i] * per;
      if (d < lo) lo = d;
      if (d > hi) hi = d;
      if (i && ts[i] - ts[i - 1] > mg) mg = ts[i] - ts[i - 1];
    }
    cur.mean_ms = per * 1e3;
    cur.rate = per > 0 ? 1.0 / per : 0;
    cur.max_gap_ms = mg * 1e3;
    cur.burst_ms = (hi - lo) * 1e3;
  }
  int bad = cur.lost || cur.misorder || cur.underruns || cur.overruns || cur.max_gap_ms > 30 || cur.burst_ms > 30;
  int marginal = cur.max_gap_ms > 10 || cur.burst_ms > 10 || (cur.fifo_min_ms >= 0 && cur.fifo_min_ms < 10);
  cur.level = bad ? 2 : marginal ? 1 : 0;
  if (nts >= 2) {
    int h = atomic_load(&ring_head), n = (h + 1) % NC_RING;
    if (n != atomic_load(&ring_tail)) {   /* full: the loop thread is stuck; drop it rather than wait */
      ring[h] = cur;
      atomic_store(&ring_head, n);
    }
  }
  win_open(t);
}

/* the HL2's report of its TX buffer, in one of the packet's two 512-byte frames */
static void hl2_fifo(const unsigned char *f, int tx) {
  if (f[0] != 0x7F || f[1] != 0x7F || f[2] != 0x7F) return;
  if (((f[3] >> 3) & 0x1F) != 0) return;   /* only the address-0 reply carries it */
  int c3 = f[6], flag = c3 & 0xC0;
  if (!tx) { tx_seen_ok = 0; last_flag = 0; return; }
  /* after RX -> TX the HL2 says "underflow" until its buffer starts filling: as old_protocol.c */
  if (flag != 0x80) tx_seen_ok = 1;
  if (!tx_seen_ok) return;
  if (flag == 0x80 && last_flag != 0x80) cur.underruns++;
  if (flag == 0xC0 && last_flag != 0xC0) cur.overruns++;
  last_flag = flag;
  if (!(c3 & 0x80)) {
    double ms = (c3 & 0x7F) * 32 / 48.0;   /* 32 samples a step, at 48 kHz */
    if (cur.fifo_min_ms < 0 || ms < cur.fifo_min_ms) cur.fifo_min_ms = ms;
  }
}

static void packet(const unsigned char *b) {
  double t = now_s();
  uint32_t s = (uint32_t)b[4] << 24 | (uint32_t)b[5] << 16 | (uint32_t)b[6] << 8 | b[7];
  int g = atomic_load(&gen);
  if (g != rx_gen || cur.start == 0) {
    rx_gen = g;
    win_open(t);
  }
  /* sequence 0, or a big jump either way: the radio restarted its stream (start, PureSignal on/off,
   * sample rate), not a gap and not a loss; the count starts again from here */
  if (have_seq && (s == 0 || (s < next_seq && next_seq - s >= 1000) || (s > next_seq && s - next_seq >= 100000))) {
    if (nts >= 2) cur.restarts++;
    win_close(t);
    have_seq = 0;
  }
  if (have_seq && s != next_seq) {
    if (s > next_seq) {
      cur.lost += s - next_seq;
    } else {
      cur.misorder++;
      return;   /* old_protocol.c drops a late EP6 packet too */
    }
  }
  have_seq = 1;
  if (nts == 0) seq0 = s;
  next_seq = s + 1;
  if (nts < NC_MAX) {
    ts[nts] = t;
    sq[nts] = s - seq0;
    nts++;
  }
  int tx = radio_is_transmitting();
  if (tx) cur.tx = 1;
  if (tx && droid_ps_is_on()) cur.ps = 1;
  if (device == DEVICE_HERMES_LITE2) {
    hl2_fifo(b + 8, tx);
    hl2_fifo(b + 520, tx);
  }
  if (t - cur.start >= 1.0 || nts >= NC_MAX) win_close(t);
}

static void look(const void *buf, ssize_t r) {
  const unsigned char *b = buf;
  if (r == 1032 && b[0] == 0xEF && b[1] == 0xFE && b[2] == 1 && b[3] == 6) packet(b);
}

/* -Wl,--wrap=recvfrom,--wrap=__recvfrom_chk (the second is what a fortified build calls) */
ssize_t __real_recvfrom(int fd, void *buf, size_t len, int flags, struct sockaddr *a, socklen_t *al);
ssize_t __real___recvfrom_chk(int fd, void *buf, size_t len, size_t buflen, int flags, struct sockaddr *a,
                              socklen_t *al);

ssize_t __wrap_recvfrom(int fd, void *buf, size_t len, int flags, struct sockaddr *a, socklen_t *al) {
  ssize_t r = __real_recvfrom(fd, buf, len, flags, a, al);
  int e = errno;
  look(buf, r);
  errno = e;
  return r;
}

ssize_t __wrap___recvfrom_chk(int fd, void *buf, size_t len, size_t buflen, int flags, struct sockaddr *a,
                              socklen_t *al) {
  ssize_t r = __real___recvfrom_chk(fd, buf, len, buflen, flags, a, al);
  int e = errno;
  look(buf, r);
  errno = e;
  return r;
}

/* ---- the loop thread's side: the log and the summary ---- */

static pthread_mutex_t sum_lock = PTHREAD_MUTEX_INITIALIZER;
static nc_window last;              /* the newest window */
static int sum_gen;                 /* the check the summary is for (under sum_lock) */
static struct {
  double secs, tx_secs, worst_gap, worst_burst, fifo_min;
  int windows, marginal, bad, lost, misorder, underruns, overruns, have;
} sum;
static char log_path[512];
static FILE *log_fp;
static double rx_quiet_since;       /* good receive-only windows are logged once a minute, summed up */
static nc_window rx_acc;
static int rx_acc_n;

static void sum_reset(void) {
  memset(&sum, 0, sizeof sum);
  sum.fifo_min = -1;
  memset(&last, 0, sizeof last);
  rx_acc_n = 0;
}

static const char *word(int level) { return level == 2 ? "BAD" : level == 1 ? "marginal" : "good"; }

static void log_open(void) {
  if (log_fp || !log_path[0]) return;
  struct stat st;
  if (stat(log_path, &st) == 0 && st.st_size > 2 * 1024 * 1024) {   /* keep it small: the older half goes */
    char old[530];
    snprintf(old, sizeof old, "%s.old", log_path);
    rename(log_path, old);
  }
  log_fp = fopen(log_path, "a");
}

static void log_line(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
static void log_line(const char *fmt, ...) {
  log_open();
  if (!log_fp) return;
  time_t t = time(NULL);
  struct tm tm;
  localtime_r(&t, &tm);
  char when[32];
  strftime(when, sizeof when, "%Y-%m-%d %H:%M:%S", &tm);
  fprintf(log_fp, "%s  ", when);
  va_list ap;
  va_start(ap, fmt);
  vfprintf(log_fp, fmt, ap);
  va_end(ap);
  fputc('\n', log_fp);
  fflush(log_fp);
}

static void log_window(const nc_window *w, const char *what) {
  char fifo[80] = "", m[16] = "?";
  if (w->fifo_min_ms >= 0) snprintf(m, sizeof m, "%.1f", w->fifo_min_ms);
  if (w->tx) snprintf(fifo, sizeof fifo, "  TX buffer min %s ms, under %d, over %d", m, w->underruns, w->overruns);
  log_line("%-8s %5.1f s  %6.0f pkt/s  gap max %5.1f ms  burst %5.1f ms  lost %d  late %d%s%s  -> %s", what, w->secs,
           w->rate, w->max_gap_ms, w->burst_ms, w->lost, w->misorder, fifo, w->restarts ? "  (restarted)" : "",
           word(w->level));
}

static void flush_rx_acc(void) {
  if (!rx_acc_n) return;
  log_window(&rx_acc, "RX");
  rx_acc_n = 0;
}

void droid_netcheck_poll(void) {
  pthread_mutex_lock(&sum_lock);
  int g = atomic_load(&gen), button = g != sum_gen;   /* a start resets sum_gen itself: this is "New check" */
  if (button) {
    sum_reset();
    sum_gen = g;
  }
  pthread_mutex_unlock(&sum_lock);
  if (button) log_line("new check (button)");
  while (atomic_load(&ring_tail) != atomic_load(&ring_head)) {
    int t = atomic_load(&ring_tail);
    nc_window w = ring[t];
    atomic_store(&ring_tail, (t + 1) % NC_RING);
    pthread_mutex_lock(&sum_lock);
    if (w.gen != sum_gen) {   /* measured before the reset */
      pthread_mutex_unlock(&sum_lock);
      continue;
    }
    last = w;
    sum.have = 1;
    sum.windows++;
    sum.secs += w.secs;
    if (w.tx) sum.tx_secs += w.secs;
    if (w.level == 1) sum.marginal++;
    if (w.level == 2) sum.bad++;
    sum.lost += w.lost;
    sum.misorder += w.misorder;
    sum.underruns += w.underruns;
    sum.overruns += w.overruns;
    if (w.max_gap_ms > sum.worst_gap) sum.worst_gap = w.max_gap_ms;
    if (w.burst_ms > sum.worst_burst) sum.worst_burst = w.burst_ms;
    if (w.fifo_min_ms >= 0 && (sum.fifo_min < 0 || w.fifo_min_ms < sum.fifo_min)) sum.fifo_min = w.fifo_min_ms;
    pthread_mutex_unlock(&sum_lock);
    /* the log: every second while transmitting or when something is off; quiet receive once a minute */
    if (w.tx || w.level) {
      flush_rx_acc();
      log_window(&w, w.tx ? (w.ps ? "TX+PS" : "TX") : "RX");
      if (w.level == 2) droid_log("netcheck: %s window: gap %.1f ms, burst %.1f ms, lost %d, TX under %d",
                                  w.tx ? "TX" : "RX", w.max_gap_ms, w.burst_ms, w.lost, w.underruns);
    } else {
      if (!rx_acc_n) { rx_acc = w; rx_quiet_since = w.start; }
      else {
        rx_acc.rate = (rx_acc.rate * rx_acc.secs + w.rate * w.secs) / (rx_acc.secs + w.secs);
        rx_acc.secs += w.secs;
        if (w.max_gap_ms > rx_acc.max_gap_ms) rx_acc.max_gap_ms = w.max_gap_ms;
        if (w.burst_ms > rx_acc.burst_ms) rx_acc.burst_ms = w.burst_ms;
        rx_acc.restarts += w.restarts;
      }
      rx_acc_n++;
      if (w.start - rx_quiet_since >= 60) flush_rx_acc();
    }
  }
}

/* RadioService, before each start: Ethernet or not, and where the log goes. Clears the summary. */
void droid_netcheck_set_link(int ethernet, const char *dir) {
  atomic_store(&link_ok, ethernet != 0);
  pthread_mutex_lock(&sum_lock);
  sum_reset();
  sum_gen = atomic_fetch_add(&gen, 1) + 1;
  pthread_mutex_unlock(&sum_lock);
  if (dir && dir[0] && strlen(dir) < sizeof log_path - 16) {
    char p[sizeof log_path];
    snprintf(p, sizeof p, "%s/netcheck.log", dir);
    if (strcmp(p, log_path)) {
      if (log_fp) fclose(log_fp);
      log_fp = NULL;
      snprintf(log_path, sizeof log_path, "%s", p);
    }
  }
  log_line("start: %s, PureSignal %s", ethernet ? "USB Ethernet" : "not Ethernet (WiFi)",
           ethernet ? "allowed" : "locked");
}

/* The drawer's "New check" */
void droid_netcheck_reset(void) { atomic_fetch_add(&gen, 1); }

/* For the drawer: see droid_app.h NC_* */
void droid_netcheck_get(double *o) {
  pthread_mutex_lock(&sum_lock);
  o[NC_LINK_OK] = atomic_load(&link_ok);
  o[NC_REFUSED] = droid_ps_link_refused();
  o[NC_HAVE] = sum.have;
  o[NC_LEVEL] = last.level;
  o[NC_RATE] = last.rate;
  o[NC_GAP] = last.max_gap_ms;
  o[NC_BURST] = last.burst_ms;
  o[NC_SECS] = sum.secs;
  o[NC_TX_SECS] = sum.tx_secs;
  o[NC_WORST_GAP] = sum.worst_gap;
  o[NC_WORST_BURST] = sum.worst_burst;
  o[NC_LOST] = sum.lost + sum.misorder;
  o[NC_UNDERRUNS] = sum.underruns;
  o[NC_OVERRUNS] = sum.overruns;
  o[NC_FIFO_MIN] = sum.fifo_min;
  o[NC_MARGINAL] = sum.marginal;
  o[NC_BAD] = sum.bad;
  o[NC_WINDOWS] = sum.windows;
  pthread_mutex_unlock(&sum_lock);
}
