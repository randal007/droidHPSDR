# droidHPSDR - GPL v3 or later. Touches for the virtual phone (run.sh): adb's `input` has only one finger.
# two or one fingers on the virtual phone: fingers.py "x0,y0>x1,y1" ["x0,y0>x1,y1"]   (landscape screen pixels), 40 steps
import struct,subprocess,sys,time
W,H=3120,1440; DEV='/dev/input/event2'
def raw(x,y): # landscape (rotation 90) to the panel's own portrait
    return int((H-1-y)/H*32767), int(x/W*32767)
ev=lambda t,c,v: struct.pack('<qqHHi',0,0,t,c,v)
f=[[tuple(map(float,p.split(','))) for p in a.split('>')] for a in sys.argv[1:]]
frames=[]; N=int(__import__("os").environ.get("N","40"))
for i in range(N+1):
    b=b''
    for s,(a,z) in enumerate(f):
        k=i/N; x,y=raw(a[0]+(z[0]-a[0])*k,a[1]+(z[1]-a[1])*k)
        b+=ev(3,47,s)
        if i==0: b+=ev(3,57,100+s)
        b+=ev(3,58,500+i%2)+ev(3,48,300)+ev(3,53,x)+ev(3,54,y)
    if i==0: b+=ev(1,330,1)
    frames.append(b+ev(0,0,0))
b=b''.join(ev(3,47,s)+ev(3,58,0)+ev(3,57,-1) for s in range(len(f)))
frames.append(b+ev(1,330,0)+ev(0,0,0))
import os
adb=[os.path.expanduser('~/Android/Sdk/platform-tools/adb'),'-s','emulator-5580']
n=max(map(len,frames)); frames=[x+ev(0,0,0)*((n-len(x))//24) for x in frames]   # all as long
open('/tmp/droidhpsdr-fingers.bin','wb').write(b''.join(frames))
subprocess.run(adb+['push','/tmp/droidhpsdr-fingers.bin','/data/local/tmp/f.bin'],stdout=subprocess.DEVNULL)
subprocess.run(adb+['shell',f'exec 9>{DEV}; i=0; while [ $i -lt {len(frames)} ]; do dd if=/data/local/tmp/f.bin bs={n} skip=$i count=1 2>/dev/null >&9; i=$((i+1)); sleep 0.012; done'])
