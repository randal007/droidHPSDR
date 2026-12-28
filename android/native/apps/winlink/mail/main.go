// Winlink's mail for droidHPSDR: Pat (github.com/la5nta/pat) as a program of its own beside the radio core, without Pat's web page and
// its open port. wl_mail.c starts it and talks to it over its standard input and output, one JSON object a line; when that closes, it ends.
// It reaches the modem as it would VARA (127.0.0.1, the port in the first line).
//
// What it's told ("do"):
//
//	start     call, grid, password, aux [calls], port, listen: first of all; again: the same as state, or a new start when something has changed
//	post      mid, to, cc, subject, body, files [{name, data}], p2p, date: into the outbox (the same mid again: the newer one)
//	drop      mid: out of the outbox
//	connect   to, bw, p2p       answered by "ended"
//	stop      now: the link ends (now: without a goodbye)
//	listen    on: other stations may call
//	answer    id, value: to an "ask"
//	got       mid: the phone has this message (received or sent): it's forgotten here
//	stations  fresh: the gateways, from Winlink's list (fresh: fetched again)
//	state     everything again, for a screen that has just opened
//
// What it says ("k"): ready, state, progress, mail (a whole message that came), out (what waits), sent, ended, ask, asked, stations, log, error.
//
// The mail lives on the phone. Here is only what waits to be sent, and what came or went until the phone has said "got", so a phone
// that's gone in the middle loses nothing. The password is never written to a file.
//
// GPL v3 or later; Pat: MIT.
package main

import (
	"bufio"
	"context"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"runtime/debug"
	"sort"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/la5nta/pat/api/types"
	"github.com/la5nta/pat/app"
	"github.com/la5nta/pat/cfg"
	"github.com/la5nta/wl2k-go/fbb"
	"github.com/la5nta/wl2k-go/mailbox"
)

type file struct {
	Name string `json:"name"`
	Data string `json:"data"` // base64
}

type order struct {
	Do       string   `json:"do"`
	Call     string   `json:"call"`
	Grid     string   `json:"grid"`
	Password string   `json:"password"`
	Aux      []string `json:"aux"`
	Port     int      `json:"port"`
	Listen   bool     `json:"listen"`
	MID      string   `json:"mid"`
	To       any      `json:"to"` // connect: a call; post: a list
	Cc       []string `json:"cc"`
	Subject  string   `json:"subject"`
	Body     string   `json:"body"`
	Files    []file   `json:"files"`
	P2P      bool     `json:"p2p"`
	Date     int64    `json:"date"`
	BW       int      `json:"bw"`
	Now      bool     `json:"now"`
	On       bool     `json:"on"`
	ID       string   `json:"id"`
	Value    string   `json:"value"`
	Fresh    bool     `json:"fresh"`
}

type fields map[string]any

var (
	real    = os.Stdout // the lines to the core; Pat's own printing goes to "log" lines
	sayLock sync.Mutex
	lastLog atomic.Value // why a link ended, in Pat's words
)

func say(k string, f fields) {
	if f == nil {
		f = fields{}
	}
	f["k"] = k
	b, err := json.Marshal(f)
	if err != nil {
		return
	}
	sayLock.Lock()
	defer sayLock.Unlock()
	if _, err := real.Write(append(b, '\n')); err != nil {
		os.Exit(0) // nobody is there any more
	}
}
func fail(mid string, err error) { say("error", fields{"mid": mid, "text": err.Error()}) }

var stamp = regexp.MustCompile(`^\d{4}/\d\d/\d\d \d\d:\d\d:\d\d `)

func logLines(r io.Reader) {
	s := bufio.NewScanner(r)
	s.Buffer(nil, 1<<20)
	for s.Scan() {
		t := s.Text()
		if strings.Contains(t, "\r") { // Pat's percent line: "progress" has it
			t = t[:strings.Index(t, "\r")]
		}
		if t = strings.TrimSpace(stamp.ReplaceAllString(t, "")); t != "" {
			lastLog.Store(t)
			say("log", fields{"text": t})
		}
	}
}

// what Pat tells its web page comes here
type hub struct {
	a    *app.App
	pass string      // asked for when Winlink wants it: its settings file has none
	auto atomic.Bool // a link station to station: no Winlink account is needed
	used atomic.Bool
	halt atomic.Bool  // "stop" came: also when Pat is still asking about the account, before it calls
	open atomic.Pointer[app.Prompt] // the question that waits for an answer
}

// the answer that lets nothing go on
func no(p *app.Prompt) string {
	if p.Kind == types.PromptKindBusyChannel {
		return "abort" // anything else is "call anyway"
	}
	return ""
}

