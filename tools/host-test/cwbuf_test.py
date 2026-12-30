"""CW without a cable: the transmit signal the HL2 is asked to keep in store (tx_buffer.c, GitHub issue 1), as deskHPSDR's simulator gets it.
Run by tools/host-test/run.sh. The simulator has no real store: that it no longer runs dry can only be seen on a radio."""
import subprocess,time,os,re,shutil,sys,threading,queue
S=sys.argv[1]; P=S+'/props-cwbuf'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P); LOG=S+'/sim.log'
sim=subprocess.Popen(['stdbuf','-oL',S+'/hpsdrsim','-hermeslite2'],stdin=subprocess.PIPE,stdout=open(LOG,'w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1.5)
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
def asked(): return [int(x) for x in re.findall(r'HL2 TX LATENCY=\s*[0-9a-fA-F]+\s*\(\s*(\d+)\)',open(LOG,errors='replace').read())]
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
CWU,USB=4,1
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('freq 0 14030000',f'mode {USB} 0'); time.sleep(2); a=asked(); ck('voice on WiFi: 40 ms, as always',a[-1:]==[40],a)
    cmd(f'mode {CWU} 0'); time.sleep(2); a=asked(); ck('CW on WiFi: 40 too, never 12',a[-1:]==[40] and 12 not in a,a)
    cmd('pslink 1 0'); time.sleep(2); a=asked(); ck('CW on a cable: 12, as deskHPSDR has it',a[-1:]==[12],a)
    cmd('pslink 0 0'); time.sleep(2); a=asked(); ck('...and WiFi again: 40',a[-1:]==[40],a)
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'CWBUF: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
