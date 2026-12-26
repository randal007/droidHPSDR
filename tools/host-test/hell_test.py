"""Hellschreiber (apps/text/hell*.c) on this PC, against the simulated radio: the paper heard through the real receiver and sent through the
real transmitter, stopped, interrupted, closed. (The submodes and noise: tools/hell/build.sh.) Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue
S=sys.argv[1]; P=S+'/props-hell'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
TT=os.path.abspath('build-android/hell/hell_test'); W=S+'/band.f32'; C=S+'/sent.f32'
subprocess.run([TT,'make','feld',W,'1200','CQ CQ DE K1ABC K1ABC PSE K'],check=True)
sim=subprocess.Popen([os.path.abspath('build-android/apps/bandsim'),'-hermeslite2'],env=dict(os.environ,APPBAND=W,APPBAND_DB='0'),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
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
R={}
def new(): R.update(r='',o='',e=[],s=[],p=[0,0],m='',l=0,q=[])
def get():
    cmd('aget 0 0 hell')
    for x in line().split('~'):
        f=x.split('|')
        if f[0] in ('r','o') and len(f)>1: R[f[0]]+=f[1]
        elif f[0] in ('e','q'): R[f[0]].append(f[1])
        elif f[0]=='s': R['s']=f[1:]
        elif f[0]=='p': R['p'][int(f[3])]+=len(f[4])//28
        elif f[0]=='m': R['m']=f[1]
        elif f[0]=='l': R['l']+=1
    return R
new()
def w(t=.4): time.sleep(t)
def until(f,t):
    e=time.time()+t
    while time.time()<e:
        if f(): return True
        w(.2)
    return False
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
def read(mode,hz,*o): return subprocess.run([TT,'read',mode,C,str(hz),*o],cwd=S,capture_output=True,text=True,errors='replace').stdout
DIGU=7
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14062000',f'mode {DIGU} 0','tx 4 40','tx 5 40'); w(1.5)
    # --- hear
    cmd('app 1 0 hell','ac 0 0 hell sql|0','ac 0 0 hell hz|1200'); ck('Feld-Hell hears and reads the band',until(lambda: 'CQ DE K1ABC K1ABC PSE K' in get()['r'],60),R['r']); ck('...the paper comes with it, nothing on the air',on()=='0' and R['p'][0]>100 and R['p'][1]==0 and R['m']=='feld',(R['p'],R['m']))
    new(); w(10); get(); ck('...17.5 columns a second',160<R['p'][0]<190,R['p'])
    cmd('ac 0 0 hell hz|1230','ac 0 0 hell set|snap|1'); w(3); get(); ck('...Snap from 30 Hz beside it',abs(int(R['s'][1])-1200)<8,R['s'])
    cmd('ac 0 0 hell set|look|K1ABC'); w(.6); ck('every font shows what it looks like',get()['l']==15,R['l'])
    # --- send, each usual kind, and read what went out
    for k in ('feld','fm105','fm245','psk105','psk245','hell80'):
        cmd('ac 0 0 hell set|kind|'+k,'ac 0 0 hell set|font|4','ac 0 0 hell hz|1500'); w(.6); get(); new(); cmd('fcap 1 0 '+C,'ac 0 0 hell send|K1ABC DE VE7XYZ OK'); w(1.5); a=on(); cmd('ac 0 0 hell send| K')
        ok=until(lambda: get()['e']==['20'],40); cmd('fcap 0 0 x'); c=line(); t=read(k,1500)
        ck(f'{k}: goes out, ends by itself, and reads',a=='1' and ok and on()=='0' and 'K1ABC DE VE7XYZ OK K' in t,(c,R['e'],t)); ck('...our own columns are on the paper, and our own signal isn\'t taken for a station',R['p'][1]>100 and 'VE7XYZ' not in R['r'] and R['o']=='K1ABC DE VE7XYZ OK K',(R['p'],R['r'],R['o']))
    cmd('ac 0 0 hell set|kind|feld','ac 0 0 hell hz|1000'); w(.5); get()
    new(); cmd('ac 0 0 hell send|ONE TWO THREE FOUR FIVE SIX SEVEN EIGHT NINE TEN'); w(3); a=on(); cmd('ac 0 0 hell stop'); w(2.6); ck('Stop: ends after the letter and its dots',a+on()=='10' and len(get()['o'])<14 and R['e']==['20'],(R['o'],R['e']))
    new(); cmd('ac 0 0 hell send|HI','ac 0 0 hell hold|1'); w(6); a=on(); cmd('ac 0 0 hell hold|0'); w(3); ck('typing: it idles on, then ends',a+on()=='10' and get()['e']==['20'],a)
    # --- what ends it
    L='THE QUICK BROWN FOX '*4
    new(); cmd('ac 0 0 hell send|'+L); w(2); a=on(); cmd('ptt 0 1'); w(.4); b=on(); cmd('ptt 0 0'); w(.8); get(); ck("PTT meanwhile: it is the operator's",a+b+on()=='110' and R['e']==['29'],(a,b,R['e']))
    for what,do,undo,y in (('Transmit enabled off','txen 0 0','txen 0 1','1'),('another frequency','freq 0 7070000','freq 0 14062000','27')):
        new(); cmd('ac 0 0 hell send|'+L); w(2); a=on(); cmd(do); w(1.2); b=on(); get(); ck(f'{what} meanwhile: receive, and it says why',a+b=='10' and R['e']==[y],(a,b,R['e'])); cmd(undo); w(1.2)
        new(); w(1.5); ck('...and the rest doesn\'t go out later',on()=='0')
    new(); cmd('ac 0 0 hell send|'+L); w(2); a=on(); cmd('app 0 0 hell'); w(.8); ck('closed: receive at once',a+on()=='10',a)
    cmd('app 1 0 hell'); w(1.5); ck('opened again: nothing on the air',on()=='0')
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'HELL: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
