#!/usr/bin/env python3
"""Makes android/native/apps/text/hell_fonts.h from fldigi's Hell fonts: tools/hell/fonts.py > android/native/apps/text/hell_fonts.h
(third_party/fldigi-hell). Each character is a row of columns, left to right, 14 dots each: bit 0 is the lowest, sent first."""
import os,re
D=os.path.join(os.path.dirname(os.path.abspath(__file__)),'../../third_party/fldigi-hell')
# in fldigi's order (feldfonts.cxx): its file, its name here
F=[('Feld7x7-14','7x7'),('Feld7x7n-14','7x7 narrow'),('FeldDx-14','DX'),('FeldFat-14','Fat'),('FeldHell-12','Hell'),('FeldLittle-12','Little'),('FeldLo8-14','Low 8'),('FeldLow-14','Low'),
   ('FeldModern-14','Modern'),('FeldModern8-14','Modern 8'),('FeldNarr-14','Narrow'),('FeldReal-14','Real'),('FeldStyl-14','Style'),('FeldVert-14','Vertical'),('FeldWide-14','Wide')]
print('''/*
 * hell_fonts.h: made by tools/hell/fonts.py from fldigi's fonts (third_party/fldigi-hell), not by hand.
 * The fonts: Copyright (C) 2006-2014 David Freese, W1HKJ, part of fldigi. GPL v3 or later.
 */
#pragma once
#include <stdint.h>
/* ' ' to '~'; n columns, bit 0 of each the lowest of its 14 dots */
typedef struct { uint8_t n; uint16_t c[16]; } hell_glyph;''')
print(f'#define HELL_FONTS {len(F)}')
print('static const char *const hell_font_name[HELL_FONTS] = { '+', '.join(f'"{n}"' for _,n in F)+' };')
print('static const hell_glyph hell_font[HELL_FONTS][95] = {')
for f,name in F:
    rows=[[int(x,16) for x in re.findall(r'0x([0-9A-Fa-f]{4})',l)] for l in open(f'{D}/{f}.cxx') if l.startswith('{')]
    assert len(rows)==95 and all(len(r)==14 for r in rows),name
    print(f' {{ /* {name} */')
    for i,r in enumerate(rows):
        cols=[sum(1<<b for b in range(14) if r[13-b]>>(15-c)&1) for c in range(16)]
        while cols and not cols[-1]: cols.pop()
        ch=chr(32+i)
        print('  { %d, { %s } },%s'%(len(cols),', '.join('0x%x'%c for c in cols) or '0','' if ch in '\\' else f'  /* {ch} */'))
    print(' },')
print('};')
