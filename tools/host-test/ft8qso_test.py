"""Whole FT8 (FT4, FT2: MODE=) QSOs through the simulated radio, against stations that answer (tools/ft8/robot.c): the app decodes them, sends,
and they decode what the radio got. Run by tools/host-test/run.sh; about 4 minutes."""
import subprocess,time,os,shutil,sys,threading,queue
S=sys.argv[1]; MODE=os.environ.get('MODE','FT8'); T={'FT8':1,'FT4':.6,'FT2':.4}[MODE]; os.environ['ROBOT_MODE']=MODE[2]; P=S+'/props-ft8q'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
sim=subprocess.Popen([os.environ['OUT']+'/../ft8/robotsim','-hermeslite2'],stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app.log','w'),text=True,cwd=S)
Q=queue.Queue()
def rd():
    for l in app.stdout:
        i=l.find('@@ ')
        if i>=0: Q.put(l[i+3:].strip())
threading.Thread(target=rd,daemon=True).start()
def cmd(*s): app.stdin.write('\n'.join(s)+'\n'); app.stdin.flush()
lines=[]
def st():
    cmd('ftget 0 0'); a,_,l=Q.get(timeout=60).partition('#'); lines.extend(x.split(',') for x in l.split('~') if x); return a.split('|')
def until(f,t):
    e=time.time()+t
    while time.time()<e:
        s=st()
        if f(s): return s
        time.sleep(.3)
    return None
res=[]
def ck(n,ok,i=''): res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+n+(f'   [{i}]' if i!='' else ''),flush=True)
def sentlist(): return [x[5] for x in lines if x[6]=='-1']
def logged(): return [x[5] for x in lines if x[6]=='-2']
try:
    l=Q.get(timeout=60); ck('radio starts',l.startswith('start 0'),l)
    cmd('txen 0 1','freq 0 14074000','mode 7 0','tx 4 50','fc 0 0 opts|VE7XYZ|CN89|1|6|1500|0||0',f'fc 0 0 mode|{MODE}','ft8 1 0')
    got=until(lambda s: any(x[5]=='CQ K1ABC FN42' for x in lines),60); m=next((x for x in lines if x[5]=='CQ K1ABC FN42'),None)
    ck('the band is decoded: K1ABC calls CQ',m,[x[5] for x in lines][:12])
    P2={'FT8':15,'FT4':7.5,'FT2':3.75}[MODE]; seen=set()     # the phone's full auto goes by it: known soon after the slot, before the next one's decode
    for _ in range(40):
        cmd('ftstat 0 0'); f=Q.get(timeout=60).split(','); now=time.time(); seen.add((int(f[7])%int(P2*1000),round((now-int(f[7])/1000)/P2-.5) if now-int(f[7])/1000>P2*.7 else 'early')); time.sleep(.2)
    ck('which slot was decoded, by its start',all(a==0 for a,_ in seen) and 'early' not in [b for _,b in seen],seen)
    if m:
        ck('...where it is',abs(float(m[4])-1200)<8 and abs(float(m[3]))<.3,m)
        cmd(f'fc 0 0 call|{m[1]}|1200|{m[2]}|{m[5]}')
        s=until(lambda s: logged() and s[0]=='0',110*T); ck('a call: the whole QSO by itself, logged, TX off',s and s[10]=='20',(s,sentlist()))
        q=logged()[0].split('|') if logged() else []; ck('...with both reports and the grid',q[:2]==['K1ABC','FN42'] and q[2] and q[3]=='-09' and q[7]==MODE,q)
        t=sentlist(); ck('...the right messages, none twice',[x.split()[-1][:1] for x in dict.fromkeys(t)]==['C','R','7'] and t[-1]=='K1ABC VE7XYZ 73' and len(t)<=4,t)
    n=len(sentlist()); cmd('fc 0 0 cq'); s=until(lambda s: len(logged())>1 and s[2]=='6',130*T)
    ck('CQ: W9ZZZ answers, the QSO, logged, and CQ again',s and s[0]=='1' and logged()[-1].startswith('W9ZZZ|EN52|'),(s,sentlist()[n:],logged()))
    time.sleep(3*T)   # they decode our RR73 at the slot's end
    cmd('fc 0 0 halt'); time.sleep(.5); s=st(); ck('Halt: off',s[0]+s[1]=='00',s)
    sim_log=open(S+'/sim.log').read(); ck('both of them have it in their log too','K1ABC logged VE7XYZ' in sim_log and 'W9ZZZ logged VE7XYZ' in sim_log)
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'{MODE} QSOs: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
