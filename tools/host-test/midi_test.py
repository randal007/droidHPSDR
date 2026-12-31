"""MIDI on this PC: simulated controllers against the app's native side and deskHPSDR's radio simulator.
Run by tools/host-test/run.sh. (No real controller has been tried: Randal has none.)"""
import subprocess,socket,time,os,shutil,sys,threading,queue,random
S=sys.argv[1]
P=S+'/props-midi'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
sim=subprocess.Popen([S+'/hpsdrsim','-hermeslite2'],stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
Q=None; app=None
def launch(mode='w'):
    global app,Q
    q=Q=queue.Queue()
    app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app-midi.log',mode),text=True,cwd=S,env=dict(os.environ,LD_PRELOAD=os.path.join(S,'..','..','ep2_tap.so'),EP2_TAP=S+'/ep2'))
    def rd(a):
        for l in a.stdout:
            i=l.find('@@ ')
            if i>=0: q.put(l[i+3:].strip())
        q.put('EOF')
    threading.Thread(target=rd,args=(app,),daemon=True).start()
def line(t=60):
    try: return Q.get(timeout=t)
    except queue.Empty: return 'TIMEOUT'
def cmd(s): app.stdin.write(s+'\n'); app.stdin.flush()
def get():
    cmd('mget 0 0'); return dict(x.split('=') for x in line().split() if '=' in x)
res=[]
def ck(name,ok,info=''):
    res.append(ok); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info or not ok else ''),flush=True)
def mb(*b,dev=0): cmd(f'mb {dev} {len(b)} '+' '.join('%02x'%x for x in b))
VOX,DRIVE,TUNE_DRIVE,TUNE_USE=96,4,5,6   # droid_app.h TXA_VOX, TX_DRIVE...
NOTE,CTRL,PITCH=1,2,3; KEY,KNOB,WHEEL=1,2,4
A={}
WH=[-1,-1,-1,-1,0,63,65,127,-1,-1,-1,-1]
def assign(ev,ch,no,ty,name,inv=0,tog=0,w=WH):
    a=A[name] if isinstance(name,str) else name
    cmd('ma 0 0 '+' '.join(map(str,[ev,ch,no,ty,a,inv,tog]+w))); return line()=='assign 1'
