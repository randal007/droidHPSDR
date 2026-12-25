/*
 * droidhpsdr-server — droidHPSDR's radio engine on a computer beside the HL2,
 * for remote operation (docs/REMOTE-PLAN.md). It is the app's own native core
 * (android/native: deskHPSDR's protocol code and WDSP, unchanged) without the
 * screen, built for this computer by tools/host-test/build.sh.
 *
 * Section 1 of the plan: it runs the radio on its own. Section 2: the phone
 * connects over the network (link.c: the pairing key, the commands, what the
 * phone is sent) and runs it from there. RECEIVE ONLY unless server.conf
 * says receive_only = 0: nothing here sets "Transmit enabled" (transmit.c's
 * safety switch, which every way into transmit checks, off at every start),
 * link.c refuses it, and no CAT, TCI or MIDI server is started unless the
 * phone asks. Section 6: a second without the phone ends any transmission
 * (link.c), and the highest drive and TX time limit below hold whatever asks.
 *
 * Only one program can use the HL2, and an HL2 can't be asked who it is
 * streaming to (its discovery answer says "free" even then). So the server
 * doesn't start while deskHPSDR runs on this computer (it checks every 5 s);
 * and when the radio's data stops (another program took it, or power or
 * cable) it lets go without sending the radio a stop (p1_wrap.c) and doesn't
 * take it back by itself: "start" does.
 *
 *   droidhpsdr-server [--start] [--config FILE] [--show-key] [--new-key] [--version] [--help]
 *
 * The settings page (section 8, web.c): http://127.0.0.1:<port + 1>/ on this computer only; and an icon in the
 * desktop's tray while the server runs (tray.c), whose click opens it.
 *
 * --start: run the radio right away (otherwise: the "start" command, or a phone).
 * --show-key: print the pairing key the phone needs (and, with the qrencode program, a
 * QR code holding it and this computer's addresses, to scan with the phone), and quit. --new-key: make a
 * new one (the phone paired with the old one can't connect any more), print it, quit.
 * --version: print the version and the commit it was built from, and quit.
 * The key lives in ~/.local/share/droidhpsdr-server/pairing.key (made at the first start).
 * Commands, one per line on standard input: start, stop, status,
 * freq <Hz>, mode <LSB|USB|CWL|CWU|AM|FMN|DIGU|DIGL|...>, quit.
 * Ctrl-C, SIGTERM or SIGHUP (terminal closed): stop the radio, save its settings, quit (about a second; while the
 * first-run FFT plans are made it just quits). If a stop ever hangs: kill -9.
 *
 * Settings file (default ~/.config/droidhpsdr-server/server.conf), "key = value"
 * lines, # for comments; anything left out keeps the default:
 *   radio_ip      the HL2's IP address (default: found by broadcast, slower)
 *   sample_rate   48000, 96000, 192000 or 384000 (default 384000, as the app)
 *   lna_db        HL2 LNA gain at each start, -12..48 (default 20)
 *   codec         1: HL2+ speaker plays (default), 0: off
 *   freq, mode    where the very first start goes (later: deskHPSDR's props file)
 *   port          where phones connect (default 50100); the firewall must let it in
 *   listen        this computer's address to listen on (default: all of them)
 *   receive_only  1: the phone can't switch "Transmit enabled" on (default); 0: it can (remote section 6)
 *   max_drive     the highest drive in %, whatever asks (phone, TUNE, CAT, TCI, MIDI); default 100
 *   tx_time_limit the longest transmission in seconds; the phone's TX timeout can't go over it, and its
 *                 "off" becomes it (default 120, Randal 2026-12-14)
 *   stay_awake    1: no sleep or idle lock while a phone is connected (systemd-inhibit; default), 0: off
 * The settings page writes receive_only, max_drive, tx_time_limit and stay_awake back into this file.
 *   hl2_filter_board, hl2_hpf, hl2_ppm, hl2_adc_cal, hl2_force_iob,
 *   hl2_split_off, hl2_region_60m, hl2_iaru_region: the app's SDR Device
 *                 settings (droid_app.h HL2_*), sent after each start when given; the phone's
 *                 sheet writes them back here when it changes one in Remote (server_hl2_keep; the codec
 *                 switch goes into "codec" above)
 * deskHPSDR's props file, the PA calibration and WDSP's FFT plans live in
 * ~/.local/share/droidhpsdr-server.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <ctype.h>
#include <dirent.h>
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#include <arpa/inet.h>
#include <netinet/in.h>
#include <gtk/gtk.h>

#include "discovered.h"
#include "mode.h"

#include "droid_app.h"
#include "ft8_app.h"
#include "js8_app.h"
#include "link.h"
#include "web.h"
#include "logcap.h"
#include "computer.h"
#include "tray.h"

/* the release (server/package.sh names the download after it), and the commit from server/build.sh ("+": changed since) */
#define SERVER_VERSION "1.0-alpha1"
#ifndef SERVER_COMMIT
#define SERVER_COMMIT "unknown"
#endif
const char *server_version(void) { return SERVER_VERSION " (" SERVER_COMMIT ")"; }

extern DISCOVERED *radio;   /* src/radio.h: the radio found */

