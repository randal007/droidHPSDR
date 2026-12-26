"""Transmit safety on this PC: a key or PTT held at the (simulated) radio, stops and starts, PureSignal's generators.
Run by tools/host-test/run.sh."""
import subprocess,socket,time,os,shutil,sys,threading,queue
S=sys.argv[1]; P=S+'/props-tx'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
sim=subprocess.Popen([S+'/hpsdrsim','-hermeslite2'],stdin=subprocess.PIPE,stdout=open(S+'/sim-tx.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app-tx.log','w'),text=True,cwd=S)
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
def get(): cmd('txget 0 0'); return dict(x.split('=') for x in line().split() if '=' in x)
def w(t=.5): time.sleep(t)
down=False
def key(on):
    """the radio's key / PTT: the simulator's 'p' changes it over"""
    global down
    if on!=down: sim.stdin.write(b'p'); sim.stdin.flush(); down=on
def hold(t):
    """the screen PTT, held: it repeats"""
    e=time.time()+t
    while time.time()<e: cmd('ptt 0 1'); w(.2)
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
TWOTONE,NOISE,VOX,PAFILE=172,173,96,47
USB,CWU=1,4
KEY='6'
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14200000','mode 1 0'); w(1)
    # --- the key as it should be
    for m,n in ((USB,'USB'),(CWU,'CW')):
        cmd(f'mode {m} 0'); w(); key(1); w(); a=get(); key(0); w(.8); b=get(); ck(f'{n}: the key transmits, with the PA; released: receive, PA still allowed',a['onair']+a['pa']=='11' and b['onair']+b['pa']+b['lock']=='010',f'{a} {b}')
    cmd('mode 1 0'); w()
    for i in range(20): key(1); w(.06); key(0); w(.06)
    w(); g=get(); ck('20 fast presses: no lock left',g['onair']+g['lock']+g['pa']=='001',str(g))
    # --- the timeout with a stuck key (REVIEW-TODO 1)
    for m,n in ((USB,'USB'),(CWU,'CW')):
        cmd(f'mode {m} 0','timeout 0 3'); w(); key(1); w(3.8); a=get(); w(1.5); b=get(); key(0); w(); c=get(); ck(f'{n}: the timeout with a stuck key: no PA as long as it is held',a['onair']+a['pa']+b['onair']+b['pa']=='0000',f'{a} {b}')
        if m==CWU: ck('CW: still off after it lets go, until armed again',c['pa']=='0' and c['lock']=='5',str(c)); cmd('tx %d 1'%205); w(.3); c=get()
        ck(f'{n}: PA allowed again after that',c['pa']+c['lock']=='10',str(c)); key(1); w(); a=get(); key(0); w(.8); ck(f'{n}: and the next press works',a['onair']+a['pa']=='11',str(a))
    cmd('mode 1 0'); w(); cmd('tune 0 1'); w(); key(1); w(3.6); a=get(); w(.5); b=get(); key(0); w(); c=get(); ck('TUNE, the key pressed meanwhile: no PA after the timeout until it lets go',a['onair']+b['onair']+b['pa']=='000' and c['pa']=='1',f'{a} {b} {c}')
    cmd('timeout 0 120'); w(.2)
    # --- a key that is down before transmitting is allowed (3)
    cmd('txen 0 0'); w(.3); key(1); w(); cmd('txen 0 1'); w(.6); a=get(); hold(.4); b=get(); cmd('ptt 0 0','tune 0 1'); w(.4); t=get(); cmd(f'tx {TWOTONE} 1'); w(.5); u=get(); key(0); w(); c=get()
    ck('the key down, then Transmit enabled on: no PA',a['onair']+a['pa']+a['lock']=='00'+KEY,str(a))
    ck('...PTT, TUNE and Two Tone say why',b['onair']+b['refused']=='0'+KEY and t['tune']+t['refused']=='0'+KEY and u['twotone']+u['refused']=='0'+KEY,f'{b} {t} {u}')
    ck('...let go: allowed',c['pa']+c['lock']=='10',str(c)); hold(.5); a=get(); cmd('ptt 0 0'); w(.8); ck('...and PTT works',a['onair']=='1' and get()['onair']=='0')
    cmd('freq 0 13000000'); w(.3); key(1); w(); cmd('freq 0 14200000'); w(.6); a=get(); key(0); w(); ck('the key down out of band, then tuned in: no PA',a['onair']+a['pa']=='00',str(a))
    key(1); w(); cmd('stop 0 0'); line(); cmd('start 0 0'); line(); w(1.2); a=get(); key(0); w(.8); b=get(); ck('the key down over a stop and start: no PA; let go: allowed',a['onair']+a['pa']=='00' and b['onair']+b['pa']=='01',f'{a} {b}')
    key(1); w(); a=get(); key(0); w(.8); ck('...and the next press works',a['onair']+a['pa']=='11',str(a))
    cmd('stop 0 0'); line(); key(1); w(.3); cmd('start 0 0'); line(); g=[]
    for i in range(25): x=get(); g.append(x['onair']+x['pa']); w(.1)
    key(0); w(); b=get(); ck('the key pressed while stopped: nothing at the start until it lets go',set(g)=={'00'} and b['onair']+b['pa']=='01',f'{set(g)} {b}')
    cmd('stop 0 0'); line(); cmd('start 0 0'); line(); w(2.5); key(1); w(); a=get(); key(0); w(.8); ck('a press soon after a start works',a['onair']+a['pa']=='11',str(a))
    cmd(f'tx {TWOTONE} 1'); w(.6); cmd(f'tx {TWOTONE} 0'); time.sleep(.04); key(1); w(.6); a=get(); key(0); w(.8); ck('Two Tone off, the key right after: the key has it',a['onair']+a['pa']=='11',str(a))
    key(1); w(); hold(.4); key(0); w(.3); cmd('ptt 0 1'); a=get(); cmd('ptt 0 0'); w(.8); ck('the key inside a screen PTT: the PTT goes on',a['onair']+a['pa']=='11' and get()['onair']=='0',str(a))
    # --- a digital mode's own TUNE (TX_APP_TUNE = 71) into this simulator's bad antenna; the radio's own TUNE goes on, as in deskHPSDR
    cmd('mode 7 0','tx 4 100','tx 71 61500'); w(.3); a=get(); w(1.7); b=get(); cmd('tune 0 1'); w(2); c=get(); cmd('tune 0 0','tx 4 50','mode 1 0'); w(.8)
    ck("an app's TUNE stops by itself at a high SWR, and says so",a['onair']+a['apptune']=='16' and b['onair']+b['refused']=='09' and c['onair']=='1',f'{a} {b}')
    # --- what the review of these fixes found
    cmd('txen 0 0'); w(.3); key(1); w(); cmd('txen 0 1','cat 3 1','cat 0 1','mode 4 0'); w(.8); k=socket.create_connection(('127.0.0.1',19090),3); k.sendall(b'KY TEST;'); g=[]
    for i in range(6): x=get(); g.append(x['onair']); w(.1)
    key(0); w(); k.sendall(b'KY TEST;'); h=[]
    for i in range(8): x=get(); h.append(x['onair']); w(.1)
    k.close(); cmd('cat 0 0','mode 1 0'); w(1); ck('the key held: CAT text does not transmit; let go: it does',set(g)=={'0'} and '1' in h,f'{g} {h}')
    for i in range(6):
        cmd('timeout 0 1'); key(1); w(1.8); a=get(); cmd(f'tx {PAFILE} 1',f'tx {TWOTONE} 0'); key(0); time.sleep(.003); key(1); w(.3); b=get(); key(0); w(.7)
        if a['onair']+a['pa']!='00' or (b['onair']=='1' and b['pa']=='0'): break
    cmd('timeout 0 120'); ck('let go and pressed again at once after the timeout: on the air only with the PA',a['onair']+a['pa']=='00' and b['onair']+b['pa']!='10',f'{a} {b}'); w()
    bad=[]
    for i in range(8):
        cmd(f'tx {TWOTONE} 1'); w(.5); cmd(f'tx {TWOTONE} 0'); time.sleep(.03); cmd('tune 0 1'); w(.6); g=get(); cmd('tune 0 0'); w(.6)
        if g['tune']!='1' or get()['onair']!='0': bad.append(g)
    ck('Two Tone off, TUNE right after: TUNE stays',not bad,bad[:1] or '')
    # --- what came while the radio was stopping (2)
    for c,n in (('ptt 0 1','PTT'),('tune 0 1','TUNE'),(f'tx {TWOTONE} 1','Two Tone'),(f'tx {NOISE} 1','Noise'),(f'tx {VOX} 1','VOX')):
        cmd('stop 0 0'); line(); cmd(c); w(.1); cmd('start 0 0'); line(); g=[]
        for i in range(8): x=get(); g.append(x['onair']+x['tune']+x['twotone']+x['noise']+x['vox']); w(.1)
        ck(f'{n} sent while stopped: nothing at the start',set(g)=={'00000'},set(g))
    cmd('stop 0 0'); line(); cmd('tx 4 33'); cmd('start 0 0'); line(); w(); ck('a setting sent while stopped does arrive',get()['drive']=='33',get()['drive'])
    # --- the screen PTT's timeout, over a stop (5)
    cmd('timeout 0 2'); hold(2.8); a=get(); cmd('stop 0 0'); line(); cmd('ptt 0 0'); cmd('start 0 0'); line(); w(.8); cmd('timeout 0 120',f'tx {TWOTONE} 1'); w(.8); b=get(); cmd(f'tx {TWOTONE} 0'); w(.8); ck('PTT timed out, let go while stopped: Two Tone works after the start',a['onair']=='0' and b['twotone']+b['onair']=='11',f'{a} {b}')
    # --- Two Tone and TUNE together (6)
    bad=[]
    for i in range(12):
        cmd(f'tx {(TWOTONE,NOISE)[i%2]} 1','tune 0 1'); w(.5); g=get(); cmd('tune 0 0'); w(.6); h=get()
        if g['tune']+g['mox']!='10' or h['onair']!='0': bad.append((g,h))
    ck('Two Tone or Noise, then TUNE at once: TUNE, no open microphone',not bad,bad[:1] or '')
    bad=[]
    for i in range(12):
        cmd('mo 0 0',f'tx {TWOTONE} 1','txen 0 0','txen 0 1'); w(.5); g=get()
        if g['onair']+g['mox']!='00': bad.append(g); cmd('txen 0 0'); w(.4); cmd('txen 0 1')
    ck('Two Tone, then Transmit enabled off and on at once: receive',not bad,bad[:1] or '')
    cmd(f'tx {TWOTONE} 1'); w(.8); a=get(); cmd(f'tx {TWOTONE} 0'); w(.8); b=get(); ck('Two Tone itself still works',a['onair']+a['twotone']=='11' and b['onair']=='0',f'{a} {b}')
    # --- the PA calibration file (10)
    cmd(f'tx {PAFILE} 1'); w(); a=get()['pafile']; f=[x for x in os.listdir(P) if x.startswith('pa_calibration')]; old=open(P+'/'+f[0]).read(); cmd(f'tx {PAFILE} 1'); w(); b=get()['pafile']
    os.chmod(P,0o555); cmd(f'tx {PAFILE} 1'); w(); c=get()['pafile']; os.chmod(P,0o755); ck('PA calibration: saved twice, a failed save says so and keeps the old file',a+b+c=='11-1' and open(P+'/'+f[0]).read()==old,a+b+c)
    cmd(f'tx {PAFILE} 2'); w(); ck('...and it loads',get()['pafile']=='2')
finally:
    os.chmod(P,0o755)
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'TX: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
