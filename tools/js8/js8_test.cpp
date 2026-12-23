/*
 * js8_test.cpp — the JS8 app's engine (android/native/apps/js8) on the PC, in real time: a make-believe radio, and a second
 * station (OpenX6100's own receiver and transmitter code) that hears what we send and calls us. Nothing of the real
 * radio in here: that's tools/host-test/js8_test.py. Built and run by tools/js8/build.sh (about 6 minutes).
 * GPL v3 or later.
 */
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <functional>
#include <map>
#include <mutex>
#include <random>
#include <string>
#include <thread>
#include <vector>

#include "app_tx.h"
#include "js8_app.h"
#include "js8_history.h"
#include "js8_rx.h"
#include "js8_speed.h"
#include "tx.hpp"
extern "C" {
#include "app_tap.h"
#include "js8_radio.h"
}
namespace jx = x6100::js8;

// ---- the make-believe radio ----
static std::atomic<bool> sending{false}, ptt{false}, highswr{false};
static std::atomic<int> refuse{0};
static std::atomic<long long> dial{14078000};
static std::atomic<double> swr{1.2};
static std::atomic<int> keyings{0};
static std::atomic<app_sound_fn> sink{nullptr};
static std::mutex sink_lock;
extern "C" {
int js8_radio_sending(void) { return sending; }
int js8_radio_operator(void) { return ptt; }
void js8_radio_mox(int on) { if (on) { if (refuse) return; keyings++; } sending = on != 0; }
double js8_radio_swr(void) { return swr; }
int js8_radio_high_swr(void) { return highswr; }
int js8_radio_link_quiet(void) { return 8; }
void js8_log(const char *l) { if (getenv("V")) fprintf(stderr, "   log: %s\n", l); }
int app_tx_why_not(int, int) { return sending ? (int)FTS_BUSY : refuse.load(); }
long long app_heard_on(void) { return dial; }
void app_tap(int, app_sound_fn f) { std::lock_guard<std::mutex> l(sink_lock); sink = f; }
int app_tap_muted(void) { return 0; }
}

static double wall() { return (double)std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::system_clock::now().time_since_epoch()).count() * 1e-6; }
static void nap(double s) { std::this_thread::sleep_for(std::chrono::duration<double>(s)); }

// ---- the air: 12 kHz, what the other station sends, and noise; and what it hears from us ----
static std::mutex air_lock;
static std::map<long long, float> air;          // by sample number since the epoch
static js8_rx_t *other;
static std::mutex heard_lock;
static std::vector<std::string> they_heard;
static std::atomic<double> on_at{0}, off_at{0}, first_tone{0};
static std::atomic<bool> run_on{true};

static void radio_thread() {                    // 10 ms at a time: the loop's poll, the sound in, the sound out
  std::mt19937 rng(1);
  std::normal_distribution<float> noise(0, 0.02f);
  long long n = (long long)(wall() * 100);
  bool was = false;
  while (run_on) {
    n++;
    double d = (double)n / 100 - wall();
    if (d > 0) nap(d);
    droid_js8_tx_poll();
    float rx[120], tx[120];
    bool s = sending;
    if (s && !was) on_at = wall();
    if (!s && was) off_at = wall();
    was = s;
    double peak = 0;
    for (int i = 0; i < 480; i++) {
      double v = 0;
      if (s && !droid_js8_mic(&v)) v = 9;       // the microphone got through
      if (i % 4 == 0) tx[i / 4] = (float)v;
      peak = std::max(peak, fabs(v));
    }
    if (s && !ptt && peak > 1.5) printf("FAIL the microphone went out\n");
    if (s && peak > 0.05 && first_tone == 0) first_tone = wall();
    {
      std::lock_guard<std::mutex> l(air_lock);
      for (int i = 0; i < 120; i++) {
        auto a = air.find(n * 120 + i);
        rx[i] = noise(rng) + (a == air.end() ? 0 : a->second);
        if (a != air.end()) air.erase(a);
      }
    }
    if (!s) { std::lock_guard<std::mutex> l(sink_lock); if (auto f = sink.load()) f(rx, 120, (double)n / 100, 0); }
    for (float &x : tx) x = (s ? x * 0.3f : 0) + noise(rng) * 0.2f;
    js8_rx_feed(other, tx, 120);
  }
}

// they send, from the next slot of that speed; returns when it's over
static double they_send(const std::string &call, const std::string &text, js8_speed_t sp, double hz = 1200) {
  auto p = jx::plan_message(call, "FN42", text, sp);
  if (!p.ok()) { printf("FAIL %s: %s\n", text.c_str(), p.error.c_str()); return 0; }
  long long at = jx::next_tx_start_ms((long long)(wall() * 1000) + 300, sp);
  double end = 0;
  for (size_t f = 0; f < p.frames.size(); f++) {
    auto a = jx::synth_frame(p.frames[f].tones, hz, 12000, sp);
    long long t = at + (long long)f * js8_speed_period_s(sp) * 1000;
    std::lock_guard<std::mutex> l(air_lock);
    for (size_t i = 0; i < a.size(); i++) air[t * 12 + (long long)i] = a[i] * 0.12f;
    end = (double)t / 1000 + (double)a.size() / 12000;
  }
  return end;
}