def on(n,ch=0,dev=0): mb(0x90|ch,n,100,dev=dev)
def off(n,ch=0,dev=0): mb(0x80|ch,n,0,dev=dev)
def cc(n,v,ch=0,dev=0): mb(0xB0|ch,n,v,dev=dev)
def w(t=.4): time.sleep(t)
def air(): return get()['onair']=='1'
try:
    launch(); l=line(); ck('radio starts',l.startswith('start 0'),l)
    if not l.startswith('start 0'): raise SystemExit
    cmd('mactions 0 0')
    acts=[x.split('|') for x in line().strip('~').split('~')]
    for a,ty,tx,name in acts: A[name]=int(a)
    ck('the list of actions',len(acts)>90 and not any(x in A for x in ('EXIT App','RX2','Voice Keyer')),len(acts))
    ck('those that transmit are marked',{x[3] for x in acts if x[2]=='1'}=={'PTT','MOX','Tune','Tune (toggle)','Two-Tone','VOX On/Off','VOX Level','TX Drive','Tune Drv','CW Key (Keyer)','PTT (CW Keyer)'},str({x[3] for x in acts if x[2]=='1'}))
    # --- assignments
    ck('assign: a key',assign(NOTE,0,10,KEY,'PTT'))
    ck('assign: a knob as a key action is refused',not assign(CTRL,0,11,KNOB,'PTT'))
    ck('assign: a note as a knob is refused',not assign(NOTE,0,11,KNOB,'AF Gain'))
    ck('assign: the pitch wheel as a wheel is refused',not assign(PITCH,0,128,WHEEL,'VFO'))
    ck('assign: bad numbers are refused',not any([assign(NOTE,16,11,KEY,'PTT'),assign(NOTE,0,128,KEY,'PTT'),assign(NOTE,0,-1,KEY,'PTT'),assign(0,0,1,KEY,'PTT'),assign(NOTE,-2,1,KEY,'PTT'),assign(CTRL,0,1,KEY,99999),assign(CTRL,0,1,KEY,-5)]))
    others=[a for a in range(1,260) if a not in A.values() and assign(NOTE,0,99,KEY,a)]
    ck('assign: no action outside the list (EXIT_APP...)',not others,str(others))
    for n,name in ((20,'A<>B'),(21,'Mode +'),(22,'Tune'),(23,'Tune (toggle)'),(24,'Two-Tone'),(25,'VOX On/Off'),(26,'MOX'),(27,'PTT (CW Keyer)'),(28,'CW Key (Keyer)'),(29,'Band 20'),(30,'Lock'),(31,'Cmpr On/Off'),(32,'PS On/Off'),(33,'Band 40'),(34,'RIT +'),(35,'Mute Audio')):
        assert assign(NOTE,-1,n,KEY,name),name
    for n,name in ((1,'AF Gain'),(2,'TX Drive'),(3,'Tune Drv'),(4,'Mic Gain'),(5,'CW Speed')): assert assign(CTRL,0,n,KNOB,name),name
    assert assign(CTRL,0,6,WHEEL,'VFO') and assign(CTRL,0,7,WHEEL,'VFO',inv=1) and assign(CTRL,0,8,WHEEL,'TX Drive')
    assert assign(CTRL,0,14,WHEEL,'VOX Level') and assign(CTRL,0,9,KEY,'PTT') and assign(CTRL,0,12,KEY,'Cmpr On/Off',tog=1) and assign(PITCH,0,128,KNOB,'AF Gain') and assign(CTRL,0,13,KEY,'PTT',inv=1)
    w(.2); cmd('mlist 0 0'); L=line().strip('~').split('~'); ck('the list of assignments',len(L)==30,len(L))
    # --- before a controller is open, its bytes mean nothing
    f0=get()['mode']; on(21); w(); ck('no controller open: nothing happens',get()['mode']==f0); cmd('mo 0 0')
    # --- receive controls
    cc(1,0); w(.2); a=get()['vol']; cc(1,127); w(.2); b=get()['vol']; cc(1,64); w(.2); c=get()['vol']; ck('a knob sets the volume',(a,b)==('-40.0','0.0') and -21<float(c)<-19,f'{a} {b} {c}')
    mb(0xE0,0,0); w(.2); a=get()['vol']; mb(0xE0,127,127); w(.2); ck('the pitch wheel sets the volume',a=='-40.0' and get()['vol']=='0.0')
    cmd('freq 0 14200000'); w(.3); f0=int(get()['f'])
    for i in range(20): cc(6,70)
    w(.6); f1=int(get()['f'])
    for i in range(20): cc(6,10)
    w(.6); f2=int(get()['f']); ck('a wheel tunes up and back',f1>f0 and f2==f0,f'{f0} {f1} {f2}')
    cc(7,70); w(.5); f1=int(get()['f']); cc(7,10); w(.5); ck('an inverted wheel tunes down',f1<f0,f'{f0} {f1}'); cc(6,64); w(.5); ck('the wheel value for "still" does nothing',int(get()['f'])==f0)
    on(30); w(.2); cc(6,70); w(.5); a=int(get()['f']); on(30); w(.2); ck('Lock stops the wheel',a==f0,a)
    on(29); off(29); w(); ck('Band 20',14e6<=int(get()['f'])<14.4e6); on(33); w(); ck('Band 40',7e6<=int(get()['f'])<7.4e6,get()['f']); on(29); w()
    m=int(get()['mode']); on(21); off(21); w(.3); ck('Mode +',int(get()['mode'])==m+1 or m>=11,get()['mode']); cmd(f'mode {m} 0'); w(.3)
    cc(5,40); w(.2); ck('CW speed knob',10<int(get()['cwspeed'])<30,get()['cwspeed'])
    a=get()['comp']; cc(12,127); w(.2); b=get()['comp']; cc(12,127); w(.2); c=get()['comp']; cc(12,0); w(.2); d=get()['comp']; ck('a toggle button: one change per new value',a!=b==c!=d==a,a+b+c+d)
    cc(4,100); w(.2); ck('mic gain (no transmitting: no leave needed)',30<float(get()['mic'])<45,get()['mic'])
    # --- "MIDI may transmit" off
    cmd('txen 0 1'); w(.2); cmd('freq 0 14200000'); cmd('mode 1 0'); w(.3); d0,t0=get()['drive'],get()['tunedrive']
    on(10); w(); g=get(); ck('PTT refused while not allowed',g['onair']=='0' and int(g['refused'])==1,str(g)); off(10)
    for n in (22,23,24,25,26,27): on(n); w(.2); off(n)
    w(); g=get(); ck('TUNE, Two-Tone, VOX, MOX, CW PTT refused',g['onair']+g['tune']+g['twotone']+g['vox']+g['cwact']=='00000' and int(g['refused'])==7,str(g))
    cmd('tx %d .5'%(VOX+1)); w(.2); a=get()['thr']; cc(14,10); cc(14,10); w(.2); ck('VOX level refused',a=='0.50'==get()['thr'],a)
    cc(2,127); cc(3,127); cc(8,70); w(.2); g=get(); ck('drive and tune drive refused',(g['drive'],g['tunedrive'])==(d0,t0)); 
    cmd('ptt 0 1'); w(.3); off(10); cc(9,0); w(.3); ck("a release doesn't end the operator's PTT",air())
    cmd('ptt 0 1'); w(.1); on(26); w(.6); ck('MOX off is always allowed',get()['onair']=='0'); cmd('ptt 0 0'); w(.5)
    # --- allowed
    cmd('mset 0 1'); w(.2)
    on(10); w(); a=air(); off(10); w(.6); ck('PTT: on while held',a and not air())
    mb(0x90,10,100); w(); a=air(); mb(0x90,10,0); w(.6); ck('PTT: note-on with velocity 0 is the release',a and not air())
    cc(9,127); w(); a=air(); cc(9,0); w(.6); ck('PTT on a controller button',a and not air())
    cc(13,0); w(); a=air(); cc(13,127); w(.6); ck('PTT on an inverted controller button',a and not air())
    on(26); w(); a=air(); off(26); w(); b=air(); on(26); w(.6); ck('MOX: on, stays, off',a and b and not air())
    on(22); w(.5); a=get()['tune']; off(22); w(.6); ck('TUNE while held',a=='1' and get()['tune']=='0' and not air())
    on(23); off(23); w(.5); a=get()['tune']; on(23); off(23); w(.6); ck('TUNE toggle',a=='1' and get()['tune']=='0' and not air())
    on(22); w(.5); on(10); w(.5); g=get(); off(22); w(.3); b=air(); off(10); w(.6); ck('PTT during TUNE takes over, and ends it',g['tune']=='0' and g['onair']=='1' and b and not air(),str(g))
    on(24); w(.6); a=get(); on(24); w(.7); ck('Two-Tone on and off',a['twotone']=='1' and get()['twotone']=='0' and not air(),str(a))
    on(25); w(.2); a=get()['vox']; on(25); w(.2); ck('VOX arms and disarms',a=='1' and get()['vox']=='0')
    cc(2,0); w(.2); a=get()['drive']; cc(2,64); w(.2); b=get()['drive']; cc(8,70); w(.2); c=get()['drive']; ck('drive: knob and wheel',a=='0' and b=='50' and c=='51',a+' '+b+' '+c)
    cc(3,64); w(.2); ck('tune drive',get()['tunedrive']=='50',get()['tunedrive'])
    for i in range(60):
        on(10); time.sleep(.02 if i%2 else .1); off(10); time.sleep(.01)
    w(.8); ck('60 fast PTT presses end in receive',not air())
    # --- safety
    cmd('txen 0 0'); w(.2); on(10); w(); a=air(); off(10); cmd('txen 0 1'); w(.2); ck('Transmit enabled off still wins',not a)
    on(10); w(); cmd('txen 0 0'); w(.5); a=air(); cmd('txen 0 1'); w(.2); on(10); w(.3); b=air(); off(10); w(.2); on(10); w(); c=air(); off(10); w(.6); ck('Transmit enabled off while held: off, and the button must be let go',not a and not b and c and not air(),f'{a}{b}{c}')
    cmd('freq 0 13000000'); w(.3); on(10); w(); a=air(); off(10); cmd('freq 0 14200000'); w(.3); ck('out of band refused',not a)
    on(10); w(); a=air(); cmd('mset 0 0'); w(.5); ck('"MIDI may transmit" off while held: unkeys',a and not air()); off(10); cmd('mset 0 1'); w(.2)
    on(10); w(); a=air(); cmd('mg 0 0'); w(.5); ck('the controller goes away while held: unkeys',a and not air())
    on(10); w(); ck('...and its late bytes mean nothing',not air()); cmd('mo 0 0'); on(10); w(); a=air(); off(10); w(.6); ck('...back again: works at once',a and not air())
    for n,what in ((26,'MOX'),(23,'TUNE'),(24,'Two-Tone')):
        on(n); w(.6); a=air(); cmd('mg 0 0'); w(.7); g=get(); ck(f'gone with {what} on: unkeys',a and g['onair']+g['tune']+g['twotone']=='000',str(g)); cmd('mo 0 0')
    on(10); w(); assign(NOTE,0,10,KEY,'Lock'); w(.5); a=air(); off(10); assign(NOTE,0,10,KEY,'PTT'); w(.2); ck('its button reassigned while held: unkeys',not a)
    on(10); w(); cmd('mdel 0 0 1 0 10'); w(.5); a=air(); off(10); assign(NOTE,0,10,KEY,'PTT'); w(.2); ck('its button deleted while held: unkeys',not a)
    on(10); w(); cmd('mlearn 1 0'); w(.5); a=air(); cmd('mlearn 0 0'); off(10); w(.2); ck('learning starts while held: unkeys',not a)
    cmd('timeout 0 3'); on(10); w(3.7); a=air(); on(10); on(10); w(.4); b=air(); off(10); w(.2); on(10); w(.4); c=air(); off(10); w(.6); ck('TX timeout: off, repeats refused, a new press works',not a and not b and c and not air(),f'{a}{b}{c}')
    on(26); w(3.7); a=air(); on(26); w(.5); b=air(); on(26); w(.6); cmd('timeout 0 120'); ck('TX timeout ends MOX; the next press starts again',not a and b and not air(),f'{a}{b}')
    on(10); w(); cmd('ptt 0 1'); w(.2); cmd('ptt 0 1'); w(.1); off(10); w(.2); a=air(); cmd('ptt 0 0'); w(.6); ck('the screen PTT takes over; its release ends it',a and not air())
    on(26); w(); cmd('ptt 0 1'); w(.2); cmd('ptt 0 0'); w(.6); ck("the screen PTT ends a controller's MOX",not air())
    cmd('tune 0 1'); w(.5); off(22); off(10); w(.3); a=get()['tune']; cmd('tune 0 0'); w(.5); ck("a release doesn't end the operator's TUNE",a=='1')
    # --- the keyer
    cmd('mode 4 0'); w(.4)
    on(28); w(.2); a=get()['cwdown']; off(28); on(27); w(.3); g=get(); on(28); w(.05); h=get(); off(28); w(.05); i=get(); off(27); w(.6); j=get()
    ck('CW key only inside its PTT',a=='0' and g['cwact']+g['onair']=='11' and h['cwdown']=='1' and i['cwdown']=='0' and j['cwact']+j['onair']=='00',f'{a} {g} {h} {i} {j}')
    on(27); on(28); w(.3); cmd('mg 0 0'); w(.5); g=get(); ck('gone with the key down: key up, unkeyed',g['cwdown']+g['cwact']+g['onair']=='000',str(g)); cmd('mo 0 0')
    on(27); on(28); w(.3); cmd('ptt 0 1'); w(.2); g=get(); cmd('ptt 0 0'); off(28); off(27); w(.6); ck('the screen PTT with the key down: key up',g['cwdown']+g['cwact']=='00' and not air(),str(g))
    on(27); on(28); w(.3); cmd('stop 0 0'); line(); cmd('start 0 0'); line(); w(.6); g=get(); ck('a stop with the key down: key up, unkeyed',g['cwdown']+g['cwact']+g['onair']=='000',str(g)); off(28); off(27); cmd('mode 1 0'); w(.3)
    # --- a keyer's dits as it keyed them (cw_play.c), measured in the signal to the radio (ep2_tap.c)
    import struct
    cmd('mode 4 0'); cmd('tx %d 100'%DRIVE); w(.5); t0=time.monotonic(); on(27); keyed=[]
    for ms in (48,48,144,48,48,144,144,48,30,30,30,90,30,30)*3:
        time.sleep(.05); a=time.monotonic(); cmd(f'mat 0 {int(a*1e6)}'); on(28); time.sleep(ms/1000); b=time.monotonic(); cmd(f'mat 0 {int(b*1e6)}'); off(28); keyed.append((b-a)*1000)
    w(.1); off(27); w(.6); b=open(S+'/ep2','rb').read(); hot=None; got=[]; k=0
    for p in range(0,len(b)-511,512):
        if struct.unpack_from('<d',b,p)[0]<t0: continue
        v=struct.unpack_from('<252h',b,p+8)
        for i in range(126):
            h=abs(v[2*i+1])>16383
            if h and hot is None: hot=k
            elif not h and hot is not None: got.append((k-hot)/48); hot=None
            k+=1
    far=[abs(x-y) for x,y in zip(got,keyed)]
    ck('the dits of a keyer on the phone: as long as they were keyed (1 ms)',len(got)==len(keyed) and max(far)<=1,f'{len(got)} of {len(keyed)}, off by {max(far,default=0):.1f} ms at most: '+' '.join(f'{x-y:+.1f}' for x,y in zip(got,keyed)))
    # a PTT refused with the key down, the cable pulled: that key isn't down in the next over (review of 10b52005)
    cmd('tx 0 0'); w(.2); on(27); on(28); w(.2); cmd('mg 0 0'); w(.2); cmd('mo 0 0'); cmd('tx 0 1'); w(.2); on(27); w(.4); g=get()
    ck('a key pressed while refused, then unplugged: the next over starts with the key up',g['onair']+g['cwdown']=='10',g['onair']+g['cwdown']); off(27); w(.4)
    cmd('tx %d %s'%(DRIVE,d0)); cmd('mode 1 0'); w(.3)
    # --- what the code review of d82f0fc found
    on(34); w(.8); a=int(get()['rit']); off(34); w(.5); b=int(get()['rit']); w(.6); c=int(get()['rit']); ck('RIT+ repeats while held, then stops',0<a<=b==c,f'{a} {b} {c}')
    on(34); w(.6); cmd('mg 0 0'); w(.4); a=get()['rit']; w(1); ck('gone with RIT+ down: it stops',get()['rit']==a,f"{a} {get()['rit']}"); cmd('mo 0 0')
    on(34); w(.6); cmd('stop 0 0'); line(); cmd('start 0 0'); line(); w(.6); a=get()['rit']; w(1); ck('a stop with RIT+ down: it stops',get()['rit']==a); off(34)
    on(25); w(.2); a=get()['vox']; cmd('mg 0 0'); w(.4); ck('gone with VOX armed: VOX off',a=='1' and get()['vox']=='0'); cmd('mo 0 0')
    on(25); w(.2); a=get()['vox']; cmd('mset 0 0'); w(.3); b=get()['vox']; cmd('mset 0 1'); w(.2); ck('"MIDI may transmit" off with VOX armed: VOX off',a=='1' and b=='0')
    cmd('tx %d 1'%VOX); w(.3); cmd('mg 0 0'); w(.4); a=get()['vox']; cmd('tx %d 0'%VOX); w(.2); cmd('mo 0 0'); ck("the operator's own VOX stays",a=='1')
    assert assign(CTRL,0,40,KEY,'PTT'); w(.2); cc(40,127); w(); a=air(); cmd('mset 1 1'); w(.5); b=air(); cc(40,0); cmd('mset 1 0'); cmd('mdel 0 0 2 0 40'); w(.2); ck('"ignore controller pairs" while held: unkeys',a and not b)
    cmd('tune 0 1'); w(.5); on(27); w(.4); g=get(); off(27); w(.6); ck('the keyer PTT during TUNE: TUNE ends, and it ends',g['tune']=='0' and g['onair']=='1' and not air(),str(g))
    # --- and what the review of those fixes found (858942f)
    cc(14,10); w(.2); ck('VOX level allowed',get()['thr']=='0.49',get()['thr'])
    on(25); on(35); w(.2); cmd('mlearn 1 0'); w(.2); cmd('mlearn 0 0'); w(.2); assign(NOTE,0,50,KEY,'Lock'); w(.2); g=get(); ck('the edit page leaves VOX and the mute alone',g['vox']+g['mute']=='11',str(g))
    cmd('mdel 0 0 1 -1 35'); w(.2); a=get()['mute']; assign(NOTE,-1,35,KEY,'Mute Audio'); ck('the mute button deleted: sound again',a=='0')
    on(35); w(.2); a=get()['mute']; cmd('mg 0 0'); w(.3); g=get(); cmd('mo 0 0'); ck('gone with the mute on: sound again, VOX off',a=='1' and g['mute']+g['vox']=='00',str(g))
    cmd('mdel 0 0 1 0 50'); assert assign(CTRL,0,15,WHEEL,'Tune Drv'); cmd('tx %d 100'%TUNE_DRIVE); cmd('tx %d 1'%TUNE_USE); cmd('tx %d 10'%DRIVE); w(.3); a=get(); cc(15,10); w(.3); g=get(); cmd('tx %d 50'%DRIVE); cmd('mdel 0 0 2 0 15'); ck('tune drive starts from the power in use',a['tuse']=='1' and g['tuse']=='0' and g['tunedrive']=='9',str(g))
    # --- with a CAT program
    cmd('cat 3 1'); cmd('cat 0 1'); w(.6); k=socket.create_connection(('127.0.0.1',19090),3); w(.3)
    k.sendall(b'TX;'); w(); on(10); w(.3); k.close(); w(.8); a=air(); off(10); w(.6); ck('a program leaving does not end a controller PTT',a and not air()); cmd('cat 0 0'); w(.3)
    # --- stop and start
    on(10); w(); cmd('stop 0 0'); line(); on(10); on(26); cc(2,127); cmd('start 0 0'); line(); w(.8); g=get(); ck('a stop while held, presses while stopped: receive after the start',g['onair']=='0' and g['drive']!='100',str(g)); off(10); w(.2); on(10); w(); a=air(); off(10); w(.6); ck('...and then it works',a and not air())
    # --- the bytes
    mb(0x90); mb(10); mb(100); w(); a=air(); mb(0x80,10); mb(0); w(.6); ck('a message in pieces',a and not air())
    mb(0x90,10,100,10,0,10,100); w(); a=air(); mb(10,0); w(.6); ck('running status',a and not air())
    mb(0x90,0xF8,10,0xFE,100,0xF8); w(); a=air(); mb(0xFE,0x80,0xF8,10,0); w(.6); ck('clock bytes inside a message',a and not air())
    mb(0xF0,0x90&0x7f,10,100,0xF7); mb(0xF0,10,100,10,100); mb(10,100); w(); a=air(); mb(0xF7); ck('system exclusive is skipped',not a)
    mb(0xC0,10,0xD0,10,0xA0,10,100,0xF2,10,100,0xF3,10); w(.3); ck('program change, pressure, song position: nothing',not air())
    on(10); w(); a=air(); on(40,dev=1); cmd('mg 1 0'); w(.5); off(10); w(.2); ck('an unopened second controller is ignored',a and not air())
    cmd('mo 1 0'); mb(0x90,dev=0); mb(0x90,dev=1); mb(10,dev=0); mb(26,dev=1); mb(100,dev=0); w(.3); a=air(); off(10); w(.6); ck('two controllers at once keep apart',a and not air()); mb(0,dev=1)
    mb(0x9F,0,127); w(.2); ck('channel 16 note 0 is a heart beat',app.poll() is None)
    mb(0x93,10,100); w(); ck('another channel: not this assignment',not air())
    mb(0x95,26,100); w(); a=air(); mb(0x95,26,100); w(.6); ck('"any channel" assignment',a and not air())
    cmd('mset 1 1'); assert assign(CTRL,0,40,KEY,'PTT'); cc(40,127); w(); a=air(); cc(40,0); cmd('mset 1 0'); w(.2); cc(40,127); w(); b=air(); cc(40,0); w(.6); ck('"ignore controller pairs"',not a and b and not air())
    # --- learning
    cmd('mlearn 1 0'); w(.1); g=get(); ck('learn starts empty',g['learn']=='0,0,0,0,0,0,0',g['learn'])
    on(10,ch=3); w(.3); g=get(); ck('learn: a key, and nothing runs',g['learn']=='1,1,3,10,1,1,1' and g['onair']=='0',g['learn'])
    for v in (60,10,100): cc(77,v,ch=2)
    w(.2); g=get(); ck('learn: a controller and its range',g['learn']=='4,2,2,77,100,10,100',g['learn']); mb(0xE1,0,64); w(.2); ck('learn: the pitch wheel',get()['learn'].startswith('5,3,1,128,8192'),get()['learn'])
    cmd('mlearn 0 0'); w(.1); on(10); w(); a=air(); off(10); w(.6); ck('learn off: works again',a and not air())
    # --- floods and junk
    on(10); w(.3); f=[]
    for i in range(20000): f+=[0xB0,1,i%128]
    for i in range(0,60000,30000): mb(*f[i:i+30000])
    off(10); w(2.5); ck('20000 knob messages at once, PTT held: ends in receive',not air() and app.poll() is None)
    cc(1,127); w(.5); ck('...and the knob still works',get()['vol']=='0.0',get()['vol'])
    random.seed(7); cmd('mset 0 0'); w(.2); j=[random.randrange(256) for i in range(60000)]
    for i in range(0,60000,2000): mb(*j[i:i+2000],dev=i//2000%2); time.sleep(.05)
    w(2); g=get(); ck('60000 junk bytes: alive, not transmitting',app.poll() is None and g['onair']=='0' and (g['drive']!='100'),str(g))
    cmd('mset 0 1'); mb(0xF7); mb(0xF7,dev=1); w(.2)
    for i in range(0,60000,2000): mb(*j[i:i+2000],dev=i//2000%2); time.sleep(.05)
    cmd('mg 0 0'); cmd('mg 1 0'); w(2); g=get(); ck('junk while allowed, then gone: receive',app.poll() is None and g['onair']+g['tune']+g['twotone']=='000',str(g)); cmd('mset 0 0')
    # --- saved
    cmd('mlist 0 0'); L=sorted(line().strip('~').split('~')); cmd('save 0 0'); w(.6); app.stdin.close(); app.wait(20)
    pf=[x for x in os.listdir(P) if x.endswith('.props')]; t=open(P+'/'+pf[0]).read(); ck("in deskHPSDR's props format",'midi[10].entry[0].channel[0].action=PTT' in t.replace(' ','') and 'midi[6].entry[0].channel[0].type=WHEEL' in t.replace(' ',''))
    u=t.replace('midi[10].entry[0].channel[0].action=PTT','midi[10].entry[0].channel[0].action=EXIT') if 'action=PTT' in t else t
    sim.kill(); time.sleep(.5); sim=subprocess.Popen([S+'/hpsdrsim','-hermeslite2'],stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
    launch('a'); l=line(); cmd('mlist 0 0'); M=sorted(line().strip('~').split('~')); ck('the assignments are back after a restart',L==M,f'{len(L)} {len(M)}')
    cmd('mo 0 0'); cmd('txen 0 1'); w(.3); on(10); w(); ck('"MIDI may transmit" is off at a start',not air())
    cmd('mclear 0 0'); w(.2); cmd('mlist 0 0'); ck('delete all',line()=='')
    app.stdin.close(); app.wait(20); open(P+'/'+pf[0],'w').write(u); sim.kill(); time.sleep(.5); sim=subprocess.Popen([S+'/hpsdrsim','-hermeslite2'],stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
    launch('a'); l=line(); cmd('mlist 0 0'); M=line().strip('~').split('~'); ck('a file that says EXIT: that one is left out',len(M)==len(L)-1 and not any(x.startswith('1|0|10|') for x in M),f'{len(L)} {len(M)}')
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'MIDI: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
