"""PSK31, RTTY and Olivia (apps/text/) on this PC, against the simulated radio: heard through the real receiver, sent through the
real transmitter and read back, stopped, refused, closed. (The modems themselves: tools/text/build.sh.) Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue,array,math
S=sys.argv[1]; P=S+'/props-text'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
TT=os.path.abspath('build-android/text/text_test'); W=S+'/band.f32'; C=S+'/sent.f32'
subprocess.run([TT,'make','psk',W,'1200','CQ CQ de K1ABC K1ABC pse k\n'],check=True)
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
R={'r':'','o':'','e':[],'s':[],'q':[]}
def get(app):
    cmd('aget 0 0 '+app)
    for x in line().split('~'):
        f=x.split('|')
        if f[0] in 'ro' and len(f)>1: R[f[0]]+=f[1]
        elif f[0] in 'eq' and f[0]: R[f[0]].append(f[1])
        elif f[0]=='s': R['s']=f[1:]
    return R
def new(a='psk'): get(a); R.update(r='',o='',e=[],q=[])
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
def read(mode,hz,*o): return subprocess.run([TT,'read',mode,C,str(hz),*o],capture_output=True,text=True,errors='replace').stdout
DIGU=7
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14070000',f'mode {DIGU} 0','tx 4 40','tx 5 40'); w(1.5)
    # --- hear
    cmd('app 1 0 psk','ac 0 0 psk hz|1200','ac 0 0 psk sql|3'); ck('PSK31 hears the band: '+'CQ',until(lambda: 'CQ CQ de K1ABC K1ABC pse k' in get('psk')['r'],45),R['r']); ck('...opened: nothing on the air',on()=='0' and R['s'][0]=='0',R['s'])
    cmd('ac 0 0 psk hz|1225|snap'); w(3); get('psk'); ck('...tapped 25 Hz off, it lands on it',abs(int(R['s'][1])-1200)<4,R['s'])
    # --- send
    new(); cmd('fcap 1 0 '+C,'ac 0 0 psk hz|1000','ac 0 0 psk send|K1ABC de VE7XYZ ok'); w(1.5); a=on(); get('psk'); ck('a text goes out',a=='1' and R['s'][0]=='2',(a,R['s'])); cmd('ac 0 0 psk send| + more')
    cmd('awfget 0 0'); line(); w(1); cmd('awfget 0 0'); f=line().split(); ck('...and shows in the waterfall while it goes out, as a strong station would',int(f[1])>=8 and float(f[2])<.6 and abs(float(f[3])-1000)<40 and 25<float(f[4])<45,f)
    ck('...another joins it, and it ends by itself',until(lambda: get('psk')['e']==['20'],30) and on()=='0',R['e']); cmd('fcap 0 0 x'); c=line(); t=read('psk',1000); ck('...on the air: both, whole','K1ABC de VE7XYZ ok + more' in t,(c,t)); ck('...and said so as it went',R['o']=='K1ABC de VE7XYZ ok + more',R['o'])
    ck('...our own signal isn\'t taken for a station',  'VE7XYZ' not in R['r'],R['r'])
    new(); cmd('ac 0 0 psk send|one two three four five six seven eight nine ten eleven twelve'); w(3); a=on(); cmd('ac 0 0 psk stop'); w(1.6); ck('Stop: ends within the character',a+on()=='10' and len(get('psk')['o'])<20 and R['e']==['20'],(R['o'],R['e']))
    new(); cmd('ac 0 0 psk send|hi','ac 0 0 psk hold|1'); w(6); a=on(); cmd('ac 0 0 psk hold|0'); w(2.3); ck('typing: it idles on, then ends',a+on()=='10' and get('psk')['e']==['20'],a)
    # --- what ends it
    new(); cmd('ac 0 0 psk send|'+'the quick brown fox '*5); w(2); a=on(); cmd('ptt 0 1'); w(.4); b=on(); cmd('ptt 0 0'); w(.8); get('psk'); ck("PTT meanwhile: it is the operator's",a+b+on()=='110' and R['e']==['29'],(a,b,R['e']))
    for what,do,undo,y in (('Transmit enabled off','txen 0 0','txen 0 1','1'),('another frequency','freq 0 7070000','freq 0 14070000','27')):
        new(); cmd('ac 0 0 psk send|'+'the quick brown fox '*5); w(2); a=on(); cmd(do); w(1.2); b=on(); get('psk'); ck(f'{what} meanwhile: receive, and it says why',a+b=='10' and R['e']==[y],(a,b,R['e'])); cmd(undo); w(1.2)
        new(); w(1.5); ck('...and the rest doesn\'t go out later',on()=='0')
    b=''
    for i in range(6):                             # closed in the same breath as it was asked to send (found by code review: keyed until the timeout)
        cmd('ac 0 0 psk send|'+'the quick brown fox '*5,'app 0 0 psk'); w(1.2); b+=on(); cmd('app 1 0 psk'); w(.3)
    cmd('ac 0 0 psk hz|1000','ac 0 0 psk sql|3'); ck('sent and closed at once: never left on the air',b=='000000',b)
    for what,do,undo,y in (('Transmit off','txen 0 0','txen 0 1','1'),('USB instead of USB-D','mode 1 0',f'mode {DIGU} 0','23'),('out of band','freq 0 13900000','freq 0 14070000','4')):
        cmd(do); w(1.2); new(); cmd('ac 0 0 psk send|hello'); w(1); ck(f'{what}: says so at once',on()=='0' and get('psk')['e']==[y],R['e']); cmd(undo); w(1.2)
    new(); cmd('ac 0 0 psk send|'+'the quick brown fox '*5); w(2); a=on(); cmd('app 1 0 rtty'); w(.7); get('rtty'); ck('another app opened meanwhile: receive',a+on()=='10',a)
    # --- RTTY and Olivia, there and back
    new('rtty'); cmd('ac 0 0 rtty hz|1000','fcap 1 0 '+C,'ac 0 0 rtty send|RYRY DE VE7XYZ 599'); w(1.2); a=on(); ck('RTTY goes out',a=='1' and until(lambda: get('rtty')['e']==['20'],20),R['e']); cmd('fcap 0 0 x'); c=line(); t=read('rtty',1000); ck('...and reads',  'RYRY DE VE7XYZ 599' in t,(c,t))
    cmd('app 1 0 oli','ac 0 0 oli set|mode|8/500','ac 0 0 oli hz|1500'); w(.3); new('oli'); cmd('fcap 1 0 '+C,'ac 0 0 oli send|VE7XYZ k'); w(1.2); a=on(); ck('Olivia goes out',a=='1' and until(lambda: get('oli')['e']==['20'],20),R['e']); cmd('fcap 0 0 x'); c=line(); t=read('oli',1500,'mode','8/500'); ck('...and reads','VE7XYZ k' in t,(c,t))
    def level(app,text,loud):                      # what the radio is sent, 0 dB = full: peak, average, and the ALC reading in the middle of it
        new(app); cmd('fcap 1 0 '+C,f'ac 0 0 {app} send|{text}'); w(1.5+loud/2); alc=float(tx()['alc']); until(lambda: get(app)['e']==['20'],60); cmd('fcap 0 0 x'); pk=float(line().split()[0][5:])
        x=array.array('f',open(C,'rb').read()); x=x[len(x)//2-24000:len(x)//2+24000]; return 20*math.log10(pk),10*math.log10(2*sum(v*v for v in x)/len(x)),alc
    o=level('oli','CQ CQ de VE7XYZ k',4); cmd('app 1 0 rtty'); w(.5); r=level('rtty','RYRYRYRYRYRYRYRYRYRY',2); ck('Olivia fills the transmitter as a steady tone does',abs(o[0]-r[0])<.7 and r[1]-o[1]<1.7 and -1.5<o[2]<=.1 and -1.5<r[2]<=.1,(o,r)); cmd('app 1 0 oli'); w(.5)
    # --- a mode's own drive, and its TUNE (transmit.c TX_APP_DRIVE = 70, TX_APP_TUNE = 71)
    lev=lambda: float(tx()['level']); w(.5); radio=lev(); n0=tx()['hands']; cmd('tx 70 6020'); w(.4); ck("Olivia's own drive: nothing changes while nothing is sent",lev()==radio and tx()['hands']!=n0 and tx()['drive']=='40',(radio,lev()))
    new('oli'); cmd('ac 0 0 oli send|'+'the quick brown fox '*2); w(2); a=lev(); d=tx()['drive']; cmd('ac 0 0 oli stop'); until(lambda: on()=='0',20); w(.4); ck("...Olivia goes out with it, the radio's stays and is back after",a<radio and lev()==radio and d=='40',(a,radio,lev(),d))
    cmd('app 1 0 rtty'); w(.5); new('rtty'); cmd('ac 0 0 rtty send|RYRYRYRYRYRY'); w(1.5); b=lev(); o1=on(); until(lambda: get('rtty')['e']==['20'],20); ck("...and RTTY with the radio's",o1=='1' and b==radio,b)
    cmd('app 1 0 oli'); w(.5); cmd('tx 71 61500'); w(1.2); t=tx(); ck('its TUNE: a carrier with its drive',t['onair']=='1' and t['tune']=='1' and t['apptune']=='6' and float(t['level'])==a and float(t['alc'])>-1.5,(t['tune'],t['apptune'],t['level'],t['alc'])); w(10); ck('...ends by itself after 10 s',on()=='0' and lev()==radio and tx()['apptune']=='0')
    new('oli'); cmd('ac 0 0 oli send|'+'the quick brown fox '*2); w(2); cmd('tx 71 61500'); w(1); t=tx(); ck('...tapped in an over: the over goes on, no TUNE',on()=='1' and t['tune']=='0' and get('oli')['e']==[] and R['s'][0]=='2',(on(),t['tune'],R['e'],R['s'])); cmd('ac 0 0 oli stop'); until(lambda: on()=='0',20); w(.4)
    cmd('tx 71 61500'); w(.8); a1=on(); cmd('tx 71 0'); w(.6); ck('...or at a tap',a1+on()=='10'); cmd('tune 0 1'); w(.8); t=tx(); cmd('tune 0 0'); w(.6); ck("...the radio's own TUNE is as it was",t['tune']=='1' and t['apptune']=='0' and float(t['level'])!=a,t['level'])
    cmd('txen 0 0','tx 71 61500'); w(.8); ck('...not with Transmit off',on()=='0'); cmd('txen 0 1'); w(.3); cmd('tx 4 0','tx 71 61500'); w(.8); ck("...nor with the radio's drive at 0",on()=='0'); cmd('tx 4 40','tx 70 6000'); w(.4); ck("the radio's again",tx()['hands']==n0 and lev()==radio)
    new('oli'); cmd('ac 0 0 oli send|'+'the quick brown fox '*3); w(2); a=on(); cmd('app 0 0 oli'); w(.7); ck('closed: receive at once',a+on()=='10',a)
    cmd('app 1 0 psk'); w(1); ck('opened again: nothing on the air',on()=='0'); new(); cmd('ac 0 0 psk send|'+'the quick brown fox '*5); w(2); a=on(); cmd('stop 0 0'); line(); w(.5); get('psk'); cmd('ac 0 0 psk send|later'); w(1.6); cmd('start 0 0'); line(); w(2); ck('the radio stopped and started: what was asked for meanwhile doesn\'t go out',a+on()=='10',(a,R['e']))
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'TEXT: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
