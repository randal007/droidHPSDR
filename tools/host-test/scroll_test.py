"""The waterfall while scrolling (radio_core.c "tuning without moving the radio's centre"): a steady carrier has to stay one thin straight line
in every row, whatever the finger does, and the screen has to stay filled. Run by tools/host-test/run.sh (TESTS=scroll picks it)."""
import subprocess,time,os,shutil,sys,threading,queue,math,random,array
S=sys.argv[1]; P=S+'/props-scroll'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
BS=os.path.abspath('build-android/apps/bandsim'); IQ=S+'/carrier.iq'; F=14100000
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
random.seed(1); a=array.array('f'); g=random.gauss
for i in range(192000): a.append(300*math.cos(2*math.pi*i*20000/192000)+g(0,2)); a.append(300*math.sin(2*math.pi*i*20000/192000)+g(0,2))
open(IQ,'wb').write(a.tobytes())                                    # a second of it: a carrier 20 kHz over the middle
sim=subprocess.Popen([BS,'-hermeslite2'],env=dict(os.environ,APPIQ=IQ,APPIQ_HZ=str(F-20000)),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT); time.sleep(1.5)
class App:
    def __init__(s,rate,px=2048,fps=30):
        s.rate=rate; s.p=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app.log','a'),text=True,cwd=S,env=dict(os.environ,RATE=str(rate),PIXELS=str(px),FPS=str(fps)))
        s.q=queue.Queue(); threading.Thread(target=s.rd,daemon=True).start()
    def rd(s):
        for l in s.p.stdout:
            i=l.find('@@ ')
            if i>=0: s.q.put(l[i+3:].rstrip('\n'))
    def line(s,t=60):
        try: return s.q.get(timeout=t)
        except queue.Empty: return 'TIMEOUT'
    def cmd(s,*c): s.p.stdin.write('\n'.join(c)+'\n'); s.p.stdin.flush()
    def rows(s): s.cmd(f'rowsee 0 {F}'); return [tuple(map(float,r.split(','))) for r in s.line().split()[1:]]
    def get(s): s.cmd('vget 0 0'); return dict(x.split('=') for x in s.line().split())
    def end(s): s.cmd('stop 0 0'); s.line(); s.p.kill()
def pct(l,p): l=sorted(l); return l[min(len(l)-1,int(p*len(l)))] if l else 0
def scroll(a,at,secs,view):
    """Tunes 60 times a second to at(t); the rows meanwhile: (error, width) while the carrier is on the screen, and how much of the screen each row filled."""
    a.rows(); t0=time.time(); out=[]; fill=[]; last=t0; n=0
    while (t:=time.time()-t0)<secs:
        f=int(at(t)); a.cmd(f'freq 0 {f}'); time.sleep(1/60)
        if time.time()-last>.1:
            last=time.time()
            for e,w,lo,hi,db in a.rows():
                n+=1; fill.append(max(0,min(hi,f+view/2)-max(lo,f-view/2))/view)
                if abs(f-F)<view*.45 and lo+view*.02<F<hi-view*.02: out.append((abs(e),w))
    return out,fill,n/secs
