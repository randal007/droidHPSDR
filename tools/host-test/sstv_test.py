"""SSTV (apps/sstv/) on this PC, against the simulated radio: a picture heard through the real receiver, one sent through the real
transmitter and read back, stopped, refused, closed. (The coders themselves: tools/sstv/build.sh.) Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue,base64,zlib,math
S=sys.argv[1]; P=S+'/props-sstv'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
TT=os.path.abspath('build-android/sstv/sstv_test'); W=S+'/band.f32'; C=S+'/sent.f32'
def ppm(f):
    b=open(f,'rb').read(); p=b.split(None,4); w,h=int(p[1]),int(p[2]); return w,h,b[-w*h*3:]
def scene(m): subprocess.run([TT,'scene',m,S+'/scene.ppm'],check=True); return ppm(S+'/scene.ppm')
def psnr(a,b): e=sum((x-y)**2 for x,y in zip(a,b))/max(1,len(a)); return 99 if e==0 else 10*math.log10(65025/e)
subprocess.run([TT,'make','r36',W,'K1ABC','4'],check=True)
sim=subprocess.Popen([os.path.abspath('build-android/apps/bandsim'),'-hermeslite2'],env=dict(os.environ,APPBAND=W,APPBAND_DB='15'),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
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
R=[]; L=[]                                         # what came last; all of it
def get():
    global R
    cmd('aget 0 0 sstv'); R=[x.split('|') for x in line().split('~') if x]; L.extend(R); return R
def of(k,l=None): return [f for f in (L if l is None else l) if f[0]==k]
def st(): get(); s=of('s'); return s[-1] if s else ['s']+['0']*11
def new(): get(); L.clear()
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
def up(key,m,rgb,skip=-1,crc=None):
    w_,h={'r8':(160,120),'r36':(320,240)}[m]; per=w_*3
    c=[f'ac 0 0 sstv up|{key}|{m}|{crc or "%08x"%zlib.crc32(rgb)}']
    for y in range(0,h,4):
        if y!=skip: c.append(f'ac 0 0 sstv ur|{key}|{y}|'+base64.b64encode(rgb[y*per:(y+4)*per]).decode())
    return c
def go(key,ident='VE7XYZ'): return f'ac 0 0 sstv go|{key}|{ident}'
def whole(id,kind):
    f=[x for x in of('f') if x[1]==id and x[7]==kind]; g={int(x[3]):base64.b64decode(x[4]) for x in of('g') if x[1]==id and x[2]==kind}
    if not f or len(g)<int(f[-1][4]): return None
    b=b''.join(g[i] for i in sorted(g)); return b if '%08x'%zlib.crc32(b)==f[-1][8] else b''
DIGU=7; DIGL=9
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14230000',f'mode {DIGU} 0','fpre 2 0','tx 4 40','tx 5 40','timeout 0 120'); w(1.5)
    # --- hear
    cmd('app 1 0 sstv','ac 0 0 sstv set|join|0','ac 0 0 sstv set|clean|2'); s=st(); ck('opened: nothing on the air, listening',on()=='0' and s[1]=='0' and s[6]=='0',s)
    ck('a picture starts by itself',until(lambda: (get(),of('p'))[1],60),of('p')); p=of('p')[0]; id=p[1]; ck('...a Robot 36, from its header',p[2:6]==['r36','320','240','v'],p)
    ck('...it grows line by line',until(lambda: (get(),len(of('l')))[1]>60,40),len(of('l'))); n=len(of('l')); L.clear(); cmd('ac 0 0 sstv all'); w(.6); get(); ck('...a screen that connects now gets what is there',of('p')[:1] and of('p')[0][1]==id and len(of('l'))>=n,(n,len(of('l'))))
    ck('...and it ends whole: as received, and cleaned',until(lambda: (get(),whole(id,'r') and whole(id,'c'))[1],60),[x[7] for x in of('f')])
    _,_,sc=scene('r36'); a,b=whole(id,'r'),whole(id,'c'); open(S+'/got.ppm','wb').write(b'P6 320 240 255\n'+(a or b'')); ck('...the picture that was sent',a and b and psnr(a,sc)>17 and psnr(b,sc)>17,'%.1f dB, cleaned %.1f'%(psnr(a,sc),psnr(b,sc)))
    ck('...from K1ABC, by its FSK ID',until(lambda: (get(),[id,'K1ABC'] in [x[1:] for x in of('i')])[1],10),of('i'))
    cmd('app 0 0 sstv'); w(.5); cmd('app 1 0 sstv'); new(); cmd('ac 0 0 sstv all',f'ac 0 0 sstv get|{id}'); ck('...closed and opened again: still to be had',until(lambda: (get(),whole(id,'r'))[1],10) and [id,'1'] in [x[1:] for x in of('h')],of('h'))
    # --- a send that's refused while one comes in; the dial turned while it's being decoded
    _,_,pic=scene('r8'); new(); cmd('txen 0 0'); until(lambda: (get(),len(of('l')))[1]>60,90); id=of('p')[-1][1]; cmd(*up('a0','r8',pic),go('a0')); w(1.5); get(); n=len(of('l')); ck('a send refused while a picture comes in: says so, nothing keyed',on()=='0' and of('e')==[['e','1']],of('e'))
    until(lambda: st()[4]!='0' or of('f'),60); cmd('freq 0 14233000'); ck('...and the picture goes on to its end, whole',until(lambda: (get(),whole(id,'r'))[1],60) and len({x[2] for x in of('l') if x[1]==id})>=230 and len(of('l'))>n and psnr(whole(id,'r'),sc)>17,(n,len(of('l')),'%.1f dB'%psnr(whole(id,'r') or b'\0',sc)))
    ck('...with the frequency it began on, though the dial has moved',[x[9] for x in of('f') if x[1]==id][:1]==['14230000'],[x[9] for x in of('f')]); cmd('freq 0 14230000','txen 0 1'); w(1.2)
    # --- send
    new(); cmd('fcap 1 0 '+C,*up('a1','r8',pic),go('a1')); w(2.5); a=on(); s=st(); ck('a picture goes out',a=='1' and s[6]=='2' and s[2]=='r8',(a,s)); ck('...once all its lines were there, by its own word',of('a')[-1]==['a','a1','120'],of('a')[-1:])
    ck('...with how far it is, and ends by itself',until(lambda: (get(),of('e'))[1],30) and of('e')==[['e','20']] and on()=='0' and any(300<int(x[7])<900 for x in of('s')),of('e')); cmd('fcap 0 0 x'); c=line()
    t=subprocess.run([TT,'read',C],capture_output=True,text=True).stdout; ck('...on the air: the same picture, and our call',t.startswith('r8 header') and float(t.split(' dB')[0].split()[-1])>20 and 'VE7XYZ' in t,(c,t.strip()))
    w(2); get(); ck("...our own isn't taken for one that came in",not [x for x in of('p') if x[2]=='r8'],of('p'))
    new(); cmd(*up('a2','r8',pic,skip=40),go('a2')); w(2); get(); ck('a piece missing: nothing is keyed, and it says so',on()=='0' and of('q')==[['q','lines']],of('q'))
    new(); cmd(*up('a3','r8',pic,crc='00000001'),go('a3')); w(2); get(); ck('...damaged on its way: the same',on()=='0' and of('q')==[['q','lines']],of('q'))
    new(); cmd(go('a2'),go('zz'),'ac 0 0 sstv go','ac 0 0 sstv up','ac 0 0 sstv ur|a3|999|AAAA','ac 0 0 sstv ur|a3|-1|AAAA','ac 0 0 sstv ur|a3|119|'+'A'*4000,'ac 0 0 sstv ur','ac 0 0 sstv set','ac 0 0 sstv now','ac 0 0 sstv get'); w(1.5); ck('nonsense: nothing is keyed',on()=='0'); cmd('ac 0 0 sstv drop')
    # --- what ends it
    new(); cmd(*up('b1','r8',pic),go('b1')); w(2.5); a=on(); cmd('ac 0 0 sstv halt'); w(1); get(); ck('Stop: receive within the second',a+on()=='10' and of('e')==[['e','20']],(a,of('e')))
    new(); cmd(go('b1')); w(2.5); a=on(); cmd('ptt 0 1'); w(.4); b=on(); cmd('ptt 0 0'); w(.8); get(); ck("PTT meanwhile: it is the operator's",a+b+on()=='110' and of('e')==[['e','29']],(a,b,of('e')))
    new(); cmd(go('b1')); w(2.5); a=on(); cmd('freq 0 14233000'); w(1.2); b=on(); get(); ck('another frequency meanwhile: receive, and it says why',a+b=='10' and of('e')==[['e','27']],(a,b,of('e'))); cmd('freq 0 14230000'); w(1)
    b=''
    for i in range(4): cmd(*up(f'c{i}','r8',pic),go(f'c{i}'),'app 0 0 sstv'); w(1.2); b+=on(); cmd('app 1 0 sstv'); w(.3)
    ck('sent and closed at once: never left on the air',b=='0000',b)
    for what,do,undo,y in (('Transmit off','txen 0 0','txen 0 1','1'),('USB instead of USB-D','mode 1 0',f'mode {DIGU} 0','23'),('a TX timeout of ten seconds','timeout 0 10','timeout 0 120','33')):
        cmd(do); w(1.2); new(); cmd(*up('d1','r8',pic),go('d1')); w(1); get(); ck(f'{what}: says so at once',on()=='0' and of('e')==[['e',y]],of('e')); cmd(undo); w(1.2)
    # --- the lower sideband
    cmd('freq 0 7171000',f'mode {DIGL} 0'); w(1.5); new(); cmd('fcap 1 0 '+C,*up('e1','r8',pic),go('e1')); w(2.5); a=on(); ck('40 m, LSB-D: it goes out too',a=='1' and until(lambda: (get(),of('e'))[1],30) and of('e')==[['e','20']],(a,of('e'))); cmd('fcap 0 0 x'); c=line()
    t=subprocess.run([TT,'read',C],capture_output=True,text=True).stdout; ck('...the same picture',t.startswith('r8 header') and 'VE7XYZ' in t,(c,t.strip()))
    cmd('app 1 0 psk'); w(.5); cmd('ac 0 0 psk hz|1000','ac 0 0 psk send|hello'); w(1.2); cmd('aget 0 0 psk'); r=line(); ck('PSK31 there: refused as before',on()=='0' and '~e|23' in '~'+r,r[-60:])
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'SSTV: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
