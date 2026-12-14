#!/usr/bin/env python3
"""A test client for droidhpsdr-server (remote section 2b, docs/REMOTE-PLAN.md): it connects the way the
phone does (server/link.c describes the messages), shows what the radio does, and sends the Engine's calls.

    tools/remote-client.py HOST [--port 50100] --key "ABCD EFGH IJKL MNOP"

Then type calls, one per line, as Engine.kt names them: start, stop, setFrequency 7074000, setMode 1,
band 5, ... ("lists" shows the lists, "quit" ends). The key: droidhpsdr-server --show-key.
Also used as a module by tools/host-test/remote_test.py."""
import hashlib, hmac, os, queue, socket, sys, threading, time

PROTO = 1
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
    def __init__(self, host, port=50100, key='', name='test client', timeout=5):
        self.key = key.replace(' ', '').upper().encode()
        self.s = socket.create_connection((host, port), timeout)
        self.f = self.s.makefile('rb')
        hi = self._line().split()
        if len(hi) != 3 or hi[0] != 'droidhpsdr':
            raise Refused('bad', 'not a droidhpsdr-server: ' + ' '.join(hi))
        nonce_s, nonce_c = hi[2], os.urandom(16).hex()
        self._send(f'hello {PROTO} {nonce_c} {self._mac("phone", nonce_s, nonce_c)} {enc(name)}')
        w = self._line().split()
        if w and w[0] == 'refused':
            raise Refused(w[1] if len(w) > 1 else '?', dec(w[2]) if len(w) > 2 else '')
        if len(w) < 2 or w[0] != 'welcome' or not hmac.compare_digest(w[1], self._mac('server', nonce_c, nonce_s)):
            raise Refused('fake', "the server doesn't know the key: not ours")
        self.s.settimeout(None)
        self.seq, self.lock = 0, threading.Lock()
        self.status, self.ack, self.radio, self.lists, self.done = [], 0, ('', ''), {}, {}
        self.on_status = None   # tests: called with (ack, status) for every status line
        self.dsp = self.tx = self.cat = self.tci = self.net = None
        self.spots, self.gone, self.changed = '', None, threading.Condition()
        threading.Thread(target=self._reader, daemon=True).start()
        threading.Thread(target=self._pinger, daemon=True).start()

    def _mac(self, what, a, b):
        return hmac.new(self.key, f'{what} {a} {b}'.encode(), hashlib.sha256).hexdigest()

    def _line(self):
        l = self.f.readline()
        if not l:
            raise ConnectionError('the server hung up')
        return l.decode().rstrip('\r\n')

    def _send(self, t):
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
                    self.changed.notify_all()
        except Exception as e:
            with self.changed:
                self.gone = str(e); self.changed.notify_all()

    def _pinger(self):
        while self.gone is None:
            time.sleep(2)
            try: self._send('ping')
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
