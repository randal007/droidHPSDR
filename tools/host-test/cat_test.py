"""CAT on this PC, without a phone or a radio: the app's native side against deskHPSDR's radio simulator.
Run by tools/host-test/run.sh."""
import subprocess,socket,time,os,shutil,sys
S=sys.argv[1]; NET=sys.argv[2]   # the build folder, and this PC's LAN address
P=S+'/props'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
sim=subprocess.Popen([S+'/hpsdrsim','-hermeslite2'],stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app.log','w'),text=True,cwd=S)
import threading,queue
Q=queue.Queue()
def rd():
    o=open(S+'/out.log','w')
    for l in app.stdout:
        o.write(l); o.flush()
        i=l.find('@@ ')
        if i>=0: Q.put(l[i+3:].strip())
    Q.put('EOF')
threading.Thread(target=rd,daemon=True).start()
def line(t=60):
    try: return Q.get(timeout=t)
    except queue.Empty: return 'TIMEOUT'
def cmd(s): app.stdin.write(s+'\n'); app.stdin.flush()
def get():
    cmd('get 0 0'); l=line(); return dict(x.split('=') for x in l.replace('|',' ').replace('cat ','',1).split() if '=' in x)
res=[]
def ck(name,ok,info=''):
    res.append(ok); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info or not ok else ''),flush=True)
class C:
    def __init__(s,h='127.0.0.1',p=19090): s.k=socket.create_connection((h,p),3); s.k.settimeout(2)
    def drain(s):
        s.k.settimeout(.15)
        try:
            while s.k.recv(4096): pass
        except OSError: pass
        s.k.settimeout(2)
    def q(s,m):
        s.drain(); s.k.sendall(m.encode()); r=b''
        try:
            while not r.endswith(b';'): 
                d=s.k.recv(500)
                if not d: break
                r+=d
        except socket.timeout: pass
        return r.decode()
    def w(s,m): s.k.sendall(m.encode())
