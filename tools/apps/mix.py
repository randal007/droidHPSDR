# Several 48 kHz mono float files into one of equal loudness, for a band with several signals: mix.py OUT.f32 IN.f32 ...  GPL v3 or later.
import sys,array
out=sys.argv[1]; a=[]
for f in sys.argv[2:]:
    x=array.array('f'); x.frombytes(open(f,'rb').read()); a.append(x)
n=max(map(len,a)); print([len(x)/48000 for x in a])
g=[0.05/(sum(v*v for v in x[::7])/len(x[::7]))**.5 for x in a]
array.array('f',(sum(x[i%len(x)]*k for x,k in zip(a,g)) for i in range(n))).tofile(open(out,'wb'))
