#!/usr/bin/env python3
"""FT8 round 2 pictures: the OpenX6100 shared map (GridTracker Dark Gray) drawn by its own code, for each map size
the layouts use, plus where every station, path and you land on it (maps/ft8map.js). Needs ~/Work/x6100/x6100_gui
(X6100 env to change). Output in maps/ (not in git: run this before shoot.sh)."""
import os, subprocess, json, pathlib
here = pathlib.Path(__file__).resolve().parent
X = pathlib.Path(os.environ.get('X6100', os.path.expanduser('~/Work/x6100/x6100_gui')))
tool = here / 'maps' / 'mapshot'
src = X / 'src/js8'
subprocess.run(['g++', '-O2', '-std=c++20', f'-I{src}', str(here / 'mapshot/mapshot.cpp'), str(src / 'map_render.cpp'),
                str(src / 'geo.cpp'), '-o', str(tool)], check=True)
HOME = 'CN89'
# call: grid (made-up calls, plausible places)
ST = {'K1ABC': 'FN42', 'W9XYZ': 'EN52', 'JA1XYZ': 'PM95', 'N4ABC': 'EM75', 'DL2ABC': 'JO62', 'VK3XYZ': 'QF22',
      'KD9ABC': 'EN61', 'EA5XYZ': 'IM98', 'K0XYZ': 'EN34', 'W5ABC': 'EM12', 'ZL2ABC': 'RF80', 'VE3ABC': 'FN03',
      'KB2XYZ': 'FN30', 'KH6ABC': 'BL11', 'AA4ABC': 'EM73', 'PY2XYZ': 'GG66', 'LU1ABC': 'GF05', 'W8XYZ': 'EN80',
      'G4ABC': 'IO91', 'XE1ABC': 'EK09', 'KC1ABC': 'FN31', 'F5XYZ': 'JN18', 'KL7XYZ': 'BP51', 'N2ABC': 'FN20',
      'OH2XYZ': 'KP20', 'W6XYZ': 'CM97', 'HL1ABC': 'PM37'}
PAIRS = [('N4ABC', 'DL2ABC'), ('KD9ABC', 'EA5XYZ'), ('AA4ABC', 'PY2XYZ'), ('W8XYZ', 'G4ABC'), ('KC1ABC', 'F5XYZ'),
         ('N2ABC', 'OH2XYZ'), ('W6XYZ', 'HL1ABC'), ('VE3ABC', 'KB2XYZ')]
SCALE = 3.75
# name: width, height (dp), centre longitude, zoom, centre latitude
VIEWS = {'full': (788, 268, -75, 1.15, 12), 'split': (788, 124, -75, 2.3, 28), 'side': (412, 180, -95, 1.0, 10)}
out = {}
for name, (w, h, lon, zoom, lat) in VIEWS.items():
    W, H = round(w * SCALE), round(h * SCALE)
    ppm = here / 'maps' / f'{name}.ppm'
    args = [str(tool), str(X / 'tools/map_data/js8_map.bin'), str(ppm), str(W), str(H), str(lon), f'@{zoom}', f'^{lat}', HOME]
    args += list(ST.values()) + [f'{HOME}-{ST["W9XYZ"]}'] + [f'{ST[a]}-{ST[b]}' for a, b in PAIRS]
    lines = subprocess.run(args, check=True, capture_output=True, text=True).stdout.split('\n')
    pos, paths = {}, {}
    for ln in lines:
        f = ln.split()
        if not f: continue
        if '-' in f[0]:
            segs, cur = [], []
            for t in f[1:]:
                if t == '|': segs.append(cur); cur = []
                else: cur.append(round(float(t) / SCALE, 1))
            segs.append(cur); paths[f[0]] = segs
        else: pos[f[0]] = [round(float(f[1]) / SCALE, 1), round(float(f[2]) / SCALE, 1)]
    out[name] = {'w': w, 'h': h, 'home': pos[HOME], 'st': {c: pos[g] for c, g in ST.items()},
                 'qso': paths[f'{HOME}-{ST["W9XYZ"]}'], 'others': [paths[f'{ST[a]}-{ST[b]}'] for a, b in PAIRS]}
    subprocess.run(['magick', str(ppm), str(here / 'maps' / f'{name}.png')], check=True); ppm.unlink()
(here / 'maps' / 'ft8map.js').write_text('window.FT8MAP = ' + json.dumps(out) + ';\n')
print('maps:', ', '.join(VIEWS))
