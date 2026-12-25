"""FT8 transmit on this PC, against the simulated radio: what goes to the radio is decoded again (main.c "cap").
The QSO logic itself: tools/ft8/build.sh --qso. Run by tools/host-test/run.sh; in real 15 s slots, about 6 minutes."""
import subprocess,time,os,shutil,sys,threading,queue
S=sys.argv[1]; P=S+'/props-ft8'; shutil.rmtree(P,ignore_errors=True); os.makedirs(P)
sim=subprocess.Popen([S+'/hpsdrsim','-hermeslite2'],stdin=subprocess.PIPE,stdout=open(S+'/sim-ft8.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(1)
app=subprocess.Popen([S+'/cattest','127.0.0.1',P],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app-ft8.log','w'),text=True,cwd=S)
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
def tx(): cmd('txget 0 0'); return dict(x.split('=') for x in line().split() if '=' in x)
F='armed sending step dx grid given got next now hold why stops left seq run'.split()
seen=[]
def st():
    cmd('ftget 0 0'); a,_,l=line().partition('#'); seen.extend(x.split(',') for x in l.split('~') if x)
    return dict(zip(F,a.split('|')))
def w(t=.4): time.sleep(t)
def into(): return time.time()%15
def till(t):
    """to t seconds into the slot that comes"""
    d=t-into(); time.sleep(d if d>0 else d+15)
def nxt(t):
    """to t seconds into the next slot, never this one"""
    time.sleep(15-into()+t)
def seq(): return int(time.time()//15)%2
def cap(): cmd('cap 0 0'); return dict(zip(('peak','from','to','text'),(x.split('=',1)[1] for x in line().split(' ',3))))
def opts(auto=1,hz=1500,s=0,wd=6): cmd(f'fc 0 0 opts|VE7XYZ|CN89|{auto}|{wd}|{hz}|{s}||0')
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
DIGU=7
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14074000',f'mode {DIGU} 0','tx 4 50','tx 5 50','ft8 1 0'); w(1.5)
    # TUNE at the same drive: what full power looks like
    cmd('tune 0 1'); w(.7); cmd('cap 1 0'); w(.5); full=float(cap()['peak']); cmd('tune 0 0'); w(.6)
    opts(); w(); s=st(); ck('nothing to send: nothing armed',s['armed']+s['sending']+s['next']=='00',s)
    # --- a CQ, whole
    if into()>11: till(.2)
    opts(s=1-seq()); cmd('fc 0 0 cq'); w(); s=st(); ck('CQ: armed, not on the air before its slot',s['armed']+s['sending']=='10' and s['next']=='CQ VE7XYZ CN89' and tx()['onair']=='0',s)
    till(14.8); cmd('cap 1 0'); till(.35); a=tx(); s=st(); ck('on the air at the start of its slot',a['onair']+s['sending']=='11' and s['now']=='CQ VE7XYZ CN89',f'{a} {s}')
    till(12.9); a=tx(); till(13.6); b=tx(); s=st(); c=cap()
    ck('...until the message has gone, then receive',a['onair']+b['onair']+s['sending']=='100' and s['armed']=='1',f'{a} {b}')
    t=c['text'].split('|'); ck('what the radio got decodes: text, frequency',t[0]=='CQ VE7XYZ CN89' and abs(float(t[1])-1500)<1.5,c)
    ck('...on time, 12.64 s long, nothing before',abs(float(t[2]))<.05 and .45<float(c['from'])<.56 and 12.5<float(c['to'])-float(c['from'])<12.75,c)
    ck('...with TUNE\'s power',.85<float(c['peak'])/full<1.0,f"{float(c['peak'])/full:.3f} of TUNE's")
    # --- an answer known in time, and one that comes just after the start
    till(.5); w(13); cmd('hear 900 -7 VE7XYZ K1ABC FN42'); s=st(); ck('...nobody of that half is answered in it',s['next']!='')
    cmd('fc 0 0 cq'); w(.2)
    # the answer is heard in the slot that isn't ours
    while seq()!=1-int(st()['seq']): till(.1)
    till(14.9); w(.2); own=int(st()['seq']); cmd('cap 1 0'); w(.9); cmd('hear 900 -7 VE7XYZ K1ABC FN42'); w(.1); s=st()
    ck('an answer 1 s into our slot: the message changes',s['sending']=='1' and s['now']=='K1ABC VE7XYZ -07',s); till(13.7); c=cap(); ck('...and the radio got the new one',c['text'].split('|')[0]=='K1ABC VE7XYZ -07',c)
    till(14.95); w(.1); till(14.0); cmd('hear 900 -7 X X'); till(.2); cmd('hear 900 -9 VE7XYZ K1ABC R-15'); w(.3); s=st(); ck('R-report: RR73',s['now']=='K1ABC VE7XYZ RR73' and s['got']=='-15',s)
    till(13.7); s=st(); q=[x for x in seen if x[6]=='-2']; n=[x[5] for x in seen if x[6]=='-1']
    ck('...the QSO is in the lines once, with its reports and the frequency',len(q)==1 and q[0][5].startswith('K1ABC|FN42|-07|-15|') and q[0][5].endswith('|14075500|FT8'),q); ck('...and what was sent',n==['CQ VE7XYZ CN89']*2+['K1ABC VE7XYZ -07']*2+['K1ABC VE7XYZ RR73'],n); ck('...CQ next',s['next']=='CQ VE7XYZ CN89' and s['armed']=='1',s)
    # --- Halt, in the middle
    def go(**k):
        """a CQ in the slot that comes: on the air when this returns"""
        cmd('fc 0 0 halt'); w(.8)
        if into()>13.5: till(.3)
        opts(s=1-seq(),**k); cmd('fc 0 0 cq'); nxt(1.2)
    go(); a=tx(); cmd('fc 0 0 halt'); w(.5); b=tx(); s=st(); ck('Halt: receive at once, TX off',a['onair']+b['onair']+s['armed']=='100',f'{a} {b} {s}')
    go(); a=tx(); cmd('fc 0 0 off'); w(.5); b=tx(); s=st(); till(13.7); c=tx(); ck('Enable TX off: this one is finished',a['onair']+b['onair']+c['onair']+s['armed']=='1100',f'{b} {c} {s}')
    # --- a station picked late into our slot is called at once, a CQ waits (Randal, 2026-12-25)
    def pick(call,mine): cmd(f'fc 0 0 call|{"000015" if mine==0 else "000000"}|900|-7|CQ {call} FN42')
    cmd('fc 0 0 halt'); w(.8); nxt(6); mine=seq(); opts(s=mine); cmd('fc 0 0 cq'); w(1); a=tx(); s=st(); ck('CQ 6 s into the slot: waits for the next one',a['onair']+s['armed']+s['sending']=='010',f'{a} {s}')
    cmd('fc 0 0 halt'); w(.5); nxt(.1)
    if seq()!=mine: nxt(.1)
    cmd('cap 1 0'); till(5.5); pick('K1ABC',mine); w(1); a=tx(); s=st(); ck('a station picked at 5.5 s: on the air at once',a['onair']+s['sending']=='11' and s['now']=='K1ABC VE7XYZ CN89',f'{a} {s}')
    w(1); pick('W9ZZZ',mine); w(.8); a=tx(); s=st(); ck('another one picked meanwhile: that one, at once',a['onair']+s['sending']=='11' and s['now']=='W9ZZZ VE7XYZ CN89',f'{a} {s}')
    till(13.8); a=tx(); s=st(); ck('...and receive again at the usual time',a['onair']+s['armed']+s['sending']=='010',f'{a} {s}')
    cmd('fc 0 0 halt'); w(.5); nxt(.1)
    if seq()!=mine: nxt(.1)
    cmd('cap 1 0'); till(5.5); pick('K1ABC',mine); till(13.8); cmd('capme 0 0 K1ABC'); c=cap(); cmd('capme 0 0'); t=c['text'].split('|'); ck('...what went out late still decodes at the station called, on time',t[0]=='K1ABC VE7XYZ CN89' and abs(float(t[2]))<.05 and 5.5<float(c['from'])<6.3 and float(c['to'])<13.3,c)
    cmd('fc 0 0 halt'); w(.5); nxt(.1)
    if seq()!=mine: nxt(.1)
    till(11.6); pick('K1ABC',mine); w(1); a=tx(); s=st(); ck('picked at 11.6 s: too late, the next one',a['onair']+s['armed']+s['sending']=='010',f'{a} {s}')
    # --- the last message is finished, whatever is picked meanwhile (code review 2)
    cmd('fc 0 0 halt'); w(.8)
    if into()>13.5: till(.3)
    mine=1-seq(); opts(s=1-mine); cmd(f'fc 0 0 call|{"000015" if mine==0 else "000000"}|900|-7|VE7XYZ W9ZZZ R-12'); nxt(1.0); a=tx(); cmd('fc 0 0 cq'); w(.5); opts(s=1-mine,hz=1700); w(4); b=tx(); till(13.8); st(); q=[x for x in seen if x[6]=='-2']
    ck('CQ (the other half) pressed while RR73 goes out: RR73 is finished',a['onair']+b['onair']=='11',f'{a} {b}'); ck('...and the QSO logged, where it was sent',q[-1][5].startswith('W9ZZZ||-07|-12|') and q[-1][5].endswith('|14075500|FT8'),q[-1]); nxt(1.5); a=tx(); s=st(); ck('...then CQ, in its half',a['onair']=='1' and s['now']=='CQ VE7XYZ CN89',f'{a} {s}')
    # --- the operator
    go(); cmd('ptt 0 1'); w(.4); a=tx(); s=st(); cmd('ptt 0 0'); w(.8); b=tx(); ck('PTT pressed meanwhile: it is the operator\'s, FT8 stops',a['onair']+b['onair']+s['armed']+s['sending']=='1000' and s['why']=='29',f'{a} {b} {s}')
    cmd('tci 3 1'); go(); cmd('tcimox 1 0'); w(.4); cmd('tcimox 0 0'); w(.4); a=tx(); s=st(); ck('a TCI program asks for TX and RX meanwhile: the over goes on',a['onair']+s['sending']+s['armed']=='111',f'{a} {s}'); till(13.7); cmd('fc 0 0 halt'); w(.3)
    n0=open(S+'/app-ft8.log').read().count('no program is left'); cmd('tcimox 1 0'); w(.6); n1=open(S+'/app-ft8.log').read().count('no program is left')   # no client here: it lets go again by itself
    ck('...and gets it when nothing is going out',(n0,n1)==(0,1),(n0,n1)); cmd('tci 3 0')
    cmd('fc 0 0 halt'); w(.8); cmd('fc 0 0 clear'); cmd('fc 0 0 opts|VE7XYZ|CN89|1|6|1500|0||0','fc 0 0 full|1'); w(.3); n=int(st()['stops']); cmd('ptt 0 1'); w(.4); cmd('ptt 0 0'); w(.8); s=st(); ck('PTT while full auto only listens: it is told, once',int(s['stops'])==n+1 and s['why']=='29',s)
    cmd('ptt 0 1'); w(.4); cmd('ptt 0 0'); w(.8); s=st(); ck('...and without full auto PTT is nothing to FT8',int(s['stops'])==n+1,s); opts()
    go(); cmd('txen 0 0'); w(.6); a=tx(); s=st(); ck('Transmit enabled off: receive, FT8 stops and says why',a['onair']+s['armed']+s['sending']+s['why']=='0001',f'{a} {s}')
    opts(s=1-seq()); cmd('fc 0 0 cq'); nxt(.4); a=tx(); s=st(); ck('...and starts nothing with it off',a['onair']+s['armed']+s['why']=='001',f'{a} {s}'); cmd('txen 0 1')
    go(); cmd('freq 0 7074000'); w(.6); a=tx(); s=st(); ck('another band meanwhile: receive, nothing goes on there',a['onair']+s['armed']+s['next']=='00' and s['why']=='27',f'{a} {s}'); cmd('freq 0 14074000')
    go(); cmd('timeout 0 3'); w(3); a=tx(); s=st(); ck('the TX timeout ends it, and FT8 stops',a['onair']+s['armed']=='00' and s['why']=='5',f'{a} {s}'); cmd('timeout 0 120')
    go(); cmd('ft8 0 0'); w(.6); a=tx(); s=st(); ck('FT8 closed: receive',a['onair']+s['armed']=='00',f'{a} {s}'); cmd('ft8 1 0')
    # --- what it doesn't start with
    for what,do,undo,why in (('USB instead of USB-D','mode 1 0',f'mode {DIGU} 0','23'),('RIT on','rit 1 200','rit 0 0','24'),('a TX frequency outside the TX filter',None,None,'25'),('out of band','freq 0 13900000','freq 0 14074000','4')):
        cmd('fc 0 0 halt'); w(.4)
        if into()>13.5: till(.3)
        if do: cmd(do); w(.4)
        opts(s=1-seq(),hz=2950 if do is None else 1500); cmd('fc 0 0 cq'); nxt(.6); a=tx(); s=st(); ck(f'{what}: not sent, and it says why',a['onair']+s['armed']+s['sending']=='000' and s['why']==why,s)
        if undo: cmd(undo); w(.4)
    # --- over a stop and start
    go(); cmd('stop 0 0'); line(); cmd('start 0 0'); line(); w(1.5); a=tx(); s=st(); ck('the radio stopped and started: receive, not armed, with the right reason',a['onair']+s['armed']+s['sending']=='000' and s['why']=='30',f'{a} {s}')
finally:
    for p in (app,sim):
        try: p.kill()
        except Exception: pass
print(f'FT8: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