func (h *hub) stop(now bool) {
	h.halt.Store(true)
	if p := h.open.Load(); p != nil && linking.Load() && h.open.CompareAndSwap(p, nil) { // only one answer each: Pat takes a second one for the next question's and drops that question
		h.a.PromptHub().Respond(p.ID, no(p), nil)
	}
	if now && h.a.GetStatus().Dialing { // Pat's hard way leaves a call that hasn't begun alone
		h.a.AbortActiveConnection(false)
	}
	h.a.AbortActiveConnection(now)
}

func (h *hub) UpdateStatus() {
	s := h.a.GetStatus()
	if s.Dialing && h.halt.Load() { // Pat is about to call: it looks at this before anything goes out (third_party/pat-vara)
		h.a.AbortActiveConnection(false)
		time.Sleep(20 * time.Millisecond)
	}
	r := s.RemoteAddr
	if i := strings.IndexByte(r, ':'); i >= 0 {
		r = r[i+1:]
	}
	say("state", fields{"calling": s.Dialing, "linked": s.Connected, "with": r, "listening": len(s.ActiveListeners) > 0})
}
func (h *hub) WriteProgress(p types.Progress) {
	say("progress", fields{"mid": p.MID, "title": p.Subject, "done": p.BytesTransferred, "of": p.BytesTotal, "in": p.Receiving, "over": p.Done})
	if p.Done && p.Sending {
		time.AfterFunc(300*time.Millisecond, func() { sent(h.a) })
	}
}
func (h *hub) WriteNotification(types.Notification) { received(h.a) }
func (h *hub) Prompt(p app.Prompt) {
	switch {
	case p.Kind == types.PromptKindPreAccountActivation && h.auto.Load():
		h.used.Store(true)
		p.Respond("confirmed", nil)
		return
	case p.Kind == types.PromptKindPassword && h.pass != "":
		p.Respond(h.pass, nil)
		return
	}
	h.open.Store(&p)
	if h.halt.Load() && linking.Load() { // stopped already: nobody is asked any more
		if h.open.CompareAndSwap(&p, nil) { // a stop at the same moment may have answered it
			p.Respond(no(&p), nil)
		}
		return
	}
	say("ask", fields{"id": p.ID, "kind": p.Kind, "text": p.Message, "options": p.Options})
	go func() { <-p.Done(); h.open.CompareAndSwap(&p, nil); say("asked", fields{"id": p.ID}) }()
}
func (h *hub) NumClients() int       { return 0 }
func (h *hub) ClientAddrs() []string { return []string{} }
func (h *hub) Close() error          { return nil }

func dir(a *app.App, box string) string { return filepath.Join(a.Mailbox().MBoxPath, box) }

// only what a mid may be: it's a file's name
var okMID = regexp.MustCompile(`^[A-Za-z0-9_-]{1,12}$`)

// each message of a folder; one that can't be read is said, and doesn't hide the others
func each(a *app.App, box string, f func(*fbb.Message)) {
	es, _ := os.ReadDir(dir(a, box))
	for _, e := range es {
		if e.IsDir() || filepath.Ext(e.Name()) != mailbox.Ext {
			continue
		}
		m, err := mailbox.OpenMessage(filepath.Join(dir(a, box), e.Name()))
		if err != nil {
			fail(strings.TrimSuffix(e.Name(), mailbox.Ext), err)
			continue
		}
		f(m)
	}
}
func addrs(l []fbb.Address) []string {
	r := []string{}
	for _, a := range l {
		r = append(r, a.Addr)
	}
	return r
}

var once sync.Mutex // received() and sent() say each message once a link, "state" all of them again
var told = map[string]bool{}

func received(a *app.App) {
	once.Lock()
	defer once.Unlock()
	each(a, mailbox.DIR_INBOX, func(m *fbb.Message) {
		if told[m.MID()] {
			return
		}
		told[m.MID()] = true
		body, _ := m.Body()
		fs := []file{}
		for _, f := range m.Files() {
			fs = append(fs, file{f.Name(), base64.StdEncoding.EncodeToString(f.Data())})
		}
		say("mail", fields{"mid": m.MID(), "from": m.From().Addr, "to": addrs(m.To()), "cc": addrs(m.Cc()), "subject": m.Subject(),
			"date": m.Date().Unix(), "body": strings.ReplaceAll(body, "\r\n", "\n"), "files": fs, "type": m.Type()})
	})
}
func sent(a *app.App) {
	once.Lock()
	defer once.Unlock()
	each(a, mailbox.DIR_SENT, func(m *fbb.Message) {
		if !told[m.MID()] {
			told[m.MID()] = true
			say("sent", fields{"mid": m.MID()})
		}
	})
}
func waiting(a *app.App) {
	l := []string{}
	each(a, mailbox.DIR_OUTBOX, func(m *fbb.Message) { l = append(l, m.MID()) })
	say("out", fields{"mids": l})
}

