"""Remote section 7b/7c on this PC: the phone's microphone and its PTT, by the network, on the radio simulator. A
phone played by tools/remote-client.py sends a 1 kHz tone in signed Opus packets that say PTT; droidhpsdr-server
keys from them, puts them through its jitter buffer into upstream's mic ring, and goes back to receive on the
release (after what's buffered has gone out) or 0.5 s after the packets stop. The truth for keying is the PTT bit the
simulator gets (its log); for the sound, the server's WDSP mic meter and its own count of packets and gaps. Run by
tools/host-test/run.sh (TESTS=voice picks it)."""
import importlib.util, math, os, random, re, shutil, socket, subprocess, sys, threading, time, queue
here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location('rc', os.path.join(here, '..', 'remote-client.py'))
rc = importlib.util.module_from_spec(spec); spec.loader.exec_module(rc)

TX_ENABLED, TX_MIC_LOCAL = 0, 10
TXS_ON_AIR, TXS_MIC, TXS_REFUSED = 48, 53, 57
USB = 1

S = sys.argv[1]
cfg, data = S + '/cfg', S + '/data'
shutil.rmtree(cfg, ignore_errors=True); shutil.rmtree(data, ignore_errors=True)
os.makedirs(cfg + '/droidhpsdr-server'); os.makedirs(data + '/droidhpsdr-server')
open(cfg + '/droidhpsdr-server/server.conf', 'w').write('radio_ip = 127.0.0.1\nport = 50100\nreceive_only = 0\n')
w = os.path.join(S, '..', '..', 'wdspWisdom01')
if os.path.exists(w): shutil.copy(w, data + '/droidhpsdr-server/')
env = dict(os.environ, XDG_CONFIG_HOME=cfg, XDG_DATA_HOME=data, DROIDHPSDR_TEST='1')
simlog = S + '/sim-voice.log'
sim = subprocess.Popen(['stdbuf', '-oL', S + '/hpsdrsim', '-hermeslite2'], stdin=subprocess.PIPE, stdout=open(simlog, 'w'),
                       stderr=subprocess.STDOUT, cwd=S)
time.sleep(1)
shown = subprocess.run([S + '/droidhpsdr-server', '--show-key'], env=env, capture_output=True, text=True).stdout
key = next(l for l in shown.splitlines() if l.startswith('pairing key:')).split(':', 1)[1].strip()
said = queue.Queue()
log = open(S + '/server-voice.log', 'w')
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
def ptt():
    v = 0
    for m in re.finditer(r'(?:^|\s)PTT= ([0-9a-f]{8})', open(simlog).read()): v = int(m.group(1), 16)
    return v
def ptt_ons(): return open(simlog).read().count(' PTT= 00000001')
def until(cond, t):
    t0 = time.time()
    while time.time() - t0 < t:
        if cond(): return time.time() - t0
        time.sleep(0.01)
    return None
