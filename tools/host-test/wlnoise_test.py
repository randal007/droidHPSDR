"""Winlink's modem after a jump from a quiet band to a noisy one (Randal, 2026-12-29: 20 m to 40 m, then the call): the call must go again and
again though the band is never quiet, and a link must still come about. The simulated 40 m: tools/winlink/station.c STATION_40M. Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue,socket
S=sys.argv[1]; P=S+'/props-wlnoise'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P); LOG=S+'/overs'
sim=subprocess.Popen([os.path.abspath('build-android/winlink/stationsim'),'-hermeslite2'],env=dict(os.environ,STATION_LOG=LOG,STATION_HZ='7104500',STATION_40M=os.environ.get('LOUD','22,3,5'),STATION_DB=os.environ.get('DB','36')),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(2)
app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app.log','w'),text=True,cwd=S)
Q=queue.Queue()
def rd():
    for l in app.stdout:
        i=l.find('@@ ')
        if i>=0: Q.put(l[i+3:].rstrip('\n'))
threading.Thread(target=rd,daemon=True).start()
def line(t=60):
    try: return Q.get(timeout=t)
    except queue.Empty: return 'TIMEOUT'
def cmd(*s): app.stdin.write('\n'.join(s)+'\n'); app.stdin.flush()
def tx(): cmd('txget 0 0'); return dict(x.split('=') for x in line().split() if '=' in x)
on=lambda: tx()['onair']
M,E,V,L,G,A=[],[],[],[],[],[]
def get():
    cmd('aget 0 0 wl')
    for x in line().split('~'):
        f=x.split('|')
        if f[0]=='m': M.append(f[1:])
        elif f[0]=='e': E.append(f[1])
        elif f[0] and f[0] in 'vlga': {'v':V,'l':L,'g':G,'a':A}[f[0]].append(f[1:])
def w(t=.4): time.sleep(t)
def until(f,t):
    e=time.time()+t
    while time.time()<e:
        if f(): return True
        w(.1)
    return False
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
class Host:                                    # a program on VARA's ports, as Pat is
    def __init__(s,port,call):
        s.said=''; s.got=b''; s.c=socket.create_connection(('127.0.0.1',port),3); s.d=socket.create_connection(('127.0.0.1',port+1),3); s.c.settimeout(None); s.d.settimeout(None)
        threading.Thread(target=s.a,daemon=True).start(); threading.Thread(target=s.b,daemon=True).start()
        for x in ('MYCALL '+call,'BW2300','COMPRESSION OFF','LISTEN ON'): s.say(x); w(.1)
    def a(s):
        try:
            while (x:=s.c.recv(4096)): s.said+=x.decode(errors='replace')
            s.said+=' HUNG UP'
        except OSError as e: s.said+=' '+repr(e)
    def b(s):
        try:
            while (x:=s.d.recv(4096)): s.got+=x
        except OSError: pass
    def say(s,x): s.c.sendall((x+'\r').encode())
    def close(s): s.c.close(); s.d.close()
overs=lambda: [[float(y) for y in x.split()] for x in open(LOG)]
DIGU=7
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14105000',f'mode {DIGU} 0','tx 4 40','tx 5 40'); w(1.5)
    cmd('app 1 0 wl'); ck('the app opens, the modem is there',until(lambda: get() or M,8) and M[0]==['1'],M); w(1)
    us=Host(8410,'VE7XYZ'); it=Host(8310,'K1ABC'); w(12)                    # it learns 20 m's noise
    cmd('ac 0 0 wl may|1'); w(.2)
    cmd('freq 0 7104500'); w(.6); us.say('CONNECT VE7XYZ K9NOT'); t=time.time(); w(26); o=overs(); n=len(o)
    gaps=[round(b[0]-a[0]-a[1],2) for a,b in zip(o,o[1:])]
    ck('nobody answers on the noisy band: it calls again every few seconds',n>=6 and max(gaps)<4.5,(n,gaps)); get(); print('     the state:',V[-1] if V else '')
    us.say('ABORT'); w(4); us.said=''; n=len(overs())
    cmd('freq 0 14105000'); w(6); cmd('freq 0 7104500'); w(.6); us.say('CONNECT VE7XYZ K1ABC'); t=time.time()
    both=lambda: '\rCONNECTED' in '\r'+us.said and '\rCONNECTED' in '\r'+it.said
    ok=until(both,50)
    first=ok
    if not ok: us.say('ABORT'); w(5); us.said=it.said=''; us.say('CONNECT VE7XYZ K1ABC'); ok=until(both,50)      # the static is by chance
    ck('a station that is there: a link',ok,f'{time.time()-t:.0f} s, {len(overs())-n} overs'+('' if first else ', at the SECOND try'))
    if res[-1]:
        a=os.urandom(4000); t=time.time(); us.d.sendall(a); until(lambda: len(it.got)>=len(a),90); ck('4 kB to it, as sent',it.got==a,f'{len(it.got)} in {time.time()-t:.0f} s')
        b=os.urandom(1000); t=time.time(); it.d.sendall(b); until(lambda: len(us.got)>=len(b),120); ck('1 kB from it, as sent',us.got==b,f'{len(us.got)} in {time.time()-t:.0f} s')
    if os.environ.get('LOG'):
        get(); print('us:',us.said.replace('\r',' | ')); print('it:',it.said.replace('\r',' | ')); [print('  ',*x) for x in L[-60:]]; [print('  a',*x) for x in A[-30:]]
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'WINLINK ON A NOISY BAND: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
