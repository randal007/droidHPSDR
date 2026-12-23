"""The WSPR beacon on this PC, against the simulated radio: when it keys, how strong, what ends it, what it refuses. (Decoding
and when it sends: tools/wspr/build.sh.) Run by tools/host-test/run.sh; WSPR's clock jumps from slot to slot, about 4 minutes."""
import subprocess,socket,time,os,shutil,sys,threading,queue
S=sys.argv[1]; P=S+'/props-wspr'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
# the simulator with a matched antenna and a WSPR band (the plain one's SWR is 7: the beacon would stop)
BAND=os.path.abspath('build-android/wspr/bandsim')
sim=subprocess.Popen([BAND,'-hermeslite2'],stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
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
T=['0']*8; ends=[]
def st():
    """the beacon: period sending slot mw dbm why stops text"""
    global T
    cmd('wget 0 0')
    for x in line().split('~'):
        f=x.split('|')
        if f[0]=='t': T=f[1:]
        elif f[0]=='e': ends.append(f)
    return T
def w(t=.4): time.sleep(t)
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
def go(p=1):
    """the beacon on, 1 slot in p; WSPR's clock to just before the slot it sends in; in it when this returns"""
    cmd('wc 0 0 tx|0'); w(.5); cmd(f'wc 0 0 tx|{p}'); w(.8); cmd('wjump 0 1'); w(3)
DIGU=7
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14095600',f'mode {DIGU} 0','tx 4 40','tx 5 40'); w(1.5)
    d=float(tx()['drive']); cmd('tune 0 1'); w(.7); cmd('cap 1 0'); w(.5); cmd('cap 0 0'); full=float(line().split()[0][5:]); cmd('tune 0 0'); w(.6)
    cmd('wc 0 0 set|VE7XYZ|CN89|1520|500|-1','wspr 1 0'); w(1); st(); ck('opened: off; 0.5 W is 27 dBm',T[0]=='0' and T[3:5]==['500','27'],T)
    cmd('wjump 0 1'); w(3); ck('...and a slot begins without it',on()=='0')
    # --- one over, whole
    cmd('wc 0 0 tx|1'); w(.8); st(); ck('on: waits for the next slot',T[0]=='1' and T[1]=='0' and on()=='0',T); cmd('wjump 0 2','wcap 1 0'); w(1); a=on(); w(1.7); b=on(); st()
    ck('on the air in it, and says what it sends',a+b=='01' and T[1]=='1' and T[7]=='VE7XYZ CN89 27',(a,b,T)); time.sleep(109.4-.7); a=on(); w(2.6); b=on(); cmd('wcap 0 0'); c=dict(zip(('peak','from','to','text'),(x.split('=',1)[1] for x in line().split(' ',3))))
    ck('...until it has gone',a+b=='10',(a,b)); ck('...from 1 s on, 110.6 s long',.9<float(c['from'])<1.12 and 110.5<float(c['to'])-float(c['from'])<110.7,c)
    ck('...it decodes',c['text'].startswith('VE7XYZ CN89 27|15') and abs(float(c['text'].split('|')[1])-1520)<.5,c['text'])
    r=float(c['peak'])/full; ck('...with 0.5 W of the 2 W the drive gives: half TUNE\'s level',.43<r<.53,f'{r:.3f} of TUNE\'s'); ck('...and the drive is where it was',float(tx()['drive'])==d,d)
    cmd('wjump 0 3'); w(1.5); st(); ck('its slot isn\'t decoded',any(e[5:7]==['0','1'] for e in ends),ends[-2:]); w(2.6); st(); ck('one slot in one: the next too',on()=='1',T)
    # --- what ends it
    cmd('wc 0 0 tx|0'); w(.5); st(); ck('off: receive at once',on()=='0' and T[0]=='0',T)
    go(); a=on(); cmd('ptt 0 1'); w(.4); b=on(); st(); cmd('ptt 0 0'); w(.8); c=on(); ck("PTT meanwhile: it is the operator's, the beacon is off",a+b+c=='110' and T[0]=='0' and T[5]=='29',(a,b,c,T))
    for what,do,undo,y in (('Transmit enabled off','txen 0 0','txen 0 1','1'),('another band','freq 0 7038600','freq 0 14095600','27')):
        go(); a=on(); cmd(do); w(1.2); b=on(); st(); ck(f'{what} meanwhile: receive, off, and it says why',a+b=='10' and T[0]=='0' and T[5]==y,(a,b,T)); cmd('wjump 0 1'); w(3); ck('...nothing in the next slot',on()=='0'); cmd(undo); w(1.2)
    go(); a=on(); cmd('wspr 0 0'); w(.6); b=on(); cmd('wspr 1 0'); w(.6); st(); cmd('wjump 0 1'); w(3); ck('closed: receive; opened again: off',a+b+on()=='100' and T[0]=='0',(a,b,T))
    go(); a=on(); cmd('stop 0 0'); line(); cmd('start 0 0'); line(); w(1.5); st(); ck('the radio stopped and started: receive, off',a+on()=='10' and T[0]=='0',T)
    # --- what it doesn't start with
    for what,do,undo,y in (('Transmit off','txen 0 0','txen 0 1','1'),('USB instead of USB-D','mode 1 0',f'mode {DIGU} 0','23'),('RIT on','rit 1 200','rit 0 0','24'),('out of band','freq 0 13900000','freq 0 14095600','4'),('a TX timeout of a minute','timeout 0 60','timeout 0 120','33')):
        cmd(do); w(1.2); cmd('wc 0 0 tx|1'); w(1.6); st(); ck(f'{what}: says so at once, and is off',on()=='0' and T[0]=='0' and T[5]==y,T); cmd(undo); w(1.2)
    # --- PTT held when its slot begins: left out, and it goes on
    cmd('wc 0 0 tx|1'); w(.8); cmd('ptt 0 1'); w(.5); st(); ck('PTT while it waits: off (you have the radio)',T[0]=='0' and T[5]=='29',T); cmd('ptt 0 0'); w(.6)
    # --- a CAT program transmits while it waits, and is gone: that ends the program's own, the beacon goes on waiting
    cmd('cat 0 1','cat 3 1'); w(1); k=socket.create_connection(('127.0.0.1',19090),3); cmd('wc 0 0 tx|60'); w(1.5); k.sendall(b'TX;'); w(.5); a=on(); k.close(); w(1.2); b=on(); st()
    ck('a CAT program goes away while it transmits: receive, and the waiting beacon is still on',a+b=='10' and T[0]=='60',(a,b,T)); cmd('wc 0 0 tx|0','cat 0 0'); w(.5)
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'WSPR: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