func have(a *app.App, box, mid string) bool {
	_, err := os.Stat(filepath.Join(dir(a, box), mid+mailbox.Ext))
	return err == nil
}

func post(a *app.App, o order) error {
	if !okMID.MatchString(o.MID) {
		return fmt.Errorf("not a message number: %q", o.MID)
	}
	if have(a, mailbox.DIR_SENT, o.MID) { // it has gone already, the phone just hasn't heard
		say("sent", fields{"mid": o.MID})
		return nil
	}
	m := fbb.NewMessage(fbb.Private, a.Options().MyCall)
	m.Header.Set(fbb.HEADER_MID, o.MID)
	if o.Date > 0 {
		m.SetDate(time.Unix(o.Date, 0))
	}
	to, _ := o.To.([]any)
	for _, t := range to {
		if s, ok := t.(string); ok && s != "" {
			m.AddTo(s)
		}
	}
	for _, c := range o.Cc {
		if c != "" {
			m.AddCc(c)
		}
	}
	m.SetSubject(o.Subject)
	if err := m.SetBody(o.Body); err != nil {
		return err
	}
	for _, f := range o.Files {
		b, err := base64.StdEncoding.DecodeString(f.Data)
		if err != nil || f.Name == "" {
			return fmt.Errorf("the file %q didn't come whole", f.Name)
		}
		m.AddFile(fbb.NewFile(f.Name, b))
	}
	if o.P2P {
		m.Header.Set("X-P2POnly", "true")
	}
	if err := m.Validate(); err != nil {
		return err
	}
	if err := a.Mailbox().AddOut(m); err != nil {
		return err
	}
	waiting(a)
	return nil
}

var heard = regexp.MustCompile(`"Timestamp"\s*:\s*"\\?/Date\((\d+)\)`)

// how old the list is, s since 1970 (0: unknown): the newest gateway's own time in it. The file's time would say "now" for the list built into Pat
func listAge() int64 {
	var most int64
	l, _ := filepath.Glob(filepath.Join(os.Getenv("XDG_DATA_HOME"), "pat", "rmslist*.json"))
	for _, f := range l {
		b, _ := os.ReadFile(f)
		for _, m := range heard.FindAllSubmatch(b, -1) {
			var t int64
			if fmt.Sscan(string(m[1]), &t); t/1000 > most {
				most = t / 1000
			}
		}
	}
	return most
}

func stations(ctx context.Context, a *app.App, fresh bool) {
	l, err := a.ReadRMSList(ctx, fresh, func(r app.RMS) bool { return r.URL != nil && r.IsMode(app.MethodVaraHF) })
	if err != nil {
		fail("", fmt.Errorf("the list of stations: %w", err))
		return
	}
	sort.Stable(app.ByDist(l))
	rows := [][]any{} // call, grid, km, degrees, dial Hz, bandwidth, mode
	for _, r := range l {
		bw := r.URL.Query().Get("bw")
		if bw == "" {
			bw = "2300"
		}
		rows = append(rows, []any{r.Callsign, r.Gridsquare, int(r.Distance), int(r.Azimuth), int64(r.Dial), bw, r.Modes})
	}
	say("stations", fields{"rows": rows, "at": listAge(), "fresh": fresh})
}

var linking atomic.Bool

func connect(a *app.App, h *hub, o order) {
	if !linking.CompareAndSwap(false, true) {
		say("ended", fields{"ok": false, "why": "there's a link already"})
		return
	}
	defer linking.Store(false)
	to, _ := o.To.(string)
	if !regexp.MustCompile(`^[A-Za-z0-9-]{3,15}$`).MatchString(to) {
		say("ended", fields{"ok": false, "why": "not a callsign"})
		return
	}
	url := app.MethodVaraHF + ":///" + strings.ToUpper(to) + "?bw=" + fmt.Sprint(o.BW)
	if o.P2P {
		url += "&p2p=true"
	}
	lastLog.Store("")
	h.used.Store(false)
	h.auto.Store(o.P2P)
	ok := a.Connect(url)
	h.auto.Store(false)
	if h.used.Load() { // Pat would remember it, and not ask before the first link with Winlink itself
		l, _ := filepath.Glob(filepath.Join(os.Getenv("XDG_STATE_HOME"), "*", ".account-confirmed_*"))
		for _, f := range l {
			os.Remove(f)
		}
	}
	received(a)
	sent(a)
	waiting(a)
	time.Sleep(50 * time.Millisecond) // the log's last line
	why, _ := lastLog.Load().(string)
	if ok {
		why = ""
	}
	say("ended", fields{"ok": ok, "why": why})
}

