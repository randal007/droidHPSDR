#!/usr/bin/env python3
"""Pictures of the mode finder's labels (docs/ROADMAP.md, 2026-12-24): a made-up 20 m, six ways to show what each signal is.
mode-finder.py OUTDIR (needs numpy and Pillow)"""
import subprocess, sys
import numpy as np
from PIL import Image, ImageDraw, ImageFont
W, H, SPLIT = 3120, 1440, 700
LO, SPAN = 14066.0, 40.0                                      # kHz
X = lambda k: (k - LO) / SPAN * W
def font(px, bold=True):
    f = subprocess.run(['fc-match', '-f', '%{file}', 'Roboto:' + ('semibold' if bold else 'regular')], capture_output=True, text=True).stdout
    return ImageFont.truetype(f, px)
# name, low, high, dB, ours, sure, callsign, colour when every mode has its own
S = [('CW', 14067.55, 14067.62, 30, 1, 1, '', '#FFD54A'), ('PSK31', 14070.28, 14070.36, 24, 1, 1, 'K1ABC', '#5AD1FF'), ('Olivia 8/250', 14071.9, 14072.15, 20, 1, 1, '', '#C58CFF'),
     ('FT8', 14074.2, 14076.95, 34, 1, 1, '', '#4DE08A'), ('JS8', 14078.4, 14080.3, 22, 1, 1, '', '#FF9C5A'), ('RTTY', 14083.1, 14083.35, 32, 1, 1, 'VE7XYZ', '#FF6F91'),
     ('RTTY', 14086.6, 14086.85, 22, 1, 1, '', '#FF6F91'), ('MFSK16?', 14090.1, 14090.42, 18, 0, 0, '', '#9FB0C8'), ('WSPR', 14095.6, 14095.8, 14, 1, 1, '', '#F2F27A'), ('VARA', 14101.4, 14103.7, 30, 0, 1, '', '#9FB0C8')]