on, off = (lambda: ptt() == 1), (lambda: ptt() == 0)
res = []
def ck(name, ok, info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ') + name + (f'   [{info}]' if info != '' else ''), flush=True)

enc = rc.opus_encoder()
phase = 0.0
def tone(level=0.3):
    """the next 20 ms of a 1 kHz tone"""
    global phase
    f = [level * math.sin(phase + 2 * math.pi * 1000 * i / 48000) for i in range(960)]
    phase += 2 * math.pi * 1000 * 960 / 48000
    return f

def talk(L, secs, release=True, jitter=0.0, loss=0.0, stop_check=None):
    """PTT held for secs, a packet every 20 ms (late by up to jitter s, some lost), then the release's 3 packets.
    stop_check: called every packet, returns True to stop sending at once (no release)."""
    t0 = time.time(); k = 0; out = []
    while time.time() - t0 < secs:
        p = L.mic_packet(True, enc(tone()))
        due = t0 + k * 0.02 + random.uniform(0, jitter)
        if random.random() >= loss: out.append((due, p))
        k += 1
        now = time.time()
        while out and out[0][0] <= now: L.send_mic(out.pop(0)[1])
        out.sort(key=lambda x: x[0])
        if stop_check and stop_check(): return k
        time.sleep(max(0, t0 + k * 0.02 - time.time()))
    for _, p in out: L.send_mic(p)
    if release:
        for i in range(3): L.send_mic(L.mic_packet(False, enc([0.0] * 960))); time.sleep(0.02)
    return k

played = [0, 0]   # the last over: ms into the buffer, ms played
def server_counts():
    l = heard('mic: back to receive', 5)
    m = l and re.search(r'\((.*)\); (\d+) packets, (\d+) rebuilt, (\d+) concealed, (\d+) gaps; (\d+) ms in, (\d+) ms played', l)
    if m: played[:] = [int(m.group(6)), int(m.group(7))]
    return (m.group(1), int(m.group(2)), int(m.group(3)), int(m.group(4)), int(m.group(5))) if m else (None, 0, 0, 0, 0)

try:
    ck('libopus for the test', enc is not None)
    heard('the phone may transmit', 30)
    L = rc.Link('127.0.0.1', key=key, name='voice phone', rows=False)
    L.call('start')
    ck('the radio runs', L.wait(lambda: L.radio[0] == 'running' and L.tx is not None, 30), L.radio)
    L.call('txSet', TX_ENABLED, 1); L.call('setFrequency', 14200000); L.call('setMode', USB)
    ck("the server's mic is the phone's (by the network)", L.wait(lambda: L.tx[TX_MIC_LOCAL] == 1, 5), L.tx[TX_MIC_LOCAL])
    # --- link 8: the HL2+ jack (Randal, 2026-12-19): packets with only the PTT key the radio, the radio's mic goes out
    L.call('txSet', TX_MIC_LOCAL, 0)
    ck("the phone can pick the HL2+ jack (link 8)", L.wait(lambda: L.tx[TX_MIC_LOCAL] == 0, 5), L.tx[TX_MIC_LOCAL])
    time.sleep(0.3)
    t0 = time.time(); kat = None
    while time.time() - t0 < 1.5:
        L.send_mic(L.mic_packet(True, b''))
        if kat is None and ptt() == 1: kat = time.time() - t0
        time.sleep(0.04)
    ck('...PTT-only packets key the radio', kat is not None and kat < 0.3, kat)
    ck('...the server says the HL2+ mic is the one on the air', heard('HL2+', 3) is not None)
    for i in range(3): L.send_mic(L.mic_packet(False, b'')); time.sleep(0.02)
    t_off = until(off, 2)
    ck('...and the release goes back to receive at once', t_off is not None and t_off < 0.4, t_off)
    server_counts()
    # a radio restart while connected keeps the jack (main.c try_start; code review)
    L.call('stop'); L.wait(lambda: L.radio[0] != 'running', 15); L.call('start')
    ck('...a radio restart keeps the HL2+ jack', L.wait(lambda: L.radio[0] == 'running', 30) and L.wait(lambda: L.tx[TX_MIC_LOCAL] == 0, 5),
       (L.radio[0], L.tx[TX_MIC_LOCAL]))
    L.call('txSet', TX_ENABLED, 1)
    L.call('txSet', TX_MIC_LOCAL, 1)
    ck("...and back to the phone's mic", L.wait(lambda: L.tx[TX_MIC_LOCAL] == 1, 5), L.tx[TX_MIC_LOCAL])
    time.sleep(0.5)

    # --- a clean over: keyed at once, the tone on the mic meter, the release after the buffer
    mics = []
    def watch():
        if L.tx: mics.append(L.tx[TXS_MIC])
        return False
    t0 = time.time(); first = [None]
    def keyed():
        if first[0] is None and ptt() == 1: first[0] = time.time() - t0
        return watch()
    talk(L, 3.0, stop_check=keyed)
    t_off = until(off, 2)
    ck('PTT in the mic packets keys the radio within 0.15 s', first[0] is not None and first[0] < 0.15, first[0])
    ck('the tone reaches the TX chain: the WDSP mic meter well above silence', mics and max(mics) > -30, f'{max(mics) if mics else None:.1f} dB')
    why, n, fec, plc, gaps = server_counts()
    ck('the release: back to receive after what was buffered went out (0.05-0.6 s)', why == 'released' and t_off is not None and 0.05 < t_off < 0.6, (why, t_off))
    ck('...every packet played, no gaps (a clean link)', n >= 150 and gaps == 0 and plc == 0, (n, fec, plc, gaps))
    ck('...all of it played, nothing thrown away at either end', played[0] >= 3000 and played[0] - played[1] < 25, played)
    time.sleep(0.5)

    # --- the first packets in a burst (they wait on the network, then come at once): none thrown away (code review)
    first = [L.mic_packet(True, enc(tone())) for i in range(4)]
    for p in first: L.send_mic(p)
    talk(L, 1.0); until(off, 2); why, n, *_ = server_counts()
    ck('the first 4 packets at once: all played', why == 'released' and played[0] >= 1060 and played[0] - played[1] < 25, (n, played))
    time.sleep(0.5)

    # --- a gap just before the release (the buffer empties, waits for more): the last 60 ms still played (code review)
    talk(L, 1.0, release=False); time.sleep(0.15)
    for i in range(3): L.send_mic(L.mic_packet(True, enc(tone()))); time.sleep(0.02)
    for i in range(3): L.send_mic(L.mic_packet(False, b'')); time.sleep(0.02)
    until(off, 2); why, n, fec, plc, gaps = server_counts()
    ck('a gap just before the release: the last packets still played', why == 'released' and played[0] - played[1] < 25, (n, gaps, played))
    time.sleep(0.5)

    # --- the packets stop without a release (the link gone): back to receive 0.5 s later
    talk(L, 1.5, release=False); t0 = time.time(); t = until(off, 2)
    why, *_ = server_counts()
    ck('the mic packets stop without a release: back to receive after 0.5 s', t is not None and 0.4 < t < 0.9 and why == 'no mic packets for 0.5 s', (t, why))
    time.sleep(0.5)

    # --- a link with jitter and loss: one over, no unkey before the release
    n0 = ptt_ons(); random.seed(7)
    talk(L, 4.0, jitter=0.06, loss=0.03); t = until(off, 2)
    why, n, fec, plc, gaps = server_counts()
    ck('60 ms jitter and 3 % lost: one over, ended by the release', ptt_ons() - n0 == 1 and why == 'released', (ptt_ons() - n0, why))
    ck('...lost packets rebuilt from the next one (FEC) or concealed', fec + plc > 0, (n, fec, plc, gaps))
    time.sleep(0.5)

    # --- pressed again before the last over had gone out: still one over
    n0 = ptt_ons()
    talk(L, 1.0)
    talk(L, 1.0); until(off, 2); server_counts()
    ck('released and pressed again at once: one over, not cut in between', ptt_ons() - n0 == 1, ptt_ons() - n0)
    time.sleep(0.5)

    # --- forged and replayed packets key nothing
    n0 = ptt_ons()
    old = [L.mic_packet(True, enc(tone()), seq=s) for s in range(1, 30)]   # numbers already used: replays
    for p in old: L.send_mic(p); time.sleep(0.02)
    bad = bytearray(L.mic_packet(True, enc(tone()))); bad[-1] ^= 1
    for i in range(20): L.send_mic(bytes(bad)); time.sleep(0.02)
    nokey = L.mic_packet(True, enc(tone())); nokey = nokey[:-16] + bytes(16)
    for i in range(20): L.send_mic(nokey); time.sleep(0.02)
    time.sleep(0.3)
    ck('replayed packets, a wrong signature, no signature: nothing keys', ptt_ons() == n0 and ptt() == 0, ptt_ons() - n0)

    # --- Transmit enabled off: the mic's PTT is refused like the screen's
    L.call('txSet', TX_ENABLED, 0); time.sleep(0.3); n0 = ptt_ons()
    talk(L, 1.0); time.sleep(0.4); server_counts()
    ck('Transmit enabled off: the mic PTT keys nothing, and the phone is told why', ptt_ons() == n0 and L.tx[TXS_REFUSED] == 1, L.tx[TXS_REFUSED])
    L.call('txSet', TX_ENABLED, 1); time.sleep(0.3)

    # --- section 6 behind it: the TCP link silent while mic packets still come
    L.quiet = True; t0 = time.time(); stop = [None]
    def cut():
        if stop[0] is None and ptt_ons() and ptt() == 0 and time.time() - t0 > 0.3: stop[0] = time.time() - t0
        return stop[0] is not None or time.time() - t0 > 3
    talk(L, 3.0, release=False, stop_check=cut); L.quiet = False
    ck("the phone's lines stop while its mic still comes: section 6's check ends it (about 1 s)", stop[0] is not None and stop[0] < 1.6, stop[0])
    time.sleep(1)

    # --- the phone goes (hangs up) mid-over
    talk(L, 0.5, release=False); L.close(); t = until(off, 2)
    ck('the phone hangs up mid-over: receive', t is not None and t < 0.5, t)
finally:
    try: srv.stdin.write('quit\n'); srv.stdin.flush(); srv.wait(10)
    except Exception: srv.kill()
    sim.kill()
print(f'VOICE: {sum(res)}/{len(res)}' + (' passed' if all(res) else ''))
sys.exit(0 if all(res) else 1)
