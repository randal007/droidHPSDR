"""PureSignal only over USB Ethernet, and the link check (netcheck.c), on this PC against deskHPSDR's simulator.
Run by tools/host-test/run.sh."""
import subprocess,socket,time,os,shutil,sys,threading,queue,re,signal
S=sys.argv[1]; P=S+'/props-ps'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
sim=subprocess.Popen([S+'/hpsdrsim','-hermeslite2'],stdin=subprocess.PIPE,stdout=open(S+'/sim-ps.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app-ps.log','w'),text=True,cwd=S)
Q=queue.Queue()
def rd():
    for l in app.stdout:
        i=l.find('@@ ')
        if i>=0: Q.put(l[i+3:].strip())
threading.Thread(target=rd,daemon=True).start()
def line(t=60):
    try: return Q.get(timeout=t)
    except queue.Empty: return 'TIMEOUT'
def cmd(*s): app.stdin.write('\n'.join(s)+'\n'); app.stdin.flush()
def nc(): cmd('ncget 0 0'); return {k:float(v) for k,v in (x.split('=') for x in line().split() if '=' in x)}
def w(t=.5): time.sleep(t)
def restart(): cmd('stop 0 0'); line(); cmd('start 0 0'); return line()
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
def cat(m):
    k=socket.create_connection(('127.0.0.1',19090),3); k.settimeout(1); k.sendall(m.encode()); r=b''
    try:
        while not r.endswith(b';'): r+=k.recv(100)
    except OSError: pass
    k.close(); return r.decode()
ENABLE,TWOTONE=169,172
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l)
    a=nc(); ck('locked by default (WiFi, remote, the server)',a['link']==0,a)
    cmd(f'tx {ENABLE} 1'); w(1.5); a=nc(); ck('...the drawer can\'t switch PS on, and says why',a['ps']==0 and a['refused']==1,a)
    cmd('cat 0 1'); w(.6); cat('ZZLI1;'); w(1); a=nc(); ck('...nor CAT (ZZLI1)',a['ps']==0 and a['refused']==2 and cat('ZZLI;')=='ZZLI0;',a)
    cmd('pslink 1 0'); w(.3); cmd(f'tx {ENABLE} 1'); w(2); a=nc(); ck('USB Ethernet: PS switches on',a['link']==1 and a['ps']==1,a)
    cmd(f'tx {ENABLE} 0'); w(1.5); cat('ZZLI1;'); w(1.5); a=nc(); ck('...and CAT may switch it on',a['ps']==1 and cat('ZZLI;')=='ZZLI1;',a)
    # the check: the simulator's stream, timed
    b=nc(); cmd('ncreset 0 0'); w(3.5); a=nc()
    ck('the check counts the radio\'s packets',a['have']==1 and a['windows']>=2 and a['rate']>100,a)
    ck('"New check" starts the summary again',b['windows']>=5 and a['windows']<=4 and a['secs']<4.5,f"{b['windows']} -> {a['windows']}")
    ck('...no losses on this PC',a['lost']==0,a)
    ck('...a PS on/off restart is not counted as a gap',a['gap']<100,a)
    ck('the main screen\'s line: the last 10 s, steady',a['rhave']==1 and 0<a['rgap']<100 and a['rlost']==0 and a['rdrop']==0 and a['rstall']==0,a)
    # transmitting: the HL2's TX buffer report (the simulator sends count 0, no under/overflow)
    cmd('txen 0 1','freq 0 14200000','mode 1 0'); w(.5); cmd(f'tx {TWOTONE} 1'); w(2.5); a=nc(); cmd(f'tx {TWOTONE} 0'); w(1)
    ck('Two Tone with PS: TX seconds, and the radio\'s TX buffer read (the simulator says 0 ms)',a['onair']==1 and a['txsecs']>=1 and a['fifo']==0 and a['under']==0,a)
    # a start off Ethernet switches PS off; the next Ethernet start brings it back (also across a save)
    cmd('pslink 0 0'); l=restart(); w(2); a=nc(); ck('restart on WiFi: PS off',l.startswith('start 0') and a['ps']==0,a)
    cmd('save 0 0'); w(.5); f=[x for x in os.listdir(P) if x.endswith('.props')][0]; t=open(P+'/'+f).read().replace(' ','')
    ck('...and the props file remembers it was on',re.search(r'(?m)^droid_ps_held=1$',t) is not None)
    cmd('pslink 1 0'); l=restart(); w(2.5); a=nc(); ck('next Ethernet start: PS back on',a['ps']==1,a)
    cmd(f'tx {ENABLE} 0'); w(1); cmd('pslink 0 0'); restart(); w(1); cmd('pslink 1 0'); restart(); w(2); a=nc(); ck('switched off by hand: stays off',a['ps']==0,a)
    # the test switch: the receive thread's priority (here, as on a phone without the right, it may be refused)
    cmd('boost 1 0'); w(1); a=nc(); cmd('boost 0 0'); w(1); b=nc()
    ck('test switch: the receive thread takes it (or says refused), and goes back',a['boost'] in (1,2) and b['boost']==0 and (a['boost']==2 or a['nice']==-19),f'{a} {b}')
    # dropouts: the Ethernet lost over a restart; a plain stop and start; last, the simulator frozen for 2.5 s
    # (last: after the freeze it floods its backlog and may stop sending; a real HL2 doesn't do that)
    w(1.5); a=nc(); cmd('nclost 0 0','stop 0 0'); line(); w(2); cmd('pslink 1 0'); cmd('start 0 0'); line(); w(2); c=nc()
    ck('Ethernet lost, restarted on the same link: a dropout, and the summary is kept',c['drops']==a['drops']+1 and c['dropmax']>=2 and c['windows']>a['windows'],f'{a} {c}')
    cmd('stop 0 0'); line(); w(1.5); cmd('pslink 1 0'); cmd('start 0 0'); line(); w(2); d=nc()
    ck('a plain stop and start: no dropout',d['drops']==c['drops'] and d['windows']>c['windows'],f'{c} {d}')
    cmd('nclost 0 0','ncforget 0 0','stop 0 0'); line(); w(1.5); cmd('pslink 1 0'); cmd('start 0 0'); line(); w(2); e=nc()
    ck('Ethernet lost, then the user\'s Stop and a later start: no dropout',e['drops']==d['drops'],f'{d} {e}')
    b=nc(); os.kill(sim.pid,signal.SIGSTOP); w(2.5); s=nc(); os.kill(sim.pid,signal.SIGCONT); w(2); a=nc()
    ck('...the main screen\'s line says "no data" during it, then shows the dropout',s['rstall']==1 and a['rstall']==0 and a['rdrop']>=2,f'{s} {a}')
    ck('no data for 2.5 s while running: a dropout, a bad second',a['drops']==b['drops']+1 and 2<=a['dropmax']<4 and a['bad']>b['bad'],f'{b} {a}')
    log=open(P+'/netcheck.log').read()
    ck('netcheck.log: starts, and the transmit seconds',all(x in log for x in ('start: USB Ethernet, PureSignal allowed','start: not Ethernet (WiFi), PureSignal locked','TX+PS')),log[-600:])
finally:
    app.kill(); sim.kill()
print(f'PS: {sum(res)}/{len(res)}'); sys.exit(0 if all(res) else 1)
