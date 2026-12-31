"""A MIDI keyer on the phone, through the server (REMOTE-PLAN section 9 B), on the radio simulator. A phone played by
tools/remote-client.py keys Morse; its packets are held up and lost as on a bad network. The dits are measured in the signal
that goes to the radio (ep2_tap.c, loaded into the server), against those keyed. Also the link dying with the key down.
Run by tools/host-test/run.sh (TESTS=cwnet picks it). OLD=1: the way it was before (link 22, an older server), to compare."""
import heapq, importlib.util, os, queue, random, re, shutil, socket, struct, subprocess, sys, threading, time
here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location('rc', os.path.join(here, '..', 'remote-client.py'))
rc = importlib.util.module_from_spec(spec); spec.loader.exec_module(rc)
OLD = os.environ.get('OLD') == '1'
if OLD: rc.PROTO = 22
S = sys.argv[1]
cfg, data, TAP = S + '/cfg', S + '/data', S + '/ep2'
shutil.rmtree(cfg, ignore_errors=True); shutil.rmtree(data, ignore_errors=True)
os.makedirs(cfg + '/droidhpsdr-server'); os.makedirs(data + '/droidhpsdr-server')
open(cfg + '/droidhpsdr-server/server.conf', 'w').write('radio_ip = 127.0.0.1\nport = 50100\nreceive_only = 0\n')
w = os.path.join(S, '..', '..', 'wdspWisdom01')
if os.path.exists(w): shutil.copy(w, data + '/droidhpsdr-server/')
env = dict(os.environ, XDG_CONFIG_HOME=cfg, XDG_DATA_HOME=data, DROIDHPSDR_TEST='1')
sim = subprocess.Popen(['stdbuf', '-oL', S + '/hpsdrsim', '-hermeslite2'], stdin=subprocess.PIPE, stdout=open(S + '/sim.log', 'w'),
                       stderr=subprocess.STDOUT, cwd=S)
time.sleep(1)
SRV = os.environ.get('SRV', S + '/droidhpsdr-server')
shown = subprocess.run([SRV, '--show-key'], env=env, capture_output=True, text=True).stdout
key = next(l for l in shown.splitlines() if l.startswith('pairing key:')).split(':', 1)[1].strip()
said, log = queue.Queue(), open(S + '/server.log', 'w')
srv = subprocess.Popen([SRV], env=dict(env, LD_PRELOAD=os.path.join(S, '..', '..', 'ep2_tap.so'), EP2_TAP=TAP), stdin=subprocess.PIPE,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, cwd=S)
def rd():
    for l in srv.stdout: log.write(l); log.flush(); said.put(l.strip())
threading.Thread(target=rd, daemon=True).start()
def heard(words, t=15):
    end = time.time() + t
    while time.time() < end:
        try: l = said.get(timeout=max(.05, end - time.time()))
        except queue.Empty: break
        if words in l: return l
    return None
