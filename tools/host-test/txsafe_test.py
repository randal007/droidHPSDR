"""Remote section 6, transmit safety, on this PC: droidhpsdr-server on deskHPSDR's radio simulator with
receive_only = 0, phones played by tools/remote-client.py. Every way the phone can go away while something
transmits must end in receive: the phone goes quiet (frozen, or the link cut), the app is killed, the PTT's release
is lost, a second phone, the same phone again, the server crashing; and the server's limits (highest drive, TX time
limit) hold whatever the phone asks. The truth is the PTT bit the simulator gets (its log), not what the server
says. Run by tools/host-test/run.sh (TESTS=txsafe picks it).

The real HL2 also unkeys by itself when its host goes away (docs/HARDWARE.md, 2026-11-25): the simulator doesn't,
so "the server crashed" is checked here only as far as the next start."""
import importlib.util, os, re, shutil, signal, socket, subprocess, sys, threading, time, queue
here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location('rc', os.path.join(here, '..', 'remote-client.py'))
rc = importlib.util.module_from_spec(spec); spec.loader.exec_module(rc)

# Engine fields (android/native/app/droid_app.h)
TX_ENABLED, TX_TIMEOUT, TX_PTT, TX_TUNE, TX_DRIVE, TX_TUNE_DRIVE, TX_TUNE_USE_DRIVE = 0, 1, 2, 3, 4, 5, 6
TXS_REFUSED, TXR_LINK = 57, 8
TWOTONE = 172   # PureSignal's Two Tone, a TX field (tx_test.py)
CAT_ON, CAT_TX = 0, 3
USB = 1
LIMIT, MAX_DRIVE = 6, 50   # this test's server.conf: tx_time_limit, max_drive


def phone_ready(L):
    """start the radio, Transmit enabled on, 20 m USB: ready to transmit"""
    L.call('start')
    if not L.wait(lambda: L.radio[0] == 'running' and L.status and L.status[0] == 1, 30):
        raise RuntimeError(f'the radio did not start: {L.radio}')
    r = L.call('txSet', TX_ENABLED, 1)
    L.call('setFrequency', 14200000); L.call('setMode', USB)
    L.wait(lambda: L.tx is not None and L.tx[TX_ENABLED] == 1, 3)
    return r


if len(sys.argv) > 1 and sys.argv[1] == '--phone':
    # a phone in its own process, so the test can freeze it (SIGSTOP) or kill it: --phone KEY NAME tune|ptt
    key, name, what = sys.argv[2:5]
    L = rc.Link('127.0.0.1', key=key, name=name, rows=False)
    phone_ready(L)
    if what == 'tune': L.call('txSet', TX_TUNE, 1)
    print('ON', flush=True)
    while True:   # a held screen PTT repeats every 250 ms (Transmit.kt)
        if what == 'ptt': L.call('txSet', TX_PTT, 1, wait=False)
        time.sleep(0.25)

S = sys.argv[1]
cfg, data = S + '/cfg', S + '/data'
shutil.rmtree(cfg, ignore_errors=True); shutil.rmtree(data, ignore_errors=True)
os.makedirs(cfg + '/droidhpsdr-server'); os.makedirs(data + '/droidhpsdr-server')
open(cfg + '/droidhpsdr-server/server.conf', 'w').write(
    f'radio_ip = 127.0.0.1\nport = 50100\nreceive_only = 0\ntx_time_limit = {LIMIT}\nmax_drive = {MAX_DRIVE}\n')
w = os.path.join(S, '..', '..', 'wdspWisdom01')   # made once by run.sh: else the first start plans for minutes
if os.path.exists(w): shutil.copy(w, data + '/droidhpsdr-server/')
env = dict(os.environ, XDG_CONFIG_HOME=cfg, XDG_DATA_HOME=data, DROIDHPSDR_TEST='1')

simlog = S + '/sim-txsafe.log'
# the simulator's log line by line (stdbuf): the test reads it
sim = subprocess.Popen(['stdbuf', '-oL', S + '/hpsdrsim', '-hermeslite2'], stdin=subprocess.PIPE, stdout=open(simlog, 'w'),
                       stderr=subprocess.STDOUT, cwd=S)
time.sleep(1)
shown = subprocess.run([S + '/droidhpsdr-server', '--show-key'], env=env, capture_output=True, text=True).stdout
key = next(l for l in shown.splitlines() if l.startswith('pairing key:')).split(':', 1)[1].strip()

said = queue.Queue()
log = open(S + '/server-txsafe.log', 'w')
def server():
    p = subprocess.Popen([S + '/droidhpsdr-server'], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                         stderr=subprocess.STDOUT, text=True, cwd=S)
    def rd():
        for l in p.stdout:
            log.write(l); log.flush(); said.put(l.strip())
    threading.Thread(target=rd, daemon=True).start()
    return p