// ---- our side's events ----
static std::vector<std::vector<std::string>> ev;
static void take() {
  char *t = droid_js8_take();
  if (!t) return;
  for (char *l = strtok(t, "\n"); l; l = strtok(nullptr, "\n")) {
    if (getenv("V") && l[0] != 'a' && l[0] != 'c' && l[0] != 't') fprintf(stderr, "   %s\n", l);
    std::vector<std::string> f;
    std::string s = l;
    for (size_t p = 0;;) { size_t e = s.find('\t', p); f.push_back(s.substr(p, e == std::string::npos ? e : e - p)); if (e == std::string::npos) break; p = e + 1; }
    ev.push_back(f);
  }
  free(t);
}
using Ev = std::vector<std::string>;
static const Ev *event(size_t from, const std::function<bool(const Ev &)> &ok) { for (size_t i = from; i < ev.size(); i++) if (ok(ev[i])) return &ev[i]; return nullptr; }
static const Ev *await(double s, size_t from, const std::function<bool(const Ev &)> &ok) {
  for (double t = wall() + s;;) { take(); if (auto *e = event(from, ok)) return e; if (wall() > t) return nullptr; nap(0.05); }
}
static bool they_got(double s, const std::string &text) {
  for (double t = wall() + s;;) {
    take();
    { std::lock_guard<std::mutex> l(heard_lock); for (auto &h : they_heard) if (h.find(text) != std::string::npos) return true; }
    if (wall() > t) return false;
    nap(0.1);
  }
}
static bool quiet(double s) { for (double t = wall() + s; wall() < t; nap(0.05)) { take(); if (sending) return false; } return true; }
static void cmd(std::string s) { for (char &c : s) if (c == '|') c = '\t'; droid_js8_cmd(s.c_str()); }
static int good, all;
static void ck(const char *what, bool ok, const std::string &more = "") { all++; good += ok; printf("%s %s%s\n", ok ? "PASS" : "FAIL", what, more.empty() ? "" : ("   [" + more + "]").c_str()); fflush(stdout); }
static std::string str(const Ev *e) { std::string s; if (e) for (auto &f : *e) s += (s.empty() ? "" : "|") + f; return s; }
static std::string last(const char *k, size_t from = 0) { std::string s; for (size_t i = from; i < ev.size(); i++) if (ev[i][0] == k) s = str(&ev[i]); return s; }
static bool has(const std::string &s, const char *t) { return s.find(t) != std::string::npos; }

static void history_test(const std::string &dir) {
  std::string f = dir + "/h.txt";
  remove(f.c_str());
  auto *h = js8_history_open(f.c_str());
  js8_rx_msg_t m{};
  auto rx = [&](const char *from, const char *text, bool me, float hz, int64_t t) {
    m = {}; snprintf(m.from, sizeof m.from, "%s", from); snprintf(m.text, sizeof m.text, "%s", text); m.to_me = me; m.freq_hz = hz; m.snr = -9;
    js8_history_rx(h, &m, "VE7XYZ", 14078000, nullptr, t);
  };
  int64_t t0 = 1700000000000;
  rx("K9XX", "K9XX: @ALLCALL HELLO", false, 900, t0);
  ck("history: a stranger's message isn't kept", !js8_history_known(h, "K9XX", 14078000));
  rx("W1ABC", "W1ABC: VE7XYZ SNR -12", true, 1200, t0 + 1000);
  js8_history_tx(h, "VE7XYZ: W1ABC HOW ARE YOU", "VE7XYZ", 14078000, 1500, 0, false, "", nullptr, t0 + 20000);
  rx("W1ABC", "W1ABC: GOOD COPY", false, 1200, t0 + 40000);
  rx("", "TNX FER CALL", false, 1204, t0 + 60000);
  rx("W1ABC", "W1ABC: VE7XYZ INFO 100W DIPOLE", true, 1200, t0 + 80000);
  rx("W1ABC", "W1ABC: VE7XYZ HI AGAIN", true, 1200, t0 + 80000 + 31 * 60000);
  js8_history_logged(h, "W1ABC", 14078000, t0);
  for (int pass = 0; pass < 2; pass++) {
    js8_hist_contact_t c{};
    js8_hist_qso_t q[5];
    js8_hist_line_t l[20];
    js8_hist_info_t i{};
    bool ok = js8_history_contact(h, "W1ABC", "20m", &c) && c.has_reported_snr && c.reported_snr == -12 && c.snr == -9;
    int n = js8_history_qsos(h, "W1ABC", q, 5), k = n == 2 ? js8_history_lines(h, q[1].id, l, 20) : 0;
    ck(pass ? "history: the same after it's read again" : "history: contact, two QSOs 30 min apart, five lines, INFO, logged", ok && n == 2 && k == 5 && l[1].tx && q[0].logged && !q[1].logged &&
       js8_history_info(h, "W1ABC", 0, &i) && !strcmp(i.text, "100W DIPOLE") && js8_history_had_qso(h, "W1ABC") && js8_history_station_count(h) == 1, std::to_string(n) + " " + std::to_string(k));
    js8_history_close(h);
    if (!pass) { FILE *x = fopen(f.c_str(), "a"); fputs("L\t1\t17000", x); fclose(x); }   // killed as it wrote
    h = js8_history_open(f.c_str());
  }
  js8_history_clear(h);
  js8_history_close(h);
  h = js8_history_open(f.c_str());
  ck("history: cleared stays cleared", js8_history_station_count(h) == 0);
  js8_history_close(h);
}

