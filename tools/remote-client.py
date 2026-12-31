#!/usr/bin/env python3
"""A test client for droidhpsdr-server (remote section 2b, docs/REMOTE-PLAN.md): it connects the way the
phone does (server/link.c describes the messages), shows what the radio does, and sends the Engine's calls.

    tools/remote-client.py HOST [--port 50100] --key "ABCD EFGH IJKL MNOP"

Then type calls, one per line, as Engine.kt names them: start, stop, setFrequency 7074000, setMode 1,
band 5, ... ("lists" shows the lists, "quit" ends). The key: droidhpsdr-server --show-key.
Also used as a module by tools/host-test/remote_test.py."""
import base64, hashlib, hmac, os, queue, socket, struct, sys, threading, time, zlib

PROTO = 23
MODES = ['LSB', 'USB', 'DSB', 'CWL', 'CWU', 'FMN', 'AM', 'DIGU', 'SPEC', 'DIGL', 'SAM', 'DRM']


def enc(s):
    return ''.join(c if 0x20 < ord(c) < 0x7f and c != '%' else ''.join('%%%02X' % b for b in c.encode()) for c in s)


def dec(s):
    out, i, b = bytearray(), 0, s.encode()
    while i < len(b):
        if b[i] == 0x25 and i + 3 <= len(b):
            out.append(int(b[i + 1:i + 3], 16)); i += 3
        else:
            out.append(b[i]); i += 1
    return out.decode(errors='replace')


class Refused(Exception):
    def __init__(self, code, words):
        super().__init__(f'{code}: {words}')
        self.code, self.words = code, words


