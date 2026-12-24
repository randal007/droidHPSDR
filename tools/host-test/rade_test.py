"""RADE V1 and V2 (apps/rade/) on this PC, against the simulated radio: a station heard through the real receiver, an over sent
through the real transmitter and read back, the closing frame before the transmitter stops, the mode's filter and what a band and
a memory remember. (The voice itself: tools/rade/build.sh.) Run by tools/host-test/run.sh (TESTS=rade picks it)."""
import socket,subprocess,time,os,shutil,sys,threading,queue
S=sys.argv[1]; P=S+'/props-rade'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
VT=os.path.abspath('build-android/rade/voice_test'); BS=os.path.abspath('build-android/apps/bandsim')
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
def vt(*a): return subprocess.run([VT,*map(str,a)],capture_output=True,text=True).stdout.split()
def pairs(l): return {l[i]:l[i+1] for i in range(0,len(l)-1,2)}
for v in (1,2): vt('make',v,'K1ABC',f'{S}/band{v}.f32',f'{S}/voice.f32')
def simulate(v):
    p=subprocess.Popen([BS,'-hermeslite2'],env=dict(os.environ,APPBAND=f'{S}/band{v}.f32',APPBAND_DB='6'),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1); return p
sim=simulate(2)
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
F='version sync snr off mistune overs mic air filter muted calls call'.split()
def get():
    cmd('rget 0 0'); a,_,r=line().partition(' rade='); d=dict(x.split('=') for x in a.split() if '=' in x)
    v=r.split(); d['version']=v[0] if v else '?'; d.update(zip(F,v)); return d
def until(f,t,step=.1):
    e=time.time()+t
    while time.time()<e:
        d=get()
        if f(d): return d
        time.sleep(step)
    return None
def hold(secs):
    e=time.time()+secs
    while time.time()<e: cmd('ptt 0 1'); time.sleep(.2)
def over(secs,name,mid=()):
    """PTT, the microphone for secs, released: seconds until the transmitter was off, what went out"""
    cmd('fcap 1 0 '+name,'ptt 0 1'); on=until(lambda d: d['onair']=='1',3,.02); m=[]; t=time.time()+secs
    while time.time()<t:
        if mid and time.time()>t-secs+1: cmd(*mid); mid=()
        cmd('ptt 0 1'); m.append(int(get().get('mic',-99))); time.sleep(.1)   # the finger is still down
    cmd('ptt 0 0'); t=time.time(); off=until(lambda d: d['onair']=='0',4,.01); t=time.time()-t; cmd('fcap 0 0 x'); cap=line()
    return on is not None, off is not None, t, max(m), cap
