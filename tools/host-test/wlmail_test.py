"""Winlink's mail (apps/winlink/mail: Pat) on this PC: messages both ways between our core, through the real receiver and transmitter, and a station with a
mail part of its own in the simulated radio (tools/winlink/station.c). Station to station: no network, no Winlink. Run by tools/host-test/run.sh."""
import subprocess,time,os,shutil,sys,threading,queue,json,base64,glob
S=sys.argv[1]; P=S+'/props-wlmail'; T=S+'/station'
for d in (P,T): shutil.rmtree(d,ignore_errors=True); os.makedirs(d)
MAIL=os.path.abspath('build-android/winlink/droidhpsdr-mail')
sim=subprocess.Popen([os.path.abspath('build-android/winlink/stationsim'),'-hermeslite2'],env=dict(os.environ,STATION_LOG=S+'/overs',STATION_HZ='14105000',STATION_DB='20'),stdin=subprocess.PIPE,stdout=open(S+'/sim.log','w'),stderr=subprocess.STDOUT,cwd=S); time.sleep(2)
app=subprocess.Popen([S+'/cattest','127.0.0.1',P],env=dict(os.environ,DROID_MAIL=MAIL),stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(S+'/app.log','w'),text=True,cwd=S)
sta=subprocess.Popen([MAIL],env={**{k:T for k in ('HOME','XDG_DATA_HOME','XDG_CONFIG_HOME','XDG_STATE_HOME')}},stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,cwd=T)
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
def on(): cmd('txget 0 0'); return dict(x.split('=') for x in line().split() if '=' in x)['onair']
O,E,I=[],[],[]                                   # what our mail part said; the modem's troubles; what the station's said
def srd():
    for l in sta.stdout: I.append(json.loads(l))
threading.Thread(target=srd,daemon=True).start()
def get():
    cmd('aget 0 0 wl')
    for x in line().split('~'):
        f=x.split('|',1)
        if f[0]=='p': O.append(json.loads(f[1]))
        elif f[0]=='e': E.append(f[1])
def us(do,**k):                                  # in pieces, as the phone sends it
    s=json.dumps(dict(k,do=do)); p=[s[i:i+6000] for i in range(0,len(s),6000)]
    for i,x in enumerate(p): cmd(f'ac 0 0 wl mail|{int(i<len(p)-1)}|{x}')
def it(do,**k): sta.stdin.write(json.dumps(dict(k,do=do))+'\n'); sta.stdin.flush()
def w(t=.4): time.sleep(t)
def until(f,t):
    e=time.time()+t
    while time.time()<e:
        get(); r=f()
        if r: return r
        w(.2)
    return None
