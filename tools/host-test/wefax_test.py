"""WeFax (apps/wefax/) on this PC, against the simulated radio: a chart heard through the real receiver, a screen that connects in the
middle of it, the dial turned, ended by hand, closed. (The receiver itself: tools/wefax/build.sh.) Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue,base64
S=sys.argv[1]; P=S+'/props-wefax'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
TT=os.path.abspath('build-android/wefax/wefax_test'); W=S+'/band.f32'; H=70; N=1810
subprocess.run([TT,'make',W,'48000',f'h={H}','phasing=14','lead=3','snr=40','pic='+S+'/chart.pgm'],check=True)
pic=open(S+'/chart.pgm','rb').read()[-H*N:]
sim=subprocess.Popen([os.path.abspath('build-android/apps/bandsim'),'-hermeslite2'],env=dict(os.environ,APPBAND=W,APPBAND_DB='18'),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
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
    cmd('aget 0 0 wefax'); r=[x.split('|') for x in line().split('~') if x]; L.extend(r); return r
def of(k): return [f for f in L if f[0]==k]
def st(): get(); s=of('s'); return s[-1] if s else ['s']+['0']*5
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
def lines(id): return {int(x[2]):base64.b64decode(x[3]) for x in of('l') if x[1]==id}
def same(id,shift,slant,first=0,rows=H):              # how like the chart that was sent, 1 = the same
    g=lines(id); b=b''.join(g.get(i,b'\xff'*N) for i in range(max(g)+1)); a=[]; c=[]
    for r in range(2,rows-2):
        o=r*N+round(shift+slant*r)
        for x in range(3,N,7):
            if 0<=o+x<len(b): a.append(b[o+x]); c.append(pic[(r+first)*N+x])
    ma,mc=sum(a)/len(a),sum(c)/len(c); xy=sum((p-ma)*(q-mc) for p,q in zip(a,c)); return xy/(sum((p-ma)**2 for p in a)*sum((q-mc)**2 for q in c))**.5
DIGU=7; HZ=8680100
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1',f'freq 0 {HZ}',f'mode {DIGU} 0','fpre 2 0'); w(1.5)
    cmd('app 1 0 wefax'); s=st(); ck('opened: listening',s[1]=='0',s)
    cmd('ac 0 0 wefax set|join|0')
    ck('a chart starts by itself',until(lambda: of('p'),150),of('p')); p=of('p')[0]; id=p[1]; ck('...by its start tone, 120 lines, IOC 576, on this frequency',p[2:5]==['120','576','s'] and p[6]==str(HZ) and abs(int(p[5])-time.time())<60,p)
    ck('...where its lines begin comes from the phasing',until(lambda: of('m') and of('m')[-1][6]=='2',10),of('m')[-1:])
    ck('...it grows line by line',until(lambda: len(lines(id))>=20,30),len(lines(id)))
    L.clear(); cmd('ac 0 0 wefax all',f'ac 0 0 wefax get|{id}|0'); w(1); get(); n=len(lines(id)); ck('...a screen that connects now gets what is there',of('p')[:1]==[p] and of('m') and n>=20 and sorted(lines(id))==list(range(n)),(n,of('p')))
    cmd(f'freq 0 {HZ+200}'); w(.5)
    ck('...a touch on the dial does not end it; it ends at its stop tone',until(lambda: of('k'),60) and of('k')[0][1]==id and of('k')[0][11]=='t' and len(of('p'))==1,of('k')); k=of('k')[0]
    ck('...as long as it was sent, and every line came',abs(int(k[7])-H)<=2 and set(range(int(k[7])))<=set(lines(id)),(k[7],len(lines(id))))
    q=same(id,float(k[8]),float(k[9])); ck('...the chart that was sent',q>.9,'%.3f'%q); ck('...with the frequency it began on',k[6]==str(HZ),k[6]); cmd(f'freq 0 {HZ}')
    cmd('app 0 0 wefax'); w(.5); cmd('app 1 0 wefax'); L.clear(); cmd('ac 0 0 wefax all',f'ac 0 0 wefax get|{id}|10'); w(1.5); get(); ck('closed and opened again: still to be had',[x[1] for x in of('k')]==[id] and sorted(lines(id))==list(range(10,int(k[7]))),(of('k'),len(lines(id))))
    # --- in the middle, by itself
    L.clear(); cmd('ac 0 0 wefax set|start|0','ac 0 0 wefax set|join|0'); ck('switched off: the next one goes by',not until(lambda: of('p'),42),of('p'))
    cmd('ac 0 0 wefax set|start|1','ac 0 0 wefax set|join|1'); ck('...joined in the middle',until(lambda: of('p'),25) and of('p')[0][4] in 'jp',of('p')); id=of('p')[0][1]; until(lambda: len(lines(id))>=16,20)
    cmd(f'freq 0 {HZ+5000}'); ck('another frequency: it ends there, kept',until(lambda: of('k'),5) and of('k')[0][1]==id and of('k')[0][11]=='q' and of('k')[0][6]==str(HZ),of('k')); cmd(f'freq 0 {HZ}')
    # --- by hand
    L.clear(); w(1); cmd('ac 0 0 wefax set|join|0','ac 0 0 wefax set|start|0','ac 0 0 wefax now'); ck('started by hand',until(lambda: of('p'),5) and of('p')[0][4]=='n',of('p')); id=of('p')[0][1]; w(4); cmd('ac 0 0 wefax drop'); ck('...and dropped: forgotten',until(lambda: of('x'),3) and of('x')[0][1]==id and not of('k'),of('x'))
    L.clear(); w(1.2); cmd('ac 0 0 wefax now'); w(10); cmd('ac 0 0 wefax keep'); ck('...and kept',until(lambda: of('k'),3) and of('k')[0][11]=='k' and int(of('k')[0][7])>4,of('k'))
    L.clear(); cmd('ac 0 0 wefax get|nope|0'); ck('one it does not have: says so',until(lambda: of('x'),3) and of('x')[0]==['x','nope'],of('x'))
    cmd('ac 0 0 wefax get','ac 0 0 wefax get|x','ac 0 0 wefax set','ac 0 0 wefax set|lpm|77','ac 0 0 wefax set|ioc|-1','ac 0 0 wefax','ac 0 0 wefax get|'+'z'*300+'|-5'); w(1); get(); cmd('ac 0 0 wefax all'); w(.6); get(); ck('nonsense: still there',len(of('k'))>=3 and len(of('k'))<=4,len(of('k')))
    cmd('ac 0 0 wefax now'); w(3); cmd('app 0 0 wefax'); w(.5); cmd('app 1 0 wefax'); L.clear(); cmd('ac 0 0 wefax all'); ck('closed in the middle of one: what came is kept',until(lambda: of('k') and of('k')[-1][11]=='k',3),of('k')[-1:])
    ck('never on the air',on()=='0')
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'WeFax: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