extern atomic_int droid_p1_hold_stop;   /* p1_wrap.c */

/* Ctrl-C, SIGTERM and SIGHUP are held back in every thread (the engine's too) and taken only while
 * the main loop waits (ppoll), so they always end in a clean stop and the props are saved. */
static char ft8_test[256];   /* server.conf ft8_test: the FT8 app test (docs/APPS-PLAN.md) */
static volatile sig_atomic_t quit_signal;
static void on_signal(int sig) { quit_signal = sig; }

static void say(const char *fmt, ...) {
  time_t t = time(NULL);
  struct tm tm;
  localtime_r(&t, &tm);
  printf("%02d:%02d:%02d server: ", tm.tm_hour, tm.tm_min, tm.tm_sec);
  va_list ap;
  va_start(ap, fmt);
  vprintf(fmt, ap);
  va_end(ap);
  putchar('\n');
  fflush(stdout);
}

/* PureSignal in Remote (Randal, 2026-12-19): allowed when this PC reaches the HL2 over a wired link. WDSP runs here,
 * so PS's feedback never crosses the phone's link; WiFi between this PC and the radio would hand the packets over
 * in bursts, which PS can't take (2026-12-13, DL1BZ). Wired = an Ethernet-type interface (ARPHRD_ETHER) that isn't
 * WiFi: Tailscale and other tunnels are type 65534, TAP devices have tun_flags, WiFi has wireless/ or phy80211 in
 * sysfs. Bridges, veth and a routed HL2 aren't looked into (docs/REVIEW-TODO.md 25: not in this setup). */
static atomic_int link_wired;
static int iface_wired(const char *name) {
  if (!name || !name[0] || strchr(name, '/') || !strcmp(name, "TCP")) return 0;
  char p[128];
  int type = 0;
  snprintf(p, sizeof p, "/sys/class/net/%s/type", name);
  FILE *f = fopen(p, "r");
  if (!f) return 0;
  if (fscanf(f, "%d", &type) != 1) type = 0;
  fclose(f);
  if (type != 1) return 0;
  snprintf(p, sizeof p, "/sys/class/net/%s/tun_flags", name);   /* a TAP device (OpenVPN, ZeroTier): a tunnel */
  if (access(p, F_OK) == 0) return 0;
  snprintf(p, sizeof p, "/sys/class/net/%s/wireless", name);
  if (access(p, F_OK) == 0) return 0;
  snprintf(p, sizeof p, "/sys/class/net/%s/phy80211", name);
  return access(p, F_OK) != 0;
}

void server_say(const char *fmt, ...) {
  char b[1024];
  va_list ap;
  va_start(ap, fmt);
  vsnprintf(b, sizeof b, fmt, ap);
  va_end(ap);
  say("%s", b);
}

static double now_s(void) {
  struct timespec ts;
  clock_gettime(CLOCK_MONOTONIC, &ts);
  return ts.tv_sec + ts.tv_nsec / 1e9;
}

/* mkdir -p */
static int make_dirs(const char *path) {
  char p[512];
  snprintf(p, sizeof p, "%s", path);
  for (char *s = p + 1; *s; s++) {
    if (*s != '/') continue;
    *s = 0;
    if (mkdir(p, 0755) != 0 && errno != EEXIST) return -1;
    *s = '/';
  }
  return mkdir(p, 0755) != 0 && errno != EEXIST ? -1 : 0;
}

/* $XDG_<kind>_HOME/droidhpsdr-server, or ~/<fallback>/droidhpsdr-server */
static void xdg_dir(char *out, size_t len, const char *env, const char *fallback) {
  const char *x = getenv(env), *home = getenv("HOME");
  if (x && x[0] == '/') snprintf(out, len, "%s/droidhpsdr-server", x);
  else snprintf(out, len, "%s/%s/droidhpsdr-server", home ? home : ".", fallback);
}

static int mode_by_name(const char *s) {
  for (int m = 0; m < MODES; m++)
    if (strcasecmp(s, mode_string[m]) == 0) return m;
  return -1;
}

/* ---- the settings file ---- */

static const struct { const char *key; int field; } hl2_keys[] = {
  { "hl2_filter_board", HL2_FILTER_BOARD }, { "hl2_hpf", HL2_HPF }, { "hl2_ppm", HL2_PPM },
  { "hl2_adc_cal", HL2_ADC_CAL }, { "hl2_force_iob", HL2_FORCE_IOB }, { "hl2_split_off", HL2_SPLIT_OFF_BAND },
  { "hl2_region_60m", HL2_REGION_60M }, { "hl2_iaru_region", HL2_IARU_REGION },
};
#define HL2_KEYS (int)(sizeof hl2_keys / sizeof hl2_keys[0])
static int hl2_given[HL2_KEYS];
static double hl2_value[HL2_KEYS];
static int hl2_dirty[HL2_KEYS], codec_dirty;   /* changed by the phone, not yet in the file (server_hl2_keep) */
static double hl2_dirty_at;

