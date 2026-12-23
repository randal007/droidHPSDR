/*
 * js8_store.cpp — the station history (js8_history.h): what OpenX6100's history.cpp keeps in SQLite (every station
 * you've exchanged messages with, per band: their INFO and STATUS, the QSOs, their lines) kept here in a text file, so
 * there's no database to cross-compile. The rules (what is an exchange, the 30 minute gap, whose QSO a text without calls
 * belongs to) are history.cpp's, and history_note_rx/tx are copied from it.
 *
 * The file: one record a line, fields separated by tabs, only ever added to; reading it again gives the same history
 * (a later record of the same thing replaces the earlier one). Rewritten whole when it has grown mostly old records.
 * One thread uses it: the JS8 app's (js8_app.cpp).
 *
 *  SPDX-License-Identifier: GPL-3.0-or-later
 *  Copyright (c) 2026 Randal Warren VE7NHW (the history's rules: OpenX6100, src/js8/history.cpp)
 */
#include "js8_history.h"

#include "classify.hpp"
#include "directed.hpp"
#include "js8_speed.h"
#include "qsolog.hpp"
#include "strutil.hpp"

#include <algorithm>
#include <cmath>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <unistd.h>
#include <vector>

using namespace x6100::js8;

namespace {

constexpr int64_t QSO_GAP_MS = 30 * 60 * 1000;   // history.hpp

struct Note {                     // history.hpp's HistoryNote
  std::string call, as_sent, grid;
  bool exchange = false, heartbeat = false, loose = false;
  std::optional<int> reported_snr;
  int info_kind = -1;
  std::string info_text, info_to;
};

// A sign and up to 3 digits: anyone can send "SNR +9999999999" as free text (history.cpp)
bool parse_snr(const std::string &text, int *out) {
  std::string w = trim(text);
  if (auto sp = w.find(' '); sp != std::string::npos) w = w.substr(0, sp);
  if (w.size() < 2 || w.size() > 4 || (w[0] != '+' && w[0] != '-')) return false;
  for (size_t i = 1; i < w.size(); i++) if (!std::isdigit((unsigned char)w[i])) return false;
  *out = std::stoi(w);
  return true;
}

std::optional<Note> note_rx(const std::string &from, const std::string &text, bool to_me, const std::string &my_call) {
  if (from.empty()) return std::nullopt;
  if (!my_call.empty() && base_callsign(from) == base_callsign(my_call)) return std::nullopt;   // our own echo
  Note n;
  n.as_sent = from;
  n.call = base_callsign(from);
  std::string body = text;
  if (auto colon = body.find(':'); colon != std::string::npos) body = body.substr(colon + 1);
  n.grid = announced_grid(body);
  auto d = parse_directed(text);
  auto mc = classify(text, my_call);   // its recipient, if it's a call or a group
  if (d && (d->cmd == " INFO" || d->cmd == " STATUS") && !trim(d->text).empty()) {
    n.info_kind = d->cmd == " INFO" ? 0 : 1;
    n.info_text = trim(d->text);
    n.info_to = d->to;
  }
  if (to_me) {
    n.exchange = true;
    n.heartbeat = d && d->cmd == " HEARTBEAT SNR";
    int snr;
    if (d && (d->cmd == " SNR" || d->cmd == " HEARTBEAT SNR") && parse_snr(d->text, &snr)) n.reported_snr = snr;
  } else if (mc.to.empty() && !mc.heartbeat && !mc.cq) {
    n.loose = true;   // "W1ABC: GOOD COPY": to whoever they're talking to
  }
  return n;
}

std::optional<Note> note_tx(const std::string &text, const std::string &my_call) {
  auto mc = classify(text, my_call);
  Note n;
  if (mc.to.empty()) {
    if (mc.heartbeat || mc.cq) return std::nullopt;
    n.loose = true;   // free text: the caller says to whom
    return n;
  }
  if (mc.to[0] == '@') return std::nullopt;
  if (!my_call.empty() && base_callsign(mc.to) == base_callsign(my_call)) return std::nullopt;
  auto d = parse_directed(text);
  n.as_sent = mc.to;
  n.call = base_callsign(mc.to);
  n.exchange = true;
  n.heartbeat = d && d->cmd == " HEARTBEAT SNR";
  return n;
}

struct Contact { std::string grid; int64_t first = 0, last = 0, heard = 0, heard_us = 0; bool has_snr = false, has_rep = false; int snr = 0, rep = 0; };
struct Info { int64_t ms = 0; std::string to, band, text; };
struct Line { int64_t ms = 0; bool tx = false, heartbeat = false, automatic = false; int snr = 0, speed = 0; double freq = 0; std::string as, text; };
struct Talk { std::string call, band; int64_t start = 0, end = 0; bool logged = false; double rx_freq = 0; int real = 0; std::vector<Line> lines; };

std::string clean(std::string s) {
  for (char &c : s) if (c == '\t' || c == '\n' || c == '\r') c = ' ';
  return s;
}

} // namespace