def say(o,fill,fps): return f'off by {pct([e for e,w in o],.5):.0f} Hz, worst {max(e for e,w in o):.0f}; width {pct([w for e,w in o],.5):.0f}, worst {max(w for e,w in o):.0f} Hz; {len(o)} rows, {fps:.0f} a second; screen filled {100*sum(fill)/len(fill):.1f} %, worst {100*min(fill):.0f} %'
try:
    for rate,zoom in ((384000,4),(384000,1),(192000,2),(48000,1),(48000,4)):
        a=App(rate); l=a.line(); view=rate/zoom*(.95 if zoom==1 else 1)
        if not l.startswith('start 0'): ck('radio starts',False,l); break
        a.cmd(f'freq 0 {F}','mode 1 0',f'zoom {zoom} 0'); time.sleep(3)
        still=scroll(a,lambda t:F,2,view)[0]; w0=pct([w for e,w in still],.5); e0=pct([e for e,w in still],.5)
        o,fill,fps=scroll(a,lambda t:F+.4*view*math.sin(2*math.pi*t/1.6),6.4,view)          # a screen's width in about a second, back and forth
        what=f'{rate//1000} kHz, {view/1000:.0f} kHz on the screen'
        ck(what+': scrolling, the carrier is as thin and as straight as at rest',max(e for e,w in o)<=e0+3*rate/16384+view/2048 and max(w for e,w in o)<=max(w0*1.5,3.1*view/2048),f'at rest {w0:.0f} Hz wide; '+say(o,fill,fps))
        ck('...the screen stays filled, and the waterfall runs on',sum(fill)/len(fill)>(.96 if zoom>1 else .8 if rate>48000 else .5) and fps>22,f'{100*sum(fill)/len(fill):.1f} % {fps:.0f}/s')
        a.end()
    # everything else sees an ordinary VFO, whatever the centre does
    a=App(192000); l=a.line(); a.cmd(f'freq 0 {F}','mode 1 0','zoom 3 0'); time.sleep(1)
    def go(f): a.cmd(f'freq 0 {f}'); time.sleep(.3); return a.get()
    h=go(F+1000); g=go(F+5000); ck('tuned a little: the dial says so, CTUN isn\'t on, the centre stayed',g['f']==str(F+5000) and g['ctun']=='0' and g['lo']==h['lo'],g)
    g=go(F+400000); ck('far away: the centre is there',g['f']==g['lo']==str(F+400000) and g['ctun']=='0',g)
    go(F+2000); g=go(F+7000); a.cmd('vfoop 0 0'); time.sleep(.3); g=a.get(); ck('A>B: B is where A is',g['fb']==str(F+7000)==g['f'] and g['ctun']=='0',g)
    go(F+9000); a.cmd('vfoop 2 0'); time.sleep(.3); g=a.get(); ck('A<>B',g['f']==str(F+7000) and g['fb']==str(F+9000) and g['ctun']=='0',g)
    go(F+8000); a.cmd('band 5 0'); time.sleep(.5); g=a.get(); b40=g['f']; a.cmd('band 7 0'); time.sleep(.5); h=a.get()
    ck('another band and back: where it was',7000000<=int(b40)<=7300000 and h['f']==str(F+8000)==h['lo'] and h['ctun']=='0',(g,h))
    go(F+6000); a.cmd('mem 1 0'); time.sleep(.3); go(F-6000); a.cmd('mem 0 0'); time.sleep(.5); g=a.get(); ck('a memory: stored and called up',g['f']==str(F+6000) and g['ctun']=='0',g)
    go(F+1000); go(F+4000); a.cmd('save 0 0'); time.sleep(.7)
    pf=[os.path.join(P,x) for x in os.listdir(P) if x.endswith('.props')][0]; pr=dict(x.strip().split('=',1) for x in open(pf) if '=' in x)
    pr={k:v.strip('"') for k,v in pr.items()}
    ck('the settings file: the dial, no CTUN, in the band stacks neither',pr['vfo.0.frequency']==str(F+4000) and pr['vfo.0.ctun']=='0' and all(v=='0' for k,v in pr.items() if k.startswith('band.') and k.endswith('.ctun')),(pr['vfo.0.frequency'],pr['vfo.0.ctun']))
    a.cmd('ctun 1 0'); time.sleep(.3); go(F+5000); g=go(F+9000); ck('the user\'s own CTUN: on, and the centre stays where it was switched on',g['ctun']=='1' and g['lo']==str(F+4000) and g['f']==str(F+9000),g)
    a.cmd('ctun 0 0'); time.sleep(.3); g=a.get(); ck('...off: the centre comes to the dial',g['ctun']=='0' and g['f']==g['lo']==str(F+9000),g)
    # a program that tunes by CAT, as a knob does
    import socket
    a.cmd('cat 0 1'); time.sleep(1); k=socket.create_connection(('127.0.0.1',19090),3); los=set()
    for i in range(40):
        k.sendall(b'FA%011d;'%(F+i*200)); time.sleep(.03)
        if i>3: los.add(a.get()['lo'])
    g=a.get(); ck('tuned by CAT: the centre stays too',g['f']==str(F+39*200) and len(los)==1 and g['ctun']=='0',(g,los)); k.close()
    k=socket.create_connection(('127.0.0.1',19090),3); k.sendall(b'ZZBS040;'); time.sleep(.7); g=a.get(); k.sendall(b'ZZBS020;'); time.sleep(.7); h=a.get()
    ck('another band by CAT and back',7000000<=int(g['f'])<=7300000 and h['f']==str(F+39*200) and h['ctun']=='0',(g,h)); k.close()
    k=socket.create_connection(('127.0.0.1',19090),3)
    def cat(s,t=.25): k.sendall(s.encode()); time.sleep(t)
    def ask(s):
        k.settimeout(.2)
        try:
            while k.recv(999): pass
        except OSError: pass
        k.settimeout(2); k.sendall(s.encode()); return k.recv(99).decode()
    # steps and moves of a knob or a program: the same with the centre held as without, and none lost at the edge of what's received
    a.cmd('stepi 50000 0'); go(F); time.sleep(.2); x=[]
    for i in range(6): cat('UP;',.15); x.append(int(a.get()['f']))
    ck('steps of 50 kHz by CAT: every one',x==[F+50000*(i+1) for i in range(6)],x)
    go(F); time.sleep(1.5); x=[]
    for i in range(3): cat('ZZAU03;',.3); x.append(int(a.get()['f'])-F)
    ck('ZZAU: the same way every time',x[0]!=0 and x[1]==2*x[0] and x[2]==3*x[0],x)
    go(F+1000); go(F+3000); cat('ZZCN1;'); g=a.get(); cat('ZZCN0;'); h=a.get(); ck('CTUN on and off by CAT while tuning',g['ctun']=='1' and h['ctun']=='0' and h['f']==h['lo']==str(F+3000),(g,h)); k.close()
    # the manual notch, set with the dial away from the centre, and then tuned a little: it stays on the carrier
    def meter(): 
        time.sleep(1); m=[]
        for _ in range(10): a.cmd('rget 0 0'); m.append(float(a.line().split('dbm=')[1].split()[0])); time.sleep(.05)
        return sorted(m)[5]
    a.cmd('mode 1 0','stepi 10 0'); go(F-12000); go(F-9000); g=go(F-1500); u=meter(); a.cmd(f'dspset 5 {F}','dspset 6 200','dspset 4 1'); n1=meter(); go(F-1200); n2=meter(); a.cmd('dspset 4 0'); u2=meter()
    ck('the manual notch away from the centre: on the carrier, and it stays there',g['lo']!=g['f'] and n1<u-20 and n2<u-20 and u2>u-3,(g,u,n1,n2,u2))
    a.cmd('mode 1 0'); go(F-1500); time.sleep(1.5); go(F-700000); go(F-1500); time.sleep(1.5); a.cmd('dspset 4 1'); n1=meter()
    k=socket.create_connection(('127.0.0.1',19090),3); k.sendall(b'FA%011d;'%(F-1100)); n2=meter(); k.close(); ck('...after a program\'s first step too',n1<u-20 and n2<u-20,(n1,n2))
    a.cmd('dspset 4 0','mode 4 0'); go(F); c=meter(); a.cmd('dspset 4 1'); n1=meter(); a.cmd('ritset 1 40'); n2=meter(); a.cmd('ritset 0 0'); ck('...and in CW, with RIT',n1<c-15 and n2<c-15,(c,n1,n2))
    a.end()
finally:
    sim.kill()
print(f'SCROLL: {sum(res)}/{len(res)}'); sys.exit(0 if all(res) else 1)
