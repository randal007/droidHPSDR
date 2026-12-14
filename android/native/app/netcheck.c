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
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>

#include "discovered.h"
#include "tx_off.h"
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
  double outage_ms;                  /* a dropout ended in this window: how long there was no data */
  uint32_t wrap_at;                 /* the radio's packet counter went back to 0 after this number */
  uint32_t restart_at;              /* the stream started again after this number */
  int level;                        /* 0 good, 1 marginal, 2 bad */
  int gen;                          /* the check it belongs to: one from before a reset is dropped */
} nc_window;

static double ts[NC_MAX];           /* arrival times of this window's packets */
static uint32_t sq[NC_MAX];         /* their place in the stream, counted from the window's first */
static int nts;
static uint32_t next_seq, last_pos;
static double last_t;               /* the last packet's arrival */
static atomic_llong last_pkt_ns;    /* the same for the loop thread's dropout watch; 0 = none since the start */
static atomic_llong outage_ns;      /* something said the data stopped, at this time; 0 = nothing pending */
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
  if (cur.outage_ms > cur.max_gap_ms) cur.max_gap_ms = cur.outage_ms;
  int bad = cur.lost || cur.misorder || cur.underruns || cur.overruns || cur.max_gap_ms > 30 || cur.burst_ms > 30;
  int marginal = cur.max_gap_ms > 10 || cur.burst_ms > 10 || (cur.fifo_min_ms >= 0 && cur.fifo_min_ms < 10);
  cur.level = bad ? 2 : marginal ? 1 : 0;
  if (nts >= 2 || cur.outage_ms > 0) {
    int h = atomic_load(&ring_head), n = (h + 1) % NC_RING;
    if (n != atomic_load(&ring_tail)) {   /* full: the loop thread is stuck; drop it rather than wait */
      ring[h] = cur;
      atomic_store(&ring_head, n);
    }
  }
  win_open(t);
}

/* the HL2's report of its TX buffer, in one of the packet's two 512-byte frames */
static void hl2_fifo(const unsigned char *f, int tx, double t) {
  static int under_pending;   /* ran dry: counted once it refills while still transmitting */
  static double tx_since;     /* key-down; its lowest level counts from 200 ms after (it fills from 0 first) */
  static double ending_until; /* key-up draining (tx_off.c), and 0.3 s on: the HL2 empties its buffer, it doesn't
                               * count. Not until RX: a VOX or PTT re-key cancels the drain and goes on sending */
  if (f[0] != 0x7F || f[1] != 0x7F || f[2] != 0x7F) return;
  if (((f[3] >> 3) & 0x1F) != 0) return;   /* only the address-0 reply carries it */
  int c3 = f[6], flag = c3 & 0xC0;
  if (!tx) {
    /* back to receive: the app stops sending and the HL2 empties its buffer before it switches over, so
     * an "underflow" nothing came after is the end of the transmission, not a dropout (seen on the radio) */
    tx_seen_ok = 0; last_flag = 0; under_pending = 0; tx_since = 0; ending_until = 0;
    return;
  }
  if (tx_since == 0) tx_since = t;
  if (tx_off_pending_target(TX_OFF_TARGET_MOX) || tx_off_pending_target(TX_OFF_TARGET_VOX)) ending_until = t + 0.3;
  /* after RX -> TX the HL2 says "underflow" until its buffer starts filling: as old_protocol.c */
  if (flag != 0x80) tx_seen_ok = 1;
  if (!tx_seen_ok) return;
  if (t < ending_until) under_pending = 0;   /* emptying at key-up, and a re-key refilling it: not a dropout */
  else if (flag == 0x80 && last_flag != 0x80) under_pending = 1;
  if (flag != 0x80 && under_pending) { cur.underruns++; under_pending = 0; }
  if (flag == 0xC0 && last_flag != 0xC0) cur.overruns++;
  last_flag = flag;
  if (!(c3 & 0x80) && t - tx_since >= 0.2 && t >= ending_until) {
    double ms = (c3 & 0x7F) * 32 / 48.0;   /* 32 samples a step, at 48 kHz */
    if (cur.fifo_min_ms < 0 || ms < cur.fifo_min_ms) cur.fifo_min_ms = ms;
  }
}