struct js8_history {
  std::string path;
  FILE *f = nullptr;
  std::map<std::pair<std::string, std::string>, Contact> contacts;   // by call, band
  std::map<std::pair<std::string, int>, Info> infos;                 // the latest, by call, kind
  std::map<int64_t, Talk> qsos;                                       // by id
  std::map<std::string, std::vector<int64_t>> by_call;               // its QSOs, in the order they began
  std::set<std::string> talked;                                      // a QSO that isn't only heartbeat ACKs
  int64_t next_id = 1, last_exchange = 0;
  unsigned rows = 0, failed = 0;
  size_t records = 0;                                                // in the file

  void put(const char *fmt, ...) __attribute__((format(printf, 2, 3))) {
    if (!f) return;
    va_list a;
    va_start(a, fmt);
    int r = vfprintf(f, fmt, a);
    va_end(a);
    records++;
    if (r < 0) failed++; else rows++;
  }
  void done() { if (f && fflush(f) != 0) failed++; }

  void put_contact(const std::pair<std::string, std::string> &k, const Contact &c) {
    put("C\t%s\t%s\t%s\t%lld\t%lld\t%lld\t%lld\t%d\t%d\t%d\t%d\n", k.first.c_str(), k.second.c_str(), c.grid.c_str(), (long long)c.first,
        (long long)c.last, (long long)c.heard, (long long)c.heard_us, c.has_snr, c.snr, c.has_rep, c.rep);
  }
  void put_info(const std::pair<std::string, int> &k, const Info &i) {
    put("I\t%s\t%d\t%lld\t%s\t%s\t%s\n", k.first.c_str(), k.second, (long long)i.ms, i.to.c_str(), i.band.c_str(), i.text.c_str());
  }
  void put_qso(int64_t id, const Talk &q) {
    put("Q\t%lld\t%s\t%s\t%lld\t%d\n", (long long)id, q.call.c_str(), q.band.c_str(), (long long)q.start, q.logged);
  }
  void put_line(int64_t id, const Line &l) {
    put("L\t%lld\t%lld\t%d\t%d\t%.0f\t%d\t%d\t%d\t%s\t%s\n", (long long)id, (long long)l.ms, l.tx, l.snr, l.freq, l.speed, l.automatic,
        l.heartbeat, l.as.c_str(), l.text.c_str());
  }

  void take_line(int64_t id, Line l) {
    Talk &q = qsos[id];
    q.end = std::max(q.end, l.ms);
    if (!l.tx) q.rx_freq = l.freq;
    if (!l.heartbeat) { q.real++; talked.insert(q.call); }
    q.lines.push_back(std::move(l));
  }

