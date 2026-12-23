/*
 * js8_app.cpp — see js8_app.h. The rules are OpenX6100's JS8 app's (src/dialog_js8.c, Randal Warren VE7NHW), which are
 * desktop JS8Call's: when a reply may go, what pauses heartbeats, what ends auto CQ. The words on the screen, the
 * settings, the alerts and the map are the phone's (Js8.kt).
 *
 * Threads: one of its own has everything below (`post` hands it work); the decoder's and the transmitter's call-backs
 * and the commands only post.
 *
 * The events (fields separated by tabs; times in ms, JS8's clock):
 *   snap / snapend                 what follows is everything there is, not news
 *   m id ms snr dt freq flags submode from to text state frame frames    a message (again: it grew, or went on). F_*
 *   i id ms text                   a line in the list from the app itself
 *   n text                         a short notice
 *   s call grid heard snr freq submode flags heardMe reported via  /  sx call     a station (flags: SF_*)
 *   e call grid last heard heardUs snr reported            a station from the history, this band
 *   t state frame frames next offset speed auto text       transmitting: 0 no, 1 waiting for its slot, 2 on the air
 *   w                              high SWR switched the automatic senders off: three beeps
 *   x why                          sending ended by itself, or couldn't: app_tx.h
 *   a key=value ...                the switches and what's due
 *   c now drift                    JS8's clock
 *   k ms freq submode level        a decode mark (js8_rx.h JS8_MARK_*)
 *   o id call kind text  /  ox id  an answer AUTO would have sent
 *   b id ms from to path read text  /  bx id        the inbox
 *   h id ms from to path delivered group got text  /  hx id      held for others
 *   q call                         a QSO ended (73): log it?
 *   l call grid start sent rcvd heard twoway        for the log box ("." = not known)
 *   p seq ok frames seconds text   a preview: as others see it, or what's wrong
 *   v seq text                     macros filled in
 *   y id 0|1                       what was typed (the id "send" came with): 0 = not sent, it goes back in the box
 *   ar id rejected gateway         an APRS gateway's receipt
 *   hc call grid first last heardUs snr reported infoMs info statusMs status , hq id band start end lines logged ,
 *   hl qso ms tx snr text , hend call               a station's history
 *   hn count                       stations in the history
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include "js8_app.h"
#include "js8_key.hpp"

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cmath>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <sys/stat.h>
#include <thread>
#include <vector>

#include "js8_history.h"
#include "js8_ops.h"
#include "js8_rx.h"
#include "js8_speed.h"
#include "js8_wisdom.h"
#include "classify.hpp"
#include "qsolog.hpp"
#include "speeds.hpp"
#include "tx.hpp"

#include "app_tx.h"
extern "C" {
#include "app_tap.h"
#include "js8_radio.h"
}

namespace {

namespace jx = x6100::js8;

constexpr int64_t MINUTE = 60000;
constexpr int64_t HB_PAUSE_MS = 10 * MINUTE;     // the constants are dialog_js8.c's
constexpr int64_t OFFER_MS = 5 * MINUTE;
constexpr int64_t REPLY_WAIT_MS = 2 * MINUTE;    // then it's too late to answer
constexpr int64_t CYCLE_WAIT_MS = 5000;          // no end of cycle heard by then: go on
constexpr int64_t OPEN_MSG_MS = 60000;           // no frame for this long: it ended
constexpr int64_t PUSH_MS = 15 * MINUTE;
constexpr int TIME_AUTO_MIN_MS = 50, TIME_SEARCH_S = 300;
constexpr size_t REPLIES = 8, OFFERS = 8, OPEN_MSGS = 8, ACTIVITY = 128, DELIVERIES = 4;
constexpr size_t MESSAGES = 300, INFO_ROWS = 64, BANDS = 16, STATIONS = 300;
constexpr int DECODE_LOW = 100, DECODE_HIGH = 3000;

enum { F_TX = 1, F_PARTIAL = 2, F_LOW = 4, F_HB = 8, F_SNR = 16, F_CQ = 32, F_ME = 64, F_GROUP = 128, F_SUM_OK = 256, F_SUM_BAD = 512,
       F_AUTO = 1024, F_NEW = 2048 };
enum { SF_HEARD_ME = 1, SF_GATE = 2, SF_REPORT = 4, SF_QSO = 8 };
enum { T_IDLE, T_WAIT, T_ON };
enum { ROW_DONE, ROW_SENDING, ROW_STOPPED };

// ---- the way out ----
std::mutex out_lock;
std::string out;
bool lost = false;               // nobody took it for long: everything again

void emit(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
void emit(const char *fmt, ...) {
  char small[1024];
  va_list a, b;
  va_start(a, fmt);
  va_copy(b, a);
  int n = vsnprintf(small, sizeof small, fmt, a);
  va_end(a);
  std::string s;
  if (n >= (int)sizeof small) {
    s.resize((size_t)n + 1);
    vsnprintf(s.data(), s.size(), fmt, b);
    s.resize((size_t)n);
  } else if (n > 0) s.assign(small, (size_t)n);
  va_end(b);
  for (char &c : s) if (c == '\n' || c == '\r') c = ' ';
  std::lock_guard<std::mutex> l(out_lock);
  if (out.size() > 1500000) { out.clear(); lost = true; }
  if (lost) return;
  out += s;
  out += '\n';
}

// a text for a field: no tabs in it
std::string field(const char *s) {
  std::string r = s ? s : "";
  for (char &c : r) if (c == '\t') c = ' ';
  return r;
}
#define FLD(s) field(s).c_str()

// ---- the way in ----
std::mutex q_lock;
std::condition_variable &q_cv = *new std::condition_variable;   // never destroyed: that waits for whoever waits on it
std::deque<std::function<void()>> queue_;
bool started = false, leave = false;
std::atomic<bool> gone{false};
void run();
void at_exit() {                   // the program ends (the server's): the thread first, then what it uses
  { std::lock_guard<std::mutex> l(q_lock); leave = true; }
  q_cv.notify_one();
  for (int i = 0; i < 300 && !gone; i++) std::this_thread::sleep_for(std::chrono::milliseconds(10));
}
void post(std::function<void()> f) {
  std::lock_guard<std::mutex> l(q_lock);
  if (!started) { started = true; atexit(at_exit); std::thread(run).detach(); }
  queue_.push_back(std::move(f));
  q_cv.notify_one();
}

// ---- everything else: the app thread's ----
struct Settings {
  std::string call, grid, info, status = "IDLE <MYIDLE> VERSION <MYVERSION>", groups, version = "droidHPSDR";
  int offset = 1500, hb_min = JS8_HB_DEFAULT_INTERVAL, cq_min = 5, keep_min = 60;
  js8_speed_t speed = JS8_SPEED_NORMAL;
  bool relay = false, all_speeds = true, ultra = false, marks = false, time_auto = false;
} cfg;

struct Row {
  int id = 0;
  int64_t ms = 0;
  bool info = false, is_new = false, automatic = false;
  js8_rx_msg_t m{};
  int state = ROW_DONE, frame = 0, frames = 0;
  std::string text;              // an info row's
};
struct Reply { js8_auto_result_t r; int64_t ms; unsigned cycle; bool checked; };
struct Offer { int id; int64_t ms; js8_auto_result_t r; };
struct Open { uint32_t id = 0; bool to_me = false; int64_t ms = 0; };
struct Heard { float hz = 0; int64_t ms = 0; };
struct Delivery { int id; std::string group_call, text; };

std::string dir = ".";
bool on = false, files_open = false;
js8_rx_t *rx = nullptr;
bool setup = false;              // the decoder's one-time setup is running
js8_auto_t *autop = nullptr;
js8_inbox_t *inbox = nullptr;
js8_held_t *held = nullptr;
js8_history_t *history = nullptr;
js8_qsos_t *qsos = nullptr;
js8_stations_t *stations = nullptr;
std::deque<std::pair<long, js8_stations_t *>> lists;   // by dial kHz, the latest used last
long long dial = 0, dial_new = 0;
int64_t dial_since = 0;

std::deque<Row> rows;
int next_row = 1, next_offer = 1;
std::vector<Reply> replies;
std::vector<Offer> offers;
std::array<Open, OPEN_MSGS> open_msgs;
std::array<Heard, ACTIVITY> activity;
size_t activity_head = 0;
std::vector<Delivery> deliveries;
unsigned cycles = 0;
int decodes = 0;
bool typing = false, ever = false;
std::string selected, last_tx_text;

bool sw_auto = false, sw_hb = false, sw_hback = false, sw_cq = false;
int64_t hb_next = 0, hb_paused_until = 0, cq_next = 0, push_next = 0;

bool found_pending = false;
js8_rx_search_t found;

std::map<std::string, std::string> sent_s, sent_e;     // what the screen has, by call
std::map<int, std::string> sent_b, sent_h;             // ... by id
std::string sent_a, sent_t;
int64_t clock_said = 0;

// the message going out
struct {
  bool active = false, automatic = false, cq = false;
  int typed = 0;                 // the phone's id of a typed message
  std::string preview;
  int row = 0;
  jx::Transmitter::Status st;
} tx;
std::atomic<int> tx_why{0};

int64_t now_ms() { return js8_wall_ms(); }

struct SlotClock final : jx::Transmitter::Clock {      // tells play() a little early, so MOX is up when the tones start
  std::atomic<int64_t> target{0};
  int64_t now_ms() override { return js8_wall_ms(); }
  bool wait_until(int64_t ms, const std::atomic<bool> &cancelled) override {
    target = ms;
    while (!cancelled) {
      int64_t left = ms - js8key::EARLY_MS - js8_wall_ms();
      if (left <= 0) return true;
      std::this_thread::sleep_for(std::chrono::milliseconds(std::min<int64_t>(left, 20)));
    }
    return false;
  }
} slot_clock;
std::atomic<bool> tx_stop{false};
std::atomic<bool> stop_pressed{false};               // the operator's Stop, not the radio's
std::atomic<int> tx_hz{1500}, tx_width{50};
std::atomic<long long> tx_dial{0};
std::atomic<int> tx_late_ms{1500};
std::unique_ptr<jx::Transmitter> sender;                // made once, never deleted: others may stop it

// ---- rows ----
void show(const Row &r) {
  if (r.info) { emit("i\t%d\t%lld\t%s", r.id, (long long)r.ms, FLD(r.text.c_str())); return; }
  const js8_rx_msg_t &m = r.m;
  int f = (m.tx ? F_TX : 0) | (m.partial ? F_PARTIAL : 0) | (m.low_confidence ? F_LOW : 0) | (m.heartbeat ? F_HB : 0) |
          (m.snr_report ? F_SNR : 0) | (m.cq ? F_CQ : 0) | (m.to_me ? F_ME : 0) | (m.to_group ? F_GROUP : 0) |
          (m.checksum > 0 ? F_SUM_OK : m.checksum < 0 ? F_SUM_BAD : 0) | (r.automatic ? F_AUTO : 0) | (r.is_new ? F_NEW : 0);
  emit("m\t%d\t%lld\t%d\t%.1f\t%.0f\t%d\t%d\t%s\t%s\t%s\t%d\t%d\t%d", r.id, (long long)r.ms, m.snr, m.dt, m.freq_hz, f, m.submode, FLD(m.from),
       FLD(m.to), FLD(m.text), r.state, r.frame, r.frames);
}

Row &add_row(Row r) {
  r.id = next_row++;
  r.ms = now_ms();
  rows.push_back(std::move(r));
  size_t infos = 0;
  for (auto &x : rows) infos += x.info;
  if (rows.back().info && infos > INFO_ROWS) rows.erase(std::find_if(rows.begin(), rows.end(), [](const Row &x) { return x.info; }));
  if (rows.size() > MESSAGES + INFO_ROWS) rows.pop_front();
  return rows.back();
}

std::string say(const char *fmt, va_list a) {
  char b[JS8_RX_TEXT_LEN + 200];
  vsnprintf(b, sizeof b, fmt, a);
  return b;
}
void info(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
void info(const char *fmt, ...) {
  va_list a;
  va_start(a, fmt);
  Row r;
  r.info = true;
  r.text = say(fmt, a);
  va_end(a);
  show(add_row(std::move(r)));
}
void notice(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
void notice(const char *fmt, ...) {
  va_list a;
  va_start(a, fmt);
  std::string s = say(fmt, a);
  va_end(a);
  emit("n\t%s", FLD(s.c_str()));
}
void logf(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
void logf(const char *fmt, ...) {
  va_list a;
  va_start(a, fmt);
  std::string s = say(fmt, a);
  va_end(a);
  js8_log(s.c_str());
}

Row *row_of(int id) {
  for (auto &r : rows) if (r.id == id) return &r;
  return nullptr;
}

// ---- stations ----
void restations() {               // what changed in the list, to the screen
  if (!stations) return;
  static js8_station_t l[STATIONS];
  int n = js8_stations_list(stations, now_ms(), l, (int)STATIONS);
  std::map<std::string, std::string> seen;
  for (int i = 0; i < n; i++) {
    const js8_station_t &s = l[i];
    int f = (s.heard_me ? SF_HEARD_ME : 0) | (s.aprs_gate ? SF_GATE : 0) | (s.has_reported_snr ? SF_REPORT : 0) |
            (js8_history_had_qso(history, s.call) ? SF_QSO : 0);
    char b[256];
    snprintf(b, sizeof b, "%s\t%s\t%lld\t%d\t%.0f\t%d\t%d\t%lld\t%d\t%s", s.call, s.grid, (long long)s.heard_ms, s.snr, s.freq_hz, s.submode, f,
             (long long)s.heard_me_ms, s.reported_snr, s.via);
    auto was = sent_s.find(s.call);
    if (was == sent_s.end() || was->second != b) emit("s\t%s", b);
    seen[s.call] = b;
  }
  for (auto &[c, t] : sent_s) if (!seen.count(c)) emit("sx\t%s", c.c_str());
  sent_s = std::move(seen);
}

void reever() {                   // the history's stations on this band, if the screen shows them
  if (!ever || !history) return;
  static js8_hist_contact_t l[1000];
  int n = js8_history_contacts(history, jx::adif_band((uint64_t)dial).c_str(), l, 1000);
  for (int i = 0; i < n; i++) {
    const js8_hist_contact_t &c = l[i];
    char b[200], rep[8] = ".";
    if (c.has_reported_snr) snprintf(rep, sizeof rep, "%d", c.reported_snr);
    snprintf(b, sizeof b, "%s\t%s\t%lld\t%lld\t%lld\t%d\t%s", c.call, c.grid, (long long)c.last_ms, (long long)c.heard_ms, (long long)c.heard_us_ms, c.snr, rep);
    std::string &was = sent_e[c.call];
    if (was != b) emit("e\t%s", b);
    was = b;
  }
}

bool find_station(const std::string &call, js8_station_t *s) { return stations && js8_stations_find(stations, call.c_str(), now_ms(), s); }

js8_stations_t *stations_on(long long hz) {   // that frequency's list, as it was left
  long k = (long)(hz / 1000);
  for (size_t i = 0; i < lists.size(); i++) if (lists[i].first == k) {
    auto e = lists[i];
    lists.erase(lists.begin() + (long)i);
    lists.push_back(e);
    return e.second;
  }
  js8_stations_t *s;
  if (lists.size() >= BANDS) { s = lists.front().second; lists.pop_front(); js8_stations_reset(s); } else s = js8_stations_create();
  lists.push_back({k, s});
  return s;
}

unsigned heard_stations(js8_heard_t *o, unsigned max) {   // the most recent first: HEARING?, QUERY CALL, RETRIEVE MSG
  static js8_station_t l[64];
  int n = js8_stations_recent(stations, now_ms(), l, (int)std::min(max, 64u));
  for (int i = 0; i < n; i++) o[i] = js8_heard_t{l[i].call, l[i].snr, l[i].heard_ms};
  return (unsigned)n;
}

// ---- the inbox and what's held for others ----
void reinbox() {
  if (inbox) {
    std::vector<js8_inbox_msg_t> l((size_t)std::max(1, js8_inbox_count(inbox)));
    int n = js8_inbox_list(inbox, l.data(), (int)l.size());
    std::map<int, std::string> seen;
    for (int i = 0; i < n; i++) {
      auto &m = l[(size_t)i];
      std::string t = std::to_string(m.id) + "\t" + std::to_string(m.utc_ms) + "\t" + field(m.from) + "\t" + field(m.to) + "\t" + field(m.path) + "\t" +
                      (m.read ? "1" : "0") + "\t" + field(m.text);
      if (auto w = sent_b.find(m.id); w == sent_b.end() || w->second != t) emit("b\t%s", t.c_str());
      seen[m.id] = t;
    }
    for (auto &[id, t] : sent_b) if (!seen.count(id)) emit("bx\t%d", id);
    sent_b = std::move(seen);
  }
  if (held) {
    std::vector<js8_held_msg_t> l((size_t)std::max(1, js8_held_count(held)));
    int n = js8_held_list(held, l.data(), (int)l.size());
    std::map<int, std::string> seen;
    for (int i = 0; i < n; i++) {
      auto &m = l[(size_t)i];
      std::string t = std::to_string(m.id) + "\t" + std::to_string(m.utc_ms) + "\t" + field(m.from) + "\t" + field(m.to) + "\t" + field(m.path) + "\t" +
                      (m.delivered ? "1" : "0") + "\t" + (m.group ? "1" : "0") + "\t" + std::to_string(m.got) + "\t" + field(m.text);
      if (auto w = sent_h.find(m.id); w == sent_h.end() || w->second != t) emit("h\t%s", t.c_str());
      seen[m.id] = t;
    }
    for (auto &[id, t] : sent_h) if (!seen.count(id)) emit("hx\t%d", id);
    sent_h = std::move(seen);
  }
}

// ---- what's on and what's due ----
bool hb_paused() { return hb_paused_until && now_ms() < hb_paused_until; }

void restate() {
  if (!rx && !on) return;
  unsigned done = 0;
  if (setup) js8_decoder_setup_running(&done);
  char a[512];
  snprintf(a, sizeof a, "a\ton=%d auto=%d hb=%d hback=%d cq=%d hbnext=%lld cqnext=%lld paused=%lld idle=%d drift=%lld search=%d setup=%d/%u "
           "decodes=%d cycles=%u muted=%d dial=%lld", on, sw_auto, sw_hb, sw_hback, sw_cq, (long long)hb_next, (long long)cq_next,
           hb_paused() ? (long long)hb_paused_until : 0LL, js8_auto_idle(autop, now_ms()), (long long)js8_drift_ms(), rx && js8_rx_searching(rx),
           setup ? (int)done : -1, js8_decoder_setup_speeds(), decodes, cycles, app_tap_muted(), dial);
  if (sent_a != a) { emit("%s", a); sent_a = a; }
  const auto &s = tx.st;
  int st = !tx.active ? T_IDLE : s.state == jx::Transmitter::State::Keying ? T_ON : T_WAIT;
  std::string t = "t\t" + std::to_string(st) + "\t" + std::to_string(s.frame) + "\t" + std::to_string(s.frames) + "\t" + std::to_string(st ? s.next_ms : 0) + "\t" +
                  std::to_string((int)s.offset_hz) + "\t" + std::to_string((int)s.speed) + "\t" + (tx.automatic ? "1" : "0") + "\t" + (st ? field(tx.preview.c_str()) : "");
  if (sent_t != t) { emit("%s", t.c_str()); sent_t = t; }
}

void say_clock() { clock_said = now_ms(); emit("c\t%lld\t%lld", (long long)clock_said, (long long)js8_drift_ms()); }

void offer_line(const Offer &o) {
  const char *k = o.r.kind == JS8_REPLY_RELAY ? "relay" : !strcmp(o.r.command, ">") ? "relayed" : o.r.deliver_id ? "held" : o.r.command;
  emit("o\t%d\t%s\t%s\t%s", o.id, FLD(o.r.to), FLD(k), FLD(o.r.text));
}

void snapshot() {
  { std::lock_guard<std::mutex> l(out_lock); out.clear(); lost = false; }
  emit("snap");
  say_clock();
  for (auto &r : rows) show(r);
  sent_s.clear(); sent_e.clear(); sent_b.clear(); sent_h.clear();
  sent_a.clear(); sent_t.clear();
  restations();
  reever();
  reinbox();
  for (auto &o : offers) offer_line(o);
  restate();
  emit("snapend");
}

// ---- sending ----
std::string fill(const std::string &text, bool prune) {   // the macros
  js8_macro_values_t v{};
  v.my_call = cfg.call.c_str(); v.my_grid = cfg.grid.c_str(); v.my_info = cfg.info.c_str(); v.my_status = cfg.status.c_str();
  v.version = cfg.version.c_str();
  int64_t last = js8_auto_last_activity(autop);
  v.idle_ms = last ? now_ms() - last : 0;
  js8_station_t s;
  if (!selected.empty()) {
    v.call = selected.c_str();
    if (find_station(selected, &s)) { v.has_snr = true; v.snr = s.snr; }
    for (auto r = rows.rbegin(); r != rows.rend(); ++r)
      if (!r->info && !r->m.tx && selected == r->m.from) { v.has_tdelta = true; v.tdelta_ms = (int)(r->m.dt * 1000); break; }
  }
  char b[JS8_RX_TEXT_LEN];
  js8_macros_expand(text.c_str(), &v, prune, b, sizeof b);
  return b;
}

void cq_stop(const char *why) {
  if (!sw_cq) return;
  sw_cq = false;
  cq_next = 0;
  notice("Auto CQ off: %s", why);
  info("Auto CQ off: %s", why);
}

void hb_pause(const char *why) {
  if (!sw_hb && !sw_hback) return;
  bool was = hb_paused();
  hb_paused_until = now_ms() + HB_PAUSE_MS;
  if (!was) info("HB and HB ACK paused %d min: %s", (int)(HB_PAUSE_MS / MINUTE), why);
}

std::string heartbeat_text() {
  char b[64];
  js8_heartbeat_text(cfg.call.c_str(), cfg.grid.c_str(), b, sizeof b);
  return b;
}

// "W1ABC ..." or "K2XYZ>W1ABC ...": whom a text is for, if it's to a station
bool starts_with_call(const std::string &text, std::string *call) {
  std::string w = text.substr(0, text.find_first_of(" >"));
  if (w.empty() || w[0] == '@' || w.size() < 3 || w.size() >= JS8_RX_CALL_LEN) return false;
  char ok[JS8_RX_CALL_LEN];
  if (!js8_operator_call_valid(w.c_str(), ok, sizeof ok) || js8_is_grid(ok)) return false;
  *call = ok;
  return true;
}

bool send_at(const std::string &text, int offset, bool automatic) {
  if (!on) return false;
  if (cfg.call.empty()) { if (!automatic) emit("x\t%d", FTS_NO_CALL); return false; }
  if (tx.active || sender->busy()) { if (!automatic) notice("Already sending: Stop first"); return false; }
  if (!dial) { if (!automatic) notice("The radio isn't running"); return false; }
  jx::TxPlan plan = jx::plan_message(cfg.call, cfg.grid, text, cfg.speed);
  if (!plan.ok()) { notice("Not sent: %s", plan.error.c_str()); return false; }
  const jx::Speed &sp = jx::speed(cfg.speed);
  offset = std::clamp(offset, jx::TX_MIN_OFFSET_HZ, sp.max_offset_hz());
  std::string why;
  tx_stop = false;
  stop_pressed = false;
  tx_why = 0;
  tx_hz = offset;
  tx_width = sp.bandwidth_hz();
  tx_dial = dial;
  tx_late_ms = cfg.speed == JS8_SPEED_NORMAL || cfg.speed == JS8_SPEED_SLOW ? 1500 : cfg.speed == JS8_SPEED_FAST ? 900 : 400;
  tx.st = {};
  tx.st.frames = (int)plan.frames.size();
  tx.st.offset_hz = offset;
  tx.st.speed = cfg.speed;
  tx.preview = plan.preview;
  if (!sender->send(plan, offset, &why)) { notice("Not sent: %s", why.c_str()); return false; }
  tx.active = true;
  tx.automatic = automatic;
  tx.cq = false;
  tx.typed = 0;
  tx.row = 0;
  std::string call;
  if (!automatic && starts_with_call(text, &call)) cq_stop("replying");      // you started a QSO
  // what you send by hand pauses heartbeats, except a heartbeat or a CQ
  if (!automatic && text.compare(0, 3, "CQ ") != 0 && text != heartbeat_text()) hb_pause("you sent");
  restate();
  return true;
}

bool send_cq(bool automatic) {
  if (!send_at("CQ CQ CQ " + cfg.grid.substr(0, 4), cfg.offset, automatic)) return false;
  tx.cq = true;
  return true;
}

int free_hb_offset(bool heartbeat) {   // in desktop's 500-1000 Hz, clear of what was heard in 30 s
  if (heartbeat && cfg.offset <= 1000) return cfg.offset;
  float hz[ACTIVITY];
  int64_t ms[ACTIVITY];
  for (size_t i = 0; i < ACTIVITY; i++) { hz[i] = activity[i].hz; ms[i] = activity[i].ms; }
  return js8_heartbeat_offset(hz, ms, ACTIVITY, now_ms());
}

bool send_heartbeat(bool automatic) {
  if (!js8_speed_heartbeats(cfg.speed)) {
    if (!automatic) notice("No heartbeats in %s, as in desktop JS8Call", js8_speed_name(cfg.speed));
    return false;
  }
  return send_at(heartbeat_text(), free_hb_offset(true), automatic);
}

bool same_text(const std::string &a, const std::string &b) {   // it's sent in capitals, trimmed
  auto norm = [](std::string s) {
    while (!s.empty() && s.back() == ' ') s.pop_back();
    s.erase(0, s.find_first_not_of(' ') == std::string::npos ? s.size() : s.find_first_not_of(' '));
    for (char &c : s) c = (char)toupper((unsigned char)c);
    return s;
  };
  return norm(a) == norm(b);
}

void deliver_start(const js8_auto_result_t &r) {   // a held message went out: it counts once it has all gone
  if (deliveries.size() >= DELIVERIES) deliveries.erase(deliveries.begin());
  deliveries.push_back({r.deliver_id, r.deliver_group_call, r.text});
}

void deliver_end(const std::string &text, bool completed) {
  for (size_t i = 0; i < deliveries.size(); i++) {
    if (!same_text(text, deliveries[i].text)) continue;
    int id = deliveries[i].id;
    if (completed) {
      if (!deliveries[i].group_call.empty()) js8_held_group_delivered(held, id, deliveries[i].group_call.c_str());
      else js8_held_delivered(held, id);
      info("Held message %d delivered", id);
      reinbox();
    } else info("Held message %d stopped before the end: still held", id);
    deliveries.erase(deliveries.begin() + (long)i);
    return;
  }
}

// ---- automatic ----
struct Auto { std::string info, status; js8_auto_settings_t s; };
void auto_settings(Auto &a) {
  a.info = fill(cfg.info, true);
  a.status = fill(cfg.status, true);
  a.s = js8_auto_settings_t{};
  a.s.autoreply = sw_auto;
  a.s.heartbeat = sw_hb && !hb_paused();
  a.s.hb_ack = sw_hback && !hb_paused();
  a.s.relay = cfg.relay;
  a.s.my_call = cfg.call.c_str(); a.s.my_grid = cfg.grid.c_str(); a.s.info = a.info.c_str(); a.s.status = a.status.c_str();
  a.s.groups = cfg.groups.c_str();
  a.s.held = held;
}

bool message_open(bool to_me) {    // is a message still arriving (to us only, or any)?
  int64_t t = now_ms();
  for (auto &o : open_msgs) {
    if (!o.id) continue;
    if (t - o.ms > OPEN_MSG_MS) o.id = 0;
    else if (o.to_me || !to_me) return true;
  }
  return false;
}

void auto_queue(const js8_auto_result_t &r) {
  for (auto &x : replies) if (!strcmp(x.r.text, r.text)) return;
  if (replies.size() >= REPLIES) { info("Auto: too many replies waiting, not sent: %s", r.text); return; }
  replies.push_back({r, now_ms(), cycles, false});
}

// The oldest reply that may go now, decided again as things are now (dialog_js8.c auto_try_send)
void auto_try_send() {
  int64_t t = now_ms();
  for (size_t i = 0; i < replies.size();) {
    Reply &x = replies[i];
    if (t - x.ms > REPLY_WAIT_MS) { replies.erase(replies.begin() + (long)i); continue; }
    // desktop answers once all of a cycle's decodes are in, and not while a message to us still arrives (an HB ACK: any)
    if (!x.checked && (x.cycle != cycles || t - x.ms > CYCLE_WAIT_MS)) {
      x.checked = true;
      if (message_open(true) || (x.r.hb_ack && message_open(false))) {
        info("Auto: %s not sent, a message is still arriving", x.r.text);
        replies.erase(replies.begin() + (long)i);
        continue;
      }
    }
    i++;
  }
  if (replies.empty() || tx.active || typing || message_open(true)) return;
  Auto a;
  auto_settings(a);
  for (size_t i = 0; i < replies.size();) {
    js8_auto_result_t r = replies[i].r;
    if (!replies[i].checked || (r.hb_ack && message_open(false))) { i++; continue; }
    replies.erase(replies.begin() + (long)i);
    if (js8_auto_decide(autop, &r, &a.s, t) != JS8_AUTO_SEND) continue;     // switched off meanwhile
    if (r.hb_ack && !js8_speed_heartbeats(cfg.speed)) continue;
    if (!send_at(r.text, r.hb_ack ? free_hb_offset(false) : cfg.offset, true)) continue;
    js8_auto_sent(autop, &r, t);
    if (r.deliver_id) deliver_start(r);
    if (r.kind == JS8_REPLY_RELAY) notice("Relaying %s's message", r.to);
    info("Auto: %s", r.text);
    return;                       // one at a time: the next when this one ends
  }
}

void offer_drop(int id) {
  for (size_t i = 0; i < offers.size(); i++) if (offers[i].id == id) { offers.erase(offers.begin() + (long)i); emit("ox\t%d", id); return; }
}

void offer_add(const js8_auto_result_t &r) {   // one for a station: a newer answer takes the place of the old one
  for (auto &o : offers) if (!strcmp(o.r.to, r.to)) { offer_drop(o.id); break; }
  if (offers.size() >= OFFERS) offer_drop(offers.front().id);
  offers.push_back({next_offer++, now_ms(), r});
  offer_line(offers.back());
}

void auto_clear() {                // all that answered stations on this frequency
  replies.clear();
  while (!offers.empty()) offer_drop(offers.front().id);
  open_msgs.fill({});
  activity.fill({});
}

void switches_off(const char *why) {
  bool any = sw_auto || sw_hb || sw_hback || sw_cq;
  sw_auto = sw_hb = sw_hback = sw_cq = false;
  hb_next = hb_paused_until = cq_next = 0;
  replies.clear();
  if (any && why) { info("Everything automatic is off: %s", why); notice("Everything automatic is off: %s", why); }
}

void push_tick() {                 // "W1ABC RETRIEVE MSG 3": desktop's notice that we hold a message for them
  int64_t t = now_ms();
  if (!push_next) push_next = t + PUSH_MS;
  if (t < push_next) return;
  push_next = t + PUSH_MS;
  if (!sw_auto || !held || js8_auto_idle(autop, t) || cfg.call.empty() || tx.active || !replies.empty() || typing) return;
  js8_heard_t h[32];
  unsigned n = heard_stations(h, 32);
  char text[64];
  int id;
  if (!js8_held_push_due(held, h, n, t, text, sizeof text, &id)) return;
  if (!send_at(text, cfg.offset, true)) return;
  js8_held_push_sent(held, id, t);
  info("Auto: %s", text);
}

void hb_tick() {
  if (hb_paused_until && !hb_paused()) hb_paused_until = 0;
  if (!sw_hb) { hb_next = 0; return; }
  int64_t t = now_ms();
  if (hb_paused() || js8_auto_idle(autop, t) || !js8_speed_heartbeats(cfg.speed)) return;
  if (!hb_next) hb_next = js8_next_heartbeat_ms(t, cfg.hb_min, js8_speed_period_s(cfg.speed));
  if (t < hb_next - 5000 || tx.active || typing || cfg.call.empty()) return;
  if (send_heartbeat(true)) hb_next = js8_following_heartbeat_ms(hb_next, t, cfg.hb_min);
  else hb_next = t + MINUTE;       // it says why once a minute, not once a second
}

void cq_tick() {
  if (!sw_cq) return;
  int64_t t = now_ms();
  if (js8_auto_idle(autop, t)) { cq_stop("nobody touched the phone for an hour"); return; }
  if (t < cq_next || tx.active || typing) return;
  if (send_cq(true)) cq_next = t + cfg.cq_min * MINUTE;    // again from its end (tx_done)
  else cq_stop("it couldn't be sent");
}

// ---- time ----
void time_apply_found() {
  if (!found_pending || tx.active || !rx) return;
  found_pending = false;
  int64_t change = found.drift_ms - js8_drift_ms();
  js8_set_drift_ms(found.drift_ms);
  js8_rx_auto_sync_restart(rx, found.drift_ms, true);
  notice("Time: found %s, JS8's time moved %+.1f s", found.text, (double)change / 1000.0);
  info("Time search: %s (%+d dB, %.0f Hz): JS8's time %+.1f s, drift %+.1f s", found.text, found.snr, found.freq_hz, (double)change / 1000.0,
       found.drift_ms / 1000.0);
  say_clock();
}

void auto_drift(int64_t d) {
  if (!cfg.time_auto || tx.active || !rx) return;
  if (js8_rx_searching(rx)) { js8_rx_search_stop(rx); notice("Time: stations decode again, search stopped"); }
  int64_t change = d - js8_drift_ms();
  if (std::llabs(change) < TIME_AUTO_MIN_MS) return;
  js8_set_drift_ms(d);
  if (std::llabs(change) >= 500) info("Time: JS8's time moved %+.1f s to match the decodes (drift %+.1f s)", (double)change / 1000.0, (double)d / 1000.0);
  say_clock();
}

// ---- receiving ----
void stored(const js8_stored_t &k) {
  if (k.kind == JS8_STORED_APRS_RECEIPT) { emit("ar\t%s\t%d\t%s", FLD(k.text), k.rejected, FLD(k.from)); return; }
  if (k.kind == JS8_STORED_NONE || k.resend) return;
  char from[JS8_PATH_LEN + 16];
  js8_path_display(k.path[0] ? k.path : k.from, from, sizeof from);
  if (k.kind == JS8_STORED_INBOX) {
    if (k.id < 0) notice("Message from %s: the inbox can't be saved, so no ACK sent", from);
    else if (k.to[0] == '@') notice("New message to %s from %s: see the Inbox", k.to, from);
    else notice("New message from %s: see the Inbox", from);
    info("Message from %s in the Inbox: %s", from, k.text);
  } else if (k.id < 0) {
    notice("Message from %s for %s: it can't be saved, so no ACK sent", from, k.to);
  } else {
    notice("Holding a message from %s for %s", from, k.to);
    info("Holding message %d from %s for %s: %s", k.id, from, k.to, k.text);
  }
  reinbox();
}

void act_on(const js8_rx_msg_t &m) {
  if (js8_starts_qso(&m)) {
    char why[JS8_RX_CALL_LEN + 12];
    snprintf(why, sizeof why, "%s answered", m.from);
    cq_stop(why);
    if (!m.low_confidence) { snprintf(why, sizeof why, "%s called", m.from); hb_pause(why); }
  }
  js8_heard_t h[32];
  unsigned n = heard_stations(h, 32);
  Auto a;
  auto_settings(a);
  js8_stored_t kept{};
  js8_auto_result_t r{};
  js8_process(autop, &m, &a.s, h, n, last_tx_text.c_str(), now_ms(), inbox, &kept, &r);
  stored(kept);
  if (r.action == JS8_AUTO_SEND) auto_queue(r);              // goes when this decode cycle ends
  else if (r.action == JS8_AUTO_OFFER) offer_add(r);
}

void received(js8_rx_msg_t m) {
  if (!on) return;
  int64_t t = now_ms();
  activity[activity_head] = {m.freq_hz, t};
  activity_head = (activity_head + 1) % ACTIVITY;
  if (m.msg_id) {                  // which messages are still arriving
    Open *mine = nullptr, *spare = &open_msgs[0];
    for (auto &o : open_msgs) {
      if (o.id == m.msg_id) mine = &o;
      if (spare->id && (!o.id || o.ms < spare->ms)) spare = &o;
    }
    if (!m.partial) { if (mine) mine->id = 0; }
    else if (m.to[0]) *(mine ? mine : spare) = {m.msg_id, m.to_me, t};
  }
  bool fresh = !m.partial && m.from[0] && !js8_stations_heard_before(stations, m.from);
  Row *r = nullptr;
  if (m.msg_id) for (auto i = rows.rbegin(); i != rows.rend() && i - rows.rbegin() < 150; ++i)
    if (!i->info && !i->m.tx && i->m.partial && i->m.msg_id == m.msg_id) { r = &*i; break; }
  if (r) r->m = m;
  else { Row n; n.m = m; r = &add_row(std::move(n)); }
  r->is_new = fresh;
  show(*r);
  if (m.partial) return;           // never acted on before it's whole
  js8_stations_add(stations, &m, cfg.call.c_str(), t);
  js8_history_rx(history, &m, cfg.call.c_str(), (uint64_t)dial, stations, t);
  if (cfg.relay) {                 // the stations a relay to us came through
    char calls[4][JS8_RX_CALL_LEN], via[JS8_RX_CALL_LEN];
    int n = js8_relay_stations(&m, cfg.call.c_str(), calls, 4, via, sizeof via);
    for (int i = 0; i < n; i++) js8_stations_add_via(stations, calls[i], via, m.freq_hz, m.submode, t);
  }
  act_on(m);
  char ended[JS8_RX_CALL_LEN];
  if (js8_qsos_received(qsos, &m, cfg.call.c_str(), t, ended, sizeof ended)) emit("q\t%s", FLD(ended));
  restations();
  reever();
}

void cycle_done(int n) {
  cycles++;
  decodes = n;
  if (on) auto_try_send();
}

// ---- the transmitter's news ----
void tx_status(const jx::Transmitter::Status &s) {
  if (!tx.active || s.state == jx::Transmitter::State::Idle) return;
  if (s.state == jx::Transmitter::State::Keying && s.frame == 1 && !tx.row) {   // it goes out: into the list
    Row r;
    r.m.tx = true;
    r.m.freq_hz = (float)s.offset_hz;
    r.m.submode = (uint8_t)js8_speed_submode(s.speed);
    snprintf(r.m.text, sizeof r.m.text, "%s", tx.preview.c_str());
    jx::MessageClass mc = jx::classify(tx.preview, cfg.call.c_str());   // whose chat it belongs in
    snprintf(r.m.from, sizeof r.m.from, "%s", mc.from.c_str());
    snprintf(r.m.to, sizeof r.m.to, "%s", mc.to.c_str());
    r.m.to_group = mc.to_group;
    r.automatic = tx.automatic;
    r.state = ROW_SENDING;
    r.frames = s.frames;
    Row &x = add_row(std::move(r));
    tx.row = x.id;
    last_tx_text = s.text;         // AGN? repeats what went out
    int64_t t = now_ms();
    js8_history_tx(history, x.m.text, cfg.call.c_str(), (uint64_t)dial, (float)s.offset_hz, x.m.submode, tx.automatic, selected.c_str(), stations, t);
    char ended[JS8_RX_CALL_LEN];
    if (!tx.automatic && js8_qsos_sent(qsos, x.m.text, cfg.call.c_str(), t, ended, sizeof ended)) emit("q\t%s", FLD(ended));
    reever();
  }
  tx.st = s;
  if (Row *r = row_of(tx.row)) { r->frame = s.frame; r->frames = s.frames; show(*r); }
  restate();
}

void tx_done(const std::string &text, bool completed) {
  if (!tx.active) return;
  int why = tx_why.exchange(0);
  if (!completed) {
    if (why && why != FTS_ENDED) emit("x\t%d", why);
    if (tx.row) info("TX stopped"); else if (why && why != FTS_ENDED) info("Not sent: %s", tx.preview.c_str());
  }
  if (Row *r = row_of(tx.row)) { r->state = completed ? ROW_DONE : ROW_STOPPED; show(*r); }
  if (tx.typed) {
    if (!completed && !stop_pressed && !tx.row && (!why || why == FTS_ENDED)) notice("Not sent: the radio stopped");
    emit("y\t%d\t%d", tx.typed, completed || stop_pressed);
  }
  deliver_end(text, completed);
  tx.active = false;
  tx.st = {};
  if (sw_cq && tx.cq) {
    if (completed) cq_next = now_ms() + cfg.cq_min * MINUTE;    // from the end of our CQ
    else cq_stop("it was stopped");
  }
  tx.cq = false;
  time_apply_found();
  restate();
  auto_try_send();                 // what came while we were sending
}

void stop_sending() {
  tx_stop = true;
  if (sender) sender->stop();
}

void ended_outside(int why) {      // transmit.c, PTT, TUNE, SWR, another frequency
  if (tx.active) { if (!tx_why) tx_why = why; stop_sending(); }
  if (why == FTS_OPERATOR) cq_stop("PTT or TUNE was used");
  else if (why == FTS_MOVED) cq_stop("the frequency changed");
  else if (why == FTS_SWR) switches_off("high SWR");
  else switches_off(why == FTS_ENDED ? "the radio stopped" : "transmit was ended");
  restate();
}

bool play(const std::vector<float> &sound, const jx::TxFrame &, int, int) {
  double at = (double)(slot_clock.target.load() - js8_drift_ms()) / 1000.0;
  int why = js8key::play(sound, at, tx_late_ms / 1000.0, tx_hz, tx_width, tx_dial, tx_stop);
  if (why && !tx_why) tx_why = why;
  return why == 0;
}

// ---- on, off, another frequency ----
int speed_mask() {
  if (setup) return 0;
  if (!cfg.all_speeds) return js8_speed_rx_mask(cfg.speed);
  return JS8_SUBMODE_NORMAL | JS8_SUBMODE_FAST | JS8_SUBMODE_TURBO | JS8_SUBMODE_SLOW | (cfg.ultra ? JS8_SUBMODE_ULTRA : 0);
}

void sound(const float *x, int n, double, int) {   // the receiver's thread
  float b[2048];
  while (n > 0) {
    int k = std::min(n, 2048);
    for (int i = 0; i < k; i++) b[i] = std::clamp(x[i] * 0.25f, -1.0f, 1.0f);   // room above the AGC's level
    js8_rx_feed(rx, b, (unsigned)k);
    x += k;
    n -= k;
  }
}

void rx_start() {
  js8_rx_cb_t cb{};
  cb.on_message = [](const js8_rx_msg_t *m, void *) { auto c = std::make_shared<js8_rx_msg_t>(*m); post([c] { received(*c); }); };
  cb.on_cycle_done = [](unsigned n, void *) { post([n] { cycle_done((int)n); }); };
  cb.on_mark = [](const js8_rx_mark_t *m, void *) { emit("k\t%lld\t%.0f\t%d\t%d", (long long)js8_wall_ms(), m->freq_hz, m->submode, m->level); };
  cb.on_report = [](const char *l, void *) { js8_log(l); };
  cb.on_auto_drift = [](int64_t d, unsigned, void *) { post([d] { auto_drift(d); }); };
  cb.on_search = [](const js8_rx_search_t *r, void *) {
    auto c = std::make_shared<js8_rx_search_t>(*r);
    post([c] {
      if (!on) return;
      if (c->found) { found = *c; found_pending = true; time_apply_found(); return; }
      notice("Time: nothing decoded in %d min: is the band open?", TIME_SEARCH_S / 60);
      info("Time search: nothing decoded in %d minutes", TIME_SEARCH_S / 60);
    });
  };
  rx = js8_rx_create(12000, speed_mask(), cfg.call.c_str(), &cb);
  if (!rx) { notice("JS8's decoder couldn't start"); return; }
  js8_rx_set_decode_range(rx, DECODE_LOW, DECODE_HIGH);
  js8_rx_set_qso_offset(rx, cfg.offset);
  js8_rx_set_sync_marks(rx, cfg.marks);
  js8_rx_set_auto_sync(rx, cfg.time_auto);
  app_tap(TAP_JS8, sound);
}

void rx_stop() {
  app_tap(TAP_JS8, nullptr);       // none is running when this returns
  js8_rx_destroy(rx);
  rx = nullptr;
}

void partials_end() {              // what was still arriving never will
  for (auto &r : rows) if (!r.info && r.m.partial) { r.m.partial = false; show(r); }
}

void open_files() {
  if (files_open) return;
  files_open = true;
  mkdir(dir.c_str(), 0700);
  inbox = js8_inbox_open((dir + "/inbox.txt").c_str());
  held = js8_held_open((dir + "/held.txt").c_str());
  history = js8_history_open((dir + "/history.txt").c_str());
  for (const char *n : {js8_inbox_notice(inbox), js8_held_notice(held)}) if (n && n[0]) { info("%s", n); notice("%s", n); }
  if (!history) notice("The JS8 history can't be saved");
}

void switch_on() {
  if (on) return;
  open_files();
  if (!sender) sender = std::make_unique<jx::Transmitter>(js8key::RATE, jx::Transmitter::Callbacks{play,
      [](const jx::Transmitter::Status &s) { post([s] { tx_status(s); }); },
      [](const std::string &t, bool ok) { post([t, ok] { tx_done(t, ok); }); }}, &slot_clock);
  on = true;
  switches_off(nullptr);           // nothing sends because JS8 opens
  push_next = 0;
  js8_auto_user_activity(autop, now_ms());
  setup = !js8_decoder_setup_begin((dir + "/fft-plans.dat").c_str());
  if (setup) info("Setting up the decoder, once: a few seconds");
  dial = dial_new = js8key::dial();
  stations = stations_on(dial);
  rx_start();
}

void switch_off() {
  if (!on) return;
  switches_off(nullptr);
  stop_sending();
  sender->join();
  tx.active = false;
  tx.st = {};
  if (Row *r = row_of(tx.row); r && r->state == ROW_SENDING) r->state = ROW_STOPPED;
  on = false;
  typing = false;
  found_pending = false;
  rx_stop();
  partials_end();
  auto_clear();
  js8_decoder_setup_save((dir + "/fft-plans.dat").c_str());
  js8_history_flush(history);
  { std::lock_guard<std::mutex> l(out_lock); out.clear(); lost = false; }
}

void retuned() {
  cq_stop("the frequency changed");
  auto_clear();                    // nothing meant for the old frequency goes out here
  last_tx_text.clear();            // `selected` stays: the phone still has that chat open
  js8_rx_clear(rx);
  partials_end();
  stations = stations_on(dial);
  sent_e.clear();
  emit("e0");
  info("%.3f MHz", (double)dial / 1e6);
  restations();
  reever();
}

void dial_tick() {
  long long d = js8key::dial();
  if (!d) return;
  if (!dial) { dial = dial_new = d; stations = stations_on(d); restations(); return; }
  if (std::llabs(d - dial) <= 20) { dial_new = d; return; }
  int64_t t = now_ms();
  if (std::llabs(d - dial_new) > 5) { dial_new = d; dial_since = t; replies.clear(); return; }   // still turning
  if (t - dial_since < 700) return;
  dial = d;
  retuned();
}

// ---- the commands ----
void send_by_hand(const std::string &text, int id) {
  bool ok = text.find_first_not_of(' ') != std::string::npos && send_at(fill(text, false), cfg.offset, false);
  if (ok) tx.typed = id; else if (id) emit("y\t%d\t0", id);
}

void set(const std::string &k, const std::string &v) {
  int n = atoi(v.c_str());
  if (k == "call") {
    if (v == cfg.call) return;
    cfg.call = v;
    if (on) { switches_off(nullptr); stop_sending(); rx_stop(); partials_end(); rx_start(); }   // the decoder marks what's to you
  } else if (k == "grid") cfg.grid = v;
  else if (k == "info") cfg.info = v;
  else if (k == "status") cfg.status = v;
  else if (k == "version") cfg.version = v;
  else if (k == "groups") { char b[256]; js8_groups_normalise(v.c_str(), b, sizeof b); cfg.groups = b; }
  else if (k == "relay") cfg.relay = n != 0;
  else if (k == "offset") { cfg.offset = std::clamp(n, jx::TX_MIN_OFFSET_HZ, js8_speed_max_offset_hz(cfg.speed)); if (rx) js8_rx_set_qso_offset(rx, cfg.offset); }
  else if (k == "speed") {
    if (n < 0 || n >= JS8_SPEED_COUNT || n == cfg.speed) return;
    if (tx.active) { notice("Not while sending: Stop first"); return; }
    cfg.speed = (js8_speed_t)n;
    cfg.offset = std::clamp(cfg.offset, jx::TX_MIN_OFFSET_HZ, js8_speed_max_offset_hz(cfg.speed));
    hb_next = 0;
    if (rx) js8_rx_set_submodes(rx, speed_mask());
  } else if (k == "allspeeds") { cfg.all_speeds = n != 0; if (rx) js8_rx_set_submodes(rx, speed_mask()); }
  else if (k == "ultra") { cfg.ultra = n != 0; if (rx) js8_rx_set_submodes(rx, speed_mask()); }
  else if (k == "marks") { cfg.marks = n != 0; if (rx) js8_rx_set_sync_marks(rx, cfg.marks); }
  else if (k == "timeauto") { cfg.time_auto = n != 0; if (rx) js8_rx_set_auto_sync(rx, cfg.time_auto); }
  else if (k == "hbmin") { cfg.hb_min = std::clamp(n, JS8_HB_MIN_INTERVAL, JS8_HB_MAX_INTERVAL); hb_next = 0; }
  else if (k == "cqmin") {
    int was = cfg.cq_min;
    cfg.cq_min = std::clamp(n, 1, 30);
    if (sw_cq && cq_next) cq_next += (cfg.cq_min - was) * MINUTE;
  } else if (k == "keep") { cfg.keep_min = std::max(0, n); js8_stations_set_expire_ms(cfg.keep_min * MINUTE); }
}

std::string rep(bool have, int v) { return have ? std::to_string(v) : "."; }

void command(const std::string &c) {
  std::vector<std::string> f;
  for (size_t p = 0;;) {
    size_t e = c.find('\t', p);
    f.push_back(c.substr(p, e == std::string::npos ? e : e - p));
    if (e == std::string::npos) break;
    p = e + 1;
  }
  const std::string w = f[0];
  f.resize(std::max<size_t>(f.size(), 6));
  const std::string &a = f[1], &b = f[2];
  bool v = a == "1";
  int64_t t = now_ms();
  if (w == "set") { set(a, b); restate(); return; }
  if (w == "snap") { snapshot(); return; }
  js8_auto_user_activity(autop, t);              // everything else is somebody at the phone
  if (w == "user") return;
  if (w == "typing") { typing = v; return; }
  if (w == "select") { selected = a; return; }
  if (w == "preview") {                          // seq, text
    jx::TxPlan p = jx::plan_message(cfg.call, cfg.grid, fill(b, false), cfg.speed);
    emit("p\t%s\t%d\t%d\t%.1f\t%s", a.c_str(), p.ok(), (int)p.frames.size(), p.seconds(), FLD((p.ok() ? p.preview : p.error).c_str()));
  } else if (w == "macro") {                     // seq, text
    if (js8_macros_need_station(b.c_str()) && selected.empty()) notice("This one is for a station: pick it first");
    else emit("v\t%s\t%s", a.c_str(), FLD(fill(b, true).c_str()));
  } else if (w == "stop") {
    cq_stop("you stopped it");
    stop_pressed = true;
    replies.clear();
    stop_sending();
  } else if (!on) {
    return;                                      // what follows needs the radio's sound
  } else if (w == "send") send_by_hand(a, atoi(b.c_str()));
  else if (w == "query") {                       // js8_query_t, call
    js8_station_t s{};
    bool have = find_station(b, &s);
    char text[128];
    int q = atoi(a.c_str());
    if (q < 0 || q >= JS8_Q_COUNT) return;
    if (q == JS8_Q_SEND_SNR && !have) { notice("%s isn't in the list: no report to give", b.c_str()); return; }
    if (js8_query_text((js8_query_t)q, b.c_str(), s.snr, cfg.grid.c_str(), text, sizeof text)) send_at(text, cfg.offset, false);
    else notice("Your grid is missing: Apps → My station");
  } else if (w == "offer") {                     // id, the text (it may have been changed)
    for (auto &o : offers) if (o.id == atoi(a.c_str())) {
      js8_auto_result_t r = o.r;
      std::string text = b.empty() ? r.text : b;
      if (send_at(text, cfg.offset, false)) {
        if (r.deliver_id && same_text(text, r.text)) deliver_start(r);
        offer_drop(o.id);
      }
      break;
    }
  } else if (w == "nooffer") offer_drop(atoi(a.c_str()));
  else if (w == "cq") {
    if (sw_cq) cq_stop("one CQ by hand");
    send_cq(false);
  } else if (w == "autocq") {
    if (!v) cq_stop("you switched it off");
    else if (!sw_cq) {
      bool busy = tx.active;
      if (!busy && !send_cq(false)) return;
      sw_cq = true;
      cq_next = t + cfg.cq_min * MINUTE;
      info("Auto CQ on, every %d min", cfg.cq_min);
    }
  } else if (w == "heartbeat") {
    hb_paused_until = 0;
    send_heartbeat(false);
  } else if (w == "auto") {
    if (v && cfg.call.empty()) { emit("x\t%d", FTS_NO_CALL); return; }
    sw_auto = v;
    if (!v) replies.clear();
    info("AUTO %s", v ? "on: questions to you are answered by themselves" : "off");
  } else if (w == "hb") {
    if (v == sw_hb) return;
    if (!v) { sw_hb = false; hb_next = hb_paused_until = 0; info("Auto heartbeat off"); }
    else if (cfg.call.empty()) emit("x\t%d", FTS_NO_CALL);
    else if (!js8_speed_heartbeats(cfg.speed)) notice("No heartbeats in %s, as in desktop JS8Call", js8_speed_name(cfg.speed));
    else {
      hb_paused_until = 0;
      if (!tx.active && !send_heartbeat(false)) return;        // one now, then every so many minutes
      sw_hb = true;
      hb_next = js8_next_heartbeat_ms(t, cfg.hb_min, js8_speed_period_s(cfg.speed));
      info("Auto heartbeat on, every %d min", cfg.hb_min);
    }
  } else if (w == "hback") {
    sw_hback = v;
    info("HB ACK %s", !v ? "off" : sw_auto && sw_hb ? "on" : "on: it works while AUTO and Auto heartbeat are on too");
  } else if (w == "resume") hb_paused_until = 0;
  else if (w == "search") {
    if (!rx) return;
    if (!v) { js8_rx_search_stop(rx); notice("Time: search stopped"); }
    else if (tx.active) notice("Not while sending: Stop first");
    else if (setup) notice("Time: after the decoder's setup (one time only)");
    else { js8_rx_search_start(rx, TIME_SEARCH_S); notice("Time: searching, up to %d min: the first station heard sets it", TIME_SEARCH_S / 60); }
  } else if (w == "nodrift") {
    if (tx.active) { notice("Not while sending: Stop first"); return; }
    js8_rx_search_stop(rx);
    found_pending = false;
    js8_rx_auto_sync_restart(rx, 0, false);
    if (js8_drift_ms()) { js8_set_drift_ms(0); info("Time: drift reset"); }
    say_clock();
  } else if (w == "clear") {                     // the list and the stations; the inbox and history stay
    rows.clear();
    tx.row = 0;
    js8_stations_clear(stations);
    js8_rx_clear(rx);
    snapshot();
  } else if (w == "ever") {
    ever = v;
    sent_e.clear();
    emit("e0");
    reever();
  } else if (w == "history") {                   // a station's page
    js8_hist_contact_t k{};
    js8_hist_info_t i{}, s{};
    bool have = js8_history_contact(history, a.c_str(), jx::adif_band((uint64_t)dial).c_str(), &k);
    js8_history_info(history, a.c_str(), 0, &i);
    js8_history_info(history, a.c_str(), 1, &s);
    emit("hc\t%s\t%s\t%lld\t%lld\t%lld\t%d\t%s\t%lld\t%s\t%lld\t%s", FLD(a.c_str()), k.grid, (long long)k.first_ms, (long long)k.last_ms,
         (long long)k.heard_us_ms, k.snr, rep(have && k.has_reported_snr, k.reported_snr).c_str(), (long long)i.ms, FLD(i.text), (long long)s.ms, FLD(s.text));
    static js8_hist_qso_t q[30];
    static js8_hist_line_t l[200];
    int n = js8_history_qsos(history, a.c_str(), q, 30);
    for (int x = 0; x < n; x++) {
      emit("hq\t%lld\t%s\t%lld\t%lld\t%d\t%d", (long long)q[x].id, q[x].band, (long long)q[x].start_ms, (long long)q[x].end_ms, q[x].real_lines, q[x].logged);
      int m = js8_history_lines(history, q[x].id, l, 200);
      for (int y = 0; y < m; y++) emit("hl\t%lld\t%lld\t%d\t%d\t%s", (long long)q[x].id, (long long)l[y].ms, l[y].tx, l[y].snr, FLD(l[y].text));
    }
    emit("hend\t%s", FLD(a.c_str()));
  } else if (w == "historycount") emit("hn\t%d", js8_history_station_count(history));
  else if (w == "historyclear") {
    js8_history_clear(history);
    sent_e.clear();
    emit("e0");
    emit("hn\t0");
    info("The station history is empty now");
    restations();
  } else if (w == "read") { js8_inbox_mark_read(inbox, atoi(a.c_str())); reinbox(); }
  else if (w == "delete") { js8_inbox_delete(inbox, atoi(a.c_str())); reinbox(); }
  else if (w == "unhold") { js8_held_delete(held, atoi(a.c_str())); reinbox(); }
  else if (w == "hold") {                        // to, text: kept here till they ask, as "MSG TO:" to us would
    if (cfg.call.empty() || a.empty() || b.empty()) return;
    int id = js8_held_add(held, cfg.call.c_str(), a.c_str(), b.c_str(), t);
    if (id < 0) notice("It can't be saved"); else info("Holding message %d for %s: %s", id, a.c_str(), b.c_str());
    reinbox();
  } else if (w == "logdata") {
    js8_qso_t q{};
    js8_station_t s{};
    bool hq = js8_qsos_get(qsos, a.c_str(), t, &q), hs = find_station(a, &s);
    bool sent = hq && q.has_sent_snr, rcvd = hq && q.has_rcvd_snr, heard = hq && q.has_heard_snr;
    emit("l\t%s\t%s\t%lld\t%s\t%s\t%s\t%d", FLD(hq ? q.call : a.c_str()), hq && q.grid[0] ? q.grid : hs ? s.grid : "", (long long)(hq ? q.start_ms : t),
         rep(sent, q.sent_snr).c_str(), rcvd ? rep(true, q.rcvd_snr).c_str() : rep(hs && s.has_reported_snr, s.reported_snr).c_str(),
         heard ? rep(true, q.heard_snr).c_str() : rep(hs, s.snr).c_str(), hq && q.two_way);
  } else if (w == "logged") {                    // call, Hz
    js8_qsos_logged(qsos, a.c_str());
    js8_history_logged(history, a.c_str(), strtoull(b.c_str(), nullptr, 10), t);
  }
  restate();
}

void tick(bool second) {
  if (!on) return;
  dial_tick();
  if (setup && !js8_decoder_setup_running(nullptr)) {
    setup = false;
    if (rx) js8_rx_set_submodes(rx, speed_mask());
    info("The decoder is ready");
  }
  if (second) {
    int64_t t = now_ms();
    for (size_t i = 0; i < offers.size();) if (t - offers[i].ms > OFFER_MS) offer_drop(offers[i].id); else i++;
    auto_try_send();               // replies first, then heartbeats, then CQ
    push_tick();
    hb_tick();
    cq_tick();
    static int n;
    if (++n % 5 == 0) restations();
    if (t - clock_said > 10000 || t < clock_said) say_clock();
  }
  restate();
}

void run() {
  autop = js8_auto_create();
  qsos = js8_qsos_create();
  js8key::high_swr = [](double swr) { post([swr] {
    if (!on || !(sw_auto || sw_hb || sw_hback || sw_cq)) return;
    char b[60];
    snprintf(b, sizeof b, "SWR %.1f:1. Check the antenna", swr);
    switches_off(b);
    emit("w");                                   // three beeps
    restate();
  }); };
  js8key::ended = [](int why) { post([why] { if (on) ended_outside(why); }); };
  auto next = std::chrono::steady_clock::now();
  unsigned ticks = 0;
  for (;;) {
    std::deque<std::function<void()>> work;
    {
      std::unique_lock<std::mutex> l(q_lock);
      if (on) q_cv.wait_until(l, next, [] { return leave || !queue_.empty(); });
      else q_cv.wait(l, [] { return leave || !queue_.empty(); });
      if (leave) break;
      work.swap(queue_);
    }
    for (auto &f : work) f();
    auto t = std::chrono::steady_clock::now();
    if (t >= next) { tick(ticks++ % 4 == 0); next = t + std::chrono::milliseconds(250); }
  }
  if (on) switch_off();
  gone = true;
}

} // namespace

extern "C" {
void droid_js8_dir(const char *d) { std::string s = d; post([s] { if (!files_open) dir = s; }); }

void droid_js8_on(int v) {
  if (!v) tx_stop = true;          // the over stops now, whatever the app's thread is doing
  post([v] { if (v) switch_on(); else switch_off(); });
}

void droid_js8_cmd(const char *cmd) {
  std::string c = cmd;
  if (c == "stop") stop_pressed = tx_stop = true;
  post([c] { command(c); });
}

char *droid_js8_take(void) {
  std::string s;
  bool again;
  {
    std::lock_guard<std::mutex> l(out_lock);
    s.swap(out);
    again = lost;
  }
  if (again) post([] { snapshot(); });
  if (s.empty()) return nullptr;
  s.pop_back();
  return strdup(s.c_str());
}
}
