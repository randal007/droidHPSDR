"""The OC outputs on this PC: what the simulated radio is sent. Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue,re
S=sys.argv[1]; P=S+'/props-oc'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
def start_sim():
    global sim
    sim=subprocess.Popen(['stdbuf','-oL',S+'/hpsdrsim','-hermeslite2'],stdout=open(S+'/sim-oc.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
def launch():
    global app,Q
    q=Q=queue.Queue()
    app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app-oc.log','w'),text=True,cwd=S)
    def rd(a):
        for l in a.stdout:
            i=l.find('@@ ')
            if i>=0: q.put(l[i+3:].strip())
    threading.Thread(target=rd,args=(app,),daemon=True).start()
def line(t=60):
    try: return Q.get(timeout=t)
    except queue.Empty: return 'TIMEOUT'
def cmd(s): app.stdin.write(s+'\n'); app.stdin.flush()
def wire():
    """the seven outputs, as the radio has them now"""
    m=re.findall(r'OpenCollector= ([0-9a-f]+)',open(S+'/sim-oc.log',errors='replace').read()); return int(m[-1],16) if m else 0
def page():
    cmd('ocget 0 0'); l=line().strip('~').split('~'); return list(map(int,l[0].split('|'))),{x.split('|')[1]:tuple(map(int,(x.split('|')[0],*x.split('|')[2:]))) for x in l[1:]}
def w(t=.5): time.sleep(t)
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
RX,TX,TUNE,FULL,MEM,USEMEM,OFF=range(7)
def oc(f,v,b=0): cmd(f'oc {f} {v} {b}')
def put(f,v,b=0):
    """set the outputs to v: the page sends the bits to change over"""
    h,l=page(); oc(f,v^(h[1] if f==TUNE else [x for x in l.values() if x[0]==b][0][f+1]),b); w(.1)
try:
    start_sim(); launch(); l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1'); cmd('freq 0 14200000'); w(1)
    h,b=page(); ck('the bands of an HL2',list(b)==['GEN','136kHz','472kHz','160','80','60','40','30','20','17','15','12','10'],list(b))
    ck('the filter board by default',h[0]==0 and b['20'][1:]==(72,72) and b['160'][1:]==(1,1) and b['10'][1:]==(96,96))
    ck('20 m: its filter is on',wire()==72,wire())
    cmd('freq 0 7100000'); w(); ck('40 m: its filter is on',wire()==68,wire()); cmd('freq 0 14200000'); w()
    b20,gen=b['20'][0],b['GEN'][0]
    oc(RX,127,b20); oc(TX,127,b20); oc(TUNE,127); oc(OFF,0); w(); h,b=page(); ck('with the filter board nothing can be changed',b['20'][1:]==(72,72) and h[1]==0 and wire()==72,f'{b["20"]} {wire()}')
    cmd('board 1 0'); w(); ck('"TX only": receive has only the 3 MHz filter',wire()==64,wire()); cmd('ptt 0 1'); w(.3); cmd('ptt 0 1'); w(.3); a=wire(); cmd('ptt 0 0'); w(); ck('...and transmit the 20 m filter',a==72 and wire()==64,a)
    cmd('board 0 0'); w(); ck('back to RX + TX',wire()==72)
    cmd('board 2 0'); w(); h,b=page(); ck('None: the filters stay until they are changed',h[0]==2 and wire()==72)
    put(RX,8,b20); put(TX,12,b20); w(); ck('receive outputs set',wire()==8,wire())
    cmd('ptt 0 1'); w(.3); cmd('ptt 0 1'); w(.3); a=wire(); oc(TX,1,b20); oc(RX,1,b20); cmd('ptt 0 1'); w(.3); c=wire(); cmd('ptt 0 0'); w(.8); ck('transmit outputs, and no change while transmitting',a==12==c and wire()==8,f'{a} {c} {wire()}')
    put(RX,0,b20); oc(RX,255+256,b20); w(); ck('only seven bits',wire()==127,wire()); put(RX,0,b20); oc(RX,1,b20); oc(RX,8,b20); w(); ck('two quick taps: both',wire()==9,wire()); put(RX,8,b20); oc(RX,5,-1); oc(RX,5,999); oc(99,5,b20); w(); ck('bad bands and fields: nothing',wire()==8 and app.poll() is None)
    put(TUNE,64); oc(MEM,700); oc(FULL,1500); oc(USEMEM,0); w()
    cmd('tune 0 1'); w(.8); a=wire(); w(1.5); c=wire(); cmd('tune 0 0'); w(.8); ck('full tune: added for its time',a==12|64 and c==12 and wire()==8,f'{a} {c} {wire()}')
    oc(USEMEM,1); w(.2); cmd('tune 0 1'); w(.4); a=wire(); w(1); c=wire(); cmd('tune 0 0'); w(.8); ck('memory tune: added for its time',a==12|64 and c==12,f'{a} {c}')
    oc(MEM,0); w(.2); cmd('tune 0 1'); w(.5); a=wire(); w(2); c=wire(); cmd('tune 0 0'); w(.8); ck('0 ms: all of TUNE',a==c==12|64 and wire()==8,f'{a} {c}')
    oc(USEMEM,0); w(.2); cmd('tune 0 1'); w(.6); a=wire(); w(1.5); c=wire(); cmd('tune 0 0'); w(.8); ck('full tune with the memory time at 0',a==12|64 and c==12,f'{a} {c}')
    cmd('ptt 0 1'); w(.3); cmd('ptt 0 1'); w(.3); a=wire(); cmd('ptt 0 0'); w(); ck('PTT without TUNE: not added',a==12,a)
    cmd('freq 0 7100000'); w(); ck('another band: its own',wire()==68,wire()); cmd('freq 0 14200000'); w()
    put(RX,3,gen); put(TX,3,gen); w(); h1,b1=page()
    cmd('stop 0 0'); line(); cmd('start 0 0'); line(); w(1); ck('kept over a stop and start',page()==(h1,b1) and wire()==8,wire())
    cmd('save 0 0'); w(); app.stdin.close(); app.wait(20); sim.kill(); w(); start_sim(); launch(); line(); cmd('txen 0 1'); cmd('freq 0 14200000'); w(1.2); h2,b2=page(); ck('kept over a restart of the app (None)',h2[:5]==h1[:5] and b2==b1 and wire()==8,f'{h1} {h2} {wire()}')
    cmd('ptt 0 1'); w(.3); cmd('ptt 0 1'); cmd('board 0 0'); w(.4); a=wire(); cmd('ptt 0 0'); w(.8); ck('the filter board chosen while transmitting: changed after it',a==12 and wire()==72,f'{a} {wire()}')
    h,b=page(); ck('back to the filter board: its own again, the hand-set ones gone',b['20'][1:]==(72,72) and b['GEN'][1:]==(0,0) and h[1]==0 and wire()==72,f'{b["GEN"]} {wire()}')
    cmd('tune 0 1'); w(.6); a=wire(); cmd('tune 0 0'); w(.8); ck('...and TUNE adds nothing',a==72,a)
    cmd('board 2 0'); w(.2); oc(OFF,0); w(); ck('all off',wire()==0 and all(v[1:]==(0,0) for v in page()[1].values()),wire())
    cmd('save 0 0'); w(); app.stdin.close(); app.wait(20); sim.kill(); w()
    f=P+'/'+[x for x in os.listdir(P) if x.endswith('.props')][0]; t=re.sub(r'(?m)^filter_board=.*$','filter_board=1',open(f).read()); open(f,'w').write(t)
    start_sim(); launch(); line(); cmd('freq 0 14200000'); w(1.2); ck("a board the HL2 can't have: the filter board",page()[0][0]==0 and wire()==72,wire())
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'OC: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