  void read(char *s) {
    std::vector<char *> v;
    for (char *p = s;;) {
      v.push_back(p);
      p = strchr(p, '\t');
      if (!p) break;
      *p++ = 0;
    }
    auto n = [&](size_t i) { return atoll(v[i]); };
    records++;
    switch (v[0][0]) {
    case 'C':
      if (v.size() == 12) {
        Contact &c = contacts[{v[1], v[2]}];
        c.grid = v[3]; c.first = n(4); c.last = n(5); c.heard = n(6); c.heard_us = n(7);
        c.has_snr = n(8) != 0; c.snr = (int)n(9); c.has_rep = n(10) != 0; c.rep = (int)n(11);
        last_exchange = std::max(last_exchange, c.last);
      }
      break;
    case 'I':
      if (v.size() == 7) infos[{v[1], (int)n(2)}] = Info{n(3), v[4], v[5], v[6]};
      break;
    case 'Q':
      if (v.size() == 6) {
        int64_t id = n(1);
        if (!qsos.count(id)) by_call[v[2]].push_back(id);
        Talk &q = qsos[id];
        q.call = v[2]; q.band = v[3]; q.start = n(4); q.end = std::max(q.end, q.start); q.logged = n(5) != 0;
        next_id = std::max(next_id, id + 1);
      }
      break;
    case 'L':
      if (v.size() == 11 && qsos.count(n(1))) {
        Line l;
        l.ms = n(2); l.tx = n(3) != 0; l.snr = (int)n(4); l.freq = atof(v[5]); l.speed = (int)n(6); l.automatic = n(7) != 0;
        l.heartbeat = n(8) != 0; l.as = v[9]; l.text = v[10];
        take_line(n(1), std::move(l));
      }
      break;
    }
  }

  // the whole of it, in a new file that takes the old one's place once it's on the disk
  bool rewrite() {
    std::string tmp = path + ".tmp";
    FILE *old = f;
    f = fopen(tmp.c_str(), "w");
    if (!f) { f = old; return false; }
    unsigned bad = failed;
    records = 0;
    put("droidHPSDR JS8 history 1\n");
    for (auto &[k, c] : contacts) put_contact(k, c);
    for (auto &[k, i] : infos) put_info(k, i);
    for (auto &[id, q] : qsos) { put_qso(id, q); for (auto &l : q.lines) put_line(id, l); }
    bool ok = failed == bad && fflush(f) == 0 && fsync(fileno(f)) == 0;
    if (!ok || rename(tmp.c_str(), path.c_str()) != 0) {
      fclose(f);
      remove(tmp.c_str());
      f = old;
      return false;
    }
    if (old) fclose(old);
    return true;
  }

  bool open() {
    bool torn = false;
    long good = 0;                             // where the last whole line ends
    if (FILE *in = fopen(path.c_str(), "r")) {
      char *s = nullptr;
      size_t cap = 0;
      ssize_t len;
      while ((len = getline(&s, &cap, in)) > 0) {
        torn = s[len - 1] != '\n';
        if (torn) break;                       // the app was killed as it wrote: that one record is lost
        good += (long)len;
        s[len - 1] = 0;
        read(s);
      }
      free(s);
      fclose(in);
    } else if (access(path.c_str(), F_OK) == 0) {
      return false;                            // there, but can't be read: not written over
    }
    size_t need = contacts.size() + infos.size() + 1;
    for (auto &[id, q] : qsos) need += 1 + q.lines.size();
    if (records == 0) return rewrite();
    if ((torn || records > 2 * need + 2000) && rewrite()) return true;
    if (torn && truncate(path.c_str(), good) != 0) return false;
    f = fopen(path.c_str(), "a");              // also when it couldn't be made smaller (no space): it's still good
    return f != nullptr;
  }

  // ---- history.cpp's exchange(), loose(), heard ----

  int64_t latest(const std::string &call) {
    auto i = by_call.find(call);
    if (i == by_call.end()) return 0;
    int64_t best = 0;
    for (int64_t id : i->second) if (!best || qsos[id].end >= qsos[best].end) best = id;
    return best;
  }
  bool is_open(int64_t id, const std::string &band, int64_t ms) { return id && qsos[id].band == band && ms - qsos[id].end <= QSO_GAP_MS; }

