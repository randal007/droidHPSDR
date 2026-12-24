"""NAVTEX (apps/navtex/) on this PC, against the simulated radio: two messages heard through the real receiver, a screen that comes back,
the dial turned, closed. (The receiver itself: tools/navtex/build.sh.) Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue,re
S=sys.argv[1]; P=S+'/props-navtex'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
TT=os.path.abspath('build-android/navtex/navtex_test'); W=S+'/navtex.f32'
M1='ZCZC HA42\n231410 UTC DEC 26\nCABLE OPERATIONS NEAR 49-12.5N 123-45.2W\nNNNN\n'; M2='ZCZC HE43\nGALE WARNING HECATE STRAIT\nNNNN\n'
open(S+'/m.txt','w').write('\n'+M1+'\n'+M2)
subprocess.run([TT,'make',W,'9',S+'/m.txt'],check=True)
sim=subprocess.Popen([os.path.abspath('build-android/apps/bandsim'),'-hermeslite2'],env=dict(os.environ,APPBAND=W,APPBAND_DB='15'),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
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
def on(): cmd('txget 0 0'); return dict(x.split('=') for x in line().split() if '=' in x)['onair']
L=[]
def get():                                       # a ~ is a new line in the text too: what doesn't begin like one of the app's lines belongs to the one before
    cmd('aget 0 0 nav')
    for x in re.split(r'~(?=[stn]\||$)',line()):
        if x: L.append(x.split('|'))
def of(k): return [f for f in L if f[0]==k]
def st(): get(); s=of('s'); return s[-1] if s else ['s']+['0']*7
def text(run=None): return ''.join(f[6] for f in of('t') if run is None or f[1]==run).replace('~','\n')
def w(t=.4): time.sleep(t)
def until(f,t):
    e=time.time()+t
    while time.time()<e:
        get()
        if f(): return True
        w(.2)
    return False
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
DIGU=7; HZ=518000
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1',f'freq 0 {HZ-1500}',f'mode {DIGU} 0','fpre 2 0'); w(1.5)
    cmd('app 1 0 nav','ac 0 0 nav all'); ck('opened: how it stands, on this frequency',until(lambda: of('s') and of('s')[-1][6]==str(HZ),5) and of('n'),L[-3:])
    ck('a station is found',until(lambda: of('s') and of('s')[-1][1]=='1',45),st()); w(4); get(); s=of('s')[-1]; ck('...in the middle',s[1]=='1' and abs(int(s[3]))<=6,[x[1:4]+x[7:] for x in of('s')][-14:])
    ck('two messages, without an error',until(lambda: M1 in text() and M2 in text(),75),repr(text()[-300:]))
    t=of('t'); n=[int(f[2]) for f in t]; ck('...the pieces one after the other, as sure as can be, from now',n==list(range(n[0],n[0]+len(n))) and all(f[4]==str(HZ) and len(f[6])==len(f[7]) and abs(int(f[3])/1000-time.time())<130 for f in t) and sum(f[7].count('9') for f in t)>.8*len(text()),n[:3])
    ck('...and its end',until(lambda: any(f[5]=='-' for f in of('t')),20),of('t')[-1])
    all_=[tuple(f) for f in of('t')]; run=all_[0][1]
    L.clear(); cmd('ac 0 0 nav all'); w(.6); get(); ck('a new screen gets all of it',[tuple(f) for f in of('t')][:len(all_)]==all_,(len(of('t')),len(all_)))
    k=int(all_[-1][2])-2; L.clear(); cmd(f'ac 0 0 nav all|{run}|{k}'); w(.6); get(); ck('one that comes back only what it has not had',of('t') and int(of('t')[0][2])==k,of('t')[:1]); 
    until(lambda: of('s') and of('s')[-1][1]=='1',60); w(3); L.clear(); cmd(f'freq 0 {HZ+3500}'); ck('another frequency: the station ends, the state is of the new one',until(lambda: of('s') and of('s')[-1][6]==str(HZ+5000) and any(f[5]=='-' and f[4]==str(HZ) for f in of('t')),6),L[-2:]); cmd(f'freq 0 {HZ-1500}')
    until(lambda: of('s') and of('s')[-1][1]=='1' and of('s')[-1][6]==str(HZ),60); w(2); cmd('app 0 0 nav'); w(.6); cmd('app 1 0 nav'); L.clear(); cmd('ac 0 0 nav all'); w(1); get(); ck('closed in the middle: what came is kept',of('t')[:1]==[list(all_[0])] and any(f[5]=='-' for f in of('t')),len(of('t')))
    cmd('ac 0 0 nav','ac 0 0 nav all|zz|-9','ac 0 0 nav all||','ac 0 0 nav '+'x'*400); w(1); L.clear(); ck('nonsense: still there',until(lambda: of('s'),4),st())
    ck('never on the air',on()=='0')
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'NAVTEX: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