static droid_start_opts opts;
static int port = LINK_PORT;
static char listen_addr[64];
static char config[512];   /* the settings file: read at the start, written by the settings page */
static char data[512];     /* the files folder: the pairing key */
static char key[17];       /* the pairing key (the page shows this very buffer) */

static int read_config(const char *path, int must_exist) {
  FILE *f = fopen(path, "r");
  if (!f) {
    if (!must_exist && errno == ENOENT) return 0;
    say("can't read %s: %s", path, strerror(errno));
    return -1;
  }
  char line[512];
  int n = 0, bad = 0;
  while (fgets(line, sizeof line, f)) {
    n++;
    char *h = strchr(line, '#');
    if (h) *h = 0;
    char *eq = strchr(line, '=');
    char *k = line;
    while (isspace((unsigned char)*k)) k++;
    if (!*k) continue;
    if (!eq) { say("%s:%d: no '=': %s", path, n, k); bad = 1; continue; }
    *eq = 0;
    char *v = eq + 1, *e;
    for (e = eq - 1; e >= k && isspace((unsigned char)*e); e--) *e = 0;
    while (isspace((unsigned char)*v)) v++;
    for (e = v + strlen(v) - 1; e >= v && isspace((unsigned char)*e); e--) *e = 0;
    char *end;
    double d = strtod(v, &end);
    int num = *v && !*end;
    if (!strcmp(k, "radio_ip")) {
      struct in_addr a;
      if (inet_aton(v, &a) == 0) { say("%s:%d: radio_ip: an IP address, like 192.168.1.20", path, n); bad = 1; }
      else snprintf(opts.radio_ip, sizeof opts.radio_ip, "%s", inet_ntoa(a));   /* as discovery prints it */
    }
    else if (!strcmp(k, "listen")) {
      struct in_addr a;
      if (inet_aton(v, &a) == 0) { say("%s:%d: listen: one of this computer's IP addresses", path, n); bad = 1; }
      else snprintf(listen_addr, sizeof listen_addr, "%s", inet_ntoa(a));
    }
    else if (!strcmp(k, "ft8_test")) snprintf(ft8_test, sizeof ft8_test, "%s", v);   /* FT8 app test: 1, or a folder for the slots' WAVs */
    else if (!strcmp(k, "mode")) {
      int m = mode_by_name(v);
      if (m < 0) { say("%s:%d: unknown mode %s", path, n, v); bad = 1; } else opts.mode = m;
    } else if (!num) { say("%s:%d: %s needs a number", path, n, k); bad = 1; }
    else if (!strcmp(k, "sample_rate")) {
      if (d != 48000 && d != 96000 && d != 192000 && d != 384000) { say("%s:%d: sample_rate: 48000, 96000, 192000 or 384000", path, n); bad = 1; }
      else opts.sample_rate = (int)d;
    } else if (!strcmp(k, "lna_db")) opts.lna_db = d < -12 ? -12 : d > 48 ? 48 : d;
    else if (!strcmp(k, "codec")) opts.codec = d != 0;
    else if (!strcmp(k, "port")) {
      if (d < 1024 || d > 65535 || d != (int)d) { say("%s:%d: port: 1024 to 65535", path, n); bad = 1; }
      else port = (int)d;
    }
    else if (!strcmp(k, "freq")) opts.freq = (long long)d;
    else if (!strcmp(k, "receive_only")) link_receive_only = d != 0;
    else if (!strcmp(k, "stay_awake")) computer_stay_awake = d != 0;
    else if (!strcmp(k, "max_drive")) {
      if (d < 0 || d > 100) { say("%s:%d: max_drive: 0 to 100 (%%)", path, n); bad = 1; }
      else atomic_store(&droid_drive_cap, (int)d);
    }
    else if (!strcmp(k, "tx_time_limit")) {
      if (d < 1 || d > 3600 || d != (int)d) { say("%s:%d: tx_time_limit: 1 to 3600 (seconds)", path, n); bad = 1; }
      else atomic_store(&droid_tx_time_cap, (int)d);
    }
    else {
      int i;
      for (i = 0; i < HL2_KEYS && strcmp(k, hl2_keys[i].key); i++) {}
      if (i == HL2_KEYS) { say("%s:%d: unknown setting %s", path, n, k); bad = 1; }
      else { hl2_given[i] = 1; hl2_value[i] = d; }
    }
  }
  fclose(f);
  return bad ? -1 : 0;
}

/* ---- the radio ---- */

static int wanted;           /* the radio should run (start command / --start) */
static int busy_said;        /* "deskHPSDR is running" said once, not every 5 s */
static double retry_at;      /* when to try starting again */
static unsigned long long last_rows;
static double rows_seen_at, status_at, rate_at;
static unsigned long long rate_rows;
static int rstate = RADIO_STOPPED;   /* what the phone is told (link.c) */
static char rtext[256];