def heard(words, t=15):
    end = time.time() + t
    while time.time() < end:
        try: l = said.get(timeout=max(.05, end - time.time()))
        except queue.Empty: break
        if words in l: return l
    return None

def sim_last(name):
    """the simulator's last value of a register it logs on change (hpsdrsim.c chk_data)"""
    v = None
    for m in re.finditer(r'(?:^|\s)' + re.escape(name) + r'= ([0-9a-f]{8})', open(simlog).read()):
        v = int(m.group(1), 16)
    return v
def ptt(): return sim_last('PTT') or 0
def until(cond, t):
    """seconds until cond() holds, or None"""
    t0 = time.time()
    while time.time() - t0 < t:
        if cond(): return time.time() - t0
        time.sleep(0.03)
    return None
def stays(cond, t):
    t0 = time.time()
    while time.time() - t0 < t:
        if not cond(): return False
        time.sleep(0.05)
    return True
on, off = (lambda: ptt() == 1), (lambda: ptt() == 0)

res = []
def ck(name, ok, info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ') + name + (f'   [{info}]' if info != '' else ''), flush=True)

def link(name='test phone', port=50100):
    return rc.Link('127.0.0.1', port=port, key=key, name=name, rows=False)

def proc_phone(name, what):
    p = subprocess.Popen([sys.executable, '-I', os.path.abspath(__file__), '--phone', key, name, what],
                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    l = p.stdout.readline().strip()
    if l != 'ON': raise RuntimeError(f'the phone process said {l!r}')
    return p

class Proxy:
    """phone <-> server over TCP through 127.0.0.1:50111; cut() stops passing anything both ways, with both
    connections left open: a dead mobile link, as the server sees it"""
    def __init__(self):
        self.l = socket.socket(); self.l.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.l.bind(("127.0.0.1", 50111)); self.l.listen(1); self.cut_ = False; self.socks = []
        threading.Thread(target=self.run, daemon=True).start()
    def run(self):
        a, _ = self.l.accept(); b = socket.create_connection(('127.0.0.1', 50100)); self.socks = [a, b]
        for x, y in ((a, b), (b, a)): threading.Thread(target=self.pump, args=(x, y), daemon=True).start()
    def pump(self, x, y):
        while True:
            if self.cut_: time.sleep(0.05); continue
            try: d = x.recv(4096)
            except OSError: return
            if not d: return
            if not self.cut_: y.sendall(d)
    def cut(self): self.cut_ = True
    def close(self):
        for s in self.socks + [self.l]:
            try: s.close()
            except OSError: pass

srv = server()
procs = []
try:
    ck('the server says the phone may transmit, with its limits', heard('the phone may transmit', 30) is not None)

    # --- the server's limits
    L = link()
    r = phone_ready(L)
    ck('receive_only = 0: the phone can switch Transmit enabled on', r == '' and L.tx[TX_ENABLED] == 1, (r, L.tx and L.tx[TX_ENABLED]))
    L.call('txSet', TX_TIMEOUT, 0)
    ck(f"the phone's TX timeout \"off\" becomes the server's {LIMIT} s", L.wait(lambda: L.tx[TX_TIMEOUT] == LIMIT, 3), L.tx[TX_TIMEOUT])
    L.call('txSet', TX_TIMEOUT, 600)
    ck(f'...and 10 min becomes {LIMIT} s', L.wait(lambda: L.tx[TX_TIMEOUT] == LIMIT, 3), L.tx[TX_TIMEOUT])
    L.call('txSet', TX_TUNE_USE_DRIVE, 0)
    levels = []
    for d in (100, MAX_DRIVE, 20):
        L.call('txSet', TX_TUNE_DRIVE, d); time.sleep(0.2); L.call('txSet', TX_TUNE, 1); until(on, 3); time.sleep(0.5)
        levels.append(sim_last('TX DRIVE')); L.call('txSet', TX_TUNE, 0); until(off, 3); time.sleep(0.3)
    ck(f'max_drive {MAX_DRIVE}: TUNE drive 100 goes out as {MAX_DRIVE}, 20 lower still', None not in levels and
       levels[0] == levels[1] and levels[2] < levels[1], levels)
    L.call('txSet', TX_TUNE, 1); t_on = until(on, 3); t = until(off, LIMIT + 4)
    ck(f'the time limit: TUNE ends after {LIMIT} s', t_on is not None and t is not None and LIMIT - 1 < t < LIMIT + 2.5, t)
    L.call('txSet', TX_TUNE, 0); time.sleep(0.5)
    L.call('txSet', TX_TUNE, 1); until(on, 3)
    ck('with the phone there ("here" every 250 ms), TUNE stays on', ptt() == 1 and stays(on, 3))
    L.call('txSet', TX_TUNE, 0)
    ck('...and TUNE off ends it', until(off, 2) is not None)

    # --- the TX spectrum (Randal, 2026-12-15: none in Remote): 'T' rows while on the air, none after
    L.close()
    time.sleep(1.0)
    R = rc.Link('127.0.0.1', key=key, name='tx rows phone', rows=True)
    phone_ready(R)
    R.wait(lambda: len(R.rows) > 3, 10)
    R.call('txSet', TX_TUNE, 1); until(on, 3)
    got = R.wait(lambda: len(R.tx_rows) >= 5, 4)
    R.wait(lambda: R.tx_rows and max(R.tx_rows[-1][3]) > -5, 3)   # TUNE's carrier takes about half a second to come up
    tr = R.tx_rows[-1] if R.tx_rows else None
    f = 14200000   # phone_ready's
    ck("TUNE in Remote: the TX spectrum comes to the phone ('T' rows)", got, len(R.tx_rows))
    ck('...centred where it transmits, its carrier near full drive (0 dB)', tr is not None and
       tr[1] < f < tr[1] + tr[2] * len(tr[3]) and -5 < max(tr[3]) < 15, tr and (tr[1], f, tr[1] + tr[2] * len(tr[3]), max(tr[3])))
    R.call('txSet', TX_TUNE, 0); until(off, 3); time.sleep(0.5)
    n_tx, n_rx = len(R.tx_rows), len(R.rows)
    time.sleep(1.0)
    ck('...back in receive: no more TX rows, the waterfall goes on', len(R.tx_rows) == n_tx and R.rows and R.rows[-1][0] > 0 and
       len(R.rows) >= min(50, n_rx), (len(R.tx_rows) - n_tx, len(R.rows)))
    R.close(); time.sleep(1.0)
    L = link(); phone_ready(L)

    # --- the release lost: the screen PTT's repeats stop, the link is fine
    e = time.time() + 1.5
    while time.time() < e: L.call('txSet', TX_PTT, 1, wait=False); time.sleep(0.25)
    a = ptt(); t = until(off, 4)
    ck('the PTT release lost: back to receive 1.5 s after the last repeat', a == 1 and t is not None and 0.8 < t < 2.6, (a, t))
    L.call('txSet', TX_PTT, 0); time.sleep(0.3)

    # --- the phone goes quiet (the link silent, the connection still open): TUNE
    L.call('txSet', TX_TUNE, 1); until(on, 3); L.quiet = True; t = until(off, 4)
    ck('the phone goes quiet during TUNE: back to receive within 2 s', t is not None and 0.7 < t < 2.0, t)
    L.quiet = False
    ck('...and the phone is told why (the link)', L.wait(lambda: L.tx[TXS_REFUSED] == TXR_LINK, 3), L.tx[TXS_REFUSED])
    ck('...TUNE does not come back when it is heard again', stays(off, 2))
    # quiet for 1.5 s, then TUNE as the first line back: it works (code review round 2: the silent flag is cleared by
    # the line itself, not at the next tick)
    L.quiet = True; time.sleep(1.5)
    with L.lock: L.seq += 1; L._send(f'{L.seq} txSet {TX_TUNE} 1'); L.quiet = False
    ck('quiet for 1.5 s, then TUNE as the first line back: it transmits', until(on, 2) is not None, L.tx[TXS_REFUSED])
    L.call('txSet', TX_TUNE, 0); until(off, 2)
    # PureSignal's Two Tone (not locked in remote: only PureSignal itself is)
    L.call('txSet', TWOTONE, 1); a = until(on, 3); L.quiet = True; t = until(off, 4); L.quiet = False
    ck('Two Tone, the phone goes quiet: back to receive within 2 s', a is not None and t is not None and t < 2.0, (a, t))
    ck('...and it stays off', stays(off, 1.5))
    L.call('txSet', TWOTONE, 0); time.sleep(0.3)
    # a CAT program on the server keying the radio
    L.call('catSet', CAT_ON, 1); L.call('catSet', CAT_TX, 1); time.sleep(0.8)
    c = socket.create_connection(('127.0.0.1', 19090), 3)
    c.sendall(b'TX;'); a = until(on, 3); L.quiet = True; t = until(off, 4)
    ck('a CAT program keying the server: the phone goes quiet: back to receive within 2 s', a is not None and t is not None and t < 2.0, (a, t))
    L.quiet = False
    e = time.time() + 2; held = True
    while time.time() < e:
        c.sendall(b'TX;'); time.sleep(0.3); held = held and ptt() == 0
    ck("...held: the program's repeated TX; doesn't key it again", held)
    c.sendall(b'RX;'); time.sleep(0.5); c.sendall(b'TX;')
    ck('...after RX; the program can key again', until(on, 3) is not None)
    # the phone quiet again: the program lets go and keys again meanwhile: refused, not started and cut (code review)
    L.quiet = True; until(off, 4); c.sendall(b'RX;'); time.sleep(0.4)
    m0 = open(simlog).read().count('PTT= 00000001'); c.sendall(b'TX;'); time.sleep(0.8)
    m1 = open(simlog).read().count('PTT= 00000001')
    ck('...the phone quiet, RX; then TX;: nothing goes out, not even for a moment', m1 == m0 and ptt() == 0, (m0, m1))
    L.quiet = False; time.sleep(0.3)
    c.sendall(b'RX;'); until(off, 3); c.close()
    L.call('catSet', CAT_ON, 0)
    L.close(); heard('stopped, settings saved')

    # --- the phone frozen while holding the screen PTT (SIGSTOP), then running on
    p = proc_phone('frozen phone', 'ptt'); procs.append(p)
    a = until(on, 3); p.send_signal(signal.SIGSTOP); t = until(off, 4)
    ck('the phone freezes while holding PTT: back to receive within 2 s', a is not None and t is not None and t < 2.0, (a, t))
    p.send_signal(signal.SIGCONT)
    ck('...it runs on, still repeating PTT: no transmit until it lets go', stays(off, 2.5))
    # --- killed while it holds PTT (the system closes its connection)
    p.kill(); p.wait()
    ck('the app killed: receive, and the server stops the radio', stays(off, 1) and heard('stopped, settings saved', 10) is not None)

    # --- killed during TUNE
    p = proc_phone('killed phone', 'tune'); procs.append(p)
    a = until(on, 3); p.kill(); p.wait(); t = until(off, 3)
    ck('the app killed during TUNE: back to receive at once', a is not None and t is not None and t < 1.0, (a, t))
    ck('...the server noticed and stopped the radio', heard('hung up', 5) is not None and heard('stopped, settings saved', 10) is not None)

    # --- the link cut (a dead mobile network): nothing passes, nothing is closed
    px = Proxy(); L = link(port=50111); phone_ready(L)
    L.call('txSet', TX_TUNE, 1); a = until(on, 3); px.cut(); t = until(off, 4)
    ck('the link cut during TUNE: back to receive within 2 s', a is not None and t is not None and t < 2.0, (a, t))
    ck('...after 10 s the server lets the phone go and stops the radio',
       heard('went quiet for 10 s', 14) is not None and heard('stopped, settings saved', 10) is not None)
    px.close(); L.close()

    # --- two phones; the same phone again
    A = link('phone A'); phone_ready(A); A.call('txSet', TX_TUNE, 1); until(on, 3)
    try: link('phone B').close(); b = None
    except rc.Refused as e: b = e
    ck('a second phone is told the radio is in use, and the first one transmits on', b is not None and b.code == 'busy' and ptt() == 1, b)
    A2 = link('phone A'); t = until(off, 2)
    ck('the same phone connecting again (it lost the link): back to receive at once', t is not None and t < 0.6, t)
    ck('...and it is told why', A2.wait(lambda: A2.tx is not None and A2.tx[TXS_REFUSED] == TXR_LINK, 3), A2.tx and A2.tx[TXS_REFUSED])
    ck('...the radio keeps running for it', A2.wait(lambda: A2.radio[0] == 'running', 3), A2.radio)
    A.close(); A2.close(); heard('stopped, settings saved')

    # --- the server crashes while transmitting; the next start is in receive
    L = link('crash'); phone_ready(L); L.call('txSet', TX_TUNE, 1); a = until(on, 3)
    srv.kill(); srv.wait(); L.close()
    ck('the server killed (kill -9) during TUNE', a is not None)
    srv = server(); heard('the phone may transmit', 30)
    L = link('crash'); L.call('start')
    ok = L.wait(lambda: L.radio[0] == 'running' and L.tx is not None, 30)
    ck('...started again: in receive, Transmit enabled off, TUNE off', ok and L.tx[TX_ENABLED] == 0 and L.tx[TX_TUNE] == 0
       and stays(off, 1.5), L.tx and (L.tx[TX_ENABLED], L.tx[TX_TUNE], ptt()))
    L.close()
finally:
    for p in procs:
        try: p.send_signal(signal.SIGCONT); p.kill()
        except OSError: pass
    try:
        srv.stdin.write('quit\n'); srv.stdin.flush(); srv.wait(10)
    except Exception:
        srv.kill()
    sim.kill()
print(f'TXSAFE: {sum(res)}/{len(res)}' + (' passed' if all(res) else ''))
sys.exit(0 if all(res) else 1)
