// FT8's settings and the automatic modes (Randal, 2026-12-25: "a settings menu ... full auto on for CQ and, or just hunting ... as WSJT-Z"). FA1-FA6, pictures only.
// ft8-settings-pictures.sh OUTDIR
'use strict';
(() => {
const W = 832, HH = 384, X0 = 40, G = '#22c98a', GT = '#7befc4', ACC = '#3fd0ff', RED = '#ff9b9b', AMB = '#ffb341', CQ = '#6df0a0', DIM = '#93a0b8', TXT = '#e9eef7';
const T = (t, s = 13, c = TXT, st = '') => `<span style="font-size:${s}px;color:${c};white-space:nowrap;${st}">${t}</span>`;
const C = { on: [ACC, 'rgba(63,208,255,.6)', 'rgba(63,208,255,.22)'], grn: [GT, '#1d8b62', '#0e3b31'], red: ['#fff', '#d05060', '#5a1a24'], amb: ['#ffd89a', '#8a6420', '#2c2210'] };
const bt = (t, k = '', st = '', h = 34) => { const [c, b, f] = C[k] || [TXT, '#28344a', '#0f1624'];
  return `<div style="height:${h}px;padding:0 12px;border-radius:10px;display:flex;align-items:center;justify-content:center;font-size:13px;font-weight:600;color:${c};border:1px solid ${b};background:${f};white-space:nowrap;box-sizing:border-box;${st}">${t}</div>`; };
const sp = '<div style="flex:1"></div>', row = (x, st = '') => `<div class="row" style="gap:7px;${st}">${x}</div>`, col = (x, st = '') => `<div class="col" style="gap:8px;${st}">${x}</div>`;
const pick = (l, on, st = '') => row(l.map((t, i) => bt(t, [].concat(on).includes(i) ? 'on' : '', 'padding:0 11px')).join(''), st);
const sw = on => `<div style="width:44px;height:26px;flex:none;border-radius:13px;background:${on ? G : '#2a3650'};position:relative"><div style="position:absolute;top:3px;left:${on ? 21 : 3}px;width:20px;height:20px;border-radius:50%;background:#fff"></div></div>`;
const step = (v, w = 92) => row(bt('−', '', 'width:34px;padding:0') + T(v, 14, TXT, `width:${w}px;text-align:center;font-weight:600`) + bt('+', '', 'width:34px;padding:0'), 'gap:4px');
const H = t => T(t, 10.5, DIM, 'letter-spacing:.8px;font-weight:600');
const line = (t, right, sub = '') => `<div class="row" style="min-height:42px;gap:10px;border-bottom:1px solid rgba(255,255,255,.06)"><div class="col" style="flex:1;gap:1px">${T(t, 14)}${sub ? T(sub, 11.5, DIM) : ''}</div>${right}</div>`;
const box = (x, y, w, h, inner, st = '') => abs(x, y, w, h, inner, '', `border-radius:16px;background:rgba(10,14,26,.97);border:1px solid rgba(255,255,255,.14);padding:12px 14px;box-sizing:border-box;overflow:hidden;${st}`);
const M = [['20:14', -12, 1180, 'CQ K1ABC FN42', 4010, 'cq'], ['20:14', -7, 905, 'CQ DX JA1XYZ PM95', 7560, 'cq'], ['20:14', -18, 1742, 'W9XYZ DL2ABC JO62', 7980, ''], ['20:14', 2, 640, 'CQ VK3XYZ QF22', 12350, 'cq'], ['20:15', -9, 2210, 'N4ABC VE3ABC -11', 3350, ''],
  ['20:15', -14, 1455, 'CQ KH6ABC BL11', 4350, 'new'], ['20:15', -4, 380, 'KD9ABC W9XYZ RR73', 2590, ''], ['20:15', -20, 2540, 'CQ ZL1ABC RF73', 11350, 'cq']];
const list = (x, y, w) => abs(x, y, w, 250, M.map(m => `<div class="row" style="height:29px;gap:10px;padding:0 9px;border-radius:7px;margin-bottom:2px;background:${m[5] ? 'rgba(62,224,122,.13)' : 'rgba(5,9,17,.6)'}">${T(m[0], 11.5, DIM)}${T(m[1] < 0 ? '−' + -m[1] : '+' + m[1], 13.5, TXT, 'width:28px;text-align:right')}${T(m[2], 12, DIM, 'width:34px;text-align:right')}${T(m[3], 14.5, m[5] ? CQ : TXT, 'flex:1;font-weight:600')}${T(m[4] + ' km', 12, DIM)}</div>`).join(''));
const top = (tag = '') => abs(0, 0, W, 40, row(T('‹', 26, DIM) + bt('FT8', 'grn', '', 26) + bt('20 m · 14.074', 'on', '', 26) + tag + sp + T('20:15:38', 13.5, TXT) + bt('⚙', '', 'font-size:18px;padding:0 10px', 30), `height:100%;padding:0 12px 0 ${X0}px`), '', 'background:rgba(8,12,22,.95)');
const strip = (t, red) => abs(0, 306, W, 30, row(T('TX 1500 Hz · :00/:30', 11.5, DIM) + T(t, 13, red ? '#ffb4b4' : TXT, 'flex:1'), `height:100%;padding:0 12px 0 ${X0}px`), '', `background:${red ? '#241016' : '#0b101c'}`);
const bar = b => abs(0, 338, W, 46, row(b, `height:100%;padding:0 10px 0 ${X0}px`), '', 'background:#080c16');
const buttons = (auto) => bt('Enable TX', 'red') + bt('CQ', 'on') + bt('Halt', 'amb') + auto + bt('Log') + sp + bt('List', 'on') + bt('Map') + bt('Band');
const hole = abs(10, 184, 16, 16, '', '', 'border-radius:50%;background:#000;box-shadow:0 0 0 1.5px #333;z-index:9');
const back = (tag, txt, auto, w = W - X0 - 10) => abs(0, 0, W, HH, '', '', 'background:linear-gradient(#071238,#0a2260 45%,#081640)') + top(tag) + list(X0, 46, w) + strip(txt, !!tag) + bar(buttons(auto)) + hole;
const dim = abs(0, 0, W, HH, '', '', 'background:rgba(0,0,0,.6)');
const autoTag = bt('AUTO · Hunt + CQ · 47 min left', 'red', '', 26);
const AB = bt('Full auto', 'red');
const tabs = (l, on) => row(l.map((t, i) => `<div style="flex:1;height:34px;display:flex;align-items:center;justify-content:center;border-radius:9px;font-size:13px;font-weight:600;color:${i === on ? ACC : DIM};background:${i === on ? 'rgba(63,208,255,.18)' : 'transparent'}">${t}</div>`).join(''), 'gap:3px;background:rgba(255,255,255,.05);border-radius:11px;padding:3px');
const P = html => ({ html, canvases: [] });
const TABS = ['Full auto', 'Who to call', 'My calls', 'List', 'Safety'];

const modeCard = (t, s, on) => `<div class="col" style="flex:1;gap:3px;padding:9px 12px;border-radius:13px;border:1.5px solid ${on ? G : 'rgba(255,255,255,.12)'};background:${on ? '#0e3b31' : '#0f1624'}">${T(t, 15.5, on ? '#fff' : TXT, 'font-weight:700')}${T(s, 11.5, on ? GT : DIM)}</div>`;
const auto4 = on => row(modeCard('Off', 'you tap, it finishes', on === 0) + modeCard('Call CQ', 'answers who comes back', on === 1) + modeCard('Hunt', 'answers CQs by itself', on === 2) + modeCard('Both', 'hunts, CQ when quiet', on === 3), 'align-items:stretch');

Object.assign(LAYOUTS, {
  // one page with tabs
  FA1: () => P(back(autoTag, 'next: KH6ABC VE7XYZ CN89', AB) + dim + box(52, 14, 736, 356, col(row(T('FT8 settings', 17, TXT, 'font-weight:600') + sp + bt('Close')) + tabs(TABS, 0) + auto4(3) +
    line('Stop after', pick(['30 min', '1 h', '2 h', '4 h'], 1), 'then transmit goes off until you start it again') + line('Or after', pick(['No limit', '5 QSOs', '10', '25'], 0)) + line('CQ when nobody is left to answer for', step('2 slots'))))),
  // two columns, everything about auto at one look
  FA2: () => P(back(autoTag, 'next: KH6ABC VE7XYZ CN89', AB) + dim + box(46, 8, 760, 368, row(T('Full auto', 17, TXT, 'font-weight:600') + sp + bt('Start', 'red', 'width:96px') + bt('Close')) + `<div class="row" style="gap:22px;align-items:flex-start;margin-top:8px">` +
    col(H('WHAT IT DOES') + pick(['Call CQ', 'Hunt', 'Both'], 2) + H('WHOM IT CALLS FIRST') + pick(['New ones', 'Strongest', 'Farthest'], 0) + H('NOT WEAKER THAN') + step('−16 dB') + H('WORKED BEFORE') + pick(['Skip on this band', 'Skip', 'Call'], 0), 'flex:1') +
    col(H('GIVE UP A STATION AFTER') + step('4 calls') + H('CQ GOES OUT IN') + pick(['Quieter half', 'Even', 'Odd'], 0) + H('MY FREQUENCY') + pick(['Finds a clear spot', 'Stays'], 0) + H('STOP AFTER') + pick(['30 min', '1 h', '2 h', '4 h'], 1), 'flex:1') + '</div>')),
  // a drawer: the list stays in view, and shows whom it would call
  FA3: () => P(back(autoTag, 'next: KH6ABC VE7XYZ CN89', AB, 430) + abs(X0, 46 + 31 * 5, 430, 29, '', '', `border-radius:7px;border:2px solid ${AMB};box-sizing:border-box`) + box(480, 0, 352, 384, col(row(T('FT8 settings', 16, TXT, 'font-weight:600') + sp + bt('✕')) + H('FULL AUTO') + pick(['Off', 'CQ', 'Hunt', 'Both'], 3) +
    line('Call first', bt('New ones ▾', 'on')) + line('Not weaker than', step('−16 dB', 62)) + line('Skip worked on this band', sw(1)) + line('Give up after', step('4 calls', 62)) + line('Clear spot by itself', sw(1))), 'border-radius:16px 0 0 16px')),
  // sections on the left, one at a time on the right
  FA4: () => P(back(autoTag, 'next: KH6ABC VE7XYZ CN89', AB) + dim + box(46, 8, 760, 368, `<div class="row" style="gap:16px;align-items:flex-start"><div class="col" style="width:158px;gap:5px">${T('FT8 settings', 16, TXT, 'font-weight:600;margin-bottom:6px')}${TABS.map((t, i) => `<div style="height:42px;border-radius:11px;display:flex;align-items:center;padding:0 13px;font-size:14px;font-weight:600;color:${i === 1 ? ACC : TXT};background:${i === 1 ? 'rgba(63,208,255,.18)' : 'rgba(255,255,255,.04)'}">${t}</div>`).join('')}</div>` +
    col(row(T('Whom full auto calls', 15, TXT, 'font-weight:600') + sp + bt('Close')) + line('First', pick(['New ones', 'Strongest', 'Farthest'], 0)) + line('Not weaker than', step('−16 dB')) + line('Worked before', pick(['Skip on this band', 'Skip', 'Call'], 0)) + line('Only from', pick(['All', 'NA', 'EU', 'AS', 'SA', 'OC', 'AF'], 0)) + line('Give up after', step('4 calls'), 'then leaves that station alone for 30 min') + line('Never call', bt('2 stations ▸')), 'flex:1;gap:2px') + '</div>')),
  // full auto from the bottom row, the rest behind the gear
  FA5: () => P(back(autoTag, 'next: KH6ABC VE7XYZ CN89', bt('Full auto ▴', 'red')) + box(200, 176, 430, 156, col(row(T('Full auto', 16, TXT, 'font-weight:600') + sp + T('stops at 21:02', 12.5, AMB) + bt('⚙ More')) + pick(['Off', 'Call CQ', 'Hunt', 'Both'], 3) + row(T('Call first', 13, DIM) + pick(['New', 'Strongest', 'Farthest'], 0))), 'border-color:rgba(255,155,155,.5)')),
  // full auto as a screen of its own: what it is doing, who is next
  FA6: () => P(abs(0, 0, W, HH, '', '', 'background:#070c18') + top(autoTag) + abs(X0 + 4, 48, 250, 256, col(H('FULL AUTO') + col(['Off', 'Call CQ', 'Hunt', 'Both'].map((t, i) => bt(t, i === 3 ? 'grn' : '', 'width:100%', 34)).join(''), 'gap:5px') + line('Not weaker than', step('−16', 34)))) +
    abs(X0 + 272, 48, 236, 256, col(H('NOW') + T('KH6ABC', 26, '#fff', 'font-weight:700') + T('BL11 · 4350 km · −14 dB', 13, GT) + T('call 2 of 4', 13, AMB) + H('DONE SINCE 19:48') + ['VK3XYZ  +02 / −09', 'JA1XYZ  −07 / −13', 'K1ABC  −12 / −10'].map(t => T('✓ ' + t, 14, TXT)).join(''))) +
    abs(X0 + 526, 48, 256, 256, col(H('NEXT, NEW ONES FIRST') + [['ZL1ABC', 'new square', -20, 1], ['DL2ABC', 'new square', -13], ['W7XYZ', '', -3], ['N4ABC', '', -9]].map(([c, w, d, weak]) => `<div class="row" style="height:36px;gap:8px;padding:0 10px;border-radius:9px;background:rgba(62,224,122,${weak ? .04 : .13})">${T(c, 15, weak ? DIM : CQ, 'font-weight:600;flex:1')}${T(weak ? 'too weak' : w, 11.5, weak ? DIM : AMB)}${T('−' + -d, 13.5, weak ? DIM : TXT)}</div>`).join('') + T('tap one to put it first', 11.5, DIM))) +
    strip('▲ KH6ABC VE7XYZ CN89', 1) + bar(buttons(AB)) + hole),
});
})();
