"""Winlink's modem (apps/winlink) on this PC, against a simulated radio with a station in it (tools/winlink/station.c): links and data both ways
through the real receiver and transmitter, how quick the answers are, and what keeps it from sending. Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue,socket
S=sys.argv[1]; P=S+'/props-winlink'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P); LOG=S+'/overs'
sim=subprocess.Popen([os.path.abspath('build-android/winlink/stationsim'),'-hermeslite2'],env=dict(os.environ,STATION_LOG=LOG,STATION_HZ='14105000',STATION_DB=os.environ.get('DB','20')),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(2)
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
    us=Host(8410,'VE7XYZ'); it=Host(8310,'K1ABC'); w(2)
    us.say('CONNECT VE7XYZ K1ABC'); w(4); get(); ck('a program asks for a link before we may send: nothing goes out, and it says so',not overs() and on()=='0' and E,(overs(),E)); us.say('ABORT'); w(2)
    if os.environ.get('LOG'): print(repr(us.said),repr(it.said))
    us.said=it.said=''; E.clear(); cmd('ac 0 0 wl may|1'); w(.3); us.say('CONNECT VE7XYZ K1ABC')
    ck('a link',until(lambda: '\rCONNECTED' in '\r'+us.said and '\rCONNECTED' in '\r'+it.said,45),us.said[-200:].replace('\r',' '))
    if not res[-1]: raise SystemExit(1)
    a,b=os.urandom(12000),os.urandom(9000); t=time.time(); us.d.sendall(a); ok=until(lambda: len(it.got)>=len(a),90); ck('12 kB to the other station, as sent',it.got==a,f'{len(it.got)} in {time.time()-t:.0f} s')
    t=time.time(); it.d.sendall(b); until(lambda: len(us.got)>=len(b),90); ck('9 kB from it, as sent',us.got==b,f'{len(us.got)} in {time.time()-t:.0f} s')
    w(.8); get(); v=V[-1]; ck("the screen's line: linked, with whom, both levels, S/N, the bytes, since when",v[1:3]==['linked','K1ABC'] and 'bps' in v[5]+v[6] and 5<float(v[7])<40 and int(v[9])>=len(a)*.9 and int(v[10])>=len(b)*.9 and 0<float(v[0])-float(v[11])<300 and v[12]=='2300',v)
    ck('the signals as they go, ours and its, with their time and length',{(x[1],x[2]) for x in L}>={('1','DATA'),('0','DATA'),('1','ACK'),('0','ACK')} and all(0<float(x[3])<9 for x in L) and abs(time.time()-float(L[-1][0]))<20,L[-6:])
    ck('the points of its frames',len(G)>1 and G[-1][1] in ('PSK','OFDM','FSK') and 100<=len(G[-1][3])<=800 and any('0'<c for c in G[-1][3]),G[-1:]); ck('its events in words',len(A)>1,A)
    us.say('DISCONNECT'); ck('said goodbye',until(lambda: 'DISCONNECTED' in us.said and 'DISCONNECTED' in it.said,30)); w(2); ck('in receive',on()=='0')
    o=overs(); g=[x[5] for x in o if 0<x[5]<2]; pre=[x[2] for x in o]; post=[x[3] for x in o]
    print(f'     {len(o)} overs; our answer after its last sound: {min(g):.3f}..{max(g):.3f} s; keyed before the sound {min(pre):.3f}..{max(pre):.3f}, after it {min(post):.3f}..{max(post):.3f}; peak {max(x[4] for x in o):.2f}')
    ck('its answers are in time',sorted(g)[len(g)//2]<.45,sorted(g)[len(g)//2]); ck('no sound is cut off at either end',min(pre)>=0 and min(post)>.003,(min(pre),min(post))); ck('the level: loud, not over the top',.5<max(x[4] for x in o)<=1)
    # --- what ends it: the link is given up, and nothing more goes out until it's allowed again
    def link():
        us.said=it.said=''; E.clear(); cmd('ac 0 0 wl may|1'); w(.3); us.say('CONNECT VE7XYZ K1ABC')
        if not until(lambda: '\rCONNECTED' in '\r'+us.said and '\rCONNECTED' in '\r'+it.said,45): return False
        us.d.sendall(os.urandom(6000)); return until(lambda: on()=='1',10)
    for what,do,undo,y in (('Transmit enabled off',['txen 0 0'],['txen 0 1'],'1'),('another frequency',['freq 0 14110000'],['freq 0 14105000'],'27'),('PTT',['ptt 0 1'],['ptt 0 0'],'29')):
        ok=link(); cmd(*do); w(.6); a=on(); cmd(*undo); w(.6); get(); n=len(overs()); w(8); ck(f'{what} while it sends: the link ends, it says why, nothing goes out later',ok and a==('1' if what=='PTT' else '0') and E[:1]==[y] and on()=='0' and len(overs())==n,(ok,a,E,len(overs())-n)); it.say('ABORT'); w(3)
    ok=link(); cmd('app 0 0 wl'); w(1); a=on(); n=len(overs()); w(5); ck('closed while it sends: receive at once',ok and a=='0' and len(overs())==n,(ok,a)); it.say('ABORT')
    M.clear(); cmd('app 1 0 wl'); ck('opened again: the modem is there, nothing on the air',until(lambda: get() or M,8) and M[0]==['1'] and on()=='0',M)
finally:
    try: open(S+'/said','w').write('us\n'+us.said.replace('\r','\n')+'\nthe station\n'+it.said.replace('\r','\n'))
    except NameError: pass
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'WINLINK: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