  void add(int64_t id, Line l) {
    l.as = clean(l.as);
    l.text = clean(l.text);
    put_line(id, l);
    take_line(id, std::move(l));
  }

  void exchange(const Note &n, const std::string &band, Line l) {
    std::pair<std::string, std::string> k{n.call, band};
    bool fresh = !contacts.count(k);
    Contact &c = contacts[k];
    if (fresh) c.first = l.ms;
    c.last = std::max(c.last, l.ms);
    if (!l.tx) { c.heard = std::max(c.heard, l.ms); c.heard_us = std::max(c.heard_us, l.ms); c.has_snr = true; c.snr = l.snr; }
    if (!n.grid.empty()) c.grid = clean(n.grid);
    if (n.reported_snr) { c.has_rep = true; c.rep = *n.reported_snr; }
    put_contact(k, c);
    last_exchange = l.ms;
    int64_t id = latest(n.call);
    if (!is_open(id, band, l.ms)) {
      id = next_id++;
      Talk q;
      q.call = n.call; q.band = band; q.start = q.end = l.ms;
      put_qso(id, q);
      qsos[id] = q;
      by_call[n.call].push_back(id);
    }
    l.as = n.as_sent;
    l.heartbeat = n.heartbeat;
    add(id, std::move(l));
  }

  bool known(const std::string &call, const std::string &band) const { return contacts.count({call, band}) != 0; }

  void loose(const Note &n, const std::string &band, Line l) {
    int64_t id = latest(n.call);
    l.as = n.as_sent;
    if (is_open(id, band, l.ms)) add(id, std::move(l));
  }

  void callless(const std::string &band, double window, Line l) {
    if (l.ms - last_exchange > QSO_GAP_MS) return;   // no QSO open: nothing to join
    int64_t best = 0;
    double best_d = window;
    for (auto &[call, ids] : by_call) {
      int64_t id = latest(call);
      if (!is_open(id, band, l.ms) || qsos[id].rx_freq <= 0) continue;
      double d = std::fabs(qsos[id].rx_freq - l.freq);
      if (d <= best_d) { best = id; best_d = d; }
    }
    if (best) add(best, std::move(l));
  }

  void heard(const Note &n, const std::string &band, int snr, int64_t ms) {
    Contact &c = contacts[{n.call, band}];
    c.heard = std::max(c.heard, ms);
    c.has_snr = true;
    c.snr = snr;
    if (!n.grid.empty()) c.grid = clean(n.grid);
    put_contact({n.call, band}, c);
  }
};

namespace {
void copy(char *dst, size_t len, const std::string &src) {
  size_t n = std::min(len - 1, src.size());
  memcpy(dst, src.data(), n);
  dst[n] = 0;
}
// A grid from the Stations list when the message itself has none (history.cpp)
void grid_from(js8_stations_t *stations, Note &n, int64_t now_ms) {
  js8_station_t st;
  if (n.grid.empty() && stations && js8_stations_find(stations, n.as_sent.c_str(), now_ms, &st) && st.grid[0]) n.grid = st.grid;
}
void to_c(const std::pair<std::string, std::string> &k, const Contact &c, js8_hist_contact_t &o) {
  o = js8_hist_contact_t{};
  copy(o.call, sizeof o.call, k.first);
  copy(o.grid, sizeof o.grid, c.grid);
  copy(o.band, sizeof o.band, k.second);
  o.first_ms = c.first; o.last_ms = c.last; o.heard_ms = c.heard; o.heard_us_ms = c.heard_us;
  o.snr = (int16_t)c.snr;
  o.has_reported_snr = c.has_rep;
  o.reported_snr = (int16_t)c.rep;
}
} // namespace

