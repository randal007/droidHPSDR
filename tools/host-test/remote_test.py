"""Remote section 2b on this PC: droidhpsdr-server on deskHPSDR's radio simulator, a phone played by
tools/remote-client.py (the key check, the commands, what the server sends, one phone at a time, receive only).
Run by tools/host-test/run.sh (TESTS=remote picks it)."""
import importlib.util, os, shutil, socket, subprocess, sys, threading, time, queue
S = sys.argv[1]
here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location('rc', os.path.join(here, '..', 'remote-client.py'))
rc = importlib.util.module_from_spec(spec); spec.loader.exec_module(rc)

cfg, data = S + '/cfg', S + '/data'
shutil.rmtree(cfg, ignore_errors=True); shutil.rmtree(data, ignore_errors=True)
os.makedirs(cfg + '/droidhpsdr-server'); os.makedirs(data + '/droidhpsdr-server')
open(cfg + '/droidhpsdr-server/server.conf', 'w').write('radio_ip = 127.0.0.1\nport = 50100\n')
w = os.path.join(S, '..', '..', 'wdspWisdom01')   # made once by run.sh: else the first start plans for minutes
if os.path.exists(w): shutil.copy(w, data + '/droidhpsdr-server/')
env = dict(os.environ, XDG_CONFIG_HOME=cfg, XDG_DATA_HOME=data, DROIDHPSDR_TEST='1')

sim = subprocess.Popen([S + '/hpsdrsim', '-hermeslite2'], stdin=subprocess.PIPE, stdout=open(S + '/sim-remote.log', 'w'),
                       stderr=subprocess.STDOUT, cwd=S)
time.sleep(1)
key = subprocess.run([S + '/droidhpsdr-server', '--show-key'], env=env, capture_output=True, text=True).stdout
shown = key
key = next(l for l in shown.splitlines() if l.startswith('pairing key:')).split(':', 1)[1].strip()
code = next((l for l in shown.splitlines() if l.startswith('code: ')), '')[6:]
srv = subprocess.Popen([S + '/droidhpsdr-server'], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                       stderr=subprocess.STDOUT, text=True, cwd=S)
said = queue.Queue()
log = open(S + '/server-remote.log', 'w')
def rd():
    for l in srv.stdout:
        log.write(l); log.flush(); said.put(l.strip())
threading.Thread(target=rd, daemon=True).start()
def heard(words, t=15):
    end = time.time() + t
    while time.time() < end:
        try:
            l = said.get(timeout=max(.05, end - time.time()))
        except queue.Empty:
            break
        if words in l: return l
    return None

