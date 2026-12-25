"""DSC (apps/dsc/) on this PC, against the simulated radio: calls heard through the real receiver on one channel and on two at once, the dial
turned, a screen that connects again, closed. (The receiver itself: tools/dsc/build.sh.) Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue
S=sys.argv[1]; P=S+'/props-dsc'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
W=S+'/band.f32'
TEST=[120,0,31,60,1,0,108,31,60,12,34,50,118,126,126,126,126,126,126,126,117]                  # a ship's test call to a coast station
ALERT=[112,31,60,12,34,50,105,14,81,51,23,40,12,34,109,127]                                    # a distress alert with a position
of_=lambda l: ','.join(map(str,l))
subprocess.run([os.path.abspath('build-android/dsc/dsc_test'),'make',W,'30',f'2:1000:1:{of_(TEST)}',f'14:1500:1:{of_(ALERT)}'],check=True)
def ec(l):
    x=0
    for v in l: x^=v
    return l+[x]
sim=subprocess.Popen([os.path.abspath('build-android/apps/bandsim'),'-hermeslite2'],env=dict(os.environ,APPBAND=W,APPBAND_DB='12'),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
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
def get():
    cmd('aget 0 0 dsc'); r=[x.split('|') for x in line().split('~') if x]; L.extend(r); return r
def of(k): return [f for f in L if f[0]==k]
def st(): return (of('s') or [['s','?','?','?','?']])[-1]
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
def syms(f): return [int(x) if x!='-' else -1 for x in f[7].split(',')]
DIGU=7; HZ=8413500
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1',f'freq 0 {HZ}',f'mode {DIGU} 0','fpre 2 0'); w(1.5)
    cmd('app 1 0 dsc'); ck('opened: no channels yet, it says so',until(lambda: st()[4]=='',4) and st()[1]=='0',st())
    cmd(f'ac 0 0 dsc chan|2187500,{HZ+1000},{HZ+1500},12577000'); ck('the two channels in the sound are read',until(lambda: st()[4]==f'{HZ+1000},{HZ+1500}',4),st())
    ck('a call coming in is seen',until(lambda: st()[1]!='0',35),st())
    ck('both calls, each on its channel',until(lambda: len({f[2] for f in of('call')})==2,45),of('call'))
    a=[f for f in of('call') if f[2]==str(HZ+1000)]; b=[f for f in of('call') if f[2]==str(HZ+1500)]
    ck('...the test call, every character, checked',a and syms(a[0])==ec(TEST) and a[0][5]=='1',a[:1]); ck('...the distress alert too',b and syms(b[0])==ec(ALERT) and b[0][5]=='1',b[:1])
    ck('...with the time it began, no Hz off, its level',a and abs(int(a[0][1])/1000-time.time())<60 and abs(int(a[0][3]))<=3 and 5<int(a[0][4])<30,a[0][:5] if a else '')
    n=len(of('call')); L.clear(); cmd(f'freq 0 {HZ-500}'); ck('the dial 500 Hz down: both still in the sound',until(lambda: st()[3]==str(HZ-500),4) and st()[4]==f'{HZ+1000},{HZ+1500}',st())
    ck('...and read on the channels they are on, not beside them',until(lambda: {f[2] for f in of('call')}>={str(HZ+1000),str(HZ+1500)},31) and {f[2] for f in of('call')}=={str(HZ+1000),str(HZ+1500)},of('call'))   # the radio's middle stays while tuning, and with it the simulator's stations
    L.clear(); cmd('freq 0 7070000'); ck('off the channels: none read',until(lambda: st()[4]=='',4),st()); L.clear(); ck('...and no calls',not until(lambda: of('call'),20),of('call')); cmd(f'freq 0 {HZ}')
    cmd('app 0 0 dsc'); w(.4); cmd('app 1 0 dsc',f'ac 0 0 dsc chan|{HZ+1000}'); L.clear(); ck('closed and opened, told the channel again: it reads',until(lambda: of('call'),40) and of('call')[0][2]==str(HZ+1000),(st(),of('call')))
    ck('...only that one: the other is in the sound too, but nobody asked',not until(lambda: any(f[2]!=str(HZ+1000) for f in of('call')),26),of('call'))
    cmd('ac 0 0 dsc chan','ac 0 0 dsc','ac 0 0 dsc chan|x,,-4','ac 0 0 dsc chan|'+','.join(str(HZ+300+i) for i in range(400)),'ac 0 0 dsc what|1'); w(2); L.clear(); ck('nonsense: still there',until(lambda: of('s'),4) and len(st()[4].split(','))<=8,st())
    ck('never on the air',on()=='0')
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'DSC: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