js8_history_t *js8_history_open(const char *path) {
  auto *h = new js8_history;
  h->path = path;
  if (h->open()) return h;
  // can't be read or written: kept aside, a new one started
  char stamp[32];
  time_t t = time(nullptr);
  struct tm tm {};
  gmtime_r(&t, &tm);
  strftime(stamp, sizeof stamp, "%Y%m%d-%H%M%SZ", &tm);
  delete h;
  rename(path, (std::string(path) + ".unreadable-" + stamp).c_str());
  h = new js8_history;
  h->path = path;
  if (h->open()) return h;
  delete h;
  return nullptr;
}

void js8_history_close(js8_history_t *h) {
  if (!h) return;
  if (h->f) { fflush(h->f); fsync(fileno(h->f)); fclose(h->f); }
  delete h;
}

void js8_history_rx(js8_history_t *h, const js8_rx_msg_t *m, const char *my_call, uint64_t dial_hz, js8_stations_t *stations, int64_t now_ms) {
  if (!h || !m || m->tx || m->partial || m->low_confidence) return;
  Line l;
  l.ms = now_ms; l.snr = m->snr; l.speed = m->submode; l.text = m->text;
  l.freq = (double)dial_hz + m->freq_hz;
  std::string band = adif_band((uint64_t)l.freq);
  if (!m->from[0]) {   // its first frame (the sender) missed: by its offset
    h->callless(band, js8_speed_rx_threshold_hz(js8_speed_from_submode(m->submode)), std::move(l));
  } else if (auto n = note_rx(m->from, m->text, m->to_me, my_call ? my_call : "")) {
    if (n->info_kind >= 0) {
      std::pair<std::string, int> k{n->call, n->info_kind};
      h->infos[k] = Info{now_ms, clean(n->info_to), band, clean(n->info_text)};
      h->put_info(k, h->infos[k]);
    }
    if (n->exchange) { grid_from(stations, *n, now_ms); h->exchange(*n, band, std::move(l)); }
    else if (n->loose && h->known(n->call, band)) h->loose(*n, band, std::move(l));
    else if (h->known(n->call, band)) h->heard(*n, band, m->snr, now_ms);
  }
  h->done();
}

void js8_history_tx(js8_history_t *h, const char *text, const char *my_call, uint64_t dial_hz, float offset_hz, uint8_t submode,
                    bool automatic, const char *partner, js8_stations_t *stations, int64_t now_ms) {
  if (!h || !text) return;
  auto n = note_tx(text, my_call ? my_call : "");
  if (!n) return;
  if (n->loose) {   // free text: to the station you have selected
    if (!partner || !partner[0]) return;
    n->as_sent = partner;
    n->call = base_callsign(partner);
  }
  grid_from(stations, *n, now_ms);
  Line l;
  l.ms = now_ms; l.tx = true; l.automatic = automatic; l.speed = submode; l.text = text;
  l.freq = (double)dial_hz + offset_hz;
  std::string band = adif_band((uint64_t)l.freq);
  if (n->loose) { if (h->known(n->call, band)) h->loose(*n, band, std::move(l)); }
  else h->exchange(*n, band, std::move(l));
  h->done();
}

void js8_history_logged(js8_history_t *h, const char *call, uint64_t freq_hz, int64_t now_ms) {
  (void)now_ms;
  if (!h || !call) return;
  std::string band = adif_band(freq_hz);
  int64_t best = 0;
  auto i = h->by_call.find(base_callsign(call));
  if (i == h->by_call.end()) return;
  for (int64_t id : i->second) if (h->qsos[id].band == band && (!best || h->qsos[id].end >= h->qsos[best].end)) best = id;
  if (!best) return;
  h->qsos[best].logged = true;
  h->put_qso(best, h->qsos[best]);
  h->done();
}

bool js8_history_known(js8_history_t *h, const char *call, uint64_t freq_hz) { return h && call && h->known(base_callsign(call), adif_band(freq_hz)); }
bool js8_history_had_qso(js8_history_t *h, const char *call) { return h && call && h->talked.count(base_callsign(call)) != 0; }