/* Test switch (Randal, 2026-12-13): is the stream steadier when the thread that reads it runs at a higher
 * priority? Gaps were 7-14 ms while the phone ran Bluetooth music and call audio at once, 2-5 ms otherwise.
 * Set from the drawer, applied by the receive thread itself (a thread can only renice itself here). */
static atomic_int boost_want, boost_state, boost_nice;   /* state: 0 off, 1 on, 2 Android refused */
static int boost_applied, boost_orig;                    /* the receive thread's own */

static void boost_apply(int on) {
  int e = errno;
  if (on) {
    errno = 0;
    boost_orig = getpriority(PRIO_PROCESS, 0);   /* on Linux: this thread */
    if (errno) boost_orig = 0;
    atomic_store(&boost_state, setpriority(PRIO_PROCESS, 0, -19) == 0 ? 1 : 2);
  } else {
    setpriority(PRIO_PROCESS, 0, boost_orig);
    atomic_store(&boost_state, 0);
  }
  atomic_store(&boost_nice, getpriority(PRIO_PROCESS, 0));
  boost_applied = on;
  errno = e;
}

void droid_netcheck_set_boost(int on) { atomic_store(&boost_want, on != 0); }

static void packet(const unsigned char *b) {
  double t = now_s();
  int bw = atomic_load(&boost_want);
  if (bw != boost_applied) boost_apply(bw);
  uint32_t s = (uint32_t)b[4] << 24 | (uint32_t)b[5] << 16 | (uint32_t)b[6] << 8 | b[7];
  int g = atomic_load(&gen);
  if (g != rx_gen || cur.start == 0) {
    rx_gen = g;
    win_open(t);
  }
  uint32_t step = 1;   /* how far on in the stream this packet is from the last one */
  if (have_seq && s == 0 && next_seq != 0 && t - last_t < 0.03) {
    /* back to 0 with no pause: the radio's counter wrapped (the HL2's seems to at 2^20), not a restart */
    cur.wrap_at = next_seq - 1;
  } else if (have_seq && (s == 0 || (s < next_seq && next_seq - s >= 1000) || (s > next_seq && s - next_seq >= 100000))) {
    /* sequence 0 after a pause, or a big jump: the radio started its stream again (start, PureSignal on/off,
     * sample rate): not a gap and not a loss; the count starts again from here */
    uint32_t at = next_seq - 1;
    if (nts >= 2) cur.restarts++;
    win_close(t);
    cur.restart_at = at;
    have_seq = 0;
  } else if (have_seq && s != next_seq) {
    if (s > next_seq) {
      cur.lost += s - next_seq;
      step += s - next_seq;
    } else {
      cur.misorder++;
      return;   /* old_protocol.c drops a late EP6 packet too */
    }
  }
  /* a dropout: something said the data stopped (the loop thread saw none for over a second, or the Ethernet
   * went), and this packet is the first after a pause of over a second; the pause is the dropout. Packets
   * still in flight just after "Ethernet lost" don't end it. A flag older than 2 min is dropped, and a Stop,
   * a change of link and "New check" clear it (droid_netcheck_forget). */
  long long o = atomic_load(&outage_ns);
  if (o && t - o * 1e-9 > 120) {
    atomic_store(&outage_ns, 0);   /* old news: whatever it was, it isn't this pause */
  } else if (o && last_t > 0 && t - last_t > 1.0) {
    cur.outage_ms = (t - last_t) * 1e3;
    atomic_store(&outage_ns, 0);
  }
  have_seq = 1;
  next_seq = s + 1;
  last_t = t;
  atomic_store(&last_pkt_ns, (long long)(t * 1e9));
  last_pos = nts == 0 ? 0 : last_pos + step;
  if (nts < NC_MAX) {
    ts[nts] = t;
    sq[nts] = last_pos;
    nts++;
  }
  int tx = radio_is_transmitting();
  if (tx) cur.tx = 1;
  if (tx && droid_ps_is_on()) cur.ps = 1;
  if (device == DEVICE_HERMES_LITE2) {
    hl2_fifo(b + 8, tx, t);
    hl2_fifo(b + 520, tx, t);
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
  int windows, marginal, bad, lost, misorder, underruns, overruns, have, outages;
  double worst_outage;
} sum;
/* The main screen's link line (Randal's pick "A", 2026-12-13): the last 10 s, whatever check is running */
#define NC_RECENT 16
typedef struct { double end, gap; int lost, dry, tx; double fifo, outage; } nc_recent;
static nc_recent recent[NC_RECENT];
static int recent_n;                /* under sum_lock */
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
  char extra[96] = "";
  if (w->outage_ms > 0) snprintf(extra, sizeof extra, "  DROPOUT: no data for %.1f s", w->outage_ms / 1e3);
  else if (w->restart_at) snprintf(extra, sizeof extra, "  (stream restarted after packet %u)", w->restart_at);
  else if (w->wrap_at) snprintf(extra, sizeof extra, "  (the radio's counter wrapped after %u)", w->wrap_at);
  log_line("%-8s %5.1f s  %6.0f pkt/s  gap max %5.1f ms  burst %5.1f ms  lost %d  late %d%s%s  -> %s", what, w->secs,
           w->rate, w->max_gap_ms, w->burst_ms, w->lost, w->misorder, fifo, extra, word(w->level));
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
  static int boost_logged;
  int bs = atomic_load(&boost_state);
  if (bs != boost_logged) {
    boost_logged = bs;
    if (bs == 1) log_line("test switch on: the receive thread at priority %d", atomic_load(&boost_nice));
    else if (bs == 2) log_line("test switch on, but Android refused the priority (still %d)", atomic_load(&boost_nice));
    else log_line("test switch off: the receive thread back at priority %d", atomic_load(&boost_nice));
  }
  /* the radio runs (this is its loop thread) but nothing came for over a second: a dropout began */
  long long lp = atomic_load(&last_pkt_ns), none = 0;
  if (lp && now_s() - lp * 1e-9 > 1.0 && atomic_compare_exchange_strong(&outage_ns, &none, lp))
    log_line("no data from the radio for over a second");
  while (atomic_load(&ring_tail) != atomic_load(&ring_head)) {
    int t = atomic_load(&ring_tail);
    nc_window w = ring[t];
    atomic_store(&ring_tail, (t + 1) % NC_RING);
    pthread_mutex_lock(&sum_lock);
    recent[recent_n++ % NC_RECENT] = (nc_recent){w.start + w.secs, w.max_gap_ms, w.lost + w.misorder,
                                                         w.underruns + w.overruns, w.tx, w.fifo_min_ms, w.outage_ms};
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
    if (w.outage_ms > 0) {
      sum.outages++;
      if (w.outage_ms > sum.worst_outage) sum.worst_outage = w.outage_ms;
    }
    pthread_mutex_unlock(&sum_lock);
    /* the log: every second while transmitting or when something is off; quiet receive once a minute */
    if (w.tx || w.level || w.wrap_at || w.restart_at) {
      flush_rx_acc();
      log_window(&w, w.tx ? (w.ps ? "TX+PS" : "TX") : "RX");
      if (w.level == 2) droid_log("netcheck: %s window: gap %.1f ms, burst %.1f ms, lost %d, TX under %d, dropout %.1f s",
                                  w.tx ? "TX" : "RX", w.max_gap_ms, w.burst_ms, w.lost, w.underruns, w.outage_ms / 1e3);
    } else {
      if (!rx_acc_n) { rx_acc = w; rx_quiet_since = w.start; }
      else {
        rx_acc.rate = (rx_acc.rate * rx_acc.secs + w.rate * w.secs) / (rx_acc.secs + w.secs);
        rx_acc.secs += w.secs;
        if (w.max_gap_ms > rx_acc.max_gap_ms) rx_acc.max_gap_ms = w.max_gap_ms;
        if (w.burst_ms > rx_acc.burst_ms) rx_acc.burst_ms = w.burst_ms;
        rx_acc.restarts += w.restarts;
        if (w.wrap_at) rx_acc.wrap_at = w.wrap_at;
        if (w.restart_at) rx_acc.restart_at = w.restart_at;
      }
      rx_acc_n++;
      if (w.start - rx_quiet_since >= 60) flush_rx_acc();
    }
  }
}