class Link:
    def __init__(self, host, port=50100, key='', name='test client', timeout=5, rows=True):
        self.key = key.replace(' ', '').upper().encode()
        self.host, self.port, self.want_rows = host, port, rows
        self.rows, self.row_bytes, self.udp, self.token, self.max_pkt = [], 0, None, None, 0   # rows: (seq, fmin, hzpp, [dBm]), newest last
        self.tx_rows = []      # the TX spectrum while transmitting ('T'): (seq, fmin, hzpp, [relative dB]), newest last
        self.sound = []        # (seq, opus bytes) of the sound packets (server/audio_net.c), newest last
        self.sound_bytes = 0
        self.s = socket.create_connection((host, port), timeout)
        self.f = self.s.makefile('rb')
        hi = self._line().split()
        if len(hi) != 3 or hi[0] != 'droidhpsdr':
            raise Refused('bad', 'not a droidhpsdr-server: ' + ' '.join(hi))
        nonce_s, nonce_c = hi[2], os.urandom(16).hex()
        self._send(f'hello {PROTO} {nonce_c} {self._mac("phone", nonce_s, nonce_c)} {enc(name)}', signed=False)
        w = self._line().split()
        if w and w[0] == 'refused':
            raise Refused(w[1] if len(w) > 1 else '?', dec(w[2]) if len(w) > 2 else '')
        if len(w) < 2 or w[0] != 'welcome' or not hmac.compare_digest(w[1], self._mac('server', nonce_c, nonce_s)):
            raise Refused('fake', "the server doesn't know the key: not ours")
        self.s.settimeout(None)
        # 7a: the session key; every line from here on is signed over its number (server/link.c)
        self.session = hmac.new(self.key, f'session {nonce_s} {nonce_c}'.encode(), hashlib.sha256).digest()
        self.n_out, self.hi_n, self.mic_n, self.mic_sock = 0, 0, 0, None
        self.seq, self.lock = 0, threading.Lock()
        self.status, self.ack, self.radio, self.lists, self.done = [], 0, ('', ''), {}, {}
        self.on_status = None   # tests: called with (ack, status) for every status line
        self.dsp = self.tx = self.cat = self.tci = self.net = None
        self.spots, self.gone, self.changed = '', None, threading.Condition()
        self.js8 = ''
        self.wspr = ''
        self.app = {}   # link 13: the newer apps' lines, by their id
        self.ft8, self.ft8s, self.ft8t, self.awf = '', '', '', []   # the FT8 app (link 9): decodes, status, waterfall rows (time, levels)
        threading.Thread(target=self._reader, daemon=True).start()
        threading.Thread(target=self._pinger, daemon=True).start()

    def _mac(self, what, a, b):
        return hmac.new(self.key, f'{what} {a} {b}'.encode(), hashlib.sha256).hexdigest()

    def _line(self):
        l = self.f.readline()
        if not l:
            raise ConnectionError('the server hung up')
        return l.decode().rstrip('\r\n')

    def sig(self, msg):
        return hmac.new(self.session, msg.encode(), hashlib.sha256).hexdigest()[:32]

    def _send(self, t, signed=True, n=None):
        """one line; after welcome signed over its number (n: a test's own number, to try a replay)"""
        if signed and hasattr(self, 'session'):
            if n is None: self.n_out += 1; n = self.n_out
            t = f'{t} {self.sig(f"{n} {t}")}'
        self.s.sendall((t + '\n').encode())

    def _reader(self):
        try:
            while True:
                w = self._line().split(' ')
                k = w[0]
                with self.changed:
                    if k == 'status':
                        self.ack, self.status = int(w[1]), [float(x) for x in w[2:]]
                        if self.on_status: self.on_status(self.ack, self.status)
                    elif k == 'radio': self.radio = (w[1], dec(w[2]) if len(w) > 2 else '')
                    elif k == 'list': self.lists[(w[1], w[2])] = dec(w[3]) if len(w) > 3 else ''
                    elif k == 'done': self.done[int(w[1])] = dec(w[2]) if len(w) > 2 else ''
                    elif k in ('dsp', 'tx', 'cat', 'tci', 'net'): setattr(self, k, [float(x) for x in w[1:]])
                    elif k == 'spots': self.spots += dec(w[1])
                    elif k == 'ft8': self.ft8 += dec(w[1])
                    elif k == 'js8': self.js8 += dec(w[1]) + '\n'   # link 11: the JS8 app's events
                    elif k == 'wspr': self.wspr += dec(w[1]) + '\n'   # link 12: the WSPR app's
                    elif k == 'app': self.app[w[1]] = self.app.get(w[1], '') + dec(w[2]) + '\n'
                    elif k == 'ft8s': self.ft8s = w[1]
                    elif k == 'ft8t': self.ft8t = dec(w[1])   # link 10: the FT8 transmitter
                    elif k == 'awf':
                        b = base64.b64decode(w[1])
                        for o in range(0, len(b) - 519, 520): self.awf.append((struct.unpack('<d', b[o:o + 8])[0], b[o + 8:o + 520]))
                    elif k == 'udp' and self.want_rows and self.udp is None:
                        self.udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
                        self.udp.connect((self.host, self.port))
                        self.udp.settimeout(0.5)
                        threading.Thread(target=self._rows, daemon=True).start()
                    self.changed.notify_all()
        except Exception as e:
            with self.changed:
                self.gone = str(e); self.changed.notify_all()

    def mic_packet(self, ptt, opus, seq=None):
        """7b: the phone's mic packet (server/mic_net.h): 'M', 1, flags (PTT), seq, one Opus frame, signed"""
        if seq is None: self.mic_n += 1; seq = self.mic_n
        p = b'M\x01' + bytes([1 if ptt else 0]) + struct.pack('<I', seq & 0xffffffff) + opus
        return p + hmac.new(self.session, p, hashlib.sha256).digest()[:16]

    def send_mic(self, pkt):
        if self.mic_sock is None:
            self.mic_sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); self.mic_sock.connect((self.host, self.port))
        self.mic_sock.send(pkt)

    def key_packet(self, ptt, key, now_us, ev_n, events, seq=None, overs=0):
        """9 B: the CW key's packet (server/key_net.h); events: (time us, is PTT, down), newest first, the newest is number ev_n"""
        if seq is None: self.key_n = getattr(self, 'key_n', 0) + 1; seq = self.key_n
        p = b'K\x01' + bytes([(1 if ptt else 0) | (2 if key else 0) | (overs & 63) << 2]) + struct.pack('<IQIB', seq, now_us, ev_n, len(events))
        for t, is_ptt, down in events: p += struct.pack('<IB', now_us - t, (1 if down else 0) | (2 if is_ptt else 0))
        return p + hmac.new(self.session, p, hashlib.sha256).digest()[:16]

    def hi(self, n=None):
        """the UDP hi, signed over its number (counting up; n: a test's own, to try a replay)"""
        if n is None: self.hi_n += 1; n = self.hi_n
        return f'hi {n} {self.sig(f"hi {n}")}'.encode()

    def _rows(self):
        """the waterfall by UDP (server/rows.c): signed 'hi <n> <sig>' every 2 s, rows put back together"""
        parts, hi_at = {b'R': {}, b'T': {}}, 0
        while self.gone is None:
            if time.time() - hi_at >= 2:
                try: self.udp.send(self.hi())
                except OSError: pass
                hi_at = time.time()
            try: p = self.udp.recv(2048)
            except (socket.timeout, OSError): continue
            if len(p) > 6 and p[0:1] == b'A' and p[1] == 1:
                with self.changed:
                    self.sound.append((struct.unpack_from('<I', p, 2)[0], p[6:])); self.sound = self.sound[-500:]
                    self.sound_bytes += len(p) + 28
                continue
            if len(p) < 30 or p[0:1] not in parts or p[1] != 1: continue
            kind = p[0:1]
            seq, part, nparts, first, n, width = struct.unpack_from('<IBBHHH', p, 2)
            fmin, hzpp = struct.unpack_from('<dd', p, 14)
            raw = zlib.decompress(p[30:])
            vals, b = [], 0
            for i, d in enumerate(raw):
                b = d if i == 0 else (b + d) & 255
                vals.append(b - 200.0)
            self.row_bytes += len(p) + 28
            self.max_pkt = max(self.max_pkt, len(p))
            kp = parts[kind]
            got = kp.setdefault(seq, {})
            got[first] = vals
            if len(got) == nparts:
                row = [v for k in sorted(got) for v in got[k]]
                del kp[seq]
                with self.changed:
                    if kind == b'R': self.rows.append((seq, fmin, hzpp, row)); self.rows = self.rows[-50:]
                    else: self.tx_rows.append((seq, fmin, hzpp, row)); self.tx_rows = self.tx_rows[-50:]
                    self.changed.notify_all()
            for old in [s for s in kp if s < seq - 4]: del kp[old]

    def _pinger(self):
        """'ping' every 2 s, and 'here' every 250 ms as the phone does (section 6: transmit ends after a second
        without a line); self.quiet = True stops both, as a frozen phone or a dead link would"""
        n = 0
        while self.gone is None:
            time.sleep(0.25); n += 1
            if getattr(self, 'quiet', False): continue
            try:
                with self.lock: self._send('ping' if n % 8 == 0 else 'here')
            except OSError: return

    def call(self, name, *args, wait=5):
        """sends one Engine call; returns what 'done' carried ('' mostly)"""
        with self.lock:
            self.seq += 1; n = self.seq
            self._send(' '.join([str(n), name] + [str(a) for a in args]))
        if not wait: return None
        return self.wait(lambda: n in self.done, wait) and self.done.pop(n)

    def wait(self, cond, t=5):
        end = time.time() + t
        with self.changed:
            while not cond():
                if self.gone is not None or time.time() > end: return False
                self.changed.wait(end - time.time())
        return True

    def close(self):
        try: self.s.shutdown(socket.SHUT_RDWR)   # the reader's file holds the socket open otherwise
        except OSError: pass
        self.s.close()