def said(l,k,**f): return next((x for x in l if x['k']==k and all(x.get(a)==b for a,b in f.items())),None)
res=[]
def ck(name,ok,info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ')+name+(f'   [{info}]' if info!='' else ''),flush=True)
overs=lambda: len(open(S+'/overs').readlines())
kids=lambda: subprocess.run(['pgrep','-P',str(app.pid),'-f','droidhpsdr-mail'],capture_output=True,text=True).stdout.split()
try:
    l=line(); ck('radio starts',l.startswith('start 0'),l); cmd('txen 0 1','freq 0 14105000','mode 7 0','tx 4 40','tx 5 40'); w(1.5)
    cmd('app 1 0 wl'); w(2); get(); ck('opened: no mail part until there is something for it',not kids())
    us('start',call='ve7xyz',grid='CN89',password='SECRETPW',port=8410); ck('it starts, with our call',until(lambda: said(O,'ready',call='VE7XYZ'),10),O[:1])
    pid=kids(); e=open(f'/proc/{pid[0]}/environ').read() if pid else ''; fds=[os.readlink(x) for x in glob.glob(f'/proc/{pid[0]}/fd/*')] if pid else []
    ck("it's a program of its own, in its own folder, without our connections",e.count('/props-wlmail/winlink')==4 and not any(':8410' in x for x in fds) and sum('socket' in x for x in fds)==0,(fds,e[:80]))
    it('start',call='K1ABC',grid='FN42',port=8310,listen=True); until(lambda: said(I,'state',listening=True),10)
    pic=os.urandom(6000); long='Hello from the hills. Ça va, all is well here, 73!\nSecond line, with "quotes", a \\ and a tab\there.\n'+''.join(f'Line {i}: the quick brown fox.\n' for i in range(40))
    us('post',mid='AAAAAAAAAAA1',to=['K1ABC'],subject='Is the pass open? é',body=long,p2p=True,files=[{'name':'map é.jpg','data':base64.b64encode(pic).decode()}])
    ck('a message with a picture waits in the outbox',until(lambda: said(O,'out',mids=['AAAAAAAAAAA1']),10),[x for x in O if x['k'] in('out','error')])
    us('post',mid='../../escape',to=['K1ABC'],subject='x',body='x'); us('post',mid='AAAAAAAAAAA2',to=[],subject='x',body='x')
    ck("a wrong number and a message to nobody are refused, and it's said",until(lambda: said(O,'error',mid='../../escape') and said(O,'error',mid='AAAAAAAAAAA2'),10),[x.get('text') for x in O if x['k']=='error'])
    it('post',mid='BBBBBBBBBBB1',to=['VE7XYZ'],subject='Weather',body='Snow above 900 m.',p2p=True); until(lambda: said(I,'out',mids=['BBBBBBBBBBB1']),5)
    # --- not allowed yet
    O.clear(); us('connect',to='K1ABC',bw=2300,p2p=True); r=until(lambda: said(O,'ended'),30); ck('a link before we may send: nothing goes out, and it ends',r and not r['ok'] and not overs() and E,(r,overs(),E)); w(2)
    # --- stopped at once, before Pat has begun to call; a call it can't call
    O.clear(); E.clear(); cmd('ac 0 0 wl may|1'); w(.3); us('connect',to='K1ABC',bw=2300,p2p=True); us('stop',now=True); r=until(lambda: said(O,'ended'),30); w(5); ck('stopped straight after the call: nothing goes out',r and not r['ok'] and not overs(),(r,overs()))
    O.clear(); us('connect',to='K1ABC',bw=2300,p2p=False); us('stop',now=True); r=until(lambda: said(O,'ended'),40); ck("the same to a gateway without internet: it ends, and asks nothing",r and not r['ok'] and not said(O,'ask') and not overs(),(r,said(O,'ask'),overs()))
    O.clear(); us('connect',to='K1ABC',bw=2300,p2p=False); q=until(lambda: said(O,'ask'),40); us('stop',now=False); r=until(lambda: said(O,'ended'),10); us('answer',id=(q or {}).get('id',''),value='confirmed'); w(3)
    ck("stopped while it asks: it ends, and a late answer does nothing",q and r and not r['ok'] and not overs(),(q,r,overs()))
    O.clear(); us('connect',to='W1AW/VE7',bw=2300,p2p=True); r=until(lambda: said(O,'ended'),30); ck("a call with a / isn't cut in two: refused",r and not r['ok'] and not overs(),(r,overs())); cmd('ac 0 0 wl may|0'); w(1)
    O.clear(); us('stations',fresh=False); r=until(lambda: said(O,'stations'),30)
    ck("the gateways without the internet: the list built in, and how old it really is",r and len(r['rows'])>800 and not r['fresh'] and 1.79e9<r['at']<time.time()-86400,(r and (len(r['rows']),r['at'])))
    # --- the link
    O.clear(); E.clear(); cmd('ac 0 0 wl may|1'); w(.3); t=time.time(); us('connect',to='K1ABC',bw=2300,p2p=True); r=until(lambda: said(O,'ended'),200); t=time.time()-t
    ck('a link, the mail exchanged, and goodbye',r and r['ok'],(r,f'{t:.0f} s'))
    ck('it said: calling, linked with K1ABC, nothing any more',said(O,'state',calling=True) and said(O,'state',linked=True,**{'with':'K1ABC'}) and [x for x in O if x['k']=='state'][-1]['linked']==False)
    m=until(lambda: said(I,'mail'),5) or {}; ck('ours is there as we wrote it',m.get('mid')=='AAAAAAAAAAA1' and m['from']=='VE7XYZ' and m['subject']=='Is the pass open? é' and m['body'].rstrip()==long.rstrip(),{k:m.get(k) for k in('from','to','subject')})
    ck('the picture too, every byte',m and m['files'] and m['files'][0]['name']=='map é.jpg' and base64.b64decode(m['files'][0]['data'])==pic,m and [f['name'] for f in m['files']])
    ck("it's said to be sent, and waits no more",said(O,'sent',mid='AAAAAAAAAAA1') and [x for x in O if x['k']=='out'][-1]['mids']==[])
    g=[x for x in O if x['k']=='mail']; ck('theirs came, once',len(g)==1 and g[0]['subject']=='Weather' and g[0]['body'].strip()=='Snow above 900 m.' and g[0]['from']=='K1ABC',g and {k:g[0][k] for k in('from','subject','body')})
    pr=[x for x in O if x['k']=='progress']; s=[x['done'] for x in pr if x['mid']=='AAAAAAAAAAA1']; ck('progress: ours up to its size, theirs too',s and s==sorted(s) and s[-1]==[x for x in pr if x['mid']=='AAAAAAAAAAA1'][-1]['of'] and any(x['in'] for x in pr),(len(s),s[-3:]))
    ck('in receive',on()=='0'); ck("the password isn't in any file",subprocess.run(['grep','-rl','SECRETPW',P],capture_output=True,text=True).stdout=='')
    raw=open(glob.glob(T+'/mail/K1ABC/in/*')[0],'rb').read(); ck("no folder names of ours went over the air",P.encode() not in raw and b'/home' not in raw)
    # --- a phone that comes back
    O.clear(); us('state'); ck('asked again: everything once more',until(lambda: said(O,'mail',mid='BBBBBBBBBBB1') and said(O,'sent',mid='AAAAAAAAAAA1'),5))
    us('post',mid='AAAAAAAAAAA1',to=['K1ABC'],subject='again',body='again',p2p=True); w(1); get(); ck("one that has gone isn't sent twice",not os.path.exists(P+'/winlink/mail/VE7XYZ/out/AAAAAAAAAAA1.b2f'))
    us('got',mid='BBBBBBBBBBB1'); us('got',mid='AAAAAAAAAAA1'); w(.5); O.clear(); us('state'); until(lambda: said(O,'state'),5); ck("the phone has them: they're gone here",not said(O,'mail') and not said(O,'sent'),[x['k'] for x in O])
    n=kids(); O.clear(); us('start',call='ve7xyz',grid='CN89',password='SECRETPW',port=8410); ck('told the same start again: it only says how things are',until(lambda: said(O,'state'),5) and not said(O,'log') and kids()==n)
    # --- they call us
    us('listen',on=True); until(lambda: said(O,'state',listening=True),10); it('post',mid='BBBBBBBBBBB2',to=['VE7XYZ'],subject='Second',body='Clear now.',p2p=True); O.clear(); I.clear(); it('connect',to='VE7XYZ',bw=2300,p2p=True)
    ck('they call us, and leave a message',until(lambda: said(O,'mail',mid='BBBBBBBBBBB2'),90) and until(lambda: said(I,'ended'),60),(said(I,'ended'))); w(2)
    # --- stopped
    us('listen',on=False); us('post',mid='AAAAAAAAAAA3',to=['K1ABC'],subject='Big',body='x',p2p=True,files=[{'name':'b','data':base64.b64encode(os.urandom(30000)).decode()}]); it('listen',on=True); O.clear(); E.clear()
    cmd('ac 0 0 wl may|1'); w(.3); us('connect',to='K1ABC',bw=2300,p2p=True); ok=until(lambda: any(x['k']=='progress' and x['done']>2000 for x in O),90); cmd('txen 0 0'); w(1); a=on(); cmd('txen 0 1'); r=until(lambda: said(O,'ended'),30); n=overs(); w(6)
    ck('Transmit off in the middle: it ends, the message still waits, nothing more goes out',ok and a=='0' and r and not r['ok'] and [x for x in O if x['k']=='out'][-1]['mids']==['AAAAAAAAAAA3'] and overs()==n,(ok and ok,a,r,E,overs()-n))
    us('drop',mid='AAAAAAAAAAA3'); ck('taken out of the outbox',until(lambda: said(O,'out',mids=[]),5))
    p=kids(); os.kill(int(p[0]),9); O.clear(); r=until(lambda: said(O,'gone'),5); ck("the mail part dies: said, the radio goes on",r and on()=='0',r)
    O.clear(); us('start',call='VE7XYZ',grid='CN89',port=8410); ck('and it starts again',until(lambda: said(O,'ready'),10))
    cmd('app 0 0 wl'); w(1); ck('closed: it has gone',not kids())
finally:
    json.dump({'us':O,'station':I},open(S+'/said','w'),indent=1)
    for p in (app,sta,sim):
        try: p.kill()
        except Exception: pass
print(f'WLMAIL: {sum(res)}/{len(res)}')
sys.exit(0 if res and all(res) else 1)