static void set_state(int st, const char *fmt, ...) {
  int was = rstate;
  char old[sizeof rtext];
  memcpy(old, rtext, sizeof rtext);
  rstate = st;
  va_list ap;
  va_start(ap, fmt);
  vsnprintf(rtext, sizeof rtext, fmt, ap);
  va_end(ap);
  if (st == was && !strcmp(old, rtext)) return;
  /* the settings page's "What happened" */
  if (st == RADIO_RUNNING) web_event("Radio started");
  else if (st == RADIO_STOPPED && (was != RADIO_STOPPED || rtext[0]))   /* a reason after the plain stop: said too (code review) */
    web_event("Radio stopped%s%s", rtext[0] ? ": " : "", rtext);
  else if (st == RADIO_WAITING || st == RADIO_ERROR) web_event("%s", rtext);
}

int web_server_port(void) { return port; }

/* One setting into the settings file: its line changed (the first one not commented out), or added at the end;
 * every other line and comment kept. Written to a new file first, then renamed over the old one. 0 = done. */
static int conf_write(const char *k, const char *v) {
  char tmp[600];
  snprintf(tmp, sizeof tmp, "%s.new", config);
  char dir[512];
  snprintf(dir, sizeof dir, "%s", config);
  char *sl = strrchr(dir, '/');
  if (sl) { *sl = 0; make_dirs(dir); }
  FILE *in = fopen(config, "r");
  if (!in && errno != ENOENT) return -1;   /* unreadable: never write a file with only this line (code review) */
  FILE *out = fopen(tmp, "w");
  if (!out) { if (in) fclose(in); return -1; }
  char line[512];
  int done = 0;
  size_t kl = strlen(k);
  while (in && fgets(line, sizeof line, in)) {
    const char *p = line;
    while (isspace((unsigned char)*p)) p++;
    const char *q = p + kl;
    while (*q == ' ' || *q == '\t') q++;
    if (!strncmp(p, k, kl) && *q == '=') {   /* the first one changed, any later ones dropped: read_config takes the
                                                last, so a later copy would undo this at the next start (code review) */
      if (!done) fprintf(out, "%s = %s\n", k, v);
      done = 1;
    } else fputs(line, out);
  }
  if (!done) fprintf(out, "%s = %s\n", k, v);
  if (in) fclose(in);
  if (fflush(out) != 0 || fsync(fileno(out)) != 0 || fclose(out) != 0) { unlink(tmp); return -1; }
  if (rename(tmp, config) != 0) { unlink(tmp); return -1; }
  return 0;
}

/* The phone changed one of the SDR Device sheet's HL2 settings (link.c's hl2Set, applied there): kept in the
 * settings file, so the next start (each connect) and a restarted server have it too (code review 2026-12-19).
 * Written a second after the last change (hl2_save): a slider sends every step of a drag. */
void server_hl2_keep(int field, double v) {
  if (field == HL2_CODEC) {   /* the "codec" setting, used at the start */
    if (opts.codec == (v != 0)) return;
    opts.codec = v != 0;
    codec_dirty = 1;
    hl2_dirty_at = now_s();
    return;
  }
  for (int i = 0; i < HL2_KEYS; i++) {
    if (hl2_keys[i].field != field) continue;
    if (hl2_given[i] && hl2_value[i] == v) return;
    hl2_given[i] = 1;
    hl2_value[i] = v;
    hl2_dirty[i] = 1;
    hl2_dirty_at = now_s();
    return;
  }
}

static void hl2_save(double t) {
  if (hl2_dirty_at == 0 || t - hl2_dirty_at < 1.0) return;
  hl2_dirty_at = 0;
  char val[32];
  if (codec_dirty && conf_write("codec", opts.codec ? "1" : "0") != 0) say("can't save codec in %s: %s", config, strerror(errno));
  codec_dirty = 0;
  for (int i = 0; i < HL2_KEYS; i++) {
    if (!hl2_dirty[i]) continue;
    hl2_dirty[i] = 0;
    snprintf(val, sizeof val, "%.10g", hl2_value[i]);
    if (conf_write(hl2_keys[i].key, val) != 0) say("can't save %s = %s in %s: %s", hl2_keys[i].key, val, config, strerror(errno));
  }
}

/* The settings page changes one setting (web.c): applied now, then saved. 0 = done, else err says why. */
int server_setting(const char *k, int v, char *err, size_t n) {
  char val[16];
  snprintf(val, sizeof val, "%d", v);
  if (!strcmp(k, "receive_only")) {
    link_receive_only = v != 0;
    if (v) droid_tx_set(TX_ENABLED, 0);   /* switched on: off the air now, and nothing until it's off again */
    web_event("Receive only %s", v ? "switched on" : "switched off: the phone may transmit");
  } else if (!strcmp(k, "max_drive")) {
    if (v < 0 || v > 100) { snprintf(err, n, "highest drive: 0 to 100 %%"); return -1; }
    atomic_store(&droid_drive_cap, v);
    droid_tx_cap_changed();
    web_event("Highest drive set to %d %%", v);
  } else if (!strcmp(k, "tx_time_limit")) {
    if (v < 1 || v > 3600) { snprintf(err, n, "longest transmission: 1 to 3600 s"); return -1; }
    atomic_store(&droid_tx_time_cap, v);
    if (v % 60) web_event("Longest transmission set to %d s", v);
    else web_event("Longest transmission set to %d min", v / 60);
  } else if (!strcmp(k, "stay_awake")) {
    computer_stay_awake = v != 0;
    web_event("Stay awake %s", v ? "on" : "off");
  } else if (!strcmp(k, "autostart")) {   /* not in server.conf: the service's own link (computer.c) */
    if (computer_set_autostart(v != 0, err, n) != 0) return -1;
    web_event("Start by itself %s", v ? "on (from the next login)" : "off");
    say("the settings page: start by itself %s", v ? "on" : "off");
    return 0;
  } else {
    snprintf(err, n, "unknown setting %s", k);
    return -1;
  }
  say("the settings page: %s = %s", k, val);
  if (conf_write(k, val) != 0) { snprintf(err, n, "applied, but can't save %s: %s", config, strerror(errno)); return -1; }
  return 0;
}