def main():
    a = sys.argv[1:]
    if not a or '--key' not in a:
        print(__doc__); sys.exit(2)
    host, port = a[0], int(a[a.index('--port') + 1]) if '--port' in a else 50100
    try:
        L = Link(host, port, a[a.index('--key') + 1])
    except Refused as e:
        print('refused:', e); sys.exit(1)
    print('connected. Type calls (start, setFrequency 7074000, band 5, lists, quit).')
    def show():
        last = None
        while L.gone is None:
            s = L.status
            if s:
                t = f'{L.radio[0]} {L.radio[1]} | {s[1] / 1e6:.6f} MHz {MODES[int(s[2])] if 0 <= s[2] < 12 else "?"} ' \
                    f'S {s[6]:.0f} dBm, band {int(s[21])}, rows {int(s[25])}'
                if t != last: print(t, flush=True); last = t
            time.sleep(1)
        print('gone:', L.gone)
    threading.Thread(target=show, daemon=True).start()
    for line in sys.stdin:
        w = line.split()
        if not w: continue
        if w[0] == 'quit': break
        if w[0] == 'lists':
            for (n, k), v in sorted(L.lists.items()): print(f'{n} {k}: {v[:120]!r}')
            continue
        r = L.call(*w)
        print('done' + (f': {r}' if r else '') if r is not False else 'no answer')
    L.close()


if __name__ == '__main__':
    main()


def opus_decoder():
    """the PC's libopus through ctypes: a function from a list of Opus packets to 48 kHz mono floats (None if no libopus)"""
    import ctypes
    try: lib = ctypes.CDLL('libopus.so.0')
    except OSError: return None
    lib.opus_decoder_create.restype = ctypes.c_void_p
    lib.opus_decoder_create.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.POINTER(ctypes.c_int)]
    lib.opus_decode_float.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int32, ctypes.POINTER(ctypes.c_float), ctypes.c_int, ctypes.c_int]
    err = ctypes.c_int()
    dec = lib.opus_decoder_create(48000, 1, ctypes.byref(err))
    buf = (ctypes.c_float * 5760)()
    def decode(packets):
        out = []
        for p in packets:
            n = lib.opus_decode_float(dec, p, len(p), buf, 5760, 0)
            out.extend(buf[:max(n, 0)])
        return out
    return decode


def opus_encoder(bitrate=48000):
    """the PC's libopus through ctypes, set as the phone's mic encoder (7b): a function from 960 floats (20 ms, 48 kHz
    mono) to one Opus packet; None if no libopus"""
    import ctypes
    try: lib = ctypes.CDLL('libopus.so.0')
    except OSError: return None
    lib.opus_encoder_create.restype = ctypes.c_void_p
    lib.opus_encoder_create.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.POINTER(ctypes.c_int)]
    lib.opus_encode_float.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_float), ctypes.c_int, ctypes.c_char_p, ctypes.c_int32]
    lib.opus_encoder_ctl.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
    err = ctypes.c_int()
    enc = lib.opus_encoder_create(48000, 1, 2049, ctypes.byref(err))   # OPUS_APPLICATION_AUDIO
    for ctl, v in ((4002, bitrate), (4012, 1), (4014, 10), (4004, 1103), (4024, 3002)):
        lib.opus_encoder_ctl(enc, ctl, v)   # bitrate, in-band FEC, 10 % loss, top 8 kHz (wideband), music
    pcm = (ctypes.c_float * 960)()
    out = ctypes.create_string_buffer(1500)
    def encode(frame):
        for i, v in enumerate(frame): pcm[i] = v
        n = lib.opus_encode_float(enc, pcm, 960, out, 1500)
        return out.raw[:max(n, 0)]
    return encode

