"""Remote section 8, the server's settings page (server/web.c, page.html), on this PC: droidhpsdr-server on
deskHPSDR's radio simulator, a phone played by tools/remote-client.py, the page's requests made by hand.
Only this computer may use the page (127.0.0.1, the Host header, the token); what it shows follows the radio and the
phone; STOP TRANSMIT takes the radio off the air (the simulator's PTT bit is the truth) and switches Transmit
enabled off. Run by tools/host-test/run.sh (TESTS=page picks it)."""
import http.client, importlib.util, json, os, re, shutil, socket, subprocess, sys, threading, time, queue
here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location('rc', os.path.join(here, '..', 'remote-client.py'))
rc = importlib.util.module_from_spec(spec); spec.loader.exec_module(rc)

TX_ENABLED, TX_TUNE = 0, 3
USB = 1
PAGE = 50101

S, OTHER = sys.argv[1], sys.argv[2]   # OTHER: this computer's address on the test network (not loopback)
cfg, data = S + '/cfg', S + '/data'
shutil.rmtree(cfg, ignore_errors=True); shutil.rmtree(data, ignore_errors=True)
os.makedirs(cfg + '/droidhpsdr-server'); os.makedirs(data + '/droidhpsdr-server')
open(cfg + '/droidhpsdr-server/server.conf', 'w').write(
    'radio_ip = 127.0.0.1\nport = 50100\nreceive_only = 0\ntx_time_limit = 90\nmax_drive = 40\n')
w = os.path.join(S, '..', '..', 'wdspWisdom01')
if os.path.exists(w): shutil.copy(w, data + '/droidhpsdr-server/')
env = dict(os.environ, XDG_CONFIG_HOME=cfg, XDG_DATA_HOME=data, DROIDHPSDR_TEST='1')

simlog = S + '/sim-page.log'
sim = subprocess.Popen(['stdbuf', '-oL', S + '/hpsdrsim', '-hermeslite2'], stdin=subprocess.PIPE, stdout=open(simlog, 'w'),
                       stderr=subprocess.STDOUT, cwd=S)
time.sleep(1)
shown = subprocess.run([S + '/droidhpsdr-server', '--show-key'], env=env, capture_output=True, text=True).stdout
key = next(l for l in shown.splitlines() if l.startswith('pairing key:')).split(':', 1)[1].strip()

said = queue.Queue()
log = open(S + '/server-page.log', 'w')
srv = subprocess.Popen([S + '/droidhpsdr-server'], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                       stderr=subprocess.STDOUT, text=True, cwd=S)
def rd():
    for l in srv.stdout:
        log.write(l); log.flush(); said.put(l.strip())
threading.Thread(target=rd, daemon=True).start()
def heard(words, t=15):
    end = time.time() + t
    while time.time() < end:
        try: l = said.get(timeout=max(.05, end - time.time()))
        except queue.Empty: break
        if words in l: return l
    return None

def sim_last(name):
    v = None
    for m in re.finditer(r'(?:^|\s)' + re.escape(name) + r'= ([0-9a-f]{8})', open(simlog).read()):
        v = int(m.group(1), 16)
    return v
def ptt(): return sim_last('PTT') or 0
def until(cond, t):
    t0 = time.time()
    while time.time() - t0 < t:
        if cond(): return time.time() - t0
        time.sleep(0.03)
    return None