/* The settings page's New key: the phone paired with the old one is let go and can't come back. 0 = done. */
int server_new_key(char *err, size_t n) {
  char k[17];
  if (link_key(data, 1, k, err, n) != 0) return -1;
  memcpy(key, k, sizeof key);
  link_set_key(key);
  web_event("New key: the phone has to scan the new code");
  say("the settings page: a new pairing key");
  return 0;
}
void server_radio_ip(char *out, size_t n) {
  if (opts.radio_ip[0]) snprintf(out, n, "%s", opts.radio_ip);
  else if (droid_radio_running() && radio) snprintf(out, n, "%s", inet_ntoa(radio->info.network.address.sin_addr));
  else out[0] = 0;
}

int server_radio_state(char *text, size_t n) {
  snprintf(text, n, "%s", rtext);
  return rstate;
}

static void status_line(void) {
  droid_status s;
  droid_get_status(&s);
  if (!s.running) {
    say(wanted ? "not running (trying to start)" : "not running");
    return;
  }
  double t = now_s(), rate = t > rate_at ? (s.rows - rate_rows) / (t - rate_at) : 0;
  rate_rows = s.rows;
  rate_at = t;
  say("%.6f MHz %s, S-meter %.0f dBm, noise floor %.0f dBm, %.0f rows/s, lost packets %u, ADC overloads %d",
      s.freq / 1e6, s.mode >= 0 && s.mode < MODES ? mode_string[s.mode] : "?", s.meter_dbm, s.noise_floor, rate,
      s.lost_packets, s.adc_overloads);
}

/* deskHPSDR running on this computer: it has the radio, or may take it any moment (its start
 * sends the radio a stop first, which would end ours) */
static int deskhpsdr_running(void) {
  if (getenv("DROIDHPSDR_TEST")) return 0;   /* the host tests: their own network, but this PC's processes */
  DIR *d = opendir("/proc");
  if (!d) return 0;
  int found = 0;
  for (struct dirent *e; !found && (e = readdir(d)) != NULL;) {
    if (!isdigit((unsigned char)e->d_name[0])) continue;
    char path[300], comm[32] = "";
    snprintf(path, sizeof path, "/proc/%s/comm", e->d_name);
    FILE *f = fopen(path, "r");
    if (!f) continue;
    if (fgets(comm, sizeof comm, f)) found = !strcmp(comm, "deskhpsdr\n");
    fclose(f);
  }
  closedir(d);
  return found;
}

/* The start runs on its own thread: discovery by broadcast waits 5 s on each network of this computer,
 * and the loop has to keep the phone's link alive meanwhile. 1 = starting, 2 = done (tick() takes it). */
static atomic_int start_phase;
static pthread_t starter;
static int threaded;           /* starter is a thread to join (it couldn't be made: the start ran here) */
static int start_rc;
static char start_msg[256];

static void *start_thread(void *unused) {
  (void)unused;
  start_rc = droid_radio_start(&opts, start_msg, sizeof start_msg);
  atomic_store(&start_phase, 2);
  return NULL;
}

static void try_start(void) {
  if (deskhpsdr_running()) {
    if (!busy_said) say("deskHPSDR is running on this computer: waiting until it is closed");
    busy_said = 1;
    set_state(RADIO_WAITING, "deskHPSDR has the radio: close it on the PC");
    retry_at = now_s() + 5;
    return;
  }
  busy_said = 0;
  droid_tx_set(TX_ENABLED, 0);   /* every start in receive; the phone switches it on (unless receive only) */
  droid_tx_set(TX_MIC_LOCAL, link_phone_mic());   /* 7b: the phone's by the network (audio_net.c), or the HL2+ jack (link 8) */
  start_msg[0] = 0;
  /* the link check (the phone's "radio" dot) starts afresh, as RadioService does: an old last packet would
   * show "no data" and then the stop as a dropout. PureSignal: as the last start found the link (radio_found()
   * corrects it once the HL2 is found, before the stream). */
  droid_netcheck_set_link(atomic_load(&link_wired), NULL);
  atomic_store(&start_phase, 1);
  threaded = pthread_create(&starter, NULL, start_thread, NULL) == 0;
  if (!threaded) start_thread(NULL);   /* no thread: here, then */
}

/* The start thread, at every start (radio_core.c), before the stream: wired or not, for PureSignal. The link check
 * starts afresh only when it changes (droid_netcheck_set_link: a watchdog restart keeps its summary). */