DIGU,USB,LSB,DIGL=7,1,0,9
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l)
    cmd('txen 0 1','freq 0 14236000',f'mode {DIGU} 0','fpre 2 0','tx 4 40','tx 5 40','timeout 0 120','rc 0 0 call VE7XYZ','mic 1 0 '+S+'/voice.f32'); time.sleep(1)
    d=get(); ck('off at the start',d['version']=='0' and (d['lo'],d['hi'])==('0','3000'),d)
    cmd('mode 22 0'); d=until(lambda d: d['version']=='2',3); ck('RADE V2 picked: USB-D underneath, 1000 to 2000 Hz, and the filters let it through',d and (d['mode'],d['lo'],d['hi'],d['filter'])==(str(DIGU),'1000','2000','0'),d)
    d=until(lambda d: d['sync']=='1',25); ck('a V2 station is found by itself',d,d)
    ck('...its callsign arrives',until(lambda d: d['call']=='K1ABC',40),get()); n=int(get()['overs'])
    ck('...and its closing frame',until(lambda d: int(d['overs'])>n,25),get())
    until(lambda d: d['sync']=='0',5); cmd(f'hcap 1 0 {S}/heard.f32'); until(lambda d: d['sync']=='1',20); until(lambda d: d['sync']=='0',20); time.sleep(1); cmd('hcap 0 0 x'); line()
    r=pairs(vt('like',S+'/voice.f32',S+'/heard.f32')); ck("the voice comes out in place of the receiver's sound",float(r['alike'])>.7,r)
    # --- transmit
    on,off,t,mic,cap=over(9.5,S+'/sent.f32'); ck('PTT: on the air, the microphone is seen',on and -40<mic<=6,(on,mic))
    ck('...released: the rest and the closing frame go out, then the transmitter stops',off and .2<t<1.2,'%.2f s'%t)
    shutil.copy(S+'/sent.f32',S+'/sent2.f32'); r=pairs(vt('read',2,S+'/sent.f32')); ck('...a V2 over, whole, closed, with our callsign',float(r['sync'])>8 and r['overs']=='1' and r['call']=='VE7XYZ',(r,cap))
    ck('...and the receiver is back',until(lambda d: d['sync']=='1',30))
    cmd('tx 72 1','tx 73 20','tx 81 1','tx 82 1','tx 83 1',*[f'tx {104+k} {15 if k<7 else -15}' for k in range(1,13)]); time.sleep(.3)
    over(6,S+'/sent.f32'); r=pairs(vt('read',2,S+'/sent.f32')); ck('the speech processor, CFC and TX equalizer stay out of it',float(r['snr'])>=18 and r['overs']=='1',r)
    l=open(S+'/app.log').read(); ck('...and are back afterwards',0<l.rfind('speech processing off')<l.rfind('speech processing back'),''); cmd('tx 72 0','tx 81 0','tx 82 0','tx 83 0')
    on,off,t,_,cap=over(.4,S+'/sent.f32'); ck('a very short press ends as it should',on and off and t<1.2,('%.2f s'%t,cap))
    cmd('fcap 1 0 '+S+'/sent.f32','ptt 0 1'); hold(3); cmd('ptt 0 0'); time.sleep(.12); cmd('ptt 0 1'); time.sleep(.3); a=[]
    for _ in range(25): cmd('ptt 0 1'); a.append(get()['onair']); time.sleep(.1)
    cmd('ptt 0 0'); off=until(lambda d: d['onair']=='0',4); cmd('fcap 0 0 x'); line(); r=pairs(vt('read',2,S+'/sent.f32'))
    ck('released and pressed again at once: it stays on, and what follows is heard',set(a)=={'1'} and off and float(r['sync'])>3.5 and int(r['overs'])>=1,(r,len(set(a))))
    cmd('fcap 1 0 '+S+'/sent.f32','tune 0 1'); time.sleep(1); a=get(); cmd('tune 0 0'); off=until(lambda d: d['onair']=='0',3); cmd('fcap 0 0 x'); line(); r=pairs(vt('read',2,S+'/sent.f32')); ck('TUNE is a plain carrier',a['air']=='0' and off and float(r['sync'])==0,(a,r))
    cmd('txen 0 0'); time.sleep(.2); cmd('ptt 0 1'); time.sleep(.6); d=get(); cmd('ptt 0 0','txen 0 1'); ck('Transmit off: PTT does nothing',d['onair']=='0' and d['air']=='0',d)
    # --- the mode
    cmd('ptt 0 1'); until(lambda d: d['air']=='1',2); cmd(f'mode {USB} 0'); d=until(lambda d: d['version']=='0',2); cmd('ptt 0 0'); off=until(lambda d: d['onair']=='0',2); ck('another mode in the middle of an over: RADE is off, the release still works',d and off,(d,off))
    cmd(f'mode {DIGU} 0'); time.sleep(.4); d=get(); ck('USB-D has its own filter again',d['version']=='0' and (d['lo'],d['hi'])==('0','3000'),d)
    cmd('mode 22 0'); time.sleep(.3); cmd('save 0 0','mem 1 3',"band 5 0"); time.sleep(.8); a=get(); b0=a['mode']
    cmd(f'mode {LSB} 0','band 6 0','band 5 0'); time.sleep(.8); a=get(); ck('another band has its own mode',a['version']=='0' and a['mode']==str(LSB),a)
    cmd(f'mode {DIGL} 0'); time.sleep(.5); a=get(); ck("...and LSB-D its own filter",(a['lo'],a['hi'])==('-3000','0'),a); cmd(f'mode {LSB} 0')
    cmd('band 5 0'); time.sleep(.5); cmd(f'mode {DIGU} 0','band 6 0','band 5 0'); time.sleep(.5); a=get(); cmd('mode 22 0'); time.sleep(.3); seen=[]
    for _ in range(12): cmd('band 5 0'); time.sleep(.3); seen.append(get()['version'])
    ck("each entry of a band's list has its own: one in RADE, the others not",a['version']=='0' and '2' in seen and '0' in seen and seen[:6].count('2')==seen[6:].count('2'),seen); cmd(f'mode {LSB} 0')
    cmd('mem 0 3'); time.sleep(.8); a=get(); ck('a memory brings RADE back',a['version']=='2' and a['hi']=='2000',a)
    cmd(f'mode {DIGL} 0','fpre 8 0','mem 1 4'); time.sleep(.6); b0=get(); cmd('mode 22 0'); time.sleep(.4); cmd('mem 0 4'); time.sleep(.6); a=get(); ck("an LSB-D memory keeps its own filter",a['version']=='0' and (a['lo'],a['hi'])==(b0['lo'],b0['hi']) and b0['lo']!='-3000',(b0,a))
    cmd(f'mode {DIGU} 0','fpre 2 0'); time.sleep(.3); cmd('band 5 0','bs 1 0','mode 22 0'); time.sleep(.6)
    cmd('freq 0 14236000','rc 0 0 between 0'); time.sleep(.5); cmd('save 0 0'); time.sleep(.5); cmd('stop 0 0'); line()
    sim.kill(); sim.wait(); sim=simulate(1); cmd('start 0 0'); l=line(); time.sleep(1); d=get(); ck('...and so does a restart',l.startswith('start 0') and d['version']=='2' and d['hi']=='2000',(l,d))
    cmd(f'mode {DIGU} 0'); time.sleep(.4); d=get(); ck("...USB-D's own filter still known",(d['version'],d['lo'],d['hi'])==('0','0','3000'),d)
    cmd('mode 22 0','cat 0 1'); until(lambda d: d['version']=='2',3); time.sleep(.5); k=socket.create_connection(('127.0.0.1',19090),3); k.sendall(b'MD9;'); d=until(lambda d: d['version']=='0',3); ck('a program that asks for USB-D gets USB-D',d and (d['mode'],d['lo'],d['hi'])==(str(DIGU),'0','3000'),d or get()); cmd('band 5 0',f'mode {DIGU} 0','band 7 0','mode 22 0'); time.sleep(.8); k.sendall(b'ZZBS040;'); time.sleep(.8); a=get(); k.sendall(b'ZZBS020;'); time.sleep(.8); b0=get(); ck("a program's band button: that band's own, and RADE back",(a['version'],b0['version'])==('0','2'),(a,b0)); k.close(); cmd('cat 0 0')
    # --- V1
    cmd('txen 0 1','mode 21 0','mic 1 0 '+S+'/voice.f32'); d=until(lambda d: d['version']=='1',3); ck('RADE V1: 700 to 2300 Hz',d and (d['lo'],d['hi'],d['filter'])==('700','2300','0'),d)
    until(lambda d: d['sync']=='1',25); until(lambda d: d['sync']=='0',25); cmd(f'hcap 1 0 {S}/heard.f32'); until(lambda d: d['sync']=='1',20); until(lambda d: d['sync']=='0',20); time.sleep(1); cmd('hcap 0 0 x'); line()
    r=pairs(vt('like',S+'/voice.f32',S+'/heard.f32')); ck('a V1 station is heard',float(r['alike'])>.7,r)
    on,off,t,mic,cap=over(6,S+'/sent.f32'); r=pairs(vt('read',1,S+'/sent.f32')); ck('a V1 over goes out whole and closed, no wider than it needs',on and off and t<1.4 and float(r['beside'])<-40 and float(r['sync'])>5 and r['overs']=='1',('%.2f s'%t,r,cap))
    on,off,t,mic,cap=over(6,S+'/sent.f32',('tx 13 1','tx 13 0')); r=pairs(vt('read',1,S+'/sent.f32')); ck('...and another TX filter picked during it changes nothing',on and off and float(r['beside'])<-40 and r['overs']=='1',(r,cap))
    cmd('fpre 8 0'); d=until(lambda d: d['filter']!='0',2); ck('a filter too narrow for it is said',d,d)
    cmd('rc 0 0 call','rc 0 0','rc 0 0 between x','mode 23 0','mode 20 0','mode -5 0'); time.sleep(.5); ck('nonsense changes nothing that matters',get()['onair']=='0')
finally:
    app.kill(); sim.kill()
print(f'{sum(res)}/{len(res)} passed'); sys.exit(0 if res and all(res) else 1)