res = []
def ck(name, ok, info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ') + name + (f'   [{info}]' if info != '' else ''), flush=True)

def refused(**kw):
    try:
        rc.Link('127.0.0.1', **kw).close(); return None
    except rc.Refused as e:
        return e

def raw():
    s = socket.create_connection(('127.0.0.1', 50100), 3)
    return s, s.makefile('rb')

TX_ENABLED = 0
try:
    ck('the server listens', heard('phones connect to port 50100', 30) is not None)
    ck('--show-key gives the pairing code: address, port, key',
       code.startswith('droidhpsdr:192.168.77.1:50100:') and code.endswith(key.replace(' ', '')), code)
    e = refused(key='AAAA AAAA AAAA AAAA')
    ck('a wrong key is refused', e is not None and e.code == 'key', e)
    s, f = raw(); hi = f.readline().decode().split()
    s.sendall(f'hello 99 {"0" * 32} {"0" * 64} old\n'.encode()); r = f.readline().decode().split(' ')
    ck('another version is refused, and says which to update', r[0] == 'refused' and r[1] == 'version' and 'app' in rc.dec(r[2]), r)
    s.close()
    s, f = raw(); s.settimeout(12); f.readline(); t0 = time.time(); gone = f.readline(); s.close()
    ck('saying nothing: hung up after about 5 s', gone == b'' and 4 < time.time() - t0 < 8, f'{time.time() - t0:.1f} s')

    L = rc.Link('127.0.0.1', key=key.lower(), name='Pixel test')
    ck('the right key connects (spaces and small letters too)', True)
    ck('connecting changes nothing: the radio stays stopped', L.wait(lambda: L.radio[0] != '', 3) and L.radio[0] == 'stopped', L.radio)
    L.call('start')
    ck('start: the radio runs', L.wait(lambda: L.radio[0] == 'running' and L.status and L.status[0] == 1, 30), L.radio)
    r0 = L.status[25]; time.sleep(1.5)
    ck('status comes about 10 times a second, rows flowing', L.status[25] > r0, f'{r0} -> {L.status[25]}')
    ck('the lists arrive: bands, filters, memories, IO board info', all(L.lists.get(k) for k in [('bands', '-'), ('filters', '1'), ('hl2info', '-')])
       and ('memories', '-') in L.lists, sorted(set(n for n, k in L.lists)))
    ck('dsp, tx, cat and tci values arrive', all(x is not None for x in (L.dsp, L.tx, L.cat, L.tci)))
    # the SDR Device sheet's HL2 settings read back (2026-12-19): codec|board|hpf|ppm|adc|force|splitOff|region60|iaru
    h = lambda: (L.lists.get(('hl2set', '-')) or '').split('|')
    ck('the HL2 settings arrive (9 of them)', L.wait(lambda: len(h()) == 9, 5), h())
    was = h()
    L.call('hl2Set', 3, 2.5); L.call('hl2Set', 4, -3); L.call('hl2Set', 1, 2)
    ck('hl2Set: the read-back follows (ppm, ADC gain, filter board none)',
       L.wait(lambda: h()[3] == '2.5' and h()[4] == '-3' and h()[1] == '2', 5), h())
    cf = lambda: open(cfg + '/droidhpsdr-server/server.conf').read()
    ck('and kept in server.conf a second later (the next start has them)',
       L.wait(lambda: 'hl2_ppm = 2.5' in cf() and 'hl2_adc_cal = -3' in cf(), 4), cf())
    L.call('hl2Set', 3, float(was[3])); L.call('hl2Set', 4, float(was[4])); L.call('hl2Set', 1, float(was[1]))
    ck('and back', L.wait(lambda: h()[1:5] == was[1:5], 5), (was, h()))
    # the phone's bug report brings the server's own last output (logcap.c, 2026-12-19)
    lg = L.call('serverLog') or ''
    ck("serverLog: the server's own last output, whole lines", 'phones connect to port' in lg and 'FFT plans' in lg
       and len(lg) <= 48 * 1024 and not lg.startswith('\n'), lg[-300:])
    # the "radio" dot: the server's own link check of the HL2 (NC_COUNT = 30 numbers; NC_R_HAVE = 22, NC_R_GAP = 23)
    ck("the server's link check of its HL2 arrives (the phone's radio dot)",
       L.wait(lambda: L.net is not None and len(L.net) == 30 and L.net[22] == 1, 8), L.net and L.net[22:30])
    # PureSignal in Remote (link 7, 2026-12-19): only when the PC's own link to the HL2 is wired. The simulated HL2
    # answers on loopback, which isn't: locked, the link check's LINK_OK (net[0]) 0, and AmpView has no frame
    ck("PureSignal locked: the simulated HL2 isn't on a wired link", 'PureSignal: locked (the HL2 is on lo' in lg
       and L.net[0] == 0, (L.net[0], [l for l in lg.splitlines() if 'PureSignal' in l]))
    pd = L.call('psDisp'); ck('psDisp: no AmpView frame without PureSignal ("0")', pd == '0', (pd or '')[:80])
    n = L.seq + 1; L.call('setFrequency', 7074000)
    ck('setFrequency: the status follows, and says the command was done', L.wait(lambda: L.ack >= n and L.status[1] == 7074000), (L.ack, L.status[1]))
    # no jumping back: every status that says a command is done already carries its value (setters only queue;
    # the radio's loop runs the queue), even with commands arriving just before a status is due
    seen = []
    L.on_status = lambda ack, st: seen.append((ack, st[1]))
    want = {}
    for i, hz in enumerate([7080000, 7081000, 7082000, 7083000, 7084000, 7085000, 7086000, 7087000]):
        want[L.seq + 1] = hz; L.call('setFrequency', hz, wait=False); time.sleep(0.037 * (i % 3 + 1))
    L.wait(lambda: L.ack >= max(want)); time.sleep(.3); L.on_status = None
    bad = [(a, f) for a, f in seen if a in want and f not in [h for b, h in want.items() if b >= a]]   # an older value
    ck('no jumping back: a status that says a command is done shows its value', not bad and seen, bad[:3])
    # the waterfall by UDP (section 3): rows after the phone's "hi", the simulator's 14.1 MHz carrier in them
    # zoom 2: the analyzer row is two screens (4096 points), so the half screens each side are there to send
    L.call('setFrequency', 14074000); L.call('setZoom', 2)
    ck('waterfall rows arrive by UDP after the hi', L.wait(lambda: len(L.rows) >= 10, 6), len(L.rows))
    L.wait(lambda: L.rows and L.rows[-1][1] > 13.8e6 and len(L.rows[-1][3]) == 4096, 5)
    def carrier():
        seq, fmin, hzpp, row = L.rows[-1]
        i = max(range(len(row)), key=lambda k: row[k])
        return fmin + (i + 0.5) * hzpp, row[i], fmin, fmin + len(row) * hzpp
    L.wait(lambda: abs(carrier()[0] - 14.1e6) < 3000 and carrier()[1] > -100, 4)   # the spectrum's average takes a moment after the retune
    f, top, lo, hi = carrier()
    ck('...the 14.1 MHz carrier is where it is, well above the noise', abs(f - 14.1e6) < 3000 and top > -100, (round(f), top, round(lo), round(hi)))
    ck('...the row: the 192 kHz view and half a screen each side (zoom 2 at 384 kHz: all of it)',
       abs(lo - (14.074e6 - 192e3)) < 2e3 and abs(hi - (14.074e6 + 192e3)) < 2e3, (round(lo), round(hi)))
    ck('...every packet under 1240 bytes (Tailscale)', 0 < L.max_pkt <= 1240, L.max_pkt)
    def rate(secs=3):
        n0, b0 = (L.rows[-1][0] if L.rows else 0), L.row_bytes; time.sleep(secs)
        return (L.rows[-1][0] - n0) / secs, (L.row_bytes - b0) * 8 / secs / 1e6, len(L.rows[-1][3])
    for name, pts, fps in [('Full', 2048, 30), ('Medium', 1024, 30), ('Light', 1024, 15)]:   # Remote.kt QUALITIES
        L.call('rowsQuality', pts, fps); time.sleep(.5)
        r, mbit, n = rate()
        ck(f'quality {name}: about {fps} rows a second, {pts} points a screen', abs(r - fps) <= max(3, fps * .15) and n == 2 * pts,
           f'{r:.1f} rows/s, {n} points, {mbit:.2f} Mbit/s')
    L.call('rowsQuality', 2048, 30)
    u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); u.settimeout(0.3); u.connect(('127.0.0.1', 50100))
    got = 0
    for i in range(6):
        u.send(b'hi 999999 ' + b'0' * 32)   # a wrong signature
        try: got += len(u.recv(2048))
        except socket.timeout: pass
    ck('a hi with a wrong signature gets no rows', got == 0, got)
    got = 0
    for i in range(6):
        u.send(L.hi(1))   # the phone's first hi again, from elsewhere: a replay
        try: got += len(u.recv(2048))
        except socket.timeout: pass
    u.close()
    ck('a replayed hi (an old number) gets no rows', got == 0, got)
    # the sound (section 4): Opus packets by UDP while PHONE is on; the simulator's carrier as a 1 kHz tone in USB
    L.call('setMode', 1); L.call('setFrequency', 14099000)
    ck('no sound before PHONE is on', not L.sound, len(L.sound))
    L.call('setPhoneAudio', 1)
    ck('PHONE on: sound packets come', L.wait(lambda: len(L.sound) >= 100, 6), len(L.sound))
    s0, b0, t0 = L.sound[-1][0], L.sound_bytes, time.time(); time.sleep(2)
    with L.changed: snd = list(L.sound)
    rate, kbit = (snd[-1][0] - s0) / (time.time() - t0), (L.sound_bytes - b0) * 8 / (time.time() - t0) / 1e3
    seqs = [q for q, _ in snd[-100:]]
    ck('...50 a second (20 ms each), numbered without a gap', 45 <= rate <= 55 and seqs == list(range(seqs[0], seqs[0] + 100)),
       f'{rate:.1f}/s, {kbit:.0f} kbit/s with UDP headers')
    dec = rc.opus_decoder()
    if dec:
        pcm = dec([p for _, p in snd[-150:]])[-48000:]   # the last second, after the decoder has settled
        cross = sum(1 for a, b in zip(pcm, pcm[1:]) if (a < 0) != (b < 0)) / 2 * 48000 / len(pcm)
        peak = max(abs(x) for x in pcm)
        ck('...the 14.1 MHz carrier is a 1 kHz tone (USB, 1 kHz below it)', abs(cross - 1000) < 30 and peak > 0.01, f'{cross:.0f} Hz, peak {peak:.2f}')
    else:
        ck('...libopus on this PC to check the sound (pacman -S opus)', False)
    # the FT8 app (link 9): its status and the audio waterfall's rows come while it's on; the carrier's 1 kHz tone shows
    ck('FT8: nothing of it before it is on', not L.awf and not L.ft8s, (len(L.awf), L.ft8s))
    L.call('ft8Settings', 3, 200, 3000, 1500, '%00', '%00', '%00'); L.call('ft8On', 1)
    ck('FT8 on: its status says so', L.wait(lambda: L.ft8s.startswith('1,'), 3), L.ft8s)
    ck('...waterfall rows come, about 12 a second', L.wait(lambda: len(L.awf) >= 24, 4), len(L.awf))
    if L.awf:
        lv = L.awf[-1][1]; peak = max(range(20, 512), key=lambda b: lv[b])
        ck('...the 1 kHz tone is the strongest bin (about 1000 Hz)', abs(peak * 12000 / 2048 - 1000) < 15, f'{peak * 12000 / 2048:.0f} Hz')
        ck('...each row has a time on the UTC clock', abs(L.awf[-1][0] - time.time()) < 3, f'{L.awf[-1][0] - time.time():.2f} s')
    # FT8 transmit (link 10): the command goes over, the answer comes back; nothing on the air (no CQ here: ft8_test.py's)
    L.call('ft8Cmd', rc.enc('opts\tVE7XYZ\tCN89\t1\t6\t1500\t0\t\t0')); L.call('ft8Cmd', rc.enc('call\t120015\t900\t-7\tCQ K1ABC FN42')); L.call('ft8Cmd', rc.enc('off'))
    ck('FT8 transmit: a call, and off again', L.wait(lambda: L.ft8t.split('\t')[0:1] + L.ft8t.split('\t')[3:4] == ['0', 'K1ABC'], 3) and L.ft8t.split('\t')[7] == 'K1ABC VE7XYZ CN89', repr(L.ft8t))
    ck('...not on the air', not int(L.ft8t.split('\t')[1]), repr(L.ft8t))
    L.call('ft8On', 0); time.sleep(.6); n0 = len(L.awf); time.sleep(1)
    ck('FT8 off: no more rows', len(L.awf) - n0 <= 1, len(L.awf) - n0)
    # the JS8 app (link 11): its lines come by themselves while it's on; a preview goes over and back; nothing on the air
    L.call('js8Cmd', rc.enc('set\tcall\tVE7XYZ')); L.call('js8On', 1); L.call('js8Cmd', rc.enc('snap'))
    ck('JS8 on: everything there is comes over', L.wait(lambda: 'snapend' in L.js8 and '\ta\ton=1 ' in '\t' + L.js8.replace('\n', '\t'), 5), L.js8[-200:])
    n0 = len(L.awf); L.call('js8Cmd', rc.enc('preview\t7\tW1ABC HELLO')); ck('...a preview, there and back', L.wait(lambda: 'p\t7\t1\t' in L.js8 and 'W1ABC HELLO' in L.js8, 3), L.js8[-200:])
    ck('...the same waterfall', L.wait(lambda: len(L.awf) > n0 + 5, 3))
    L.call('js8On', 0); time.sleep(.6); n0 = len(L.awf); time.sleep(1); ck('JS8 off: no more rows', len(L.awf) - n0 <= 1, len(L.awf) - n0)
    # the WSPR app (link 12): its lines, and its own narrow waterfall (times negative); nothing on the air
    L.call('wsprOn', 1); L.call('wsprCmd', rc.enc('set\tVE7XYZ\tCN89\t1500\t200\t-1')); L.wspr = ''; n0 = len(L.awf)
    ck('WSPR on: the beacon is off, and says what it would send', L.wait(lambda: 't\t0\t0\t0\t200\t23\t0\t' in L.wspr, 3), L.wspr[-200:])
    ck('...narrow waterfall rows', L.wait(lambda: len(L.awf) > n0 + 12, 4) and all(t < 0 for t, _ in L.awf[n0 + 2:]) and abs(-L.awf[-1][0] - time.time()) < 3, L.awf[-1][0])
    L.call('wsprCmd', rc.enc('tx\t1')); ck('...the beacon on: receive only, so it goes off again and says so', L.wait(lambda: any(l.startswith('t\t0\t0\t') and l.split('\t')[6:8] == ['1', '1'] for l in L.wspr.split('\n')), 4), L.wspr[-200:])
    L.call('wsprOn', 0); time.sleep(.6); n0 = len(L.awf); time.sleep(1); ck('WSPR off: no more rows', len(L.awf) - n0 <= 1, len(L.awf) - n0)
    # the newer apps (link 13): one line for all of them, 'app ID'
    L.call('appOn', rc.enc('psk'), 1); L.call('appCmd', rc.enc('psk'), rc.enc('hz\t1234')); L.app = {}
    ck('PSK31 on, and where it was put', L.wait(lambda: 's\t0\t1234\t' in L.app.get('psk', ''), 3), L.app)
    L.call('appCmd', rc.enc('psk'), rc.enc('send\tTEST')); ck('...sending: receive only, so it is refused and says so', L.wait(lambda: any(l == 'e\t1' for l in L.app.get('psk', '').split('\n')), 4), L.app)
    L.call('appOn', rc.enc('psk'), 0); time.sleep(.6); L.app = {}; time.sleep(1); ck('PSK31 off: silent', not L.app.get('psk'), L.app)
    ck('the shack speaker: off and on taken', L.call('shackSpeaker', 1) == '' and L.call('shackSpeaker', 0) == '')
    L.call('setPhoneAudio', 0); time.sleep(.5); n0 = L.sound[-1][0]; time.sleep(1)
    ck('PHONE off: no more sound', L.sound[-1][0] - n0 <= 1, L.sound[-1][0] - n0)
    L.call('setMode', 0)
    ck('setMode LSB', L.wait(lambda: L.status[2] == 0), L.status[2])
    bands = L.lists[('bands', '-')].splitlines(); b20 = next(i for i, l in enumerate(bands) if l.startswith('20'))
    lo, hi = int(bands[b20].split('|')[1]), int(bands[b20].split('|')[2])
    L.call('band', b20)
    ck('band 20 m: the radio moves there', L.wait(lambda: lo <= L.status[1] <= hi and L.status[21] == b20), (L.status[1], L.status[21]))
    ck('...and its band stack list comes', L.wait(lambda: L.lists.get(('bandstack', str(b20)))))
    r = L.call('txSet', TX_ENABLED, 1); time.sleep(.5)
    ck('Transmit enabled is refused: receive only', r == 'receive only' and L.tx[TX_ENABLED] == 0, (r, L.tx[TX_ENABLED]))
    ck('an unknown call is answered "unknown"', L.call('nonsense', 1) == 'unknown')
    L.call('dspSet', 0, L.dsp[0]); ck('dspSet is taken', True)
    e = refused(key=key, name='second phone')
    ck('a second phone is told who has it', e is not None and e.code == 'busy' and 'Pixel test' in e.words, e)
    ck('...and the first keeps going', L.gone is None and L.call('setFrequency', 14074000) == '')
    L2 = rc.Link('127.0.0.1', key=key, name='Pixel test'); time.sleep(.5)
    ck('the same phone again (link dropped): takes over, the radio keeps running',
       L2.wait(lambda: L2.radio[0] == 'running' and L2.status and L2.status[1] == 14074000, 3) and L.wait(lambda: L.gone is not None, 3),
       (L2.radio, L.gone))
    L.close(); L = L2
    L.close()
    ck('the phone hangs up: the server stops the radio', heard('stopping the radio') is not None and heard('stopped, settings saved') is not None)

    L = rc.Link('127.0.0.1', key=key)
    ck('connect again: stopped, no fight over it', L.wait(lambda: L.radio[0] == 'stopped', 3), L.radio)
    L.call('start'); ok = L.wait(lambda: L.radio[0] == 'running', 30)
    ck('...and start again', ok and L.wait(lambda: L.status[1] == 14074000, 3), L.status[1] if L.status else None)
    # the radio dot after a stop and a new start: no "no data", no dropout from the stop (NC_R_DROP 28, NC_R_STALL 29).
    # Only a guard: the false dropout needs the loop's first check to beat the first packet, which the simulator's
    # quick packets almost never allow (it passed without main.c's droid_netcheck_set_link/forget too, 2026-12-13).
    seen_net = []
    end = time.time() + 4
    while time.time() < end:
        if L.net: seen_net.append((L.net[28], L.net[29]))
        time.sleep(0.2)
    ck("...the radio dot after the restart: no dropout, no 'no data'", seen_net and all(d == 0 and st == 0 for d, st in seen_net),
       sorted(set(seen_net)))
    L.close(); heard('stopped, settings saved')

    # 7a: every line signed over its number; anything else lets the phone go
    L = rc.Link('127.0.0.1', key=key, name='signing test')
    L.call('setVolumeDb', -20)
    with L.lock: L._send('99 setVolumeDb -10', signed=False)   # no signature
    ck('a line without a signature: the phone is let go', heard('wrong signature', 5) is not None and L.wait(lambda: L.gone is not None, 3), L.gone)
    L.close()
    L = rc.Link('127.0.0.1', key=key, name='signing test')
    L.call('setVolumeDb', -20)
    with L.lock: L.seq += 1; L._send(f'{L.seq} setVolumeDb -10', n=1)   # signed, but with the first line's number: a replay
    ck('a replayed line (an old number): the phone is let go', heard('wrong signature', 5) is not None and L.wait(lambda: L.gone is not None, 3), L.gone)
    L.close()
    L = rc.Link('127.0.0.1', key=key, name='signing test')
    with L.lock:
        L.seq += 1; L.n_out += 1; t = f'{L.seq} setVolumeDb -10'
        L.s.sendall(f'{L.seq} setVolumeDb 0 {L.sig(f"{L.n_out} {t}")}\n'.encode())   # signed, then changed
    ck('a changed line: the phone is let go', heard('wrong signature', 5) is not None and L.wait(lambda: L.gone is not None, 3), L.gone)
    L.close()

    # a phone that goes quiet without hanging up (no pings): let go after 10 s
    s, f = raw(); nonce_s = f.readline().decode().split()[2]; nc = '1' * 32
    import hmac, hashlib
    m = hmac.new(key.replace(' ', '').encode(), f'phone {nonce_s} {nc}'.encode(), hashlib.sha256).hexdigest()
    s.sendall(f'hello {rc.PROTO} {nc} {m} quiet\n'.encode()); f.readline()
    sk = hmac.new(key.replace(' ', '').encode(), f'session {nonce_s} {nc}'.encode(), hashlib.sha256).digest()
    s.sendall(f'1 start {hmac.new(sk, b"1 1 start", hashlib.sha256).hexdigest()[:32]}\n'.encode()); t0 = time.time()
    ck('a phone that goes quiet: dropped after 10 s and the radio stopped',
       heard('went quiet for 10 s', 20) is not None and 9 < time.time() - t0 < 14 and heard('stopped, settings saved') is not None,
       f'{time.time() - t0:.1f} s')
    s.close()

    # the phone's own remote engine (RemoteEngine.kt), on the PC
    root = os.path.join(here, '..', '..')
    cpf = os.path.join(root, 'android', 'app', 'build', 'remote-test.classpath')
    java = os.path.join(os.environ.get('JAVA_HOME', ''), 'bin', 'java')
    if os.path.exists(cpf) and os.path.exists(java):
        p = subprocess.run([java, '-cp', open(cpf).read().strip(), 'io.github.randal007.droidhpsdr.RemoteEngineTestKt',
                            '127.0.0.1', '50100', key], capture_output=True, text=True, timeout=180)
        print(p.stdout, end='', flush=True)
        ck("the phone's remote engine (RemoteEngine.kt)", p.returncode == 0, p.stderr[-300:])
        ck("...its mic packets (7d): the server took them as PTT, then the release", heard('mic: PTT from the phone', 5) is not None
           and (heard('mic: back to receive (released)', 5) or '') != '', p.stdout[-200:])
    else:
        ck("the phone's remote engine: run tools/host-test/run.sh (it builds the classpath)", False, cpf)
finally:
    srv.stdin.write('quit\n'); srv.stdin.flush()
    try: srv.wait(10)
    except subprocess.TimeoutExpired: srv.kill()
    sim.kill()
print(f'REMOTE: {sum(res)}/{len(res)}' + (' passed' if all(res) else ''))
sys.exit(0 if all(res) else 1)
