"""Transverter bands on this PC: what the (simulated) radio is tuned to and told. Run by tools/host-test/run.sh.
(No real transverter has been tried: Randal has none.)"""
import subprocess,socket,time,os,shutil,sys,threading,queue,re
S=sys.argv[1]; P=S+'/props-xvtr'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
def start_sim():
    global sim
    sim=subprocess.Popen(['stdbuf','-oL',S+'/hpsdrsim','-hermeslite2'],stdin=subprocess.PIPE,stdout=open(S+'/sim-xvtr.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
def launch():
    global app,Q
    q=Q=queue.Queue()
    app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app-xvtr.log','a'),text=True,cwd=S)
    def rd(a):
        for l in a.stdout:
            i=l.find('@@ ')
            if i>=0: q.put(l[i+3:].strip())
    threading.Thread(target=rd,args=(app,),daemon=True).start()
def line(t=60):
    try: return Q.get(timeout=t)
    except queue.Empty: return 'TIMEOUT'
def cmd(*s): app.stdin.write('\n'.join(s)+'\n'); app.stdin.flush()
def w(t=.6): time.sleep(t)
def wire(name):
    """the last value the radio was sent"""
    m=re.findall(name+r'= [0-9a-f]+ \( *(-?\d+)\)',open(S+'/sim-xvtr.log',errors='replace').read()); return int(m[-1]) if m else None
rx=lambda: wire('RX FREQ1'); tx=lambda: wire('TX FREQ'); pa=lambda: wire('HermesLite2 PA enable'); oc=lambda: wire('OpenCollector')
def page():
    cmd('xvget 0 0'); l=line(); h,*r=l.strip('~').split('~'); d=dict(x.split('=') for x in h.split() if '=' in x); return {k:int(v) for k,v in d.items()},[x.split('|') for x in r]
def f(): return page()[0]['f']
def xv(slot,title,a=0,b=0,lo=0,err=0,gain=0,dis=1,cal=53.0): cmd(f'xv {slot} 0 {title} {a} {b} {lo} {err} {gain} {dis} {cal}'); r=line(); w(.3); return r=='xv 1'
def onair(): cmd('txget 0 0'); return 'onair=1' in line()
def ptt(t=.8):
    e=time.time()+t
    while time.time()<e: cmd('ptt 0 1'); time.sleep(.2)
td=lambda: wire('TX DRIVE')
def pas(): return [int(x) for x in re.findall(r'HermesLite2 PA enable= [0-9a-f]+ \( *(\d+)\)',open(S+'/sim-xvtr.log',errors='replace').read())]
def drive(): cmd('txget 0 0'); return line().split('drive=')[1].split()[0]
def mark(): return os.path.getsize(S+'/sim-xvtr.log')
def radio_on(m,ok):
    """since the mark m, while the radio transmitted: only on frequencies that are ok, with the PA and the drive as they were"""
    t=open(S+'/sim-xvtr.log',errors='replace').read(); ptt=f_=None; bad=[]
    for x in re.finditer(r'( PTT|HermesLite2 PA enable|TX FREQ|TX DRIVE)= [0-9a-f]+ \( *(\d+)\)',t):
        n,v=x[1],int(x[2]); new=x.start()>=m
        if n==' PTT': ptt=v
        elif n=='TX FREQ': f_=v
        else:
            if new and ptt: bad.append((n,v))
        if new and ptt and not ok(f_): bad.append(f_)
    return bad
on2=lambda x: 28*M<=x<=32*M
M=1000000; X=24
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
try:
    open(S+'/app-xvtr.log','w').close(); start_sim(); launch(); l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14200000','mode 1 0'); w(1)
    ck('no transverter bands at first',page()[1]==[] and rx()==14200000,rx())
    cmd('freq 0 144200000'); w(); ck('144 MHz without one: not taken',f()==14200000 and rx()==14200000)
    # --- what isn't possible is refused
    ck('nonsense is refused',not any([xv(0,'2m',148*M,144*M,116*M),xv(0,'2m',0,148*M,116*M),xv(0,'2m',144*M,148*M,0),xv(0,'2m',144*M,148*M,150*M),xv(0,'2m',144*M,900*M,116*M),xv(10,'2m',144*M,148*M,116*M),xv(-1,'2m',144*M,148*M,116*M),xv(0,'|=|',144*M,148*M,116*M),xv(0,'2m',144*M,148*M,116*M,err=2*M),xv(0,'2m',144*M,148*M,116*M,gain=500)]) and page()[1]==[])
    ck('2 m is taken',xv(0,'2_m',144*M,148*M,116*M)); p=page()[1]; ck('...and listed',p==[['0','2 m','144000000','148000000','116000000','0','0','1','53.0']],p)
    ck('...and the radio stays where it was',rx()==14200000)
    # --- receive
    cmd('freq 0 144200000'); w(); s=page()[0]; ck('144.200: the radio tunes 28.200',s['f']==144200000 and s['band']==X and rx()==28200000,f'{s} {rx()}')
    bad=[]
    for x in (144000000,144000001,145123456,147999999,148000000,144200000):
        cmd(f'freq 0 {x}'); w(.3)
        if f()!=x or abs(rx()-(x-116*M))>3000:   # while tuning the radio's middle stays, the receiver moves in what it gets (scroll_test.py)
            bad.append((x,f(),rx()))
    ck('all over the band, the radio near enough to hear it',not bad,bad or '')
    cmd('freq 0 14200000'); w(); ck('back to 20 m',rx()==14200000 and page()[0]['band']==7); cmd('band 24 0'); w(); s=page()[0]; ck('the band button: back on 2 m',s['band']==X and 144*M<=s['f']<=148*M and rx()==s['f']-116*M,f'{s} {rx()}'); cmd('band 30 0','band 99 0','band -1 0'); w(.3); ck('bands not in use: nothing',page()[0]['band']==X)
    cmd('freq 0 144200000'); w(.3)
    # --- the edges (deskHPSDR drops the LO there)
    cmd('freq 0 148020000'); w(); ck('just past the edge (vfo.c allows 25 kHz)',f()==148020000 and rx()==32020000)
    for x in (200000000,500000000,1000000000000,61440001,0,-5): cmd(f'freq 0 {x}'); w(.15)
    w(.3); ck('past that: not taken',f()==148020000 and rx()==32020000,f'{f()} {rx()}'); cmd('freq 0 144200000'); w(.3)
    cmd('cat 0 1'); w(.8); k=socket.create_connection(('127.0.0.1',19090),3); w(.3); bad=[]
    for x in (500000000,177500000,160000000,115999999,99999999999):
        k.sendall(b'FA%011d;'%x); w()
        if f()!=144200000 or rx()!=28200000: bad.append((x,f(),rx()))
    ck('a program sends it there: straight back',not bad,bad or '')
    g=[]
    for x in (148500000,150000000,143000000,120000000): k.sendall(b'FA%011d;'%x); w(.4); g.append((f()==x,rx()==x-116*M,page()[0]['band']==X))
    k.sendall(b'FA00148500000;'); w(.4); cmd('ptt 0 1'); w(.3); cmd('ptt 0 1'); w(.3); a=onair(); cmd('ptt 0 0'); w(.4); ck('a program goes past the edge: receives there, does not transmit',all(all(x) for x in g) and not a,f'{g} {a}')
    cmd('freq 0 148450000'); w(.4); ck('...the screen can still tune there, and back',f()==148450000 and (cmd('freq 0 144200000'),w(.4),f())[2]==144200000)
    cmd('ctun 1 0'); w(.3); k.sendall(b'FA00145500000;'); w(.4); cmd('freq 0 145510000'); w(.4); h=(f(),rx()); k.sendall(b'FA00999000000;'); w(.5); ck('CTUN: back to where it was',(f(),rx())==h,f'{h} {f()} {rx()}'); cmd('ctun 0 0'); w(.4)
    k.sendall(b'FA00145500000;'); w(); ck('a program tunes inside the band',f()==145500000 and rx()==29500000); fb,d=page()[0]['fb'],drive(); k.sendall(b'FB00999000000;'); w(); ck('VFO B the same, and the drive stays',page()[0]['fb']==fb and drive()==d,page()[0]); k.close(); cmd('cat 0 0','freq 0 147990000'); w(.4)
    cmd('ctun 1 0'); w(.4); cmd('freq 0 148010000'); w(.4); a=(f(),rx()); cmd('freq 0 148060000'); w(); b=rx(); cmd('ctun 0 0'); w(.4); ck('CTUN over the edge: always tunable',28*M-25000<=a[1]<=32*M+25000 and 28*M<=b<=32*M+100000 and 28*M<=rx()<=32*M+100000,f'{a} {b} {rx()}')
    # --- transmit
    cmd('freq 0 144200000'); w(.5); ptt(); a=onair(); t,p=tx(),pa(); cmd('ptt 0 0'); w(.9); ck('transmit: 28.200, the PA off',a and t==28200000 and p==0 and not onair(),f'{a} {t} {p}')
    cmd('tune 0 1'); w(.8); a=onair(); t,p=tx(),pa(); cmd('tune 0 0'); w(.8); ck('TUNE the same',a and t==28200000 and p==0,f'{t} {p}')
    cmd('freq 0 148010000'); w(.4); ptt(.5); a=onair(); cmd('ptt 0 0'); w(.5); ck('past the edge: no transmit',not a); cmd('freq 0 14200000'); w(.5); ptt(); a=onair(); t,p=tx(),pa(); cmd('ptt 0 0'); w(.9); ck('20 m: 14.200, the PA on',a and t==14200000 and p==1,f'{t} {p}')
    xv(0,'2_m',144*M,148*M,116*M,dis=0); cmd('freq 0 144200000'); w(.5); ptt(); t,p=tx(),pa(); cmd('ptt 0 0'); w(.9); ck('"Disable PA" off: the PA on',t==28200000 and p==1,f'{t} {p}'); xv(0,'2_m',144*M,148*M,116*M); w(.4); ck('...and on again: off',pa()==0)
    # --- the drive: worked out with each band's PA calibration
    cmd('tx 7 0','freq 0 14200000','tx 4 100'); w(.5); a=td(); cmd('freq 0 144200000'); w(.5); b=td(); cmd('freq 0 14200000'); w(.5); c=td(); ck('the drive follows the band when a frequency is typed',a==240 and b==0 and c==240,f'{a} {b} {c}')
    cmd('freq 0 144200000'); w(.5); xv(0,'2_m',144*M,148*M,116*M,cal=38.8); w(.4); a=td(); xv(0,'2_m',144*M,148*M,116*M); w(.4); ck('...and when the calibration is changed',a==240 and td()==0,f'{a} {td()}')
    cmd('cat 0 1','freq 0 147990000'); w(.8); k=socket.create_connection(('127.0.0.1',19090),3); w(.3); ptt(.4); a=onair(); n=len(pas()); k.sendall(b'FA00148500000;'); ptt(1); b=onair(); cmd('freq 0 147990000'); ptt(.6); c=onair(); cmd('ptt 0 0'); w(.4); ptt(.5); e=onair(); cmd('ptt 0 0'); w(.8); ck('past the edge while transmitting: receive until PTT is let go, the PA never on',a and not b and not c and e and 1 not in pas()[n:],f'{a} {b} {c} {e} {pas()[n:]}')
    cmd('freq 0 144200000'); w(.5); ptt(.4); a=onair(); n=len(pas()); k.sendall(b'FA00500000000;'); ptt(1); b=onair(); cmd('ptt 0 0'); w(.6); ck('a frequency out of reach while transmitting: receive, the PA never on',a and not b and f()==144200000 and 1 not in pas()[n:],f'{a} {b} {f()} {pas()[n:]}')
    ptt(.4); a=onair(); m=mark(); cmd('freq 0 14200000'); w(.15); ptt(.8); b=onair(); q=radio_on(m,on2); cmd('ptt 0 0'); w(.6); ck('to 20 m while transmitting on 2 m: receive, and not a moment on 20 m',a and not b and not q,f'{a} {b} {q}')
    cmd('freq 0 144200000'); w(.5); ptt(.5); cmd('ptt 0 0','freq 0 14200000'); w(.8); ptt(.5); a=onair(); cmd('ptt 0 0'); w(.8); ck('PTT let go, then another band at once: the next PTT works',a)
    cmd('freq 0 144200000'); w(.5); ptt(.4); a=onair(); m=mark(); cmd('band 7 0'); ptt(.6); b=onair(); q=radio_on(m,on2); cmd('ptt 0 0'); w(.6); ck('the band button while transmitting on 2 m: receive',a and not b and not q,f'{a} {b} {q}')
    for n,c in (('a program',lambda: k.sendall(b'FA00014200000;')),('a memory',lambda: cmd('mem 0 5')),('A<>B',lambda: cmd('vfoop 2 0'))):
        cmd('freq 0 14200000'); w(.4); cmd('mem 1 5','vfoop 0 0','freq 0 144200000'); w(.5); ptt(.4); a=onair(); m=mark(); c(); ptt(.6); b=onair(); q=radio_on(m,on2); g=f(); cmd('ptt 0 0'); w(.8); ck(f'{n} to 20 m while transmitting on 2 m: receive, and not a moment on 20 m',a and not b and not q and g==14200000,f'{a} {b} {q} {g}')
    cmd('freq 0 144200000'); w(.5); ptt(.4); a=onair(); cmd('vfoop 0 0'); ptt(.5); b=onair(); cmd('ptt 0 0'); w(.8); ck('A>B while transmitting on 2 m: goes on',a and b)
    cmd('freq 0 14200000'); w(.4); cmd('tx 4 100'); ptt(.4); a=onair(); m=mark(); cmd('band 24 0'); ptt(.6); b=onair(); q=radio_on(m,lambda x: x==14200000); cmd('ptt 0 0'); w(.8); ck('from 20 m to 2 m while transmitting: receive, and not a moment into the transverter',a and not b and not q and rx()>28*M and td()==0,f'{a} {b} {q} {rx()} {td()}')
    xv(0,'2_m',144*M,148*M,116*M,dis=0); cmd('freq 0 147990000'); w(.5); ptt(.4); a=onair(); m=mark(); k.sendall(b'FA00148500000;'); ptt(.6); b=onair(); q=radio_on(m,on2); cmd('ptt 0 0'); w(.8); ck('past the edge with the PA on: not a moment there',a and not b and not q and f()==148500000,f'{a} {b} {q} {f()}')
    cmd('freq 0 144200000'); w(.4); cmd('vfoop 0 0'); w(.3); cmd('freq 0 14200000','vfoop 3 0'); w(.6); ptt(.4); a=onair(); m=mark(); cmd('vfoop 3 0'); ptt(.6); b=onair(); q=radio_on(m,on2); cmd('ptt 0 0'); w(.8); ck('split off while transmitting on 2 m: receive, and not a moment on 20 m',a and not b and not q,f'{a} {b} {q}'); xv(0,'2_m',144*M,148*M,116*M)
    cmd('freq 0 14200000'); w(.4); ptt(.4); a=onair(); cmd('freq 0 7100000'); ptt(.5); b=onair(); p=pa(); cmd('ptt 0 0'); w(.8); ck('from 20 m to 40 m: goes on, as in deskHPSDR',a and b and p==1)
    cmd('tx 7 1','freq 0 14200000'); w(.4); cmd('tx 4 100'); w(.3); cmd('freq 0 144200000'); w(.4); cmd('tx 4 1'); w(.3); xv(0,'2_m',144*M,148*M,116*M,cal=38.8); ptt(.4); a=onair(); m=mark(); cmd('band 7 0'); ptt(.6); b=onair(); q=radio_on(m,on2); cmd('ptt 0 0'); w(.8); ck('drive per band, 1 % on 2 m and 100 % on 20 m: the change sends no drive to 2 m',a and not b and not q and td()==240,f'{a} {b} {q} {td()}')
    xv(0,'2_m',144*M,148*M,116*M); cmd('tx 7 0','tx 4 100','cat 3 1','freq 0 14200000'); w(.5); k.sendall(b'TX;'); w(.5); a=td(); k.sendall(b'RX;'); w(.03); m=mark(); k.sendall(b'FA00144200000;TX;'); w(.7); q=radio_on(m,lambda x: x==14200000); k.sendall(b'RX;'); w(.6); k.sendall(b'TX;'); w(.5); b,c=onair(),td(); k.sendall(b'RX;'); w(.8); ck('RX, another band and TX right behind each other: not while 20 m is still going, then with its own drive',a==240 and not q and b and c==0,f'{a} {b} {c}'); cmd('cat 3 0','tx 4 50')
    cmd('tx 7 1','freq 0 14200000'); w(.4); cmd('tx 4 100'); w(.3); cmd('freq 0 144200000'); w(.4); cmd('tx 4 1'); w(.3); k.sendall(b'FB00144300000;'); w(.3); k.sendall(b'FB00014200000;'); w(.4); ck('the other VFO goes to 20 m: the drive on 2 m stays',drive()=='1',drive())
    cmd('freq 0 14200000'); w(.4); a=drive(); cmd('freq 0 144200000'); w(.4); ck('drive per band: each its own when tuned there',a=='100' and drive()=='1',f'{a} {drive()}'); cmd('tx 4 0'); w(.2); z=drive(); cmd('freq 0 14200000'); w(.4); cmd('save 0 0'); w(.3); cmd('freq 0 144200000'); w(.4); ck('a band set to 0 % comes back at 1 %, not with the other one\'s drive',z=='0' and drive()=='1',f'{z} {drive()}')
    cmd('tx 4 0','tx 5 0'); w(.3); cmd('tune 0 1'); w(.5); a=onair(); cmd('tune 0 0'); w(.6); cmd('mget 0 0'); g=line(); ck('0 % stays 0 % through a TUNE','drive=0 tunedrive=0 ' in g and a,g); cmd('tx 7 0','tx 4 50')
    cmd('freq 0 14200000'); w(.6); sim.stdin.write(b'p'); sim.stdin.flush(); w(.5); a=onair(); m=mark(); cmd('freq 0 144200000'); w(.8); b,t=onair(),tx(); q=radio_on(m,lambda x: x==14200000); sim.stdin.write(b'p'); sim.stdin.flush(); w(.6); ck('the radio\'s own PTT held over the change: the radio stays on 20 m until it is let go',a and not b and not q and t==14200000 and tx()==28200000,f'{a} {b} {t} {tx()}')
    xv(4,'vlf',10000,500000,-20*M); cmd('freq 0 136000'); w(.4); a=rx(); cmd('freq 0 1000000'); w(.4); ck('from a low-band converter to what the radio tunes itself',a==20136000 and rx()-1000000 in (0,500),f'{a} {rx()}'); xv(4,'-'); w(.4); cmd('mode 1 0')
    # a transverter for a band the app could also tune itself
    xv(5,'6m',50*M,54*M,22*M); cmd('freq 0 53990000','mode 1 0'); w(.5); a=(page()[0]['band'],rx()); ptt(.4); b=onair(); n=len(pas()); k.sendall(b'FA00054100000;'); ptt(.8); c=onair(); cmd('ptt 0 0'); w(.6); d=(page()[0]['band'],f(),rx()); ck('6 m: past its edge the LO stays, and transmit ends',a==(29,31990000) and b and not c and d==(29,54100000,32100000) and 1 not in pas()[n:],f'{a} {b} {c} {d} {pas()[n:]}')
    cmd('freq 0 14200000'); w(.4); a=rx(); k.sendall(b'FA00033000000;'); w(.4); ck('...and HF is the radio itself',a==14200000 and rx()==33000000,f'{a} {rx()}'); xv(5,'-'); w(.4)
    n=len(pas()); cmd('cat 3 1','freq 0 14200000','tx 4 100'); w(.5); k.sendall(b'FA00144200000;TX;'); w(.6); a,b=onair(),td(); k.sendall(b'RX;'); w(.8); ck('a frequency and TX in one go: the drive is right',a and b==0,f'{a} {b}'); cmd('cat 3 0'); k.close(); cmd('cat 0 0','ptt 0 0','tx 4 50','freq 0 144200000'); w(.8)
    cmd('vfoop 0 0'); w(.3); cmd('freq 0 14200000'); w(.3); cmd('vfoop 2 0'); w(.4); cmd('vfoop 3 0'); w(.6); s=page()[0]; ptt(); t,p,r=tx(),pa(),rx(); cmd('ptt 0 0'); w(.9); ck('split, 2 m receive and 20 m transmit: 14.200, the PA on',s['f']==144200000 and s['fb']==14200000 and r==28200000 and t==14200000 and p==1,f'{s} {r} {t} {p}')
    cmd('vfoop 2 0'); w(.6); ptt(); t,p,r=tx(),pa(),rx(); cmd('ptt 0 0'); w(.9); ck('split the other way: 28.200, the PA off',r==14200000 and t==28200000 and p==0,f'{r} {t} {p}'); cmd('vfoop 3 0'); w(.4); cmd('freq 0 144200000'); w(.5)
    cmd('ptt 0 1'); w(.4); xv(0,'2_m',144*M,148*M,114*M); cmd('ptt 0 1'); w(.3); a,t=onair(),tx(); cmd('ptt 0 0'); w(1); ck('a change while transmitting waits',a and t==28200000 and rx()==30200000,f'{t} {rx()}')
    # --- the LO
    xv(0,'2_m',144*M,148*M,116*M,err=1500); w(.5); ck('the LO error counts',rx()==28198500 and f()==144200000,rx()); xv(0,'2_m',144*M,148*M,116*M); w(.4)
    ck('10 GHz',xv(3,'3cm',10368*M,10370*M,10340*M)); cmd(f'freq 0 {10368100000}'); w(); ck('...10368.100: the radio tunes 28.100',f()==10368100000 and rx()==28100000,f'{f()} {rx()}'); ck('an LO below zero (a converter for the low bands)',xv(4,'vlf',10000,500000,-100*M)==False and xv(4,'vlf',10000,500000,-20*M)); cmd('freq 0 136000'); w(); ck('...136 kHz: the radio tunes 20.136',rx()==20136000,rx()); xv(4,'-'); w(.5)
    cmd('freq 0 144200000','mode 1 0'); w(.6)
    # --- memories, the filter outputs
    cmd('mem 1 3'); w(.3); cmd('freq 0 7100000'); w(.4); cmd('mem 0 3'); w(); ck('a memory on 2 m',f()==144200000 and rx()==28200000,f'{f()} {rx()}')
    ck('2 m: no filter outputs',oc()==0,oc()); cmd('oc 0 64 24','oc 1 96 24','oc 0 64 7'); w(); ck('...they can be set with the filter board, the other bands not',oc()==64 and (cmd('freq 0 14200000'),w(),oc())[2]==72,oc()); cmd('board 2 0'); w(.3); cmd('board 0 0'); w(.3); cmd('freq 0 144200000'); w(.4); ck('...and they stay when the filter board is set to None and back',oc()==64,oc()); ptt(); o=oc(); cmd('ptt 0 0'); w(.9); ck('...and for transmit',o==96,o)
    # --- saved
    cmd('save 0 0'); w(.6); a=page(); app.stdin.close(); app.wait(20); sim.kill(); w(); start_sim(); launch(); line(); w(1.2); b=page(); ck('all back after a restart, on 2 m',a==b and rx()==28200000 and oc()==64,f'{a} {b} {rx()}')
    cmd('stop 0 0'); line(); cmd('start 0 0'); line(); w(1.2); ck('a stop and start on 2 m',f()==144200000 and rx()==28200000,rx())
    # --- removing
    xv(3,'-'); w(.4); ck('remove one not in use',[x[0] for x in page()[1]]==['0'] and f()==144200000); cmd('vfoop 0 0'); w(.4)
    xv(0,'-'); w(.8); s,l=page(); ck('remove the one in use: both VFOs leave it',l==[] and s['band']!=X and 0<s['f']<=61440000 and rx()-s['f'] in (0,500) and 0<s['fb']<=61440000,f'{s} {l} {rx()}')
    cmd('freq 0 144200000'); w(.4); ck('...and 144 MHz is out of reach',f()<=61440000); cmd('mem 0 3'); w(); ck('...also from the memory',0<=rx()<=61440000 and f()<=61440000,f'{f()} {rx()}')
    cmd('txen 0 1','freq 0 14200000','mode 1 0'); w(1); ptt(); t,p=tx(),pa(); cmd('ptt 0 0'); w(.9); ck('20 m as ever',rx()==14200000 and t==14200000 and p==1)
    cmd('tx 7 1'); xv(0,'2_m',144*M,148*M,116*M); cmd('band 24 0'); w(); cmd('tx 4 100'); w(.3); xv(0,'-'); w(.6); cmd('freq 0 14200000','tx 4 20'); w(.5)
    xv(0,'70cm',432*M,436*M,404*M); cmd('band 24 0'); w(); cmd('txget 0 0'); d=line(); ck('...it starts at 1 % drive','drive=1 ' in d,d); s,l=page(); ck('the slot used again: nothing left of the old one',l[0][6:]==['0','1','53.0'] and 432*M<=s['f']<=436*M and rx()==s['f']-404*M and oc()==0,f'{s} {l} {oc()}')
    ck('still alive',app.poll() is None)
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'XVTR: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
