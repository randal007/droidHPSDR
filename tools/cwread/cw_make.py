# A band with Morse in it for tools/apps/bandsim: cw_make.py OUT.f32 SECONDS HZ:WPM:LEVEL:START:TEXT ...   (48 kHz mono float; LEVEL 0..1;
# a second tone, "HZ/HZ2", takes turns with the first at every "|" in the text: two stations of one contact). GPL v3 or later.
import sys,array,math
M=dict(zip('ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/?.,=+-','.- -... -.-. -.. . ..-. --. .... .. .--- -.- .-.. -- -. --- .--. --.- .-. ... - ..- ...- .-- -..- -.-- --.. ----- .---- ..--- ...-- ....- ..... -.... --... ---.. ----. -..-. ..--.. .-.-.- --..-- -...- .-.-. -....-'.split()))
R=48000
def key(out,hz,wpm,level,start,text):
    t=1.2/wpm; at=start; hz=[float(h) for h in str(hz).split('/')]; k=0
    for w in text.upper().replace('|',' | ').split():
        if w=='|': k=(k+1)%len(hz); at+=1.5; continue
        i=0
        while i<len(w):
            if w[i]=='<': j=w.index('>',i); code=''.join(M[c] for c in w[i+1:j]); i=j+1
            else: code=M.get(w[i],''); i+=1
            for c in code:
                n=int((3 if c=='-' else 1)*t*R); a=int(at*R); e=240; q=2*math.pi*hz[k]/R
                for s in range(n):
                    if a+s>=len(out): return at
                    g=.5-.5*math.cos(math.pi*min(s,n-s)/e) if min(s,n-s)<e else 1
                    out[a+s]+=level*g*math.sin(q*(a+s))
                at+=n/R+t
            at+=2*t
        at+=4*t
    return at
if __name__=='__main__':
    o=array.array('f',bytes(4*int(float(sys.argv[2])*R)))
    for a in sys.argv[3:]:
        hz,wpm,l,st,text=a.split(':',4); print(f'{hz} Hz until {key(o,hz,float(wpm),float(l),float(st),text):.0f} s')
    o.tofile(open(sys.argv[1],'wb'))