static void radio_found(const char *iface) {
  static int said = -1;
  int w = iface_wired(iface);
  if (w != atomic_load(&link_wired)) {
    atomic_store(&link_wired, w);
    droid_netcheck_set_link(w, NULL);
  }
  if (w != said)
    server_say(w ? "PureSignal: allowed (the HL2 is on %s, wired)"
                 : "PureSignal: locked (the HL2 is on %s, not a wired link: WiFi or a tunnel)", iface[0] ? iface : "?");
  said = w;
}

/* The start thread has finished (start_phase 2): its result. */
static void start_done(void) {
  if (atomic_load(&start_phase) == 0) return;
  if (threaded) pthread_join(starter, NULL);
  threaded = 0;
  atomic_store(&start_phase, 0);
  const char *msg = start_msg;
  if (start_rc != 0 && !wanted) {   /* the phone left meanwhile: no retry, and no old error for the next one */
    say("can't start: %s", msg);
    set_state(RADIO_STOPPED, "");
    return;
  }
  if (start_rc != 0) {
    say("can't start: %s; trying again in 5 s", msg);
    set_state(RADIO_ERROR, "%s", msg);
    retry_at = now_s() + 5;
    return;
  }
  for (int i = 0; i < HL2_KEYS; i++)
    if (hl2_given[i]) droid_hl2_set(hl2_keys[i].field, hl2_value[i]);
  say("running: %s", msg);
  set_state(RADIO_RUNNING, "%s", msg);
  droid_status st;
  droid_get_status(&st);   /* the row count goes on from the last run */
  double t = now_s();
  last_rows = st.rows;
  rows_seen_at = t;
  status_at = t + 5;   /* the first status line once data flows */
  rate_at = t;
  rate_rows = st.rows;
}

/* Stops the radio. A start under way is waited for first (only on quitting: otherwise tick() stops it
 * once the start is done, so the loop never waits on discovery). */
static void stop_radio(void) {
  if (atomic_load(&start_phase)) start_done();
  if (!droid_radio_running()) return;
  droid_radio_stop();   /* back to receive first (radio_core.c), then saves the props file */
  say("stopped, settings saved");
  set_state(RADIO_STOPPED, "");
}

/* every second: start when wanted, the data watchdog, a status line every minute */
static void tick(void) {
  double t = now_s();
  int sp = atomic_load(&start_phase);
  if (sp == 1) return;          /* starting: discovery can take a while */
  if (sp == 2) start_done();
  hl2_save(t);
  if (computer_tick(link_phone()) < 0) {
    say("couldn't keep the computer awake (systemd-inhibit)");
    web_event("Couldn't keep the computer awake (systemd-inhibit)");
  }
  if (!wanted && droid_radio_running() && !quit_signal) {   /* the phone left while it was starting */
    stop_radio();
    droid_netcheck_forget();
    return;
  }
  if (!wanted || quit_signal) return;   /* quitting: no start now */
  if (!droid_radio_running()) {
    if (t >= retry_at) try_start();
    return;
  }
  droid_status s;
  droid_get_status(&s);
  if (s.rows != last_rows) {
    last_rows = s.rows;
    rows_seen_at = t;
  } else if (t - rows_seen_at > 3) {
    /* Another program took the radio (deskHPSDR's start stops our stream first), or the power or the
     * cable went. Our stop would end that program's stream: let go without it, and don't fight back. */
    say("no data from the radio for 3 s: another program has it, or power or cable; letting go "
        "(\"start\" takes it again)");
    atomic_store(&droid_p1_hold_stop, 1);
    stop_radio();
    atomic_store(&droid_p1_hold_stop, 0);
    wanted = 0;
    set_state(RADIO_STOPPED, "no data from the radio: another program has it, or power or cable");
    return;
  }
  if (t >= status_at) {
    status_line();
    status_at = t + 60;
  }
}

int server_starting(void) { return atomic_load(&start_phase) != 0; }
int server_pixels(void) { return opts.pixels; }

void server_want(int on) {
  if (on) {
    if (!wanted || !droid_radio_running()) {
      wanted = 1;
      retry_at = 0;
      busy_said = 0;   /* say again why it waits */
      if (!droid_radio_running()) set_state(RADIO_STARTING, "");
    }
  } else {
    wanted = 0;
    if (!atomic_load(&start_phase)) {   /* starting: tick() stops it when the start is done */
      stop_radio();
      droid_netcheck_forget();   /* after the stop: the phone's stop or hang-up isn't a dropout of the HL2's link */
    }
    set_state(RADIO_STOPPED, "");
  }
}