/* RadioService, before each start: Ethernet or not, and where the log goes. Clears the summary. */
void droid_netcheck_set_link(int ethernet, const char *dir) {
  static int last_link = -1;
  atomic_store(&link_ok, ethernet != 0);
  /* a new check only when the link changes: the watchdog's restarts keep the summary (and a dropout in it) */
  if ((ethernet != 0) != last_link) droid_netcheck_forget();
  pthread_mutex_lock(&sum_lock);
  if ((ethernet != 0) != last_link) sum_reset();
  last_link = ethernet != 0;
  recent_n = 0;
  sum_gen = atomic_fetch_add(&gen, 1) + 1;
  pthread_mutex_unlock(&sum_lock);
  if (!atomic_load(&outage_ns)) atomic_store(&last_pkt_ns, 0);   /* a start, not a dropout: don't count the stop */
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

/* RadioService: the USB Ethernet went away (the stream stops): a dropout from the last packet on */
void droid_netcheck_link_lost(void) {
  long long lp = atomic_load(&last_pkt_ns), none = 0;
  if (lp) atomic_compare_exchange_strong(&outage_ns, &none, lp);
  log_line("USB Ethernet lost");
}

/* A Stop (the user's, not the watchdog's), a change of link, "New check": a pending dropout is forgotten */
void droid_netcheck_forget(void) {
  atomic_store(&outage_ns, 0);
  atomic_store(&last_pkt_ns, 0);
}

/* The drawer's "New check": a pending dropout is forgotten, but not when the last packet came (while no data
 * comes, the main screen's "no data" stays, and the dropout is flagged again for the new check) */
void droid_netcheck_reset(void) {
  atomic_store(&outage_ns, 0);
  atomic_fetch_add(&gen, 1);
}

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
  o[NC_OUTAGES] = sum.outages;
  o[NC_WORST_OUTAGE] = sum.worst_outage / 1e3;
  /* the last 10 s, for the main screen; the TX buffer over the last 2 s */
  double now = now_s();
  int n = recent_n < NC_RECENT ? recent_n : NC_RECENT, have = 0, lost = 0, dry = 0, tx = 0;
  double gap = 0, fifo = -1, drop = 0, newest = 0;
  for (int i = 0; i < n; i++) {
    nc_recent *r = &recent[i];
    if (now - r->end > 10) continue;
    have = 1;
    if (r->gap > gap && r->outage == 0) gap = r->gap;
    lost += r->lost;
    dry += r->dry;
    if (r->outage > drop) drop = r->outage;
    if (r->end > newest) { newest = r->end; tx = r->tx; }
    if (r->tx && now - r->end <= 2 && r->fifo >= 0 && (fifo < 0 || r->fifo < fifo)) fifo = r->fifo;
  }
  long long lp = atomic_load(&last_pkt_ns);
  o[NC_R_HAVE] = have;
  o[NC_R_GAP] = gap;
  o[NC_R_LOST] = lost;
  o[NC_R_DRY] = dry;
  o[NC_R_TX] = tx;
  o[NC_R_FIFO] = fifo;
  o[NC_R_DROP] = drop / 1e3;
  o[NC_R_STALL] = lp && now - lp * 1e-9 > 1.0;   /* nothing for over a second, right now */
  o[NC_BOOST] = atomic_load(&boost_state);
  o[NC_BOOST_NICE] = atomic_load(&boost_nice);
  pthread_mutex_unlock(&sum_lock);
}
