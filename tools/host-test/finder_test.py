"""The mode finder (apps/finder/) in the running receiver, on a made-up band (tools/finder/build.sh --band): every mode named where it
is on the air, also after tuning and in CW, whose middle is beside the dial; off means off. (The engine itself:
tools/finder/build.sh.) Run by tools/host-test/run.sh (TESTS=finder picks it)."""
import subprocess,time,os,shutil,sys,threading,queue
S=sys.argv[1]; P=S+'/props-finder'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
BS=os.path.abspath('build-android/apps/bandsim'); IQ=os.path.abspath('build-android/finder/band.iq')
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
sim=subprocess.Popen([BS,'-hermeslite2'],env=dict(os.environ,APPIQ=IQ,APPIQ_HZ='14080000'),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT); time.sleep(1.5)
app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app.log','w'),text=True,cwd=S,env=dict(os.environ,RATE='192000'))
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
def get(): cmd('fget 0 0'); return [(f[0],f[1],int(f[3]),int(f[4]),int(f[5])) for f in (x.split('|') for x in line().split('~')) if len(f)>5]
WANT=[('FT8','',14074410,12),('JS8','',14078900,12),('PSK31','',14070950,4),('PSK63','',14072400,4),('RTTY','45/170',14084300,8),('RTTY','45/170',14086730,8),('MFSK','16',14090200,20),('Olivia','8/250',14071500,20),
      ('Hell','',14092800,30),('CW','',14040400,6),('CW','',14041530,6),('CW','',14043000,6),('CW','',14062000,6),
      ('RADE','V2',14101500,60),('SSTV','Scottie 1',14106000,15),('VARA','500',14113500,150),('JTTY','',14088500,12),('THOR 11','',14097500,20)]
def there(l,w,off=0): return any(n==w[0] and (k==w[1]) and abs(hz-w[2])<=w[3]+off for n,k,a,b,hz in l)
def short(l): return [f'{n}{k}@{(hz-14000000)/1000:.2f}' for n,k,a,b,hz in l]
def wait(t,want,f=lambda l,w: there(l,w)):
    e=time.time()+t
    while time.time()<e:
        l=get()
        if all(f(l,w) for w in want): return l
        time.sleep(1)
    return l
near=[w for w in WANT if 14070000<w[2]<14115000]
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l)
    def meter():
        m=[]
        for _ in range(20): cmd('rget 0 0'); m.append(float(line().split('dbm=')[1].split()[0])); time.sleep(.1)
        return max(m)
    cmd('freq 0 14084000','mode 1 0'); time.sleep(2); u=meter(); cmd('mode 0 0'); time.sleep(1); lo=meter()
    ck('the made-up band is the right way round: a signal over the dial is heard in USB, not in LSB',u>lo+5,(u,lo))
    cmd('freq 0 14080000','mode 7 0','fpre 2 0'); time.sleep(2)
    ck('off at the start',get()==[])
    cmd('finder 1 0'); t=time.time(); l=wait(45,near); ck('the modes in what the radio hears, where they are on the air',all(there(l,w) for w in near),(round(time.time()-t),short(l)))
    ck('...and nothing else',len(l)<=len(WANT) and all(any(there([x],w) for w in WANT) for x in l),short(l))
    cmd('freq 0 14060000'); time.sleep(1); l=get(); ck('another frequency: what was found stays in its place',any(n=='FT8' for n,*_ in l),short(l))
    cw=[w for w in WANT if w[0]=='CW']; l=wait(30,cw); ck('...and what is there is found',all(there(l,w) for w in cw),short(l))
    cmd('finder 0 0'); time.sleep(.3); ck('off: nothing',get()==[])
    cmd('mode 4 0'); time.sleep(1); cmd('finder 1 0'); l=wait(30,cw); ck('in CW, whose middle is beside the dial, the same',all(there(l,w) for w in cw),short(l))
    cmd('stop 0 0'); line(); ck('radio stopped: nothing',get()==[])
finally:
    app.kill(); sim.kill()
print(f'FINDER: {sum(res)}/{len(res)}'); sys.exit(0 if all(res) else 1)