res = []
def ck(name, ok, info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ') + name + (f'   [{info}]' if info != '' else ''), flush=True)
def now(): return time.monotonic()

# ---- the signal at the radio
def sent(since):
    """(key-downs [(start s, ms)], MOX from, MOX to) since then; a sample's time counts on from the first one's"""
    b = open(TAP, 'rb').read(); n = len(b) // 512
    t0, runs, on, k, mox = None, [], None, 0, []
    for p in range(n):
        t = struct.unpack_from('<d', b, p * 512)[0]
        if t < since: continue
        if t0 is None: t0 = t
        v = struct.unpack_from('<252h', b, p * 512 + 8)
        if v[0] & 0xff: mox.append(t)
        for i in range(126):
            hot = abs(v[2 * i + 1]) > 16383   # half of full, the middle of the ramps
            if hot and on is None: on = k
            elif not hot and on is not None: runs.append((t0 + on / 48000, (k - on) / 48)); on = None
            k += 1
    if on is not None: runs.append((t0 + on / 48000, (k - on) / 48))
    return runs, (mox[0] if mox else None), (mox[-1] if mox else None)

# ---- the phone with its keyer
M = {'C': '-.-.', 'Q': '--.-', 'D': '-..', 'E': '.', 'V': '...-', 'A': '.-', 'T': '-', 'S': '...', '5': '.....', 'P': '.--.', 'R': '.-.', 'I': '..', 'H': '....'}
def morse(text, wpm):
    """[(from, to)] in s"""
    d, t, o = 1.2 / wpm, 0.0, []
    for word in text.split():
        for ch in word:
            for e in M[ch]: n = 1 if e == '.' else 3; o.append((t, t + n * d)); t += (n + 1) * d
            t += 2 * d
        t += 4 * d
    return o
class Phone:
    """its packets reach the server after delay() s; delay() None: lost. CLOCK: its clock is another one"""
    CLOCK = 5_000_000_000
    def __init__(self, L):
        self.L, self.delay, self.out, self.cv = L, lambda: 0.002, [], threading.Condition()
        self.ev, self.n, self.ptt, self.key, self.keyer, self.k, self.overs = [], 0, 0, 0, False, 0, 0
        for f in (self.net, self.beat): threading.Thread(target=f, daemon=True).start()
    def post(self, what):
        d = self.delay()
        if d is None and not OLD: return
        at = now() + (0.25 if d is None else d)
        if OLD: at = self.last = max(at, getattr(self, 'last', 0))   # TCP: a lost one comes later, in order
        with self.cv: self.k += 1; heapq.heappush(self.out, (at, self.k, what)); self.cv.notify()
    def net(self):
        while True:
            with self.cv:
                while not self.out or self.out[0][0] > now(): self.cv.wait(self.out[0][0] - now() if self.out else 1)
                what = heapq.heappop(self.out)[2]
            if isinstance(what, bytes): self.L.send_mic(what)
            else: self.L.call('midiBytes', 0, what[0], wait=0)
    def packet(self):
        t = int(now() * 1e6) + self.CLOCK
        self.post(self.L.key_packet(self.ptt, self.key, t, self.n, self.ev[:12], overs=self.overs))
    def beat(self):
        n = 0
        while True:   # a press ends the idle wait at once, as CwKey.kt's notify does
            time.sleep(0.02); n += 1
            busy = self.ptt or self.key or (self.ev and now() * 1e6 + self.CLOCK - self.ev[0][0] < 1e6)
            if not busy and n % 10: continue
            if self.keyer and not OLD: self.packet()
    def note(self, ptt, down):
        if ptt: self.overs += down and not self.ptt; self.ptt = down
        else: self.key = down
        self.ev.insert(0, (int(now() * 1e6) + self.CLOCK, ptt, down)); del self.ev[12:]; self.n += 1
        if OLD: self.post(('%02x%02x40' % (0x90 if down else 0x80, 18 if ptt else 17),))
        else: self.packet(); threading.Timer(0.008, self.packet).start()
    def send(self, text, wpm=25, lead=0.05):
        t0 = now(); self.note(1, 1); t0 += lead
        for a, b in morse(text, wpm):
            time.sleep(max(0, t0 + a - now())); self.note(0, 1)
            time.sleep(max(0, t0 + b - now())); self.note(0, 0)
        time.sleep(0.15); self.note(1, 0)
def over(name, text, wpm, delay, worst, settle=3, count=True):
    P.delay = delay; time.sleep(settle)
    since = now(); P.send(text, wpm)
    l = heard('cw key: back to receive', 4) if not OLD else time.sleep(1.5)
    time.sleep(0.3)
    got, up, dn = sent(since); el = morse(text, wpm)
    if len(got) != len(el):
        ck(name, False, f'{len(got)} key-downs of {len(el)}; {[round(g[1]) for g in got]}'); return
    on = [abs(g[1] - (b - a) * 1000) for g, (a, b) in zip(got, el)]
    # the space after each, but the pauses between words: there it may put itself right
    gap = [abs((got[i + 1][0] - got[i][0]) * 1000 - got[i][1] - (el[i + 1][0] - el[i][1]) * 1000) for i in range(len(el) - 1) if el[i + 1][0] - el[i][1] < 0.24]
    ck(name, max(on) <= worst and max(gap) <= worst, f'{len(el)} key-downs, off by {max(on):.1f} ms at most, the spaces by {max(gap):.1f}; first {1000 * (got[0][0] - since - 0.05):.0f} ms after the press'
       + (f'; {l.split("cw key: ")[1]}' if l else ''))

try:
    heard('the phone may transmit', 30)
    L = rc.Link('127.0.0.1', key=key, name='cw phone', rows=False)
    L.s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)   # as the app
    L.call('start')
    ck('the radio runs', L.wait(lambda: L.radio[0] == 'running' and L.tx is not None, 30), L.radio)
    L.call('txSet', 0, 1); L.call('setFrequency', 14050000); L.call('setMode', 4); L.call('txSet', 4, 100)   # Transmit enabled, CWU, drive
    L.call('midiSet', 0, 1); L.call('midiOpen', 0)
    act = {x.split('|')[3]: x.split('|')[0] for x in L.lists[('midiactions', '-')].splitlines()} if L.wait(lambda: ('midiactions', '-') in L.lists, 5) else {}
    for note, name in ((18, 'PTT (CW Keyer)'), (17, 'CW Key (Keyer)')):
        L.call('midiAssign', 1, 0, note, 1, act[name], 0, 0, *[-1] * 12)
    P = Phone(L); P.keyer = True; random.seed(5)
    spread = lambda lo, hi, loss=0.0: (lambda: None if random.random() < loss else random.uniform(lo, hi))
    over('a quiet network: every dit as it was keyed', 'CQ CQ DE TEST', 25, spread(0.002, 0.004), 1.5)
    over('...at 45 WPM', 'CQ DE TEST', 45, spread(0.002, 0.004), 1.5, settle=1)
    over('WiFi: 2-40 ms late, unevenly', 'CQ CQ DE TEST', 25, spread(0.002, 0.04), 1.5, settle=11)
    over('...and one packet in ten lost', 'CQ CQ DE TEST TEST', 25, spread(0.002, 0.04, 0.1), 1.5)
    over('mobile data: 40-160 ms, 5 % lost', 'CQ CQ DE TEST', 22, spread(0.04, 0.16, 0.05), 1.5, settle=11)
    if OLD: raise SystemExit

    # a hold-up longer than the delay, in a space: what follows waits, no dit is lost
    P.delay = spread(0.002, 0.004); time.sleep(11); since = now()
    stop = [0, 0]
    P.delay = lambda: max(0.002, stop[1] - now()) if stop[0] <= now() < stop[1] else 0.002
    el = morse('CQ TEST', 20); stop[:] = [since + 0.05 + el[4][0] - 0.1, since + 0.05 + el[4][0] + 0.15]   # from before the T... to 0.15 s into it
    P.send('CQ TEST', 20); l = heard('cw key: back to receive', 4); time.sleep(0.3); got = sent(since)[0]
    ck('0.25 s of nothing in a space: all of it still sent, no key-down longer', len(got) == len(el) and all(abs(g[1] - (b - a) * 1000) < 2 for g, (a, b) in zip(got, el)),
       (len(got), len(el), [round(g[1] - (b - a) * 1000, 1) for g, (a, b) in zip(got, el)], l and l.split('; ')[1:]))

    # a hold-up that begins inside a dah: that one may come out wrong (40 ms longer at most), all the others are right
    P.delay = lambda: 0.002; time.sleep(11); since = now(); d0 = el[4]
    stop[:] = [since + 0.05 + d0[0] + 0.04, since + 0.05 + d0[0] + 0.29]
    P.delay = lambda: max(0.002, stop[1] - now()) if stop[0] <= now() < stop[1] else 0.002
    P.send('CQ TEST', 20); l = heard('cw key: back to receive', 4); time.sleep(0.3); got = sent(since)[0]
    off = [g[1] - (b - a) * 1000 for g, (a, b) in zip(got, el)]
    ck('0.25 s of nothing from inside a dah on: only that dah may be wrong, 40 ms longer at most', len(got) == len(el) and off[4] < 42 and all(abs(o) < 2 for i, o in enumerate(off) if i != 4),
       (len(got), len(el), [round(o, 1) for o in off], l and l.split('; ')[1:]))
    # nothing gets through from the start of an over on, for longer than the last 12 presses: the rest still goes out
    P.delay = lambda: 0.002; time.sleep(1); since = now(); z = morse('TEST TEST TEST TEST', 30); t1 = since + 1.4
    P.delay = lambda: None if now() < t1 else 0.002
    P.send('TEST TEST TEST TEST', 30); l = heard('cw key: back to receive', 4); time.sleep(0.3); got = sent(since)[0]; want = [(b - a) * 1000 for a, b in z][-len(got):] if got else []
    ck('the first 1.4 s of an over lost: what comes after is sent', len(got) >= 10 and all(abs(g[1] - x) < 2 for g, x in list(zip(got, want))[1:]), (len(got), len(z), l and l.split('; ')[1:]))
    # the delay gets shorter again: the words stay apart
    P.delay = spread(0.002, 0.004); time.sleep(11); stop[:] = [now(), now() + 0.45]; P.delay = lambda: max(0.002, stop[1] - now()); time.sleep(1.2); since = now(); P.send('E E E E E E E E E E E E E E E E E E E E E E E E E E E E E E E E E E E E', 25); heard('cw key: back to receive', 4); time.sleep(.3); got = sent(since)[0]
    gaps = [(b[0] - a[0]) * 1000 - a[1] for a, b in zip(got, got[1:])]
    ck('the delay gets shorter while it keys: words stay apart (a word space is 336 ms, a letter space 144)', len(got) == 36 and 245 < min(gaps) < 330, f'{len(got)}; {min(gaps, default=0):.0f}-{max(gaps, default=0):.0f} ms')

    # nothing for 0.45 s in the middle of an over (from 0.5 s on it's ended): what comes after is 0.4 s late at most, and 10 s later no more
    P.delay = lambda: 0.002; time.sleep(11); t1 = now() + 1; P.delay = lambda: None if t1 <= now() < t1 + 0.45 else 0.002
    P.send('TEST TEST TEST TEST TEST TEST', 25); t2 = now(); heard('cw key: back to receive', 4); time.sleep(.3); dn = sent(t2 - 1)[2]; time.sleep(11); since = now(); P.send('TEST', 25); heard('cw key: back to receive', 4); time.sleep(.3); got = sent(since)[0]
    ck('0.45 s of nothing inside an over: the end of it at most 0.45 s late, an over 10 s later on time', dn and dn - t2 < 0.45 and len(got) == 6 and got[0][0] - since < 0.2, f'{1000 * (dn - t2 if dn else 0):.0f} ms, {len(got)} key-downs, the first {1000 * (got[0][0] - since if got else 0):.0f} ms after PTT')
    # the over ended for a dead link, let go and a new one begun meanwhile, longer than the last 12 presses: that one goes out
    t1 = now() + 0.7; P.delay = lambda: None if t1 <= now() < t1 + 3.5 else 0.002; P.send('TEST TEST', 25); time.sleep(.3); l = heard('no word from the CW key', 2); since = now()
    P.send('TEST TEST TEST TEST TEST', 30); time.sleep(.6); got = sent(since)[0]
    ck('a new over begun while the link was dead: the rest of it is sent', l and len(got) >= 6, (l is not None, len(got)))

    # the link dies with the key down
    P.delay = lambda: 0.002; time.sleep(11)
    since = now(); P.note(1, 1); time.sleep(0.05); P.note(0, 1); time.sleep(1); t0 = now(); P.delay = lambda: None
    l = heard('no word from the CW key', 3); time.sleep(0.5); got, up, dn = sent(since)
    end = got[-1][0] + got[-1][1] / 1000 if got else 0
    ck('the link dies with the key down: the key goes up within 0.15 s', len(got) == 1 and 0 < end - t0 < 0.15, f'{1000 * (end - t0):.0f} ms; {len(got)}')
    ck('...and the radio goes back to receive within 0.7 s', l and dn - t0 < 0.7, f'{1000 * (dn - t0):.0f} ms')
    P.delay = lambda: 0.002; time.sleep(1); got = sent(t0 + 0.8)
    ck("...the link comes back with the key still held: it doesn't start again by itself", not got[0] and got[1] is None, got)
    P.note(0, 0); P.note(1, 0); time.sleep(0.5)
    over('...let go, and it keys again', 'TEST', 25, lambda: 0.002, 1.5, settle=1)

    # a long key-down holds as long as the phone says so
    since = now(); P.note(1, 1); time.sleep(0.05); P.note(0, 1); time.sleep(3); P.note(0, 0); time.sleep(0.1); P.note(1, 0); time.sleep(1); got = sent(since)[0]
    ck('the key held for 3 s: 3 s', len(got) == 1 and abs(got[0][1] - 3000) < 5, [round(g[1], 1) for g in got])
    # PTT let go and pressed again before the server has played it: one over
    since = now(); P.note(1, 1); time.sleep(0.05); P.note(0, 1); time.sleep(0.05); P.note(0, 0); P.note(1, 0); time.sleep(0.02); P.note(1, 1); time.sleep(0.02)
    P.note(0, 1); time.sleep(0.05); P.note(0, 0); P.note(1, 0); time.sleep(1)
    b = open(TAP, 'rb').read(); m = [(struct.unpack_from('<d', b, p)[0], b[p + 8]) for p in range(0, len(b) - 511, 512)]; m = [x for t, x in m if t > since]
    ck('PTT let go and pressed again at once: still one over', len(sent(since)[0]) == 2 and sum(1 for a, c in zip(m, m[1:]) if c and not a) == 1)

    # who may key
    since = now(); L.call('midiBytes', 0, '901240'); L.call('midiBytes', 0, '901140'); time.sleep(0.5); L.call('midiBytes', 0, '801140'); L.call('midiBytes', 0, '801240'); time.sleep(0.3)
    ck('the same notes as plain MIDI bytes key nothing here', sent(since)[1] is None)
    since = now(); P.keyer = False; t = int(now() * 1e6) + P.CLOCK
    for s in range(1, 40): L.send_mic(L.key_packet(1, 1, t + s * 20000, P.n + 2, [(t, 0, 1), (t, 1, 1)], seq=s)); time.sleep(0.005)   # used numbers
    bad = bytearray(L.key_packet(1, 1, t, P.n + 2, [(t, 0, 1), (t, 1, 1)])); bad[-1] ^= 1; L.send_mic(bytes(bad)); time.sleep(0.5)
    ck('replayed packets, a wrong signature: nothing keys', sent(since)[1] is None)
    P.keyer = True; L.call('txSet', 0, 0); time.sleep(0.3); since = now(); P.send('E'); time.sleep(1)
    ck('Transmit enabled off: nothing keys', sent(since)[1] is None and not sent(since)[0]); L.call('txSet', 0, 1)
    L.call('midiSet', 0, 0); time.sleep(0.3); since = now(); P.send('E'); time.sleep(1)
    ck('"MIDI may transmit" off: nothing keys', sent(since)[1] is None and not sent(since)[0]); L.call('midiSet', 0, 1); time.sleep(0.3)
    over('...both on again: it keys', 'TEST', 25, lambda: 0.002, 1.5, settle=1)
    # the controller unplugged, and the phone gone, with the key down
    since = now(); P.note(1, 1); time.sleep(0.05); P.note(0, 1); time.sleep(0.5); t0 = now(); L.call('midiGone', 0); time.sleep(0.6); dn = sent(since)[2]
    ck('the keyer unplugged with the key down: receive', dn and dn - t0 < 0.3, dn and round(dn - t0, 3)); P.note(0, 0); P.note(1, 0); L.call('midiOpen', 0); time.sleep(0.5)
    since = now(); P.note(1, 1); time.sleep(0.05); P.note(0, 1); time.sleep(0.5); t0 = now(); P.keyer = False; L.close(); time.sleep(1.5); dn = sent(since)[2]
    ck('the phone hangs up with the key down: receive', dn and dn - t0 < 0.5, dn and round(dn - t0, 3))

    # the phone's own code (CwKey.kt, RemoteEngine.kt), on the PC
    cpf = os.path.join(here, '..', '..', 'android', 'app', 'build', 'remote-test.classpath')
    java = os.path.join(os.environ.get('JAVA_HOME', ''), 'bin', 'java')
    p = subprocess.Popen([java, '-cp', open(cpf).read().strip(), 'io.github.randal007.droidhpsdr.CwKeyTestKt', '127.0.0.1', '50100', key],
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    def phone(end):
        for l in p.stdout:
            print('  ' + l, end='', flush=True)
            if l.strip() == end: return True
        return False
    if phone('GO'):
        since, el = now(), morse('CQ CQ DE TEST', 25)
        p.stdin.write(' '.join(f'{1000 * t:.1f}' for e in el for t in e) + '\n'); p.stdin.flush(); phone('DONE'); got = sent(since)[0]
        off = [abs(g[1] - (b - a) * 1000) for g, (a, b) in zip(got, el)]
        ck("the phone's own code: every dit as it was keyed", len(got) == len(el) and max(off) <= 1.5, f'{len(got)} of {len(el)}, off by {max(off, default=0):.1f} ms at most')
        p.stdin.write('\n'); p.stdin.flush(); phone('')
    ck("the phone's own code: all its checks", p.wait(20) == 0)
finally:
    try: srv.stdin.write('quit\n'); srv.stdin.flush(); srv.wait(10)
    except Exception: srv.kill()
    sim.kill()
print(f'CWNET: {sum(res)}/{len(res)}' + (' passed' if all(res) else ''))
sys.exit(0 if all(res) else 1)