void js8_history_clear(js8_history_t *h) {
  if (!h) return;
  h->contacts.clear(); h->infos.clear(); h->qsos.clear(); h->by_call.clear(); h->talked.clear();
  h->last_exchange = 0;
  h->rewrite();
}

int js8_history_station_count(js8_history_t *h) {
  std::set<std::string> s;
  if (h) for (auto &[k, c] : h->contacts) s.insert(k.first);
  return (int)s.size();
}

void js8_history_flush(js8_history_t *h) { if (h) h->done(); }

bool js8_history_stats(js8_history_t *h, unsigned *rows, unsigned *commits, unsigned *failed, int64_t *busy_us) {
  if (!h) return false;
  if (rows) *rows = h->rows;
  if (commits) *commits = 0;
  if (failed) *failed = h->failed;
  if (busy_us) *busy_us = 0;
  bool any = h->rows || h->failed;
  h->rows = h->failed = 0;
  return any;
}

int js8_history_contacts(js8_history_t *h, const char *band, js8_hist_contact_t *out, int max) {
  if (!h || !band || !out || max <= 0) return 0;
  std::vector<std::pair<const std::pair<std::string, std::string> *, const Contact *>> v;
  for (auto &[k, c] : h->contacts) if (k.second == band) v.push_back({&k, &c});
  std::stable_sort(v.begin(), v.end(), [](auto &a, auto &b) { return a.second->last > b.second->last; });
  int n = 0;
  for (auto &[k, c] : v) { if (n >= max) break; to_c(*k, *c, out[n++]); }
  return n;
}

bool js8_history_contact(js8_history_t *h, const char *call, const char *band, js8_hist_contact_t *out) {
  if (!h || !call || !band || !out) return false;
  auto i = h->contacts.find({base_callsign(call), band});
  if (i == h->contacts.end()) return false;
  to_c(i->first, i->second, *out);
  return true;
}

bool js8_history_info(js8_history_t *h, const char *call, int kind, js8_hist_info_t *out) {
  if (!h || !call || !out) return false;
  auto i = h->infos.find({base_callsign(call), kind});
  if (i == h->infos.end()) return false;
  *out = js8_hist_info_t{};
  out->ms = i->second.ms;
  copy(out->text, sizeof out->text, i->second.text);
  copy(out->to, sizeof out->to, i->second.to);
  return true;
}

int js8_history_qsos(js8_history_t *h, const char *call, js8_hist_qso_t *out, int max) {
  if (!h || !call || !out || max <= 0) return 0;
  auto i = h->by_call.find(base_callsign(call));
  if (i == h->by_call.end()) return 0;
  std::vector<int64_t> ids;
  for (int64_t id : i->second) if (h->qsos[id].real > 0) ids.push_back(id);
  std::stable_sort(ids.begin(), ids.end(), [&](int64_t a, int64_t b) { return h->qsos[a].end > h->qsos[b].end; });
  int n = 0;
  for (int64_t id : ids) {
    if (n >= max) break;
    const Talk &q = h->qsos[id];
    js8_hist_qso_t &o = out[n++];
    o = js8_hist_qso_t{};
    o.id = id; o.start_ms = q.start; o.end_ms = q.end;
    copy(o.band, sizeof o.band, q.band);
    o.lines = (int)q.lines.size();
    o.real_lines = q.real;
    o.logged = q.logged;
  }
  return n;
}

int js8_history_lines(js8_history_t *h, int64_t qso_id, js8_hist_line_t *out, int max) {
  if (!h || !out || max <= 0) return 0;
  auto i = h->qsos.find(qso_id);
  if (i == h->qsos.end()) return 0;
  int n = 0;
  for (auto &l : i->second.lines) {
    if (n >= max) break;
    js8_hist_line_t &o = out[n++];
    o = js8_hist_line_t{};
    o.ms = l.ms; o.tx = l.tx; o.heartbeat = l.heartbeat; o.snr = (int16_t)l.snr;
    copy(o.text, sizeof o.text, l.text);
  }
  return n;
}
