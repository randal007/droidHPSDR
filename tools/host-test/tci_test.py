"""TCI on this PC, without a phone or a radio: the app's native side against deskHPSDR's radio simulator.
Run by tools/host-test/run.sh."""
import subprocess,socket,time,os,shutil,sys,threading,queue,struct,base64,math
S=sys.argv[1]; NET=sys.argv[2]
P=S+'/props'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
sim=subprocess.Popen([S+'/hpsdrsim','-hermeslite2'],stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app.log','w'),text=True,cwd=S)
Q=queue.Queue()
def rd():
    o=open(S+'/out.log','w')
    for l in app.stdout:
        o.write(l); o.flush(); i=l.find('@@ ')
        if i>=0: Q.put(l[i+3:].strip())
threading.Thread(target=rd,daemon=True).start()
def line(t=60):
    try: return Q.get(timeout=t)
    except queue.Empty: return 'TIMEOUT'
def cmd(s): app.stdin.write(s+'\n'); app.stdin.flush()
def get(): cmd('tgt 0 0'); return dict(x.split('=') for x in line().split() if '=' in x)
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
class W:
    """a small WebSocket client"""
    def __init__(s,h='127.0.0.1',p=40001,origin=None):
        s.k=socket.create_connection((h,p),3); key=base64.b64encode(os.urandom(16)).decode()
        s.k.sendall((f'GET / HTTP/1.1\r\nHost: {h}:{p}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n'+(f'Origin: {origin}\r\n' if origin else '')+'\r\n').encode())
        r=b''
        while b'\r\n\r\n' not in r:
            d=s.k.recv(1)
            if not d: raise OSError('closed')
            r+=d
        if b' 101 ' not in r.split(b'\r\n')[0]: raise OSError(r[:60])
        s.text=[]; s.bin=[]; s.dead=False; threading.Thread(target=s.rx,daemon=True).start()
    def rx(s):
        def rn(n):
            b=b''
            while len(b)<n:
                d=s.k.recv(n-len(b))
                if not d: raise OSError
                b+=d
            return b
        try:
            while True:
                a,l=rn(2); n=l&127
                if n==126: n=struct.unpack('>H',rn(2))[0]
                elif n==127: n=struct.unpack('>Q',rn(8))[0]
                d=rn(n)
                if a&15==1: s.text.append(d.decode(errors='replace'))
                elif a&15==2: s.bin.append((time.time(),d))
                elif a&15==9: s.send(d,10)
        except OSError: s.dead=True
    def send(s,d,op=1):
        if isinstance(d,str): d=d.encode()
        m=os.urandom(4); n=len(d); h=bytes([0x80|op])+(bytes([0x80|n]) if n<126 else bytes([0x80|126])+struct.pack('>H',n) if n<65536 else bytes([0x80|127])+struct.pack('>Q',n))
        s.k.sendall(h+m+bytes(b^m[i&3] for i,b in enumerate(d)))
    def ask(s,d,pre,t=2):
        s.text.clear(); s.send(d); e=time.time()+t
        while time.time()<e:
            for x in list(s.text):
                for y in x.split(';'):
                    if y.lower().startswith(pre): return y
            time.sleep(.02)
        return ''
    def close(s):
        try: s.k.shutdown(socket.SHUT_RDWR)
        except OSError: pass
        s.k.close()
def no(h='127.0.0.1',p=40001,origin=None):
    try: w=W(h,p,origin); time.sleep(.2); d=w.dead; w.close(); return d
    except OSError: return True
def tone(w,n,f=1000,rate=48000):
    """answer n TX chrono frames with a tone"""
    t0=time.time(); done=0; ph=0; seen=len([1 for _,b in w.bin if struct.unpack_from('<8I',b)[6]==3])
    while done<n and time.time()-t0<n*.03+3 and not w.dead:
        c=[b for _,b in w.bin if struct.unpack_from('<8I',b)[6]==3]
        while seen<len(c) and done<n:
            h=struct.unpack_from('<8I',c[seen]); seen+=1; ln=h[5]; ch=h[7] or 2; fr=ln//ch
            v=[]
            for i in range(fr):
                x=.8*math.sin(ph); ph+=2*math.pi*f/rate; v+=[x]*ch
            w.send(struct.pack('<16I',0,rate,3,0,0,len(v),2,ch,*[0]*8)+struct.pack(f'<{len(v)}f',*v),2); done+=1
        time.sleep(.002)
    return done
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l)
    if not l.startswith('start 0'): raise SystemExit
    ck('TCI off by default',no())
    cmd('tci 0 1'); time.sleep(1); w=W(); time.sleep(1); tx=' '.join(w.text).lower()
    ck('says hello',all(k in tx for k in ('protocol:','device:','vfo:','modulation:','ready')),tx[:110]); ck('client counted',get()['clients']=='1')
    ck('phone only: network refused',no(NET)); ck('a web page is refused',no(origin='https://evil.example')); ck('a sandboxed web page is refused',no(origin='null'))
    w.send('vfo:0,0,7074000;'); time.sleep(.5); ck('sets frequency',get()['f']=='7074000',get()['f'])
    w.send('modulation:0,digu;'); time.sleep(.6); ck('sets mode DIGU',get()['mode']=='7',get()['mode'])
    cmd('cat 0 1'); time.sleep(.5); k=socket.create_connection(('127.0.0.1',19090)); k.sendall(b'FA00014074000;'); time.sleep(.6); ck('hears a change made elsewhere',any('14074000' in x for x in w.text))
    ck('CAT is counted apart',get()['clients']=='1'); k.close()
    # --- receive audio
    w.bin.clear(); w.send('audio_samplerate:48000;'); w.send('audio_start:0;'); time.sleep(3.2); fr=[(t,b) for t,b in w.bin if struct.unpack_from('<8I',b)[6]==1]; w.send('audio_stop:0;')
    if fr:
        h=struct.unpack_from('<8I',fr[0][1]); n=sum((len(b)-64)//4//(struct.unpack_from('<8I',b)[7] or 2) for _,b in fr[1:]); r=n/(fr[-1][0]-fr[0][0]); ck('receive audio at 48 kHz',abs(r-48000)<2500,f'{len(fr)} frames, {r:.0f}/s, channels {h[7]}')
        p=b''.join(b[64:] for _,b in fr); s=struct.unpack(f'<{len(p)//4}f',p); ck('and it is sound, not silence',max(map(abs,s))>1e-6 and all(map(math.isfinite,s)),f'peak {max(map(abs,s)):.4f}')
    else: ck('receive audio at 48 kHz',False,'no frames')
    def level(db):
        cmd(f'tci 4 {db}'); time.sleep(.3); w.bin.clear(); time.sleep(1.2); p=b''.join(b[64:] for _,b in w.bin if struct.unpack_from('<8I',b)[6]==1); s=struct.unpack(f'<{len(p)//4}f',p); return 10*math.log10(sum(x*x for x in s)/len(s)+1e-20)
    w.send('audio_start:0;'); time.sleep(.5); a=level(-20); b=level(0); c=level(20); cmd('tci 4 0'); w.send('audio_stop:0;'); ck('the receive level slider works',16<b-a<24 and 16<c-b<24,f'{a:.0f} / {b:.0f} / {c:.0f} dB'); time.sleep(.3)
    time.sleep(.3); n=len(w.bin); time.sleep(.6); ck('audio stops',len(w.bin)-n<3,len(w.bin)-n)
    # --- transmit guard
    cmd('txen 0 1'); time.sleep(.3); g0=get()
    w.send('trx:0,true,tci;'); time.sleep(.6); g=get(); ck('TX refused while not allowed',g['onair']=='0' and int(g['refused'])>int(g0['refused']),str(g)); w.send('trx:0,false;'); time.sleep(.5)
    w.send('tune:0,true;'); time.sleep(.6); ck('TUNE refused',get()['tune']=='0'); w.send('tune:0,false;'); time.sleep(.3)
    w.send('drive:0,100;'); time.sleep(.4); ck('drive change refused',get()['drive']==g0['drive'],get()['drive']); w.send('tune_drive:0,100;'); time.sleep(.4); ck('tune drive change refused',get()['tunedrive']==g0['tunedrive'],get()['tunedrive'])
    w.send('modulation:0,cw;vfo:0,0,14030000;'); time.sleep(.6); w.send('cw_macros:0,TEST;'); time.sleep(1.2); ck('CW text refused',get()['onair']=='0')
    w.send('rtty_enable:1;'); w.send('rtty_start;'); w.send('rtty_text:RYRYRY;'); time.sleep(1); ck('RTTY refused',get()['onair']=='0')
    cmd('tci 3 1'); time.sleep(.3); w.send('modulation:0,digu;'); w.send('vfo:0,0,14074000;'); time.sleep(.8)
    w.bin.clear(); w.send('trx:0,true,tci;'); time.sleep(.7); a=get()['onair']; n=tone(w,60); g=get(); ck('TX works when allowed',a=='1'); ck('transmit audio goes through',n>=50 and float(g['alc'])>-20,f"{n} frames, ALC {g['alc']} dB")
    cmd('tci 5 -20'); tone(w,40); lo=float(get()['alc']); cmd('tci 5 0'); tone(w,40); hi=float(get()['alc']); ck('the transmit level slider works',15<hi-lo<25,f'{lo} dB at -20, {hi} dB at 0')
    w.send('trx:0,false;'); time.sleep(1.6); ck('RX ends it',get()['onair']=='0')
    w.send('drive:0,40;'); time.sleep(.4); ck('drive works when allowed',get()['drive']=='40',get()['drive'])
    cmd('txen 0 0'); time.sleep(.3); w.send('trx:0,true,tci;'); time.sleep(.6); ck('Transmit enabled off still wins',get()['onair']=='0'); w.send('trx:0,false;'); cmd('txen 0 1'); time.sleep(.8)
    w.send('vfo:0,0,13000000;'); time.sleep(.5); w.send('trx:0,true,tci;'); time.sleep(.6); ck('out of band refused',get()['onair']=='0'); w.send('trx:0,false;'); time.sleep(.4); w.send('vfo:0,0,14074000;'); time.sleep(.6)
    w.send('trx:0,true,tci;'); time.sleep(.6); a=get()['onair']; w.close(); time.sleep(1.2); ck('program vanishes while keyed: unkeys',a+get()['onair']=='10',a)
    w=W(); time.sleep(.6); w.send('trx:0,true,tci;'); time.sleep(.6); a=get()['onair']; cmd('tci 3 0'); time.sleep(.6); ck('switch off while keyed: unkeys',a+get()['onair']=='10',a); w.send('trx:0,false;'); cmd('tci 3 1'); time.sleep(1.2)
    cmd('timeout 0 3'); w.send('trx:0,true,tci;'); time.sleep(3.8); a=get()['onair']
    for i in range(6): w.send('trx:0,true,tci;'); time.sleep(.1)
    ck('TX timeout holds against repeats',a+get()['onair']=='00',a); w.send('trx:0,false;'); time.sleep(1); cmd('timeout 0 120'); time.sleep(5.2)
    w.send('trx:0,true,tci;'); time.sleep(.6); ck('and may again afterwards',get()['onair']=='1'); w.send('trx:0,false;'); time.sleep(1.5)
    w.send('modulation:0,cw;'); w.send('vfo:0,0,14030000;'); time.sleep(.6); w.send('cw_macros:0,TEST;'); time.sleep(1); a=get()['onair']; time.sleep(5); ck('CW text keys, then stops',a+get()['onair']=='10',a+get()['onair'])
    w.send('cw_macros:0,CQ CQ CQ CQ CQ DE TEST TEST TEST;'); time.sleep(1.2); a=get()['onair']; w.close(); time.sleep(1.5); ck('CW text stops when its program leaves',a+get()['onair']=='10',a)
    # --- what the code review of 7556335 found
    w=W(); time.sleep(.6); w.send('modulation:0,digu;'); w.send('vfo:0,0,14074000;'); time.sleep(.6)
    w.send('trx:0,true,tci;'); time.sleep(.6); a=get()['onair']; cmd('tci 0 0'); time.sleep(1); ck('server off while keyed: unkeys',a+get()['onair']=='10',a); cmd('tci 0 1'); time.sleep(1.2)
    w=W(); time.sleep(.6); cmd('tci 3 0'); time.sleep(.3); w.bin.clear(); w.send('trx:0,true,tci;'); time.sleep(.5)
    for i in range(3): cmd('ptt 0 1'); time.sleep(.2)
    stop=threading.Event()
    def hold():
        while not stop.is_set(): cmd('ptt 0 1'); time.sleep(.2)
    h=threading.Thread(target=hold); h.start(); n=tone(w,30); time.sleep(.3); g=get(); ck("a refused program's audio does not go out with the operator's PTT",g['onair']=='1' and n==0 and float(g['alc'])<-50,f"{n} frames taken, ALC {g['alc']}")
    w.close(); time.sleep(.8); ck("nor does its leaving end the operator's transmission",get()['onair']=='1'); stop.set(); h.join(); cmd('ptt 0 0'); time.sleep(1.2); cmd('tci 3 1'); time.sleep(.3)
    w=W(); time.sleep(.6); w.send('modulation:0,cw;'); w.send('vfo:0,0,14030000;'); time.sleep(.6); w.send('cw_terminal:true;'); w.send('cw_macros:0,E;'); time.sleep(2); a=get()['onair']; w.close(); time.sleep(1.5); ck('CW terminal: leaving unkeys',get()['onair']=='0',a)
    w=W(); o=W(); time.sleep(.6); w.send('cw_macros:0,CQ CQ CQ CQ CQ DE TEST TEST TEST;'); time.sleep(1.2); a=get()['onair']; w.close(); time.sleep(1.5); ck('CW text stops though another program stays',a+get()['onair']=='10',a)
    # --- and the review after that
    w=W(); time.sleep(.6); w.send('cw_terminal:true;'); time.sleep(2.5); w.close(); time.sleep(1); cmd('cat 0 1'); cmd('cat 3 1'); time.sleep(.6); k=socket.create_connection(('127.0.0.1',19090)); time.sleep(.3); k.sendall(b'KY E;'); time.sleep(4); ck('CW terminal does not outlive its program',get()['onair']=='0')
    w=W(); time.sleep(.6); w.send('cw_msg:0,CQ CQ CQ,VE7NHW,TU TU TU;'); time.sleep(1.2); a=get()['onair']; w.close(); time.sleep(1.2); k.sendall(b'KY E;'); t=time.time(); time.sleep(1); n=0
    while time.time()-t<7: n+=get()['onair']=='1'; time.sleep(.25)
    ck('the rest of a stopped CW message stays unsent',a=='1' and n<8,f'{n} of 24 looks on the air'); k.close()
    w=W(); time.sleep(.6); w.send('cw_macros:0,CQ CQ CQ CQ DE TEST TEST;'); time.sleep(1.2); a=get()['onair']; cmd('tune 0 1'); time.sleep(1.2); b=get()['tune']; cmd('tune 0 0'); time.sleep(.8); ck("the operator's TUNE over CW text holds",a+b=='11',a+b); w.close(); time.sleep(.5)
    cmd('tci 3 0'); time.sleep(.3); w=W(); time.sleep(.6); d=get()['tunedrive']; w.send('vfo:0,1,7030000;'); time.sleep(.4)
    for i in range(4): w.send('split_enable:0,true;'); w.send('tune_drive:0,100;'); w.send('split_enable:0,false;')
    time.sleep(.8); a=get()['tunedrive']; w.send('split_enable:0,true;'); time.sleep(.5); w.send('split_enable:0,false;'); time.sleep(.5); ck('tune drive refused with split too',a==d and get()['tunedrive']!='100',a)
    for i in range(3000): w.send(f'volume:{-10-i%20};')
    w.send('vfo:0,0,14033000;'); time.sleep(3); ck('3000 commands at once',get()['f']=='14033000',get()['f'])
    w.close(); o.close(); cmd('tci 3 1'); time.sleep(1)
    # --- spots (☰ -> Spots)
    def spots(): cmd('spots 0 0'); return line()[6:].strip()
    w=W(); time.sleep(.6); spots(); w.send('spot:VK9LX,cw,14010500,16777215,hello;'); w.send('spot:K1ABC,usb,14250000;'); time.sleep(.5); a=spots(); ck('spots arrive',a=='A|14010500|VK9LX~A|14250000|K1ABC~',a); ck('and only once',spots()=='',a)
    w.send('spot_delete:K1ABC;'); w.send('spot:A|B\x01\xe9C,cw,7000000;'); w.send('spot:X,cw,-5;'); w.send('spot:X,cw,nan;'); time.sleep(.5); a=spots(); ck('spot deleted; odd characters left out',a=='D|0|K1ABC~A|7000000|ABC~',a)
    for i in range(400): w.send(f'spot:T{i}X,cw,{7000000+i};')
    time.sleep(4); a=spots().split('~'); ck('400 spots at once: the newest 256',len(a)==257 and a[0].endswith('T144X') and a[255].endswith('T399X'),f'{len(a)} {a[0]}')
    w.send('spot:X1X,cw,7000000;'); w.send('spot_clear;'); time.sleep(.5); a=spots(); ck('spots cleared',a=='C|0|~',a); w.close(); time.sleep(.5)
    # --- network, junk, restart
    cmd('tci 1 1'); time.sleep(1.5); n=W(NET); time.sleep(.5); ck('my network too',len(n.text)>0); n.close(); time.sleep(.5)
    w=W(); time.sleep(.3); w.send('x'*60000+';'); w.send(';;;:,,;vfo;vfo:;vfo:9,9,9;trx:;drive:0;'); w.send(os.urandom(5000),2); w.send(struct.pack('<16I',0,0,3,0,0,0xffffffff,2,0xffff,*[0]*8),2); time.sleep(.6); ck('survives junk',app.poll() is None and 'vfo' in w.ask('vfo:0,0;','vfo:0,0'))
    t=time.time(); cmd('stop 0 0'); l=line(); ck('stops, promptly, with a program connected',l=='stopped' and time.time()-t<4,f'{time.time()-t:.1f} s'); ck('TCI closes with the radio',no())
    cmd('start 0 0'); l=line(); cmd('tci 0 1'); time.sleep(1.2); w=W(); time.sleep(.5); ck('back after a restart',l.startswith('start 0') and len(w.text)>0); ck('not transmitting',get()['onair']=='0')
    for i in range(6): cmd(f'tci 0 {i%2}'); time.sleep(.15)
    time.sleep(2); ck('quick off and on',not no())
    s=socket.socket(); s.bind(('0.0.0.0',19778)); s.listen(); cmd('tci 2 19778'); time.sleep(1.5); ck('port in use is reported',get()['err']=='1',get()['err']); s.close()
    ck('still alive',app.poll() is None)
finally:
    print(f'TCI: {sum(res)}/{len(res)} passed'); app.kill(); sim.kill()
sys.exit(0 if res and all(res) else 1)