int main(int argc, char **argv) {
  std::string dir = argc > 1 ? argv[1] : "/tmp/js8test";
  setvbuf(stdout, nullptr, _IOLBF, 0);
  history_test(dir);
  js8_rx_cb_t cb{};
  cb.on_message = [](const js8_rx_msg_t *m, void *) { if (m->partial) return; std::lock_guard<std::mutex> l(heard_lock); they_heard.push_back(m->text); if (getenv("V")) fprintf(stderr, "   THEY HEARD %s\n", m->text); };
  droid_js8_dir((dir + "/js8").c_str());
  cmd("set|call|VE7XYZ"); cmd("set|grid|CN89KG"); cmd("set|offset|1500"); cmd("set|speed|1"); cmd("set|info|100W VERTICAL"); cmd("set|relay|1");
  other = js8_rx_create(12000, 31, "W1ABC", &cb);
  std::thread radio(radio_thread);
  nap(0.2);
  droid_js8_on(1);
  cmd("snap");
  ck("the decoder gets ready", await(60, 0, [](const Ev &e) { return e[0] == "a" && has(str(&e), "setup=-1"); }) != nullptr, last("a"));
  size_t p = ev.size();
  // ---- receive, AUTO off
  double end = they_send("W1ABC", "VE7XYZ SNR?", JS8_SPEED_FAST);
  auto *m = await(end - wall() + 8, p, [](const Ev &e) { return e[0] == "m" && !(atoi(e[6].c_str()) & 2); });
  ck("a question to us is decoded", m && has((*m)[10], "VE7XYZ SNR?") && (*m)[8] == "W1ABC" && (atoi((*m)[6].c_str()) & 64), str(m));
  ck("...its station is in the list", await(3, p, [](const Ev &e) { return e[0] == "s" && e[1] == "W1ABC"; }) != nullptr);
  auto *o = await(3, p, [](const Ev &e) { return e[0] == "o"; });
  ck("AUTO off: the answer is offered, not sent", o && has((*o)[4], "W1ABC SNR") && quiet(12) && keyings == 0, str(o));
  if (o) cmd("offer|" + (*o)[1]);
  ck("...and sent when asked: they get it", they_got(25, "VE7XYZ: W1ABC SNR"));
  double at = fmod(on_at.load(), 10), tone = fmod(first_tone.load(), 10);
  ck("...MOX up just before the tones, the tones at 0.2 s less the way out", at < 0.02 + 0.2 || at > 9.6, std::to_string(at) + " tone " + std::to_string(tone));
  ck("...tones begin 0.05 s into the slot (0.15 s early for the way out)", tone > 0.02 && tone < 0.12, std::to_string(tone));
  nap(1);
  ck("...and MOX is off after 7.9 s", !sending && off_at - on_at > 7.9 && off_at - on_at < 8.6, std::to_string(off_at - on_at));
  // ---- a longer one, both ways
  p = ev.size();
  cmd("send|W1ABC HELLO FROM THE PHONE, NAME IS TEST AND THE RIG IS A HERMES LITE");
  ck("a long message: they get all of it", they_got(90, "HELLO FROM THE PHONE, NAME IS TEST AND THE RIG IS A HERMES LITE"));
  take();
  ck("...our row says how far it got, and done", await(4, p, [](const Ev &e) { return e[0] == "m" && (atoi(e[6].c_str()) & 1) && e[11] == "0"; }) != nullptr);
  // ---- AUTO, the inbox
  cmd("auto|1");
  p = ev.size();
  end = they_send("W1ABC", "VE7XYZ GRID?", JS8_SPEED_FAST);
  ck("AUTO on: answered by itself", they_got(end - wall() + 25, "VE7XYZ: W1ABC GRID CN89"));
  nap(2);
  end = they_send("W1ABC", "VE7XYZ MSG CALL ME ON SUNDAY", JS8_SPEED_FAST);
  ck("a MSG goes into the inbox", await(end - wall() + 8, p, [](const Ev &e) { return e[0] == "b" && has(str(&e), "CALL ME ON SUNDAY"); }) != nullptr);
  ck("...and is acknowledged", they_got(25, "VE7XYZ: W1ABC ACK"));
  // ---- typing holds a reply
  nap(2);
  int k0 = keyings;
  cmd("typing|1");
  end = they_send("W1ABC", "VE7XYZ INFO?", JS8_SPEED_FAST);
  nap(end - wall() + 2);
  bool q = quiet(12) && keyings == k0;
  cmd("typing|0");
  ck("a reply waits while you type, then goes", q && they_got(45, "100W VERTICAL"));
  cmd("auto|0");
  // ---- stop, PTT, another frequency, refused, SWR
  nap(1.5);
  auto start = [&](const char *t) { p = ev.size(); cmd(t); for (double x = wall() + 15; wall() < x && !sending;) nap(0.02); nap(1); return sending.load(); };
  bool a = start("send|W1ABC THIS ONE IS STOPPED HALF WAY THROUGH BY HAND");
  cmd("stop"); nap(0.3);
  ck("Stop: off the air at once", a && !sending && quiet(12), last("m", p));
  ck("...and the row says stopped", await(2, p, [](const Ev &e) { return e[0] == "m" && e[11] == "2"; }) != nullptr);
  a = start("send|W1ABC THIS ONE IS STOPPED BY THE PTT OF THE RADIO");
  ptt = true; droid_js8_operator(); nap(0.2);
  bool mic; { double v; mic = droid_js8_mic(&v) == 0; }
  ck("PTT: the microphone is the operator's at once", a && mic && !droid_js8_keyed());
  ptt = false; sending = false;
  ck("...and nothing more goes out", quiet(12) && has(last("x", p), "29"), last("x", p));
  a = start("autocq|1");
  dial = 7078000; nap(0.4);
  ck("another frequency: off the air, auto CQ off", a && !sending && quiet(12) && has(last("a"), " cq=0"), last("x", p));
  ck("...the list goes on with that frequency's name", has(last("i", p), "7.078 MHz"), last("i", p));
  dial = 14078000; nap(2);
  refuse = 4; p = ev.size();
  cmd("cq");
  ck("refused by transmit.c: it says why, nothing goes on", await(14, p, [](const Ev &e) { return e[0] == "x" && e[1] == "4"; }) && !sending);
  refuse = 0;
  cmd("auto|1"); cmd("hback|1");
  a = start("send|W1ABC THIS ONE GOES ON WITH A BAD ANTENNA"); swr = 4; nap(1);
  ck("SWR over 3: everything automatic off, this message goes on", a && sending && await(2, p, [](const Ev &e) { return e[0] == "w"; }) && has(last("a"), "auto=0 hb=0 hback=0 cq=0"), last("a"));
  highswr = true; nap(0.3);
  ck("the radio's own SWR protection: off the air", !sending && await(2, p, [](const Ev &e) { return e[0] == "x" && e[1] == "28"; }), last("x", p));
  highswr = false;
  swr = 1.2;
  a = start("send|CQ CQ CQ CN89");
  droid_js8_on(0); nap(0.4);
  ck("JS8 closed while sending: off the air", a && !sending);
  // ---- open again: nothing automatic, the list still there
  cmd("auto|1"); droid_js8_on(1); p = ev.size(); cmd("snap");
  await(3, p, [](const Ev &e) { return e[0] == "snapend"; });
  ck("opened again: nothing automatic, the messages still there", has(last("a", p), "auto=0") && has(last("m", p), "CQ CQ CQ") && has(last("b", p), "SUNDAY"));
  ck("...a page of its own", (cmd("history|W1ABC"), await(3, p, [](const Ev &e) { return e[0] == "hl" && has(e[5], "RIG IS A HERMES"); }) != nullptr));
  // ---- Turbo and Normal
  cmd("set|speed|2");
  nap(0.5);
  cmd("send|W1ABC TURBO WORKS");
  ck("Turbo: they get it", they_got(40, "TURBO WORKS"));
  nap(1); cmd("set|speed|0"); nap(0.3);
  cmd("heartbeat");
  ck("Normal: a heartbeat, in the heartbeat band", they_got(40, "HEARTBEAT CN89"), last("t"));
  droid_js8_on(0);
  nap(1);
  run_on = false;
  radio.join();
  js8_rx_destroy(other);
  printf("JS8: %d/%d\n", good, all);
  _Exit(good == all ? 0 : 1);
}
