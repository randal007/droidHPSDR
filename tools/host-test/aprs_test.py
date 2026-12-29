"""APRS packets (apps/aprs) through Winlink's modem on this PC, against a simulated radio with an APRS station in it (tools/winlink/station.c with
STATION_KISS): packets both ways through the real receiver and transmitter, and what keeps them from going out. Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue,socket
S=sys.argv[1]; P=S+'/props-aprs'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P); LOG=S+'/overs'
sim=subprocess.Popen([os.path.abspath('build-android/winlink/stationsim'),'-hermeslite2'],env=dict(os.environ,STATION_LOG=LOG,STATION_HZ='10148200',STATION_KISS='8100',STATION_DB=os.environ.get('DB','10')),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(2)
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
got={k:[] for k in 'mkseqv'}
def get():
    cmd('aget 0 0 aprs')
    for x in line().split('~'):
        f=x.split('|')
        if f[0] in got and f[0]: got[f[0]].append(f[1:])
def w(t=.4): time.sleep(t)
def until(f,t):
    e=time.time()+t
    while time.time()<e:
        if f(): return True
        w(.1)
    return False
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
def addr(c,last=0):
    c,_,s=c.partition('-'); return bytes(ord(x)<<1 for x in c.ljust(6))+bytes([0x60|int(s or 0)<<1|last])
def ax(src,dst,path,info): a=[dst,src]+path; return b''.join(addr(c,i==len(a)-1) for i,c in enumerate(a))+b'\x03\xf0'+info
class Kiss:                                    # the other station's program
    def __init__(s,port):
        s.f=[]; s.c=socket.create_connection(('127.0.0.1',port),3); s.c.settimeout(None); threading.Thread(target=s.rd,daemon=True).start()
    def rd(s):
        b=b''
        while (x:=s.c.recv(4096)):
            b+=x
            while b.count(b'\xc0')>=2: _,m,b=b.split(b'\xc0',2); s.f.append(m.replace(b'\xdb\xdc',b'\xc0').replace(b'\xdb\xdd',b'\xdb'))
    def send(s,f): s.c.sendall(b'\xc0\0'+f.replace(b'\xdb',b'\xdb\xdd').replace(b'\xc0',b'\xdb\xdc')+b'\xc0')
overs=lambda: [[float(y) for y in x.split()] for x in open(LOG)]
send=lambda i,f: cmd(f'ac 0 0 aprs send|{i}|{f.hex()}')
may=lambda n: cmd(f'ac 0 0 aprs may|{n}')
done=lambda i: next((x[1] for x in got['s'] if x[0]==i),None)
wait=lambda i,t: until(lambda: get() or done(i),t) and done(i)
pos=ax('VE7XYZ-7','APDR20',['WIDE1-1'],b'!4916.45N/12307.12W$Testing')          # VARA's own form has one letter for = and !: it comes out as !
msg=ax('VE7XYZ-7','APDR20',['WIDE1-1'],b':K1ABC    :Hello from droidHPSDR{12')
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 10148200','mode 7 0','tx 4 40','tx 5 40'); w(1.5)
    cmd('app 1 0 aprs'); ck('the app opens, the modem is there',until(lambda: get() or got['m'],10) and got['m'][0]==['1'],got['m'])
    s=socket.socket(); s.settimeout(1); ck('it opens no port',s.connect_ex(('127.0.0.1',8410))!=0); it=Kiss(8100); w(2)
    send('a',pos); ck('a packet before we may send: refused, nothing goes out',wait('a',5)=='0' and not overs() and on()=='0',overs())
    may(1); w(.3)
    for n,(i,f) in enumerate((('pos',pos),('msg',msg),('long',ax('VE7XYZ-7','APDR20',['WIDE1-1','WIDE2-1'],b'>'+b'The quick brown fox jumps over the lazy dog. '*4)),('odd',ax('VE7XYZ-7','APDR20',[],b'>\xc0\xdb\xc3\xa9 \xf0\x9f\x93\xa1')))):
        send(i,f); ok=wait(i,60); until(lambda: len(it.f)>n,5); o=overs(); ck(f'"{i}" goes out and the other station has it, as sent',ok=='1' and it.f[-1:]==[b'\0'+f],(ok,len(f),f'{o[-1][1]:.1f} s' if o else '',it.f[-1:]))
    o=overs(); ck('an over for each, no sound cut off, loud but not over the top',len(o)==4 and min(x[2] for x in o)>=0 and min(x[3] for x in o)>.003 and .5<max(x[4] for x in o)<=1,o); w(2)
    for i,f in (('position',ax('K1ABC-9','APDR20',['WIDE1-1'],b'!4237.14N/07105.90W>To work')),('message',ax('K1ABC-9','APDR20',[],b':VE7XYZ-7 :Got it{7')),('escapes',ax('K1ABC-9','APDR20',[],b'>\xc0\xdb and more'))):
        got['k'].clear(); it.send(f); ck(f'its {i} comes to us, as sent, with its S/N',until(lambda: get() or got['k'],60) and got['k'][0][2]=='00'+f.hex() and -20<float(got['k'][0][1] or -99)<60,got['k']); w(3)
    # --- several at once, and taking them back
    n=len(overs()); m=len(it.f)
    for i in range(3): send(f'q{i}',ax('VE7XYZ-7','APDR20',[],b'>number %d of three'%i))
    ck('three at once: each goes out, in order',until(lambda: get() or done('q2'),120) and [done(f'q{i}') for i in range(3)]==['1']*3 and until(lambda: len(it.f)==m+3,5) and [x[-10:] for x in it.f[m:]]==[b'0 of three',b'1 of three',b'2 of three'],(got['s'][-3:],it.f[m:]))
    n=len(overs())
    for i in range(12): send(f'x{i}',pos)
    until(lambda: get() or done('x11'),5); ck('twelve at once: the ones too many are refused',done('x11')=='0' and done('x9')=='0' and done('x5') is None,got['s'][-6:])
    until(lambda: on()=='1',20); may(0); w(1); a=on(); get(); early=done('x0'); may(1); k=len(overs()); w(22); get(); ck('stopped in the middle: receive at once, the rest never goes out',a=='0' and len(overs())==k and all(done(f'x{i}')=='0' for i in range(1,12)),(a,len(overs())-k,got['s'][-12:]))
    ck('... the one cut off does not count as sent, and that is said at once; allowed again meanwhile it does not come back',early=='0',early)
    may(1); w(3); send('qk',msg); ok=until(lambda: on()=='1',30); got['e'].clear(); cmd('ac 0 0 aprs may|0','ac 0 0 aprs may|1'); w(.5); a=on(); send('qk2',msg); z=wait('qk2',60); ck('Stop and Allow at once while it sends: it stops, and sending is allowed for the next one',ok and a=='0' and done('qk')=='0' and z=='1' and not got['e'],(ok,a,done('qk'),z,got['e'])); w(2)
    # --- what else ends it: said, and nothing more until it's allowed again
    for what,do,undo,y in (('Transmit enabled off',['txen 0 0'],['txen 0 1'],'1'),('another frequency',['freq 0 10145000'],['freq 0 10148200'],'27'),('PTT',['ptt 0 1'],['ptt 0 0'],'29')):
        got['e'].clear(); may(1); w(.3); send(what,msg); ok=until(lambda: on()=='1',40); cmd(*do); w(.6); a=on(); cmd(*undo); w(.6); get(); k=len(overs()); send(what+'2',msg); w(8); get()
        ck(f'{what} while it sends: it stops, says why, and nothing goes out later',ok and a==('1' if what=='PTT' else '0') and got['e'][:1]==[[y]] and done(what)=='0' and done(what+'2')=='0' and len(overs())==k,(ok,a,got['e'],done(what),done(what+'2'),len(overs())-k))
    # --- a channel that's in use: what waits there can be taken back, and PTT meanwhile doesn't lose it
    long=ax('K1ABC-9','APDR20',['WIDE1-1'],b'!4237.14N/07105.90W>To work'); busy=lambda: until(lambda: get() or (got['v'] and got['v'][-1][4]=='1'),25)
    got['e'].clear(); may(1); w(3); got['v'].clear(); it.send(long); b=busy(); send('old',pos); w(2); may(0); w(.6); get(); d=done('old'); may(1); send('new',msg); n=len(it.f); k=len(overs()); ok=wait('new',60); until(lambda: len(it.f)>n,5); w(20); get()
    ck('stopped and allowed again while one waits: that one never goes out, the next one does, sending stays on',b and d=='0' and ok=='1' and len(overs())==k+1 and not got['e'] and it.f[-1:]==[b'\0'+msg],(b,d,ok,len(overs())-k,got['e'],it.f[n:]))
    w(3); got['v'].clear(); it.send(long); b=busy(); send('held',msg); w(11); cmd('tx 71 111500'); w(8); a=on(); get(); d=done('held'); cmd('tx 71 0'); ok=wait('held',60); ck('TUNE while one waits: it goes out after it, sending stays on',b and a=='1' and d is None and ok=='1' and not got['e'],(b,a,d,ok,got['e']))
    w(3); cmd('tx 71 111500'); w(1.5); a=on(); cmd('tx 71 0'); w(1); send('aft',msg); ck("TUNE at APRS's place near the end of the band, and a packet after it",a=='1' and on()=='0' and wait('aft',60)=='1',(a,done('aft')))
    threads=lambda: int(next(l for l in open(f'/proc/{app.pid}/status') if l.startswith('Threads')).split()[1]); w(3); cmd('app 0 0 aprs'); w(3); t0=threads()
    for i in range(3):
        got['m'].clear(); cmd('app 1 0 aprs'); until(lambda: get() or got['m'],10); may(1); w(3); got['v'].clear(); it.send(long); busy(); send(f'cl{i}',msg); w(1); cmd('app 0 0 aprs'); w(20)
    t=threads(); ck('closed while one waits, three times: nothing of it stays behind',t<=t0,(t0,t)); got['m'].clear(); cmd('app 1 0 aprs'); until(lambda: get() or got['m'],10); w(1)
    may(1); send('c',msg); ok=until(lambda: on()=='1',30); cmd('app 0 0 aprs'); w(1); a=on(); k=len(overs()); w(5); ck('closed while it sends: receive at once',ok and a=='0' and len(overs())==k,(ok,a))
    got['m'].clear(); cmd('app 1 0 aprs'); ck('opened again: the modem is there, nothing on the air',until(lambda: get() or got['m'],10) and got['m'][0]==['1'] and on()=='0')
    got['k'].clear(); w(2); it.send(pos); ck('... and it hears',until(lambda: get() or got['k'],60),got['k'])
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'APRS: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
