#!/usr/bin/env python3
# Makes the app's station list (android/app/src/main/assets/wefax/stations.txt) from OpenX6100's (third_party/openx6100-wefax/wefax_stations.txt,
# weatherfax.com's schedules): its words in small letters, where each station is, and what NOAA's lists say differently. GPL v3 or later.
import re, os
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), '../..'))
KEEP = set('MSLP IR GOES NE NW SW ASAS SST IPS VMW VMC JMH JFX ANPS KMA NOAA AWJP AWKO AWPN ASPN ASFE FWPN FWAS FIOH SFCA NAIS H T W S E U P PD MB N A B EUMETSAT'.split())
NAMES = '''Pacific Atlantic Asia Australian Indian Casey Kyodo Arctic China Asian Japan Newfoundland Lawrence Misaki Okinawa Nagasaki Kagoshima Cook Inlet European Europe Baltic
American Canadian English Furusato Suisan Kaiun Sumo Monday Tuesday Wednesday Friday Saturday December August Tasmania Korean Antarctic St'''.split()
NAMES = {n.upper(): n for n in NAMES}
LONGER = {'FCST': 'forecast', 'TEMPS': 'temperatures', 'TEMP': 'temperature', 'PRELIM': 'preliminary', 'HR': 'h', 'HRS': 'h', 'SERV': 'service', 'INT': 'int.', 'PAC': 'Pacific', 'DIR': 'direction', 'AMENDMENTS': 'amendments'}
def small(t):
    t = re.sub(r'(\d)HR\b', r'\1 h', t).replace('PRESSUREFORECAST', 'PRESSURE FORECAST').replace('INT. ', 'INT ').replace('SERV. ', 'SERV ')
    t = re.sub(r'([A-Z]+)(?![a-z])', lambda m: m[0] if m[0] in KEEP or t[m.end():m.end() + 1].isdigit() or re.search(r'\d$', t[:m.start()]) else NAMES.get(m[0]) or LONGER.get(m[0]) or m[0].lower(), t)
    t = t.replace('if A ', 'if a ').replace('sea of Japan', 'Sea of Japan').replace('Indian ocean', 'Indian Ocean').replace('Pacific ocean', 'Pacific Ocean').replace('Atlantic ocean', 'Atlantic Ocean').replace('south China sea', 'South China Sea').replace('east China sea', 'East China Sea').replace('gulf of St', 'Gulf of St').replace('St lawrence', 'St Lawrence')
    return t[:1].upper() + t[1:]
AT = {'DDH3/DDK6': (53.67, 9.81), 'GYA': (51.62, -0.41), 'SVJ4': (37.98, 23.73), 'NMC': (38.10, -122.94), 'NMF': (41.7, -70.5), 'NMG': (29.88, -89.94), 'NOJ': (57.78, -152.53), 'KVM70': (21.31, -158.07),
  'VMC': (-26.33, 146.27), 'VMW': (-26.34, 120.56), 'VCO': (46.19, -59.89), 'VFA': (68.33, -133.6), 'VFF': (63.73, -68.55), 'VFR': (74.75, -94.97), 'CBM': (-53.17, -70.93), 'CBV': (-33.02, -71.64),
  'XSG': (31.1, 121.54), 'XSQ': (23.15, 113.51), 'JMH': (36.2, 139.8), 'JFX': (31.6, 130.6), 'JJC': (35.7, 139.7), 'HLL2': (37.57, 126.97), 'UDK2': (68.97, 33.08), 'HSW64': (13.73, 100.57)}
PLACE = {'St. Petersburg': (59.93, 30.33), 'Vanino': (49.09, 140.26)}
US = 'The US weather service proposed in June 2026 to end its shortwave charts towards the end of 2026; not decided when this list was made'
NORTH = 'Mid-June to late November only. NOAA lists it as closed since 2019'
MONTHS = {'VFA': '7-10', 'VFF': '6-11', 'VFR': '6-11'}
NOTE = {'NMC': US, 'NMF': US, 'NMG': US, 'NOJ': US, 'KVM70': US, 'VFA': 'NOAA lists it as closed since 2019', 'VFF': NORTH, 'VFR': NORTH, 'UDK2': 'NOAA has heard it on 8444 kHz in 2024; other sources give 6446 and 7907 kHz too',
  'HLL2': 'The times differ between sources', 'HSW64': 'The times differ between sources', 'JJC': 'Kyodo News: a newspaper, for ships. It may have ended in September 2026'}
out = ['# Stations that send weather charts, their frequencies (kHz, as published: the dial goes 1.9 kHz lower, USB) and times (UTC).',
  '# From OpenX6100 (Hany El Imam), after weatherfax.com, 11 October 2026; compared with NOAA\'s "Worldwide Marine Radiofacsimile Broadcast Schedules"',
  '# (7 March 2025) and the US weather service\'s pages, 23 December 2026. Made by tools/wefax/stations.py. You can bring in a list of your own:',
  '# S|country|place|call|kHz[:call] kHz ...|note|latitude,longitude|months it sends (none: all)     G|kHz kHz ... those the next lines are for     E|HHMM|what']
for l in open('third_party/openx6100-wefax/wefax_stations.txt'):
    f = l.rstrip('\n').split('|')
    if f[0] == 'S':
        c, call = f[1], f[3]
        c = {'USA': 'USA', 'UK': 'UK'}.get(c, c.title())
        la = AT.get(call) or PLACE[f[2]]
        fr = f[4]
        if call == 'XSQ': fr = '4199.75 8412.5 12629.25 16826.25'
        if call == 'NOJ': fr = '2054.0 ' + fr
        out.append('|'.join(['S', c, f[2], call, fr, NOTE.get(call, ''), '%.2f,%.2f' % la] + ([MONTHS[call]] if call in MONTHS else [])))
    elif f[0] == 'G':
        g = f[1]
        if call == 'XSQ': g = '4199.75 8412.5 12629.25 16826.25'
        if call == 'NOJ': g = '2054.0 ' + g
        out.append('G|' + g)
    elif f[0] == 'E': out.append('E|%s|%s' % (f[1], small(f[2])))
open('android/app/src/main/assets/wefax/stations.txt', 'w').write('\n'.join(out) + '\n')