def refused(h,p=19090):
    try: socket.create_connection((h,p),2).close(); return False
    except OSError: return True
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l)
    if not l.startswith('start 0'): raise SystemExit
    ck('CAT off by default',refused('127.0.0.1'))
    cmd('cat 0 1'); time.sleep(.6); c=C(); time.sleep(.3)
    ck('identifies as TS-2000',c.q('ID;')=='ID019;',c.q('ID;'))
    ck('reads frequency',c.q('FA;')=='FA00014074000;',c.q('FA;'))
    c.w('FA00007074000;'); time.sleep(.3); g=get(); ck('sets frequency',g['f']=='7074000',g['f']); ck('client counted',g['clients']=='1')
    c.w('MD3;'); time.sleep(.3); r=c.q('MD;'); ck('sets mode CW',r=='MD3;' ,r); c.w('MD2;'); time.sleep(.2)
    r=c.q('IF;'); ck('status report (IF)',r.startswith('IF00007074000') and len(r)==38,r)
    ck('phone only: network refused',refused(NET))
    # --- transmit guard
    cmd('txen 0 1'); time.sleep(.2); d0=get()['drive']
    c.w('TX;'); time.sleep(.4); g=get(); ck('TX refused while not allowed',g['onair']=='0' and int(g['refused'])>=1,str(g))
    c.w('PC100;'); time.sleep(.3); ck('drive change refused',get()['drive']==d0,get()['drive'])
    c.w('ZZTU1;'); time.sleep(.3); ck('TUNE refused',get()['onair']=='0'); c.w('ZZUT1;'); time.sleep(.3); ck('two-tone refused',get()['onair']=='0')
    c.w('VX1;'); time.sleep(.3); ck('VOX refused','VX0' in c.q('VX;'),c.q('VX;'))
    cmd('cat 3 1'); time.sleep(.2); c.w('TX;'); time.sleep(.4); ck('TX works when allowed',get()['onair']=='1')
    c.w('RX;'); time.sleep(.6); ck('RX ends it',get()['onair']=='0')
    cmd('txen 0 0'); time.sleep(.2); c.w('TX;'); time.sleep(.4); ck('Transmit enabled off still wins',get()['onair']=='0'); cmd('txen 0 1'); time.sleep(.2)
    c.w('FA00013000000;'); time.sleep(.3); c.w('TX;'); time.sleep(.4); ck('out of band refused',get()['onair']=='0'); c.w('FA00014200000;'); time.sleep(.3)
    bad=0
    for i in range(60):
        c.w('TX;RX;'); time.sleep(.03 if i%2 else .12)
    time.sleep(.8); ck('60 fast TX;RX; pairs end in receive',get()['onair']=='0')
    c.w('TX;'); time.sleep(.4); a=get()['onair']; cmd('cat 3 0'); time.sleep(.4); ck('switch off while keyed: unkeys',a=='1' and get()['onair']=='0'); cmd('cat 3 1'); time.sleep(.2)
    c.w('TX;'); time.sleep(.4); a=get()['onair']; c.k.close(); time.sleep(1); ck('program vanishes while keyed: unkeys',a=='1' and get()['onair']=='0',get()['onair'])
    # --- what the code review of e5b5e86 found
    c=C(); time.sleep(.2); c.w('VX1;'); time.sleep(.5); g=get(); ck('VOX on arms it, does not key',g['onair']=='0' and g['vox']=='1',str(g)); c.w('VX0;'); time.sleep(.4); ck('VOX off again',get()['vox']=='0')
    c.w('ZZZS0100000;ZZZP211;'); time.sleep(.5); ck('Andromeda commands do not crash it',app.poll() is None and c.q('ID;')=='ID019;')
    c.w('FA;'*3000+'FA00014201000;'); time.sleep(3); ck('3000 commands at once: all done, in order',get()['f']=='14201000',get()['f'])
    c.drain(); c.w('TX;'); time.sleep(.4); o=C(); time.sleep(.2); o.k.close(); time.sleep(.7); ck('another program leaving does not unkey',get()['onair']=='1'); c.w('RX;'); time.sleep(.6)
    cmd('timeout 0 3'); c.w('TX;'); time.sleep(3.6); a=get()['onair']; c.w('TX;'*5); time.sleep(.5); b=get()['onair']; ck('TX timeout holds against repeats',a=='0' and b=='0',a+b)
    c.w('RX;'); time.sleep(.3); c.w('TX;'); time.sleep(.4); ck('RX re-arms after the timeout',get()['onair']=='1'); c.w('RX;'); time.sleep(.6); cmd('timeout 0 120')
    cmd('tune 0 1'); time.sleep(.5); a=get()['tune']; c.w('TX;RX;ZZTU0;'); time.sleep(.5); b=get()['tune']; cmd('tune 0 0'); time.sleep(.5); ck("no program ends the operator's TUNE",a=='1' and b=='1',a+b)
    # --- and the review of those fixes: several programs, and the operator's own transmissions
    o=C(); time.sleep(.3); c.w('TX;'); time.sleep(.4); o.w('TX;'); time.sleep(.3); o.k.close(); time.sleep(.6); ck("a second program's TX does not take over",get()['onair']=='1')
    o=C(); time.sleep(.3); o.w('TX;'); time.sleep(.2); c.k.close(); time.sleep(.8); ck('the owner leaving unkeys, another still there',get()['onair']=='0')
    c=C(); time.sleep(.3); cmd('timeout 0 3'); c.w('TX;'); time.sleep(3.5)
    c.w('TX;'); o.w('RX;'); time.sleep(.3); c.w('TX;'); time.sleep(.4); ck("another program's RX does not lift the timeout's hold",get()['onair']=='0')
    c.w('PC040;'); time.sleep(.3); ck('drive still works during the hold',get()['drive']=='40',get()['drive'])
    c.k.close(); time.sleep(.3); c=C(); time.sleep(.3); c.w('TX;'); time.sleep(.4); ck('a restarted program may transmit',get()['onair']=='1'); c.w('RX;'); time.sleep(.6); cmd('timeout 0 120'); o.k.close()
    for i in range(3): cmd('ptt 0 1'); time.sleep(.2)
    a=get()['onair']; c.w('TX;'); cmd('ptt 0 1'); time.sleep(.2); c.k.close()
    for i in range(4): cmd('ptt 0 1'); time.sleep(.2)
    b=get()['onair']; cmd('ptt 0 0'); time.sleep(.8); ck("a program leaving does not end the operator's transmission",a+b=='11' and get()['onair']=='0',a+b)
    c=C(); time.sleep(.3); c.w('MD3;FA00014030000;'); time.sleep(.4); c.w('KY CQ CQ CQ CQ DE TEST TEST;'); time.sleep(.01); c.k.close(); time.sleep(1.2); ck('CW text stops when its program leaves',get()['onair']=='0')
    c=C(); time.sleep(.3); cmd('tune 0 1'); time.sleep(.5); c.w('KY TEST;ZZUT1;'); time.sleep(.8); a=get()['tune']; cmd('tune 0 0'); time.sleep(.6); ck("CW text does not end the operator's TUNE",a=='1',a)
    c.w('MD2;FA00014201000;'); time.sleep(.4)
    # --- and the third review
    c.w('TX;'); time.sleep(.5); c.w('RX;TX;'); time.sleep(.5); a=get()['onair']; c.k.close(); time.sleep(.8); ck('TX again in the speech tail still has an owner',a=='1' and get()['onair']=='0',a)
    c=C(); time.sleep(.3); c.w('TX;'); time.sleep(.4); c.w('ZZTU0;ZZUT0;'); time.sleep(.3); c.k.close(); time.sleep(.8); ck('ZZTU0 during TX does not lose the owner',get()['onair']=='0')
    c=C(); time.sleep(.3); c.w('ZZUT1;RX;'); time.sleep(1); ck('two-tone then RX at once ends in receive',get()['onair']=='0')
    c.w('TX;'); time.sleep(.4); cmd('tune 0 1'); time.sleep(.6); a=get()['tune']; c.w('ZZTU0;RX;'); time.sleep(.3); c.k.close(); time.sleep(.7); b=get()['tune']; cmd('tune 0 0'); time.sleep(.6); ck("TUNE pressed over a program's TX is the operator's",a+b=='11',a+b)
    c=C(); o=C(); time.sleep(.3); cmd('timeout 0 3'); n=0
    for i in range(70):
        try: c.w('TX;'); o.w('TX;')
        except OSError: pass
        time.sleep(.15); n+=i>50 and get()['onair']=='1'
    ck('two stuck programs do not take turns past the timeout',n==0,n); cmd('timeout 0 120'); c.k.close(); o.k.close(); time.sleep(.6)
    c=C(); time.sleep(.3); d0=get()['f']
    try: c.w('POST / HTTP/1.1\r\nHost: x;\r\n\r\nFA00007010000;TX;'); time.sleep(.6); dead=c.k.recv(100)==b''
    except OSError: dead=True
    g=get(); ck('a web page cannot use it',dead and g['f']==d0 and g['onair']=='0',str(g))
    c=C(); time.sleep(.3)
    try: c.w('POST /'+'A'*2100+'; HTTP/1.1\r\nHost: x\r\n\r\n;FA00007010000;TX;'); time.sleep(.6)
    except OSError: pass
    g=get(); ck('nor with a long address',g['f']==d0 and g['onair']=='0',str(g))
    # --- CW text
    c=C(); time.sleep(.2); c.w('MD3;FA00014030000;'); time.sleep(.3); c.w('KY TEST;'); time.sleep(.8); a=get()['onair']; time.sleep(5); b=get()['onair']; ck('CW text keys, then stops',a=='1' and b=='0',a+b)
    cmd('cat 3 0'); time.sleep(.2); c.w('KY TEST;'); time.sleep(.9); ck('CW text refused when not allowed',get()['onair']=='0')
    # --- network, junk, restart
    cmd('cat 1 1'); time.sleep(1.2); n=C(NET); ck('my network too',n.q('ID;')=='ID019;'); n.k.close()
    time.sleep(.4); c=C(); c.w('A'*5000+';'+'\x00\xff;;;ZZ;FA;'); time.sleep(.4); r=c.q('ID;'); ck('survives junk','ID019;' in r,r[-30:])
    for i in range(6):
        try: C().k.close()
        except OSError: pass
    time.sleep(.8)
    cmd('stop 0 0'); l=line(); ck('stops',l=='stopped',l); ck('CAT closes with the radio',refused('127.0.0.1'))
    cmd('start 0 0'); l=line(); ck('restarts',l.startswith('start 0'),l); cmd('cat 0 1'); time.sleep(.8); c=C(); ck('CAT back after restart',c.q('ID;')=='ID019;'); ck('not transmitting after restart',get()['onair']=='0')
    s=socket.socket(); s.bind(('127.0.0.1',19777)); s.listen(); cmd('cat 2 19777'); time.sleep(1); g=get(); print('  port in use ->',g['err']); s.close()
    ck('still alive',app.poll() is None)
finally:
    print(f'CAT: {sum(res)}/{len(res)} passed'); app.kill(); sim.kill()
sys.exit(0 if res and all(res) else 1)
