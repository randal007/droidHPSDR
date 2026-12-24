"""JTTY (apps/jtty/) on this PC, against the simulated radio: messages heard through the real receiver, sent through the real
transmitter and read back, stopped, refused, closed. (The modem itself: tools/jtty/build.sh.) Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue
S=sys.argv[1]; P=S+'/props-jtty'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
TT=os.path.abspath('build-android/jtty/jtty_test'); W=S+'/band.f32'; C=S+'/sent.f32'
subprocess.run([TT,'make',W,'1500','CQ K1ABC CQ','1700','W9XYZ 599 012'],check=True)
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
L=[]                                                # all that came since new()
def get(): cmd('aget 0 0 jtty'); L.extend(x.split('|') for x in line().split('~') if x); return L
def of(k): get(); return [f for f in L if f[0]==k]
def new(): get(); L.clear()
def st(tag): return ''.join(f[2] for f in of('t') if f[1]==tag)
def why(): return [f[1] for f in of('e')]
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
def key(tag,n,hz,his='',nr=7): return f'ac 0 0 jtty key|{tag}|{n}|{hz}|VE7XYZ|{his}|{nr}'
def send(tag,hz,t): return f'ac 0 0 jtty send|{tag}|{hz}|{t}'
def read(): cmd('fcap 0 0 x'); c=line(); r=subprocess.run([TT,'read',C],capture_output=True,text=True).stdout; return [x.split('\t') for x in r.splitlines()],c
LONG='THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG AND AGAIN OVER THE LAZY DOG'
DIGU=7
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14090000',f'mode {DIGU} 0','fpre 2 0','tx 4 40','tx 5 40'); w(1.5)
    # --- hear
    cmd('app 1 0 jtty'); w(1); ck('opened: nothing on the air',on()=='0' and not of('e'))
    whole=lambda t,hz: [f for f in of('m') if f[7]=='1' and f[8].strip()==t and abs(float(f[3])-hz)<3]
    ck('hears a CQ',until(lambda: whole('CQ K1ABC CQ',1500),60),of('m')[-3:]); ck('...and another station beside it',until(lambda: whole('W9XYZ 599 012',1700),30),[f[8] for f in of('m')])
    m=whole('W9XYZ 599 012',1700); ids=[f for f in of('m') if m and f[1]==m[0][1]]; ck('...which grows piece by piece, one line',len(ids)>1 and len(ids[0][8].strip())<len(m[0][8].strip()),[f[8] for f in ids]); ck('...with its strength',m and -4<float(m[0][4])<4,m[:1])
    new(); ok_=until(lambda: any(f[7]=='0' for f in of('m')),40); m=[f for f in L if f[0]=='m' and f[7]=='0'][-1:]; cmd('ac 0 0 jtty forget|14091000'); w(.8); l=[f for f in of('m')+of('f')]; e=[f for f in L if f[0]=='m' and m and f[1]==m[0][1]]
    ck('the dial moves: a half message ends as not whole, then it says from where the new ones are',ok_ and e[-1][6:8]==['1','1'] and L.index(e[-1])<L.index(['f','14091000']),(e[-1:],[f for f in L if f[0]=='f']))
    # --- send
    new(); cmd('fcap 1 0 '+C,key('a',1,1500)); w(1.2); a=on(); ck('F1 goes out',a=='1' and until(lambda: why()==['20'],20) and on()=='0',(a,why())); r,c=read(); ck('...on the air: that, where it should be',[x[2] for x in r]==['CQ VE7XYZ CQ'] and abs(float(r[0][0])-1500)<2,(r,c)); s=st('a'); ck('...and said so as it went',s[0]=='w' and 'a' in s and s[-1]=='d',s)
    ck("...our own isn't taken for a station",not [f for f in of('m') if 'VE7XYZ' in f[8]])
    new(); cmd('fcap 1 0 '+C,key('b',3,1400,'K1ABC'),key('c',2,1400,'W9XYZ',8)); w(.3); cmd(send('d',1400,'HELLO')); ck('three at once: one over',until(lambda: why()==['20'],40),why()); r,c=read(); ck('...all read, in order',[x[2] for x in r]==['K1ABC TU CQ VE7XYZ CQ','W9XYZ 599 008','HELLO'],r); ck('...each said when it was out',[st(t)[-1] for t in 'bcd']==['d']*3,[st(t) for t in 'bcd'])
    new(); cmd(key('e',1,1500),send('f',1650,'QRL')); ck('another frequency: an over of its own after it',until(lambda: st('f').endswith('d'),30) and st('e').endswith('d') and why()==['20'] and on()=='0',(st('e'),st('f'),why()))
    # --- what ends it
    new(); cmd(send('g',1500,LONG),send('h',1500,'NEXT')); w(4); a=on(); cmd('ac 0 0 jtty stop'); w(1); ck('Stop: receive within the second, the rest not sent',a+on()=='10' and st('g')[-1]=='x' and st('h')[-1]=='n' and why()==['20'],(a,st('g'),st('h'),why())); w(2); ck('...nothing later',on()=='0')
    new(); cmd(send('i',1500,LONG)); w(3); a=on(); cmd('ptt 0 1'); w(.4); b=on(); cmd('ptt 0 0'); w(.8); ck("PTT meanwhile: it is the operator's",a+b+on()=='110' and why()==['29'] and st('i')[-1]=='x',(a,b,why(),st('i')))
    for what,do,undo,y in (('Transmit off','txen 0 0','txen 0 1','1'),('another frequency','freq 0 14093000','freq 0 14090000','27')):
        new(); cmd(send('j',1500,LONG),send('k',1500,'NEXT')); w(3); a=on(); cmd(do); w(1.2); b=on(); ck(f'{what} meanwhile: receive, and it says why',a+b=='10' and why()==[y] and st('j')[-1]=='x' and st('k')[-1]=='n',(a,b,why(),st('j'),st('k'))); cmd(undo); w(2.5); ck("...and the rest doesn't go out later",on()=='0')
    b=''
    for i in range(6): cmd(send(f'l{i}',1500,LONG),'app 0 0 jtty'); w(1.2); b+=on(); cmd('app 1 0 jtty'); w(.3)
    ck('sent and closed at once: never left on the air',b=='000000',b)
    for what,do,undo,y in (('Transmit off','txen 0 0','txen 0 1','1'),('USB instead of USB-D','mode 1 0',f'mode {DIGU} 0','23'),('out of band','freq 0 13900000','freq 0 14090000','4')):
        cmd(do); w(1.2); new(); cmd(key('m',1,1500)); w(1); ck(f'{what}: says so at once, not sent',on()=='0' and why()==[y] and st('m')[-1]=='n',(why(),st('m'))); cmd(undo); w(1.2)
    new(); cmd(key('n',2,1500,'K1ABC/P'),key('o',2,1500),send('p',1500,' '),'ac 0 0 jtty key','ac 0 0 jtty send','ac 0 0 jtty send|q','ac 0 0 jtty key|r|99|1500|VE7XYZ|K1ABC|1','ac 0 0 jtty key|s|2|-5|VE7XYZ|K1ABC|-3','ac 0 0 jtty stop'); w(1.5); ck('calls that do not fit, nothing to send, nonsense: nothing is keyed',on()=='0' and st('n')[-1]=='c',[f[1:3] for f in of('t')])
    new(); cmd(send('t',1500,LONG)); w(3); a=on(); cmd('app 1 0 psk'); w(.7); ck('another app opened meanwhile: receive',a+on()=='10',a); cmd('app 1 0 jtty'); w(1); ck('opened again: nothing on the air',on()=='0')
    new(); ck('...and it hears again',until(lambda: whole('CQ K1ABC CQ',1500),60))
    new(); cmd(send('u',1500,LONG)); w(3); a=on(); cmd('stop 0 0'); line(); w(.5); cmd(send('v',1500,'LATER')); w(1.6); cmd('start 0 0'); line(); w(2.5); ck("the radio stopped and started: what was asked for meanwhile doesn't go out",a+on()=='10' and st('v')[-1:]!='d',(a,why(),st('v')))
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'JTTY: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