res = []
def ck(name, ok, info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ') + name + (f'   [{info}]' if info != '' else ''), flush=True)

def req(method, path, host=f'127.0.0.1:{PAGE}', token=None, body=None, addr='127.0.0.1'):
    c = http.client.HTTPConnection(addr, PAGE, timeout=3)
    h = {'Host': host}
    if token: h['X-Token'] = token
    c.request(method, path, body=body, headers=h)
    r = c.getresponse()
    out = (r.status, dict((k.lower(), v) for k, v in r.getheaders()), r.read())
    c.close()
    return out
def state(): return json.loads(req('GET', '/state', token=tok)[2])

L = None
try:
    ck('the server says where its page is', heard(f'settings page: http://127.0.0.1:{PAGE}/', 30))

    # --- only this computer, only this page
    st, h, body = req('GET', '/')
    page = body.decode()
    m = re.search(r"const T='([0-9a-f]{32})'", page)
    tok = m and m.group(1)
    ck('the page: served, with this start\'s token in it', st == 200 and tok and '@TOKEN@' not in page, st)
    ck('...it can\'t be put in a frame on another page', "frame-ancestors 'none'" in h.get('content-security-policy', '')
       and h.get('x-frame-options') == 'DENY', h)
    ck('...also as localhost', req('GET', '/', host=f'localhost:{PAGE}')[0] == 200)
    ck('a name pointed at this computer (Host) is refused', req('GET', '/', host=f'evil.example:{PAGE}')[0] == 403)
    ck('the state without the token, or a wrong one: refused',
       req('GET', '/state')[0] == 403 and req('GET', '/state', token='0' * 32)[0] == 403)
    try:
        socket.create_connection((OTHER, PAGE), timeout=1).close(); reached = True
    except OSError:
        reached = False
    ck('not reachable from the network, only 127.0.0.1', not reached)

    s = state()
    ck('no phone: waiting, the settings from server.conf',
       s['phone'] is None and not s['running'] and s['receive_only'] == 0 and s['max_drive'] == 40
       and s['tx_time_limit'] == 90 and s['port'] == 50100 and s['key'] == key.replace(' ', ''),
       {k: s[k] for k in ('phone', 'running', 'receive_only', 'max_drive', 'tx_time_limit', 'port', 'key')})
    st, h, svg = req('GET', '/qr.svg?t=' + tok)
    ck('the pairing QR code', st == 200 and h.get('content-type') == 'image/svg+xml' and b'<svg' in svg, (st, svg[:60]))
    ck('...not without the token', req('GET', '/qr.svg?t=' + '0' * 32)[0] == 403)

    # --- a phone
    L = rc.Link('127.0.0.1', key=key, name='SM-S948U abc123', rows=False)
    L.call('start')
    L.wait(lambda: L.radio[0] == 'running' and L.status and L.status[0] == 1, 30)
    L.call('setFrequency', 14200000); L.call('setMode', USB)
    time.sleep(2.5)
    s = state()
    p = s['phone'] or {}
    ck('the phone: its model (not its id), home, since, a delay, a data rate',
       p.get('name') == 'SM-S948U' and p.get('tailscale') == 0 and re.match(r'\d\d:\d\d$', p.get('since', ''))
       and p.get('rtt_ms', -1) >= 0 and p.get('kbps', 0) > 0, p)
    ck('the radio: receiving on 14.200 USB', s['running'] and s['freq'] == 14200000 and s['mode'] == 'USB' and not s['on_air'],
       (s['running'], s['freq'], s['mode']))
    ck('the HL2: its address, the link good', s['hl2']['ip'] == '127.0.0.1' and s['hl2']['have'] and not s['hl2']['stall'], s['hl2'])
    ck('what happened: radio started, phone connected (home)',
       any('Radio started' in e for e in s['events']) and any('Phone connected (home)' in e for e in s['events']), s['events'])

    # --- STOP TRANSMIT
    L.call('txSet', TX_ENABLED, 1); L.call('txSet', TX_TUNE, 1)
    ck('TUNE from the phone: on the air', until(lambda: ptt() == 1, 3) is not None)
    time.sleep(1.2)
    s = state()
    ck('...the page says ON AIR with the time', s['on_air'] == 1 and s['tx_secs'] >= 1, (s['on_air'], s['tx_secs']))
    ck('STOP without the token: refused, still on the air',
       req('POST', '/do', body='stop')[0] == 403 and time.sleep(0.3) is None and ptt() == 1)
    t0 = time.time()
    st = req('POST', '/do', token=tok, body='stop')[0]
    a = until(lambda: ptt() == 0, 2)
    ck('STOP TRANSMIT: off the air', st == 200 and a is not None and a < 0.5, (st, a))
    s = state()
    ck('...Transmit enabled is off (the phone sees it too)', s['tx_enabled'] == 0 and
       L.wait(lambda: L.tx is not None and L.tx[TX_ENABLED] == 0, 2), s['tx_enabled'])
    time.sleep(0.3)
    s = state()
    ck('...what happened: STOP, then the over with its length',
       any('STOP TRANSMIT pressed on the air' in e for e in s['events']) and any(re.search(r'Over, \d+ s', e) for e in s['events']),
       s['events'][:4])
    L.call('txSet', TX_TUNE, 1)
    ck('...TUNE again stays off until the phone switches Transmit on', until(lambda: ptt() == 1, 1) is None)
    L.call('txSet', TX_TUNE, 0)

    L.close(); L = None
    time.sleep(1)
    s = state()
    ck('the phone gone: no phone, said in what happened', s['phone'] is None and any('Phone gone' in e for e in s['events']),
       s['events'][:3])
finally:
    if L: L.close()
    try:
        srv.stdin.write('quit\n'); srv.stdin.flush(); srv.wait(10)
    except Exception:
        srv.kill()
    sim.kill()
print(f'PAGE: {sum(res)}/{len(res)}' + (' passed' if all(res) else ''))
sys.exit(0 if all(res) else 1)