SPOTS = [('DL1ABC', 14067.58), ('W1AW', 14083.2), ('JA1XYZ', 14092.6)]
rng = np.random.default_rng(7)
def level(row):                                               # dB over the noise, one row
    y = rng.exponential(1.0, W); y = 10 * np.log10(y + .05)
    k = LO + np.arange(W) / W * SPAN
    for n, a, b, db, *_ in S:
        if n == 'FT8' or n == 'JS8':
            r = np.random.default_rng(int(row // 190) * 31 + len(n) + (1 if n == 'JS8' else 0)); on = row % 190 < 160
            for _i in range(16 if n == 'FT8' else 6):
                f = r.uniform(a, b - .05); d = r.uniform(.4, 1) * db
                if on: y += d * np.exp(-((k - f - .025) / .028) ** 4)
        else:
            on = {'CW': (row // 9) % 3 != 0, 'WSPR': True}.get(n, True) and not (n == 'PSK31' and row % 520 > 430) and not (n == 'RTTY' and a > 14086 and row % 400 > 300)
            w = max(b - a, .03)
            shape = np.exp(-((k - (a + b) / 2) / (w / 2 + .012)) ** 6)
            if n == 'RTTY': shape = np.exp(-((k - a - .03) / .03) ** 2) + np.exp(-((k - b + .03) / .03) ** 2)
            if on: y += db * shape * rng.uniform(.75, 1.05, W)
    return y
def theme(y):
    t = np.clip((y + 6) / 42, 0, 1); P = np.array([[4, 10, 48], [14, 44, 150], [24, 130, 190], [60, 200, 110], [235, 225, 70], [245, 90, 40]], float)
    i = np.clip(t * 5, 0, 4.999); j = i.astype(int); f = (i - j)[..., None]
    return P[j] * (1 - f) + P[j + 1] * f
def scene():
    rows = np.array([level(r) for r in range((H - SPLIT - 60) // 2)])
    wf = np.repeat(theme(rows), 2, 0).astype(np.uint8)
    im = Image.new('RGB', (W, H), '#04060C'); im.paste(Image.fromarray(wf), (0, SPLIT + 60)); d = ImageDraw.Draw(im)
    y = np.mean([level(r) for r in range(0, 60, 5)], 0); y = np.convolve(y, np.ones(5) / 5, 'same')
    base = SPLIT - 10; top = base - np.clip((y + 5) * 11, 0, 480)
    for x in range(W): d.line([(x, top[x]), (x, base)], fill=(16, 70, 62))
    d.line([(x, top[x]) for x in range(W)], fill='#58E0B0', width=3)
    d.rectangle([0, SPLIT, W, SPLIT + 60], fill='#080E1C')
    for k in range(14070, 14106, 5): t = f'{k / 1000:.3f}'; d.text((X(k) - d.textlength(t, font(34, 0)) / 2, SPLIT + 9), t, font=font(34, 0), fill='#A9B6C8')
    return im, top
def pill(d, x, y, t, c, on=False, size=44, h=78, a=210):
    f = font(size); w = d.textlength(t, f) + 66; d.rounded_rectangle([x - w / 2, y, x + w / 2, y + h], h / 2, fill=c if on else (8, 14, 28, a), outline=c, width=4)
    d.text((x - w / 2 + 33, y + h / 2), t, font=f, fill='#081020' if on else c, anchor='lm'); return w
def chrome(d):
    d.rounded_rectangle([1090, 26, 2030, 250], 44, fill=(8, 14, 28, 225), outline=(50, 66, 92, 255), width=3)
    d.text((1150, 60), '14.074', font=font(112), fill='#EAF1FA'); d.text((1530, 92), '.000', font=font(74, 0), fill='#8393AA'); d.rounded_rectangle([1780, 60, 1980, 150], 24, fill='#0F2C44'); d.text((1880, 105), 'USB-D', font=font(44), fill='#4CC9F0', anchor='mm')
def spots(d, top=290):
    for c, k in SPOTS: d.line([(X(k), top + 78), (X(k), SPLIT - 10)], fill=(255, 255, 255, 70), width=3); pill(d, X(k), top, c, '#FFFFFF')
NEW = '#3FE6D0'
def names(call): return [(n + (' ' + c if call and c else ''), (a + b) / 2, a, b, ours, sure, col) for n, a, b, db, ours, sure, c, col in S]
def m1(d, top):                                               # pills among the spots, one new colour
    spots(d)
    for i, (n, m, a, b, ours, sure, col) in enumerate(names(1)):
        c = NEW if ours else '#8FA3BC'; y = 385 + (i % 2) * 92; d.line([(X(m), y + 78), (X(m), SPLIT - 10)], fill=c + '80', width=3); pill(d, X(m), y, n, c)
def m2(d, top):                                               # a frame round the signal in the waterfall
    spots(d)
    for n, m, a, b, ours, sure, col in names(1):
        c = NEW if ours else '#8FA3BC'; x0, x1 = min(X(a), X(m) - 14) - 8, max(X(b), X(m) + 14) + 8
        d.rounded_rectangle([x0, SPLIT + 68, x1, 1130], 14, outline=c, width=5); f = font(42); w = d.textlength(n, f) + 40; x = min(max(X(m) - w / 2, 6), W - w - 6)
        d.rounded_rectangle([x, 1140, x + w, 1212], 16, fill=(8, 14, 28, 225), outline=c + 'A0', width=3); d.text((x + 20, 1176), n, font=f, fill=c, anchor='lm')
def m3(d, top):                                               # a lane of its own under the frequencies
    spots(d); d.rectangle([0, SPLIT + 60, W, SPLIT + 148], fill=(6, 10, 20, 235))
    for n, m, a, b, ours, sure, col in names(0):
        f = font(42); w = max(X(b) - X(a), d.textlength(n, f) + 36); x = X(m) - w / 2
        d.rounded_rectangle([x, SPLIT + 68, x + w, SPLIT + 140], 12, fill=col + ('FF' if sure else '60')); d.text((X(m), SPLIT + 104), n, font=f, fill='#081020' if sure else '#EAF1FA', anchor='mm')
        d.line([(X(a), SPLIT + 146), (max(X(b), X(a) + 6), SPLIT + 146)], fill=col, width=10)
def m4(d, top):                                               # every mode its own colour, the signal lit in it
    spots(d)
    for i, (n, m, a, b, ours, sure, col) in enumerate(names(1)):
        x0, x1 = min(X(a), X(m) - 10), max(X(b), X(m) + 10); d.rectangle([x0, 463 + (i % 2) * 92, x1, H], fill=col + '38'); pill(d, X(m), 385 + (i % 2) * 92, n, col, on=ours == 1, size=42)
def m5(d, top):                                               # the name stands on its signal's peak
    spots(d)
    for n, m, a, b, ours, sure, col in names(1):
        c = NEW if ours else '#8FA3BC'; i0, i1 = int(min(X(a), X(m) - 12)), int(max(X(b), X(m) + 12)); y = max(top[max(i0, 0):i1].min() - 92, 385); f = font(44); w = d.textlength(n, f)
        d.text((X(m) - w / 2, y), n, font=f, fill=c, stroke_width=6, stroke_fill='#04060C'); d.line([(i0, y + 62), (i0, y + 74), (i1, y + 74), (i1, y + 62)], fill=c, width=5)
def m6(d, top):                                               # upright names: room for a crowded band
    spots(d)
    for n, m, a, b, ours, sure, col in names(1):
        c = NEW if ours else '#8FA3BC'; f = font(44); w = int(d.textlength(n, f)) + 40; t = Image.new('RGBA', (w, 64), (0, 0, 0, 0)); q = ImageDraw.Draw(t)
        q.rounded_rectangle([0, 0, w - 1, 63], 16, fill=(8, 14, 28, 215), outline=c + 'B0', width=3); q.text((20, 32), n, font=f, fill=c, anchor='lm'); t = t.rotate(90, expand=True)
        d._image.alpha_composite(t, (int(X(m)) - 32, SPLIT + 74)); d.line([(X(m), SPLIT + 46), (X(m), SPLIT + 74)], fill=c, width=5)
base, top = scene(); out = sys.argv[1]
for i, (f, t) in enumerate([(m1, 'labels among the spots, one new color'), (m2, 'a frame around the signal in the waterfall'), (m3, 'a lane of its own under the frequencies'), (m4, 'every mode its own color, the signal lit in it'),
                            (m5, 'the name stands on its signal'), (m6, 'upright names, for a crowded band')], 1):
    im = base.convert('RGBA'); lay = Image.new('RGBA', im.size, (0, 0, 0, 0)); d = ImageDraw.Draw(lay); f(d, top); chrome(d); im.alpha_composite(lay)
    d = ImageDraw.Draw(im); s = f'M{i}  {t}'; w = d.textlength(s, font(50)); d.rounded_rectangle([40, 40, 100 + w, 140], 24, fill='#000000'); d.text((70, 90), s, font=font(50), fill='#FFFFFF', anchor='lm')
    im.convert('RGB').resize((1560, 720), Image.LANCZOS).save(f'{out}/M{i}.jpg', quality=90)
