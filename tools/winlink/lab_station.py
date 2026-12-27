"""The other station for looking at Winlink in the lab (tools/emulator/lab.sh with SIMAPP=.../stationsim): K1ABC, listening, with mail for VE7XYZ.
In the lab's network: nsenter -t $(cat ~/.cache/droidhpsdr-lab/pid) -U -n --preserve-credentials python3 tools/winlink/lab_station.py [FILE...] [call] [--list FILE]
"call": it calls us every minute instead, for the page of a station that listens."""
import subprocess,os,sys,json,base64,tempfile,threading,time
T=tempfile.mkdtemp(prefix='station-'); MAIL=os.path.join(os.path.dirname(os.path.abspath(__file__)),'../../build-android/host-test/droidhpsdr-mail')
p=subprocess.Popen([MAIL],env={k:T for k in('HOME','XDG_DATA_HOME','XDG_CONFIG_HOME','XDG_STATE_HOME')},stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,cwd=T)
def say(do,**k): p.stdin.write(json.dumps(dict(k,do=do))+'\n'); p.stdin.flush()
def hear():
    for l in p.stdout:
        print(l[:300].rstrip(),flush=True); m=json.loads(l)
        if m['k'] in('mail','sent'): say('got',mid=m['mid'])
threading.Thread(target=hear,daemon=True).start()
call='call' in sys.argv
say('start',call='K1ABC',grid='FN42',port=8310,listen=not call); time.sleep(2)
def post(mid,subject,body,files=()): say('post',mid=mid,to=['VE7XYZ'],subject=subject,body=body,p2p=True,files=[{'name':n,'data':base64.b64encode(d).decode()} for n,d in files])
n=f'{int(time.time())%10**9:09d}'
if '--list' in sys.argv:   # a gateways' list, as asked for by radio
    i=sys.argv.index('--list'); post('LL0'+n,'INQUIRY - PUB_VARA',open(sys.argv[i+1]).read()); del sys.argv[i:i+2]
post('LA1'+n,'Net on Thursday','Hi,\nthe net moves to 19:30 this week, still on 3.7 MHz. Could you bring the list of stations?\n\n73')
post('LA2'+n,'Antenna photos','Two of them, small.\n73',[(os.path.basename(f),open(f,'rb').read()) for f in sys.argv[1:] if os.path.exists(f)] or [('stations.txt',('A list of stations, one a line: '+' '.join(f'K{i}ABC' for i in range(2600))).encode())])
while p.poll() is None:
    if call: say('connect',to='VE7XYZ',bw=2300,p2p=True)
    time.sleep(60)