static void command(char *line) {
  char *nl = strchr(line, '\n');
  if (nl) *nl = 0;
  char word[32] = "", arg[64] = "";
  if (sscanf(line, "%31s %63s", word, arg) < 1) return;
  if (!strcmp(word, "start")) {
    if (droid_radio_running()) say("already running");
    server_want(1);
  } else if (!strcmp(word, "stop")) {
    if (!droid_radio_running()) say("not running");
    server_want(0);
  } else if (!strcmp(word, "status")) {
    status_line();
  } else if (!strcmp(word, "quit") || !strcmp(word, "exit")) {
    quit_signal = -1;
  } else if (!strcmp(word, "freq") || !strcmp(word, "mode")) {
    if (!droid_radio_running()) { say("not running"); return; }
    if (word[0] == 'f') {
      char *end;
      double hz = strtod(arg, &end);
      if (!arg[0] || *end || hz < 100000 || hz > 61440000) { say("freq: Hz, 100000 to 61440000"); return; }
      droid_set_frequency((long long)hz);
    } else {
      int m = mode_by_name(arg);
      if (m < 0) { say("mode: LSB, USB, DSB, CWL, CWU, FMN, AM, DIGU, SPEC, DIGL, SAM or DRM"); return; }
      droid_set_mode(m);
    }
  } else {
    say("commands: start, stop, status, freq <Hz>, mode <name>, quit");
  }
}

