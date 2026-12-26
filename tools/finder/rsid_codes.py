#!/usr/bin/env python3
"""Makes android/native/apps/finder/rsid_codes.h from fldigi's list of RSID numbers: rsid_codes.py rsid_defs.cxx > rsid_codes.h
(https://github.com/w1hkj/fldigi/blob/master/src/rsid/rsid_defs.cxx). The names are made shorter for the lane."""
import re,sys
src=open(sys.argv[1]).read()
sets=re.split(r'#define\s+RSID_LIST2',src)
def ids(t): return [(int(a),b) for a,b in re.findall(r'ELEM2?_\(\s*(\d+)\s*,\s*(\w+)\s*,',t)]
a=ids(sets[0]); b=ids(sets[1]) if len(sets)>1 else []
def split(n):
    """mode of the finder's own, or OTHER; the rest of the name"""
    m=re.fullmatch(r'BPSK(31|63|125)',n)
    if m: return 'FND_PSK'+m[1],''
    m=re.fullmatch(r'RTTY_ASCII_(\d)_(\d+)',n)
    if m: return 'FND_OTHER',f'RTTY {m[2]} ASCII'
    m=re.fullmatch(r'RTTY(?:_)?(\d+)',n)
    if m: return ('FND_RTTY',m[1]+'/170') if m[1] in ('45','50') else ('FND_OTHER','RTTY '+m[1])
    m=re.fullmatch(r'OLIVIA_(\d+)_(\d+)(K?)',n)
    if m: return 'FND_OLIVIA',f'{m[1]}/{m[2]}{"000" if m[3] else ""}'
    m=re.fullmatch(r'MFSK_?(\d+)',n)
    if m: return 'FND_MFSK',m[1]
    m=re.fullmatch(r'DOMINOEX_?(\d+)',n)
    if m: return 'FND_DOMINO',m[1]
    m=re.fullmatch(r'CONTESTIA_(\d+)_(\d+)(K?)',n)
    if m: return 'FND_OTHER',f'Contestia {m[1]}/{m[2]}{"000" if m[3] else ""}'
    m=re.fullmatch(r'THOR_?(\d+)(\w*)',n)
    if m: return 'FND_OTHER','THOR '+m[1]+m[2].replace('_',' ').lower()
    m=re.fullmatch(r'MT63_(\d+)_(LG|ST|VST)',n)
    if m: return 'FND_OTHER',f'MT63 {m[1]}{ {"LG":"L","ST":"S","VST":"VS"}[m[2]] }'
    m=re.fullmatch(r'DOMINOEX_(\d+)_FEC',n)
    if m: return 'FND_OTHER',f'DominoEX {m[1]} FEC'
    m=re.fullmatch(r'RTTYM_(\d+)_(\d+)',n)
    if m: return 'FND_OTHER',f'RTTYM {m[1]}/{m[2]}'
    n=n.replace('OFDM7F0F','OFDM750F').replace('PACKET_','Packet ').replace('_MICRO',' micro').replace('DOMINOEX','DominoEX').replace('DOMINOF','DominoF').replace('PACTOR','Pactor')
    if n=='CW': return 'FND_CW',''
    if n in ('HELL_FELD','FELD_HELL'): return 'FND_HELL',''
    if n=='HELL_80': return 'FND_HELL','80'
    if n=='PSK_HELL': return 'FND_HELL','PSK'
    if n.startswith('FM_HELL_'): return 'FND_HELL','FM '+n[8:]
    return 'FND_OTHER',n.replace('_',' ')[:19]
SKIP={'NONE','NONE2','EOT','ESCAPE','ESCAPE2','VOICE','CALL_ID','DTMF','SSTV'}       # SSTV: its line sync is what says where its dial is
print('''/*
 * rsid_codes.h: made by tools/finder/rsid_codes.py from fldigi's src/rsid/rsid_defs.cxx, not by hand.
 * The numbers and what they stand for: Copyright (C) 2008-2012 Dave Freese, W1HKJ; 2009-2012 Stelios Bounanos, M0GLD;
 * 2012 John Douyere, VK2ETA; RSID itself: Patrick Lindecker, F6CTE. GPL v3 or later, as here.
 */
typedef struct { short id; signed char mode; const char *kind; } rsid_code;''')
print('static const rsid_code RSID[] = {')
for i,n in a+b:
    if n in SKIP: continue
    m,k=split(n); print(f'  {{ {i}, {m}, "{k}" }},')
print('};')