// one Pat, until it's to start again (what's to start with) or the core has gone (nil)
func run(first order, in <-chan order) *order {
	c := cfg.DefaultConfig
	c.MyCall = strings.ToUpper(first.Call)
	c.Locator = cfg.MaidenheadLocator(first.Grid)
	c.MOTD = []string{"droidHPSDR"}
	c.VersionReportingDisabled = true
	c.Prediction.Engine = cfg.PredictionEngineDisabled
	c.VaraHF = cfg.VaraConfig{Addr: fmt.Sprintf("127.0.0.1:%d", first.Port), Bandwidth: 2300}
	for _, x := range first.Aux {
		c.AuxAddrs = append(c.AuxAddrs, cfg.AuxAddr{Address: strings.ToUpper(x)})
	}
	if err := app.WriteConfig(c, "pat.json"); err != nil {
		fail("", err)
		return wait(in)
	}
	a := app.New(app.Options{MyCall: c.MyCall, MailboxPath: "mail", ConfigPath: "pat.json", LogPath: "pat.log", EventLogPath: os.DevNull, FormsPath: "forms", PrehooksPath: "none"})
	h := &hub{a: a, pass: first.Password}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	var next *order
	a.Run(ctx, app.Command{Str: "droid", LongLived: true, MayConnect: true, HandleFunc: func(ctx context.Context, a *app.App, _ []string) {
		a.EnableWebSocket(ctx, h)
		v := ""
		if b, ok := debug.ReadBuildInfo(); ok {
			for _, d := range b.Deps {
				if d.Path == "github.com/la5nta/pat" {
					v = d.Version
				}
			}
		}
		all := func() {
			say("ready", fields{"call": c.MyCall, "pat": v})
			once.Lock()
			told = map[string]bool{}
			once.Unlock()
			received(a)
			sent(a)
			waiting(a)
			h.UpdateStatus()
		}
		all()
		if first.Listen {
			a.Listen(app.MethodVaraHF)
		}
		for o := range in {
			switch o.Do {
			case "start":
				if reflect.DeepEqual(o, first) { // a phone that came back: a link goes on
					all()
					break
				}
				next = &o
				return
			case "post":
				if err := post(a, o); err != nil {
					fail(o.MID, err)
				}
			case "drop", "got":
				if !okMID.MatchString(o.MID) {
					break
				}
				boxes := []string{mailbox.DIR_INBOX, mailbox.DIR_SENT}
				if o.Do == "drop" {
					if a.GetStatus().Connected { // Pat may be sending it: it ends itself when a message it has sent isn't there
						fail(o.MID, fmt.Errorf("not while there's a link"))
						break
					}
					boxes = []string{mailbox.DIR_OUTBOX}
				}
				for _, b := range boxes {
					os.Remove(filepath.Join(dir(a, b), o.MID+mailbox.Ext))
				}
				if o.Do == "drop" {
					waiting(a)
				}
			case "connect":
				if !linking.Load() {
					h.halt.Store(false)
				}
				go connect(a, h, o)
			case "stop":
				h.stop(o.Now)
			case "listen":
				if o.On {
					a.Listen(app.MethodVaraHF)
				} else {
					a.Unlisten(app.MethodVaraHF)
				}
			case "answer":
				if p := h.open.Load(); p != nil && p.ID == o.ID && h.open.CompareAndSwap(p, nil) { // a late one would be taken for the next question's
					a.PromptHub().Respond(o.ID, o.Value, nil)
				}
			case "stations":
				go stations(ctx, a, o.Fresh)
			case "state":
				all()
			}
		}
	}}, nil)
	if next == nil {
		os.Exit(0) // the core has gone, and the modem with it: no goodbyes
	}
	a.Close()
	return next
}

func wait(in <-chan order) *order {
	for o := range in {
		if o.Do == "start" {
			return &o
		}
	}
	return nil
}

func main() {
	r, w, err := os.Pipe()
	if err != nil {
		os.Exit(1)
	}
	os.Stdout, os.Stderr = w, w
	go logLines(r)
	in := make(chan order, 16)
	go func() {
		s := bufio.NewReader(os.Stdin)
		for {
			l, err := s.ReadBytes('\n')
			if err != nil {
				os.Exit(0)
			}
			var o order
			if err := json.Unmarshal(l, &o); err != nil {
				fail("", fmt.Errorf("not understood: %w", err))
				continue
			}
			in <- o
		}
	}()
	for o := wait(in); o != nil; {
		o = run(*o, in)
	}
}
