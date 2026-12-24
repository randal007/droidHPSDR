"""The CW reader (apps/cwread/) on this PC, against the simulated radio: stations found and read through the real receiver, in USB and in
CWU, the dial turned, one picked, your own sending, a screen that comes back. (The reading itself: tools/cwread/build.sh.) Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue,array
S=sys.argv[1]; P=S+'/props-cw'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
sys.path.insert(0,'tools/cwread'); import cw_make
A='CQ CQ CQ DE VE7XYZ VE7XYZ K '; B='K1ABC DE W1XYZ = GM ES TNX FER CALL = UR RST 579 579 = NAME BOB BOB = QTH BOSTON <KN> '
W=S+'/cw.f32'; o=array.array('f',bytes(4*48000*60))
cw_make.key(o,700,22,.3,.5,A*8); cw_make.key(o,1500,18,.1,1,B*3); o.tofile(open(W,'wb'))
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
def tx(): cmd('txget 0 0'); return dict(x.split('=') for x in line().split() if '=' in x)
L=[]
def get():
    cmd('aget 0 0 cw')
    for x in line().split('~'):
        if x: L.append(x.split('|'))
def of(k): return [f for f in L if f[0]==k]
def w(t=.4): time.sleep(t)
def st(): get(); s=of('s'); return s[-1] if s else ['s']+['0']*6+['']
def stations(): return [dict(zip(('id','main','picked','hz','wpm','db','idle'),map(float,x.split(',')))) for x in st()[7].split(';') if x]
def near(hz): return next((s for s in stations() if abs(s['hz']-hz)<12),None)
def text(hz=None,since=0): return ''.join(f[6] for f in of('t') if int(f[2])>=since and (hz is None or abs(int(f[5])-hz)<12))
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
CWL,CWU,USB=3,4,1; F=14030000
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','mode 1 0',f'freq 0 {F}','fpre 2 0'); w(1.5); mode0=st() and tx()
    cmd('app 1 0 cw','ac 0 0 cw all'); ck('opened: how it stands',until(lambda: of('s') and of('n') and of('s')[-1][4]==str(F),5),L[-3:])
    ck('two stations found, no more',until(lambda: near(700) and near(1500),30) and len(stations())==2,st())
    ck('...what they send',until(lambda: 'CQ CQ CQ DE VE7XYZ' in text(F+700) and 'DE W1XYZ = GM ES TNX FER CALL' in text(F+1500),40),(text(F+700),text(F+1500)))
    ck('...their speeds',abs(near(700)['wpm']-22)<=2 and abs(near(1500)['wpm']-18)<=2,stations())
    ck('...one of them is listened to; none picked',sum(s['main'] for s in stations())==1 and not any(s['picked'] for s in stations()),stations())
    n=[int(f[2]) for f in of('t')]; ck('the pieces one after the other',n==list(range(n[0],n[0]+len(n))) and all(len(f[6])==len(f[7]) for f in of('t')),n[:3])
    ck('what may still change comes too',of('l') and all(len(f[2])==len(f[3]) for f in of('l')) and any(f[2] for f in of('l')),of('l')[-1:])
    a=near(1500); cmd('ac 0 0 cw pick|1494'); ck('a tap picks the one there',until(lambda: (near(1500) or a)['picked'],4) and near(1500)['main'] and near(1500)['id']==a['id'],stations())
    k=len(of('t')); all_=[tuple(f) for f in of('t')]; L.clear(); cmd('ac 0 0 cw all'); w(.6); get(); ck('a new screen gets all of it',[tuple(f) for f in of('t')][:k]==all_,(len(of('t')),k))
    r,q=all_[-1][1],int(all_[-1][2])-2; L.clear(); cmd(f'ac 0 0 cw all|{r}|{q}'); w(.6); get(); ck('one that comes back only what it has not had',of('t') and int(of('t')[0][2])==q,of('t')[:1])
    # the sounds of the simulator stay on the dial, so after the turn the same tones are other stations; the picked one's tone goes along
    get(); cmd(f'freq 0 {F+300}'); ck('the dial turned: the picked one is looked for where it went',until(lambda: st()[4]==str(F+300) and near(1200) and near(1200)['picked'],5) and near(1200)['id']==a['id'],st())
    cmd(f'freq 0 {F}','ac 0 0 cw pick|0','ac 0 0 cw clear'); w(1); L.clear(); ck('...back, by itself again',until(lambda: near(700) and near(1500) and not any(s['picked'] for s in stations()),30),st())
    cmd(f'mode {CWU} 0','fpre 2 0'); w(1); L.clear(); t=st(); p=int(t[5]); ck('CWU: the pitch, the dial',p>=100 and t[6]=='0' and tx()['onair']=='0',t)
    # the simulator's sounds stay where they are to the radio's oscillator, which is a pitch below the dial now: 700 Hz is 100 below the pitch
    ck('...a station beside the pitch is read, on its frequency on the air, and listened to',until(lambda: near(700) and near(700)['main'] and 'DE VE7XYZ' in text(F+700-p),45),(st(),text()))
    cmd(f'freq 0 {F}',f'mode {USB} 0','fpre 2 0','ac 0 0 cw clear'); w(1); L.clear(); until(lambda: near(700) and near(1500),30); cmd('drive 0 0','ptt 0 1'); ck('your own sending: it rests',until(lambda: st()[2]=='1',4),st()); w(1.5); L.clear(); w(1.5); get(); quiet=not of('t'); cmd('ptt 0 0')
    ck('...nothing read meanwhile',quiet,of('t')); L.clear(); ck('...and goes on after it, as the same stations',until(lambda: st()[2]=='0' and near(700) and 'VE7XYZ' in text(F+700),30),st())
    cmd('app 0 0 cw'); w(.6); k=len(of('t')); cmd('app 1 0 cw'); L.clear(); cmd('ac 0 0 cw all'); w(1); get(); ck('closed and opened: the text is kept',[tuple(f) for f in of('t')][:20]==all_[:20],len(of('t')))
    cmd('app 0 0 cw','app 1 0 psk'); w(.6); cmd('app 1 0 cw'); w(.6); cmd('app 0 0 psk'); w(1); get(); L.clear(); ck('another app closed late: this one still hears',until(lambda: 'VE7XYZ' in text(F+700),40),st())
    cmd('ac 0 0 cw','ac 0 0 cw pick','ac 0 0 cw pick|nan','ac 0 0 cw pick|1e9','ac 0 0 cw pick|-5','ac 0 0 cw all|zz|-9','ac 0 0 cw all||','ac 0 0 cw '+'x'*400); w(2); L.clear(); ck('nonsense: still there',until(lambda: of('s'),4),st())
    print('load',[f[3] for f in of('s')][-1],'% of a core',flush=True)
    ck('never on the air by itself',tx()['onair']=='0')
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'CW reader: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
