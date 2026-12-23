"""JS8 transmit on this PC, against the simulated radio: when it keys, what ends it, what it refuses. (Decoding, answers, the
inbox: tools/js8/build.sh.) Run by tools/host-test/run.sh; in real 15 s slots, about 6 minutes."""
import subprocess,time,os,shutil,sys,threading,queue
S=sys.argv[1]; P=S+'/props-js8'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
sim=subprocess.Popen([S+'/hpsdrsim','-hermeslite2'],stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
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
said=[]; T=['t','0']; A={}; rows=[]
def st():
    """JS8's lines; its transmitter: 0 nothing, 1 waiting, 2 on the air"""
    global T,A
    cmd('jget 0 0')
    for x in line().split('~'):
        f=x.split('|')
        if f[0]=='t': T=f
        elif f[0]=='a': A=dict(k.split('=') for k in f[1].split())
        elif f[0] in 'nxiy': said.append(f)
        elif f[0]=='m': rows.append(f)
    return int(T[1])
def why(): st(); return [f[1] for f in said if f[0]=='x'][-1:] or ['']
def w(t=.4): time.sleep(t)
def into(): return time.time()%15
def nxt(t): time.sleep(15-into()+t)
def cap(): cmd('cap 0 0'); return dict(zip(('peak','from','to','text'),(x.split('=',1)[1] for x in line().split(' ',3))))
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
def go(t='TESTING ONE TWO THREE FOUR FIVE SIX SEVEN EIGHT NINE'):
    """a message of several frames in the slot that comes: on the air when this returns"""
    cmd('jc 0 0 stop'); w(.8)
    if into()>12.5: time.sleep(15-into()+.5)
    cmd('jc 0 0 send|'+t); nxt(1.3)
DIGU=7
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14078000',f'mode {DIGU} 0','tx 4 50','tx 5 50'); w(1.5)
    cmd('tune 0 1'); w(.7); cmd('cap 1 0'); w(.5); full=float(cap()['peak']); cmd('tune 0 0'); w(.6)
    cmd('jc 0 0 set|call|VE7XYZ','jc 0 0 set|grid|CN89','jc 0 0 set|offset|1500','js8 1 0','jc 0 0 snap'); w(1)
    s=st(); ck('opened: on, nothing to send, nothing automatic',s==0 and [A.get(k) for k in ('on','auto','hb','hback','cq')]==['1','0','0','0','0'],A)
    nxt(1.5); ck('...and it stays off the air',on()=='0' and st()==0)
    # --- a message of one frame, whole
    if into()>12.5: time.sleep(15-into()+.5)
    cmd('jc 0 0 cq'); w(); s=st(); ck('CQ: waits for the slot',s==1 and on()=='0',T); time.sleep(max(0,14.4-into())); cmd('cap 1 0'); nxt(.6)
    ck('on the air in it',on()=='1' and st()==2,T); time.sleep(12); a=on(); w(.9); b=on(); c=cap(); ck('...until it has gone',a+b=='10' and st()==0,(a,b,T))
    ck('...from 0.5 s on, 12.64 s long',.43<float(c['from'])<.62 and 12.5<float(c['to'])-float(c['from'])<12.75,c); ck('...with TUNE\'s power',.85<float(c['peak'])/full<1.02,f"{float(c['peak'])/full:.3f} of TUNE's")
    # --- several frames: receive between them, the next in the next slot
    go(); a=on(); f=T; st(); n=int(T[3]); time.sleep(max(0,13.9-into())); b=on(); nxt(1.3); c=on(); st(); ck('several frames: one a slot, receive between',a+b+c=='101' and n>1 and T[2]=='2',(a,b,c,T))
    cmd('jc 0 0 stop'); w(.5); ck('Stop: receive at once',on()=='0' and st()==0,T); nxt(1.3); ck('...and nothing more of it',on()=='0')
    go('K7XYZ HELLO BOB'); st(); r=rows[-1] if rows else []; ck('the list has it, from me and to them: it belongs in their chat',r[8:10]==['VE7XYZ','K7XYZ'] and int(r[6])&1,r)
    said.clear(); cmd('jc 0 0 send|A SECOND ONE|7'); w(.5); s=st(); ck('another one while sending: refused, and the phone gets it back',['y','7','0'] in said and s==2,said)
    said.clear(); cmd('jc 0 0 stop'); w(.8); st(); ck('...and nothing about it after Stop',not [f for f in said if f[0]=='y'] and on()=='0',said)
    if into()>10: nxt(.5)
    said.clear(); cmd('jc 0 0 send|TEST|8'); w(.5); cmd('stop 0 0'); line(); w(1); st(); ck('the radio stops before its slot: given back, and it says so',['y','8','0'] in said and any('radio stopped' in f[1] for f in said if f[0]=='n'),said); cmd('start 0 0'); line(); w(2)
    if into()>10: nxt(.5)
    said.clear(); cmd('jc 0 0 send|TEST|9'); w(.5); cmd('jc 0 0 stop'); w(.8); st(); ck('Stop: not given back',['y','9','1'] in said,said)
    # --- the operator, and what ends it
    go(); a=on(); cmd('ptt 0 1'); w(.4); b=on(); s=st(); cmd('ptt 0 0'); w(.8); c=on(); ck("PTT meanwhile: it is the operator's, JS8 stops",(a+b+c,s)==('110',0) and why()==['29'],(a,b,c,said[-2:]))
    go(); cmd('txen 0 0'); w(.6); ck('Transmit enabled off: receive, and it says why',on()=='0' and st()==0 and why()==['1'],said[-2:])
    cmd('jc 0 0 send|TEST'); w(.6); s=st(); nxt(1); ck('...and starts nothing with it off',on()=='0' and st()==0,(s,said[-2:])); cmd('txen 0 1')
    go(); cmd('freq 0 7078000'); w(1.5); ck('another band meanwhile: receive, nothing goes on there',on()=='0' and st()==0 and why()==['27'],said[-2:]); nxt(1.3); ck('...not in the next slot either',on()=='0'); cmd('freq 0 14078000'); w(1.5)
    go(); cmd('timeout 0 3'); w(3); ck('the TX timeout ends it',on()=='0' and st()==0 and why()==['5'],said[-2:]); cmd('timeout 0 120')
    # --- what sends by itself goes off with it
    cmd('jc 0 0 stop'); w(.8)
    if into()>12: time.sleep(15-into()+.5)
    cmd('jc 0 0 auto|1','jc 0 0 autocq|1'); w(.4); st(); a=A['auto']+A['cq']; nxt(1.3); b=on(); cmd('jc 0 0 stop'); w(.5); st(); ck('auto CQ sends; Stop ends it too',(a,b,A['cq'],on())==('11','1','0','0'),(a,b,A))
    cmd('jc 0 0 autocq|1'); w(.3); cmd('js8 0 0'); w(1); a=on(); cmd('js8 1 0','jc 0 0 snap'); w(1); st(); nxt(1.3)
    ck('closed and opened again: AUTO and auto CQ are off, nothing goes out',a+on()+A['auto']+A['cq']=='0000',A)
    go(); cmd('js8 0 0'); w(.6); ck('closed while sending: receive',on()=='0'); cmd('js8 1 0'); w(.5)
    # --- what it doesn't start with
    for what,do,undo,y in (('USB instead of USB-D','mode 1 0',f'mode {DIGU} 0','23'),('RIT on','rit 1 200','rit 0 0','24'),('a frequency outside the TX filter','jc 0 0 set|offset|2940','jc 0 0 set|offset|1500','25'),('out of band','freq 0 13900000','freq 0 14078000','4')):
        cmd('jc 0 0 stop',do); w(1.6)
        if into()>12: time.sleep(15-into()+.5)
        said.clear(); cmd('jc 0 0 send|TEST'); nxt(1); a=on(); ck(f'{what}: not sent, and it says why',a=='0' and st()==0 and why()==[y],said[-3:])
        cmd(undo); w(1.2)
    go(); cmd('stop 0 0'); line(); cmd('start 0 0'); line(); w(1.5); ck('the radio stopped and started: receive',on()=='0' and st()==0,T)
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'JS8: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