int main(int argc, char **argv) {
  int start_now = 0, config_given = 0, show_key = 0, new_key = 0;
  atomic_store(&droid_tx_time_cap, 120);   /* the server's TX time limit unless server.conf says otherwise (Randal, 2026-12-14) */
  for (int i = 1; i < argc; i++) {
    if (!strcmp(argv[i], "--start")) start_now = 1;
    else if (!strcmp(argv[i], "--show-key")) show_key = 1;
    else if (!strcmp(argv[i], "--new-key")) new_key = 1;
    else if (!strcmp(argv[i], "--config") && i + 1 < argc) { snprintf(config, sizeof config, "%s", argv[++i]); config_given = 1; }
    else if (!strcmp(argv[i], "--version")) { printf("droidhpsdr-server %s\n", server_version()); return 0; }
    else {
      int help = !strcmp(argv[i], "--help") || !strcmp(argv[i], "-h");
      fprintf(help ? stdout : stderr, "usage: %s [--start] [--config FILE] [--show-key] [--new-key] [--version] [--help]\n", argv[0]);
      if (help) printf("  --start        run the radio right away (otherwise when the phone connects)\n"
                       "  --config FILE  the settings file (default ~/.config/droidhpsdr-server/server.conf)\n"
                       "  --show-key     print the pairing key and code (a QR code with the qrencode program), and quit\n"
                       "  --new-key      make a new pairing key (the paired phone must be paired again), and quit\n"
                       "  --version      print the version, and quit\n");
      return help ? 0 : 2;
    }
  }
  setvbuf(stdout, NULL, _IOLBF, 0);
  if (!config_given) {
    char dir[480];
    xdg_dir(dir, sizeof dir, "XDG_CONFIG_HOME", ".config");
    snprintf(config, sizeof config, "%s/server.conf", dir);
  }
  {
    const char *x = getenv("XDG_CONFIG_HOME"), *home = getenv("HOME");
    char ch[480];
    if (x && x[0] == '/') snprintf(ch, sizeof ch, "%s", x);
    else snprintf(ch, sizeof ch, "%s/.config", home ? home : ".");
    computer_init(ch);
  }
  xdg_dir(data, sizeof data, "XDG_DATA_HOME", ".local/share");
  if (make_dirs(data) != 0) {
    say("can't make %s: %s", data, strerror(errno));
    return 1;
  }

  char kerr[700];
  if (show_key) {
    if (link_key(data, 0, key, kerr, sizeof kerr) != 0) { say("%s", kerr); return 1; }
    if (read_config(config, config_given) != 0) return 1;   /* the port */
    char code[200];
    link_pair_code(port, key, code, sizeof code);
    if (isatty(1) && link_show_qr(code) == 0) printf("Scan this with the phone: Discovery > Remote > Scan a new key.\n");
    printf("pairing key: %.4s %.4s %.4s %.4s\n", key, key + 4, key + 8, key + 12);
    printf("code: %s\n", code);
    return 0;
  }

  /* one server at a time: both would fight over the radio and the props file */
  char lock[600];
  snprintf(lock, sizeof lock, "%s/server.lock", data);
  int lfd = open(lock, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
  if (lfd < 0 || flock(lfd, LOCK_EX | LOCK_NB) != 0) {
    say("another droidhpsdr-server is already running");
    return 1;
  }

  /* the app's defaults (Radio.kt) */
  opts.freq = 14074000;
  opts.mode = modeUSB;
  opts.lna_db = 20;
  opts.codec = 1;
  opts.sample_rate = 384000;
  opts.pixels = 2048;   /* Radio.PIXELS, Radio.FPS: the rows the phone will get */
  opts.fps = 30;
  if (strlen(data) >= sizeof opts.props_dir) {
    say("the files folder's path is too long: %s", data);
    return 1;
  }
  memcpy(opts.props_dir, data, strlen(data) + 1);
  {
    char js8[600];
    snprintf(js8, sizeof js8, "%s/js8", data);
    droid_js8_dir(js8);   /* the JS8 app's inbox, history and held messages */
  }
  if (read_config(config, config_given) != 0) return 1;

  if (link_key(data, new_key, key, kerr, sizeof kerr) != 0) { say("%s", kerr); return 1; }
  if (new_key) {
    printf("new pairing key: %.4s %.4s %.4s %.4s (the phone paired before must be paired again)\n", key, key + 4,
           key + 8, key + 12);
    return 0;
  }
  logcap_start();   /* its own output for the phone's bug report (link.c serverLog); the key isn't printed from here on */
  droid_radio_found_hook = radio_found;   /* PureSignal: wired or not, at every start */
  if (ft8_test[0] && strcmp(ft8_test, "0")) {   /* the FT8 app's decoder on the receiver's sound, into this log (and WAVs) */
    if (strcmp(ft8_test, "1")) { mkdir(ft8_test, 0700); droid_ft8_save_slots(ft8_test); }
    link_ft8_keep = 1;
    droid_ft8_on(1);
    say("FT8 test: decoding the receiver's sound into this log%s%s", strcmp(ft8_test, "1") ? ", slots saved in " : "",
        strcmp(ft8_test, "1") ? ft8_test : "");
  }
  if (link_init(listen_addr, port, key, kerr, sizeof kerr) != 0) { say("%s", kerr); return 1; }
  /* the settings page: this computer only (web.c); without it the server still runs */
  if (web_init(port + 1, key, kerr, sizeof kerr) != 0) say("%s", kerr);
  else say("settings page: http://127.0.0.1:%d/ (this computer only)", port + 1);

  signal(SIGPIPE, SIG_IGN);
  say("settings: %s; files: %s", access(config, R_OK) == 0 ? config : "defaults", data);
  if (link_receive_only) say("receive only (server.conf: receive_only = 0 lets the phone transmit)");
  else say("the phone may transmit: highest drive %d %%, %d s at most a transmission, back to receive after 1 s without the phone",
           atomic_load(&droid_drive_cap), atomic_load(&droid_tx_time_cap));
  say("phones connect to port %d%s%s (the key: droidhpsdr-server --show-key)", port, listen_addr[0] ? " on " : "",
      listen_addr);
  char wdir[520];
  snprintf(wdir, sizeof wdir, "%s/", data);   /* WDSP adds the file name straight on */
  say("FFT plans (the first time takes a while)");
  droid_wisdom(wdir);   /* nothing to stop yet: Ctrl-C here simply ends the program */

  /* the tray icon once the loop is about to answer it: the FFT plans above can take minutes the first time, and a
   * tray that gets no answer drops the icon (code review) */
  if (tray_init(port + 1) == 0) say("the tray icon is offered (its click opens the settings page)");

  /* from here on, before any engine thread exists (they inherit the mask) */
  sigset_t quit, waiting;
  sigemptyset(&quit);
  sigaddset(&quit, SIGINT);
  sigaddset(&quit, SIGTERM);
  sigaddset(&quit, SIGHUP);   /* the terminal closed, an ssh session dropped */
  sigprocmask(SIG_BLOCK, &quit, &waiting);   /* waiting: the mask without them, for ppoll */
  struct sigaction sa = { 0 };
  sa.sa_handler = on_signal;
  sigaction(SIGINT, &sa, NULL);
  sigaction(SIGTERM, &sa, NULL);
  sigaction(SIGHUP, &sa, NULL);

  wanted = start_now;
  int have_stdin = 1;
  double next_tick = 0;
  char line[256];
  size_t used = 0;
  int skipping = 0;   /* the rest of a line too long to keep: thrown away up to its end */
  while (!quit_signal) {
    struct pollfd p[1 + LINK_FDS + WEB_FDS + 1];
    p[0] = (struct pollfd){ .fd = have_stdin ? 0 : -1, .events = POLLIN };
    int nl = link_fds(p + 1);
    int nw = web_fds(p + 1 + nl);
    p[1 + nl + nw] = (struct pollfd){ .fd = tray_fd(), .events = POLLIN };
    int np = 1 + nl + nw + 1;
    struct timespec wait_20ms = { 0, 20000000 };   /* rows wait at most this long (section 3) */
    int r = ppoll(p, (nfds_t)np, &wait_20ms, &waiting);
    if (r > 0) link_io(p + 1, nl);
    if (r > 0) web_io(p + 1 + nl, nw);
    tray_io();
    if (r > 0 && p[0].revents) {
      ssize_t n = read(0, line + used, sizeof line - 1 - used);
      if (n <= 0) have_stdin = 0;   /* no terminal (a service): just keep running */
      else {
        used += (size_t)n;
        line[used] = 0;
        char *s = line, *e;
        while ((e = strchr(s, '\n')) != NULL) {
          *e = 0;
          if (skipping) skipping = 0;
          else command(s);
          s = e + 1;
        }
        used = strlen(s);
        memmove(line, s, used + 1);
        if (used == sizeof line - 1) {   /* a line too long: none of it runs */
          used = 0;
          skipping = 1;
          say("line too long, ignored");
        }
      }
    }
    if (now_s() >= next_tick) {
      tick();
      next_tick = now_s() + 1;
    }
    link_tick(now_s());
    web_tick();
  }
  if (quit_signal > 0) say("signal %d", (int)quit_signal);
  stop_radio();
  hl2_save(now_s() + 1);   /* a change from the last second still goes into the file */
  computer_quit();
  tray_quit();
  say("bye");
  return 0;
}
