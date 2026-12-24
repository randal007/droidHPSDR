// The JS8 screen again (Randal, 2026-12-24: "6 UI options for JS8, is there a better way to lay it out"). J1-J6, pictures only.
// Everything the app has now is in each: frequency, speed, clock, waterfall, who's there, messages, typing, CQ, HB, Auto, Stop, the rest in "...".
// js8-pictures.sh OUTDIR
'use strict';
(() => {
const W = 832, HH = 384, X0 = 40;                                        // left of X0: the camera
const G = '#22c98a', GT = '#7befc4', ACC = '#3fd0ff', RED = '#ff9b9b', AMB = '#ffb341', CQ = '#6df0a0', DIM = '#93a0b8', TXT = '#e9eef7';
const hole = abs(10, 184, 16, 16, '', '', 'border-radius:50%;background:#000;box-shadow:0 0 0 1.5px #333;z-index:9');
const T = (t, s = 13, c = TXT, st = '') => `<span style="font-size:${s}px;color:${c};white-space:nowrap;${st}">${t}</span>`;
const bt = (t, k = '', st = '', h = 38) => { const [c, b, f] = { cq: [ACC, '#2b5f85', '#0c1d2e'], go: ['#04150e', G, G], red: ['#ff9b9b', '#8a3a44', '#241018'], on: [GT, '#1d6b52', '#0e3b31'] }[k] || [TXT, '#28344a', '#0f1624'];
  return `<div style="height:${h}px;padding:0 13px;border-radius:12px;display:flex;align-items:center;justify-content:center;font-size:13.5px;font-weight:600;color:${c};border:1px solid ${b};background:${f};white-space:nowrap;text-shadow:none;${st}">${t}</div>`; };
const tile = `<div style="width:28px;height:28px;flex:none;border-radius:8px;display:flex;align-items:center;justify-content:center;background:linear-gradient(135deg,#22c98a,#0a7a5e);font-size:9.5px;font-weight:700;color:#fff">JS8</div>`;
const tag = (t, c = TXT) => `<div style="height:26px;padding:0 10px;border-radius:8px;display:flex;align-items:center;font-size:13px;font-weight:600;color:${c};background:${c === ACC ? 'rgba(63,208,255,.15)' : c === G ? 'rgba(34,201,138,.16)' : 'rgba(255,255,255,.08)'};white-space:nowrap">${t}</div>`;
const clock = `<div style="width:56px;height:7px;border-radius:4px;background:rgba(255,255,255,.1);overflow:hidden"><div style="width:58%;height:100%;background:${G}"></div></div>${T('19:42:09', 13.5, TXT, 'font-weight:500')}`;
const top = (right = '', bg = 'rgba(8,12,22,.97)') => abs(0, 0, W, 42, `<div class="row" style="height:100%;padding:0 12px 0 ${X0}px;gap:9px">${T('‹', 26, DIM)}${tile}${tag('20 m · 14.078', ACC)}${tag('Normal · 1500 Hz')}<div style="flex:1"></div>${right}${clock}</div>`, '', `background:${bg}`);

// call, dB here, km, hears you (dB there), audio Hz, minutes ago, unread, what it said last, kind
const S = [
  ['W9XYZ', -11, 2590, -8, 1190, 'now', 2, 'GOOD COPY, NAME IS BOB IN MADISON WI', 'me'],
  ['K1ABC', -3, 4010, null, 1442, '1 m', 0, 'CQ CQ CQ FN42', 'cq'],
  ['KD9ABC', -18, 2780, -14, 1770, '2 m', 0, 'HEARTBEAT EN61', ''],
  ['JA1XYZ', -7, 7560, null, 905, '3 m', 0, 'CQ DX PM95', 'cq'],
  ['VK3XYZ', 2, 12350, null, 640, '4 m', 0, 'KH6ABC SNR +02', ''],
  ['N4ABC', -15, 3700, -17, 2215, '5 m', 0, '@ALLCALL QSL?', ''],
  ['DL2ABC', -21, 7980, null, 2560, '7 m', 0, 'HEARTBEAT JO62', ''],
  ['KH6ABC', -6, 4350, null, 2010, '9 m', 0, 'VK3XYZ TNX 73', ''],
  ['VE3ABC', -9, 3350, -11, 380, '12 m', 0, 'HEARTBEAT FN03', ''],
];
const db = v => (v > 0 ? '+' : v < 0 ? '−' : '') + Math.abs(v);
const km = v => String(v).replace(/(\d)(\d{3})$/, '$1 $2') + ' km';
const sc = v => v >= -8 ? '#6df0a0' : v >= -15 ? '#ffe07a' : '#ffa26b';
const M = [   // utc, dB, Hz, text, kind
  ['19:38', -15, 2215, 'N4ABC: @ALLCALL QSL?', ''], ['19:39', 2, 640, 'VK3XYZ: KH6ABC SNR +02', ''], ['19:40', -7, 905, 'JA1XYZ: @ALLCALL CQ DX PM95', 'cq'],
  ['19:40', 0, 1500, 'W9XYZ DE VE7XYZ, YOU ARE −11 HERE', 'tx'], ['19:41', -3, 1442, 'K1ABC: @ALLCALL CQ CQ CQ FN42', 'cq'], ['19:41', -11, 1190, 'W9XYZ: VE7XYZ GOOD COPY, NAME IS BOB IN MADISON WI', 'me'] ];
const KC = { me: RED, cq: CQ, tx: AMB, '': TXT }, KB = { me: 'rgba(255,77,77,.20)', cq: 'rgba(62,224,122,.10)', tx: 'rgba(255,179,65,.13)', '': 'transparent' };
const msgs = (l, o = {}) => l.map(m => `<div class="row" style="gap:9px;min-height:${o.h || 27}px;padding:3px 9px;border-radius:7px;background:${o.words ? `linear-gradient(${KB[m[4]]},${KB[m[4]]}),rgba(5,9,17,.74)` : o.solid && m[4] ? `linear-gradient(${KB[m[4]]},${KB[m[4]]}),rgba(5,9,17,.45)` : KB[m[4]]};margin-top:1px">${T(m[0], 12, DIM)}${o.short ? '' : T(m[4] === 'tx' ? 'TX' : db(m[1]), 12.5, m[4] === 'tx' ? AMB : sc(m[1]), 'width:26px;text-align:right') + T(m[2], 12.5, DIM, 'width:32px;text-align:right')}<span style="font-size:${o.fs || 14.5}px;font-weight:500;color:${KC[m[4]]};line-height:1.25">${m[3]}</span></div>`).join('');
const type = (t, w = '') => `<div style="flex:1;height:38px;border-radius:19px;background:rgba(255,255,255,.07);display:flex;align-items:center;padding:0 16px;${w}">${T(t, 13.5, DIM)}</div>`;
const seg = (l, on) => `<div class="row" style="height:38px;border-radius:12px;background:#151c2a;padding:3px;gap:2px">${l.map((t, i) => `<div style="height:32px;padding:0 13px;border-radius:9px;display:flex;align-items:center;${i === on ? 'background:rgba(63,208,255,.2)' : ''}">${T(t, 13, i === on ? ACC : DIM, 'font-weight:600')}</div>`).join('')}</div>`;
const bar = (inner, h = 46, y = HH - h, bg = '#080c16') => abs(0, y, W, h, `<div class="row" style="height:100%;gap:7px;padding:0 10px 0 ${X0}px">${inner}</div>`, '', `background:${bg}`);
const sp = '<div style="flex:1"></div>';

function rnd(seed) { let s = seed >>> 0; return () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296); }
const PAL = ['#04103e', '#071a6e', '#0d2f9e', '#1747c8', '#1fa84a', '#cfd52a', '#f2862a', '#ff2d24'].map(h => [1, 3, 5].map(i => parseInt(h.substr(i, 2), 16)));
const lut = v => { v = Math.max(0, Math.min(.999, v)) * (PAL.length - 1); const i = Math.floor(v), f = v - i; return [0, 1, 2].map(j => PAL[i][j] + (PAL[i + 1][j] - PAL[i][j]) * f); };
// the waterfall: JS8's 8 tones, 50 Hz wide, the decoder's brackets; o.vert: the frequency goes up, time to the left; o.names: the calls on it
const wfall = (o = {}) => cvs => {
  const d = window.devicePixelRatio || 1, w = cvs.clientWidth, h = cvs.clientHeight, W2 = cvs.width = Math.round(w * d), H2 = cvs.height = Math.round(h * d);
  const c = cvs.getContext('2d'), img = c.createImageData(W2, H2), R = rnd(5), g = new Float32Array(W2 * H2), f0 = 200, f1 = 2800, v = !!o.vert, F = v ? H2 : W2, N = v ? W2 : H2, secs = o.secs || 40;
  for (let i = 0; i < g.length; i++) g[i] = .08 + R() * (o.long ? .24 : .17);
  // o.long: a few minutes of them, each station on and off by 15 s slots
  const live = (j, t) => { const n = Math.floor((t + 3) / 15); return j === 0 ? n % 5 < 3 : ((n * 7 + j * 5 + ((n * n * (j + 3)) % 11)) % 9) < 3 + j % 2; };
  S.forEach((s, j) => { const Q = rnd(90 + j * 17), a = Math.max(.12, (s[1] + 27) / 30), from = [0, 6, 3, 0, 19, 11, 2, 24, 14][j], to = [secs, secs, 18, 27, secs, secs, 17, secs, 29][j];
    for (let t = o.long ? 0 : from; t < (o.long ? secs : to); t += .16) { if (o.long && !live(j, t)) continue; if ((t + 3) % 15 < 2.4) continue; const u = Math.round((s[4] + Math.floor(Q() * 8) * 6.25 - f0) / (f1 - f0) * F), n0 = Math.round(t / secs * N), n1 = Math.round((t + .16) / secs * N) + (o.long ? 3 : 1);
      for (let n = n0; n < n1 && n < N; n++) for (let e = o.long ? -5 : -2; e <= (o.long ? 5 : 2); e++) { const uu = u + e; if (uu < 0 || uu >= F) continue; const i = v ? (H2 - 1 - uu) * W2 + W2 - 1 - n : n * W2 + uu; g[i] = Math.max(g[i], .22 + a * (Math.abs(e) > (o.long ? 3 : 1) ? .42 : .72)); } } });
  for (let i = 0; i < g.length; i++) { const p = lut(g[i]); img.data.set([p[0], p[1], p[2], 255], i * 4); }
  c.putImageData(img, 0, 0); c.scale(d, d);
  const x = f => (f - f0) / (f1 - f0) * (v ? h : w), hz = 50 / (f1 - f0) * (v ? h : w);
  c.font = '500 10px Roboto'; c.fillStyle = 'rgba(225,235,248,.8)';
  for (let f = 500; f < f1; f += 500) v ? c.fillText(f, 4, h - x(f) - 3) : c.fillText(f, x(f) + 3, 11);
  S.forEach((s, j) => { const col = ['#ffd600', '#ffd600', '#fff', '#ffd600', '#ffd600', '#00e6ff', '#008ca0', '#ffd600', '#00e6ff'][j], at = [.30, .52, .28, .30, .55, .42, .3, .72, .5][j]; c.fillStyle = col;
    if (o.long) { for (let n = 0; n * 15 - 3 < secs; n++) if (live(j, n * 15)) { const X = x(s[4]), Y = (n * 15 + 1) / secs * h; c.fillRect(X, Y, 1.7, 9); c.fillRect(X + hz, Y, 1.7, 9); c.fillRect(X, Y + 3.6, hz, 1.7); } return; }
    if (v) { const X = w - at * w, Y = h - x(s[4]); c.fillRect(X, Y - hz, 9, 1.7); c.fillRect(X, Y, 9, 1.7); c.fillRect(X + 3.6, Y - hz, 1.7, hz); }
    else { const X = x(s[4]), Y = o.names ? h - 13 - at * 20 : at * h; c.fillRect(X, Y, 1.7, 9); c.fillRect(X + hz, Y, 1.7, 9); c.fillRect(X, Y + 3.6, hz, 1.7); } });
  c.strokeStyle = '#ff4d4d'; c.lineWidth = 2; v ? c.strokeRect(1, h - x(1500) - hz, w - 2, hz) : c.strokeRect(x(1500), 1, hz, (o.txTo || h) - 2);
  if (o.names) { const ends = []; c.textBaseline = 'middle';
    [...S].sort((a, b) => a[4] - b[4]).forEach(s => { const X = x(s[4]) - 3, k = KC[s[8]]; c.font = '600 14px Roboto'; const a = c.measureText(s[0]).width; c.font = '500 12px Roboto'; const t = `${db(s[1])} · ${km(s[2])}`, tw = Math.max(a, c.measureText(t).width) + 14;
      const X1 = Math.min(X, w - tw - 4); let r = 0; while ((ends[r] ?? -99) > X1 - 4) r++; ends[r] = X1 + tw; const Y = 18 + r * 41;
      c.fillStyle = 'rgba(4,8,18,.84)'; c.beginPath(); c.roundRect(X1, Y, tw, 36, 8); c.fill(); c.strokeStyle = s[3] != null ? G : 'rgba(255,255,255,.22)'; c.lineWidth = s[3] != null ? 1.6 : 1; c.stroke();
      c.fillStyle = k; c.font = '600 14px Roboto'; c.fillText(s[0], X1 + 7, Y + 11); c.fillStyle = '#c3cee0'; c.font = '500 12px Roboto'; c.fillText(t, X1 + 7, Y + 26); }); }
};
const wf = (id, x, y, w, h, o) => [cv(id, x, y, w, h), ['#' + id, { custom: wfall(o) }]];
const page = parts => { let html = abs(0, 0, W, HH, '', '', 'background:#060a12'), canvases = []; for (const p of parts) if (Array.isArray(p)) { html += p[0]; canvases.push(p[1]); } else html += p; return { html: html + hole, canvases }; };
const dot = on => `<div style="width:8px;height:8px;flex:none;border-radius:50%;background:${on ? G : '#2a3854'}"></div>`;
const badge = n => n ? `<div style="background:${G};color:#04150e;border-radius:8px;padding:1px 6px;font-size:11px;font-weight:700;text-shadow:none">${n}</div>` : '';
const head = (cols, h = 20) => `<div class="row" style="height:${h}px;padding:0 9px;gap:7px">${cols.map(([t, w, a]) => T(t, 10, DIM, `letter-spacing:.6px;${w ? `width:${w}px;` : 'flex:1;'}text-align:${a || 'left'}`)).join('')}</div>`;

// the world map (maps/full.png, 788 x 268), a piece of it w x h px starting at u, v, z times as big
const map = (x, y, w, h, z, u, v, o = {}) => { const P = FT8MAP.full, H = P.home, at = c => [(P.st[c][0] - u) * z, (P.st[c][1] - v) * z], me = [(H[0] - u) * z, (H[1] - v) * z];
  let lines = '', marks = '';
  S.forEach((s, i) => { if (!P.st[s[0]]) return; const [a, b] = at(s[0]); if (a < 0 || a > w || b < 0 || b > h) return; const c = s[3] != null ? G : s[8] === 'cq' ? CQ : ACC;
    lines += `<path d="M${me[0]} ${me[1]}Q${(a + me[0]) / 2} ${(b + me[1]) / 2 - 26} ${a} ${b}" fill="none" stroke="${c}" stroke-opacity="${s[3] != null ? .9 : .35}" stroke-width="${i ? 1.3 : 2.4}"/>`;
    marks += `<circle cx="${a}" cy="${b}" r="${i ? 4 : 6}" fill="${c}"/>`; if (o.names !== false) { const dy = o.dy?.[s[0]] ?? 4, dx = o.dx?.[s[0]] ?? 9; marks += `<text x="${a + dx}" y="${b + dy}" font-size="12.5" font-weight="600" fill="${TXT}" stroke="#101319" stroke-width="3" paint-order="stroke">${s[0]} ${db(s[1])}</text>`; } });
  return abs(x, y, w, h, `<div style="position:absolute;left:${-u * z}px;top:${-v * z}px;width:${788 * z}px;height:${268 * z}px;background:url(maps/full.png) 0 0/100% 100%"></div><svg style="position:absolute;left:0;top:0" width="${w}" height="${h}">${lines}<circle cx="${me[0]}" cy="${me[1]}" r="6" fill="${AMB}"/>${marks}</svg>`, '', 'overflow:hidden;background:#222227'); };

const DARK = 'rgba(5,9,17,.74)';
const j1 = (see, words) => { const sh = see ? 'text-shadow:0 1px 2px #000,0 0 4px rgba(0,0,0,.9)' : ''; return page([top(tag('heartbeat 4:12', G)), see ? wf('w', X0, 42, W - X0, HH - 42, { long: 1, secs: 165 }) : wf('w', X0, 42, W - X0, 50, {}),
    see && !words ? abs(X0, 92, W - X0, HH - 92, '', '', `background:rgba(6,10,18,${1 - see})`) : '',
    abs(X0, 92, 342, 246, head([['STATION', 0], ['SIGNAL', 48, 'right'], ['DISTANCE', 72, 'right'], ['HEARS YOU', 62, 'right'], ['', 34, 'right']]) + S.slice(0, 7).map((s, i) => `<div class="row" style="height:32px;padding:0 9px;gap:7px;border-radius:8px;${words ? 'margin-bottom:1px;height:31px;' : ''}background:${i ? (words ? DARK : 'transparent') : see ? 'rgba(14,59,49,.85)' : '#0e3b31'}">
      <div class="row" style="flex:1;gap:7px">${T(s[0], 15, TXT, 'font-weight:600')}${badge(s[6])}</div>${T(db(s[1]), 15, sc(s[1]), 'width:48px;text-align:right;font-weight:600')}${T(km(s[2]), 14, TXT, 'width:72px;text-align:right')}${T(s[3] != null ? db(s[3]) : '·', 15, s[3] != null ? GT : '#45526b', 'width:62px;text-align:right;font-weight:600')}${T(s[5], 12, DIM, 'width:34px;text-align:right')}</div>`).join(''), '', `${see ? '' : 'background:#070b14;'}border-right:1px solid rgba(255,255,255,${see ? .16 : .08});${sh}`),
    abs(X0 + 346, 94, W - X0 - 350, 200, `<div class="col" style="height:100%;justify-content:flex-end">${msgs(M.slice(1), { solid: see, words })}</div>`, '', sh),
    abs(X0 + 350, 297, W - X0 - 360, 40, `<div class="row" style="gap:7px">${type('to W9XYZ', see ? 'background:rgba(16,22,34,.86)' : '')}${bt('Send', 'go')}</div>`),
    bar(bt('CQ', 'cq') + bt('HB', 'cq') + bt('Auto', 'on') + bt('Stop', 'red') + bt('Saved') + bt('Inbox') + bt('•••') + sp + seg(['Chat', 'Map', 'Split'], 0) + bt('Band'), 46, HH - 46, see ? 'transparent' : '#080c16')]); };

Object.assign(LAYOUTS, {
  // today's, with a real table for the stations; J1a-J1f: the waterfall behind it all, see-through (Randal's pick, 2026-12-24)
  J1: () => j1(0),
  J1a: () => j1(.15), J1b: () => j1(.30), J1c: () => j1(.45), J1d: () => j1(.60), J1e: () => j1(.75), J1f: () => j1(.75, true),

  // JS8Call's own three parts
  J2: () => page([top(tag('Auto on', G)), 
    abs(X0, 42, 206, 210, head([['HZ', 36, 'right'], ['ON THE BAND', 0]]) + [...S].sort((a, b) => a[4] - b[4]).slice(0, 7).map(s => `<div class="row" style="height:27px;gap:8px;padding:0 9px;border-radius:6px;background:${KB[s[8]]}">${T(s[4], 13, ACC, 'width:36px;text-align:right')}<span style="font-size:13px;color:${KC[s[8]]};overflow:hidden;white-space:nowrap;text-overflow:ellipsis">${s[0]}: ${s[7]}</span></div>`).join(''), '', 'background:#080d17;border-right:1px solid rgba(255,255,255,.08);overflow:hidden'),
    abs(X0 + 210, 44, 336, 166, `<div class="col" style="height:100%;justify-content:flex-end">${msgs(M.slice(2), { short: 1, fs: 14.5 })}</div>`),
    abs(X0 + 212, 212, 334, 40, `<div class="row" style="gap:6px">${type('to W9XYZ')}${bt('Send', 'go')}</div>`),
    abs(X0 + 550, 42, W - X0 - 550, 210, head([['STATION', 0], ['SIG', 32, 'right'], ['DIST', 70, 'right'], ['YOU', 32, 'right']]) + S.slice(0, 7).map((s, i) => `<div class="row" style="height:27px;gap:7px;padding:0 9px;border-radius:6px;background:${i ? '' : '#0e3b31'}">${T(s[0], 14, TXT, 'flex:1;font-weight:600')}${T(db(s[1]), 14, sc(s[1]), 'width:32px;text-align:right;font-weight:600')}${T(km(s[2]), 13, TXT, 'width:70px;text-align:right')}${T(s[3] != null ? db(s[3]) : '', 14, GT, 'width:32px;text-align:right;font-weight:600')}</div>`).join(''), '', 'background:#080d17;border-left:1px solid rgba(255,255,255,.08)'),
    wf('w', X0, 254, W - X0, 84, { secs: 48 }),
    bar(bt('CQ', 'cq') + bt('HB', 'cq') + bt('Auto', 'on') + bt('Stop', 'red') + bt('Saved') + bt('Inbox') + bt('APRS') + bt('•••') + sp + bt('Map') + bt('Band'))]),

  // a messenger: big words, one talk at a time
  J3: () => page([top(), 
    abs(X0, 42, 226, 342, S.slice(0, 6).map((s, i) => `<div class="row" style="height:55px;gap:10px;padding:0 11px;border-radius:12px;margin:1px 4px;background:${i ? '' : '#0e3b31'}">
      <div style="width:38px;height:38px;flex:none;border-radius:50%;background:${s[3] != null ? '#0f5f48' : '#1b2538'};display:flex;align-items:center;justify-content:center;border:2px solid ${sc(s[1])}">${T(db(s[1]), 13.5, TXT, 'font-weight:700')}</div>
      <div class="col" style="flex:1;gap:2px;min-width:0"><div class="row" style="justify-content:space-between">${T(s[0], 15.5, TXT, 'font-weight:600')}${s[6] ? badge(s[6]) : T(s[5], 12, DIM)}</div>${T(km(s[2]) + (s[3] != null ? ' · hears you' : ''), 13, s[3] != null ? GT : '#c3cee0')}</div></div>`).join(''), '', 'background:#070b14;border-right:1px solid rgba(255,255,255,.08);padding-top:3px;overflow:hidden'),
    abs(X0 + 228, 42, 448, 44, `<div class="row" style="height:100%;gap:10px;padding:0 14px">${T('W9XYZ', 18, TXT, 'font-weight:600')}${T('Madison, USA · 2 590 km', 13.5, '#c3cee0')}${sp}${bt('SNR?', '', '', 32)}${bt('Log', '', '', 32)}${bt('•••', '', '', 32)}</div>`, '', 'background:#0a101c'),
    abs(X0 + 228, 88, 448, 248, `<div class="col" style="height:100%;justify-content:flex-end;gap:8px;padding:0 14px">${[['W9XYZ', 'HELLO FROM WISCONSIN, HOW COPY?', '19:39 · −11', 0], ['', 'YOU ARE −11 HERE IN CN89, NAME?', '19:40 · sent', 1], ['W9XYZ', 'GOOD COPY, NAME IS BOB IN MADISON WI', '19:41 · −11', 0]].map(([, t, n, me]) => `<div style="align-self:${me ? 'flex-end' : 'flex-start'};max-width:350px;border-radius:16px;padding:9px 14px;background:${me ? '#0e3b31' : '#1b202b'}"><div style="font-size:16.5px;font-weight:500;line-height:1.3">${t}</div><div style="font-size:11.5px;color:${DIM};margin-top:3px;text-align:right">${n}</div></div>`).join('')}</div>`),
    abs(X0 + 228, 338, 448, 46, `<div class="row" style="height:100%;gap:7px;padding:0 10px">${bt('+')}${type('message to W9XYZ')}${bt('Send', 'go')}</div>`, '', 'background:#0a101c'),
    wf('w', 718, 42, 114, 210, { vert: 1, secs: 30 }),
    abs(718, 254, 114, 130, `<div class="col" style="gap:5px;padding:2px 6px"><div class="row" style="gap:5px">${bt('CQ', 'cq', 'flex:1;padding:0')}${bt('HB', 'cq', 'flex:1;padding:0')}</div><div class="row" style="gap:5px">${bt('Auto', 'on', 'flex:1;padding:0')}${bt('Map', '', 'flex:1;padding:0')}</div>${bt('Stop', 'red', '', 34)}</div>`)]),

  // the waterfall is the screen
  J4: () => page([top(), wf('w', X0, 42, W - X0, 204, { names: 1, secs: 60 }),
    abs(X0, 246, W - X0, 92, `<div class="col" style="height:100%;justify-content:center">${msgs(M.slice(3), { h: 28, fs: 15 })}</div>`, '', 'background:#080d17;border-top:1px solid rgba(255,255,255,.12)'),
    bar(bt('CQ', 'cq') + bt('HB', 'cq') + bt('Auto', 'on') + bt('Stop', 'red') + type('to W9XYZ') + bt('Send', 'go') + bt('List') + bt('Map') + bt('•••'))]),

  // the map is the screen
  J5: () => page([map(0, 0, 524, HH, 1.95, 195, 0, { dy: { K1ABC: 16, KD9ABC: 21, VE3ABC: -9, W9XYZ: -11, N4ABC: 24 }, dx: { W9XYZ: -70, VE3ABC: 2, N4ABC: -2, KD9ABC: -92 } }), top('', 'rgba(8,12,22,.72)'),
    abs(X0, 338, 480, 46, `<div class="row" style="height:100%;gap:7px">${bt('CQ', 'cq', 'background:#0b1b2b')}${bt('HB', 'cq', 'background:#0b1b2b')}${bt('Auto', 'on')}${bt('Stop', 'red', 'background:#241018')}${bt('List')}${bt('Inbox')}${bt('•••')}</div>`),
    abs(524, 42, 308, 342, '', '', 'background:#080d17;border-left:1px solid rgba(255,255,255,.12)'), wf('w', 525, 42, 307, 44, {}),
    abs(525, 86, 307, 58, `<div class="col" style="height:100%;justify-content:center;gap:3px;padding:0 13px"><div class="row" style="gap:9px">${T('W9XYZ', 18, TXT, 'font-weight:600')}${T('2 590 km · 97°', 14, '#c3cee0')}${sp}${bt('All', '', '', 26)}</div>${T(`you hear <b style="color:${sc(-11)}">−11</b> · hears you <b style="color:${GT}">−8</b>`, 13.5, '#c3cee0')}</div>`, '', 'background:#0e2a25'),
    abs(525, 146, 307, 190, `<div class="col" style="height:100%;justify-content:flex-end;gap:6px;padding:0 10px">${[['HELLO FROM WISCONSIN, HOW COPY?', 0], ['YOU ARE −11 HERE, NAME?', 1], ['GOOD COPY, NAME IS BOB IN MADISON WI', 0]].map(([t, me]) => `<div style="align-self:${me ? 'flex-end' : 'flex-start'};max-width:260px;border-radius:14px;padding:7px 12px;font-size:15px;font-weight:500;line-height:1.25;background:${me ? '#0e3b31' : '#1b202b'}">${t}</div>`).join('')}</div>`),
    abs(525, 338, 307, 46, `<div class="row" style="height:100%;gap:6px;padding:0 9px">${type('to W9XYZ')}${bt('Send', 'go')}</div>`)]),

  // a card for each station
  J6: () => page([top(`<div class="row" style="gap:5px">${['All 9', 'CQ 2', 'Hears me 4'].map((t, i) => bt(t, i ? '' : 'on', 'font-size:12.5px;padding:0 10px', 28)).join('')}</div>`), wf('w', X0, 42, W - X0, 40, {}),
    ...S.slice(0, 8).map((s, i) => abs(X0 + 2 + (i % 4) * 197, 87 + Math.floor(i / 4) * 102, 191, 97, `<div class="col" style="height:100%;padding:8px 11px;gap:3px"><div class="row" style="gap:7px">${T(s[0], 17, TXT, 'font-weight:700')}${badge(s[6])}${sp}${T(db(s[1]), 19, sc(s[1]), 'font-weight:700')}</div>
      <div class="row" style="justify-content:space-between">${T(km(s[2]), 14, '#c3cee0')}${s[3] != null ? T('hears you ' + db(s[3]), 12.5, GT, 'font-weight:600') : T(s[5], 12.5, DIM)}</div><div style="font-size:13px;line-height:1.25;color:${KC[s[8]]};overflow:hidden;display:-webkit-box;-webkit-line-clamp:2;-webkit-box-orient:vertical">${s[7]}</div></div>`, '', `border-radius:12px;background:${s[8] === 'me' ? '#2a1620' : s[8] === 'cq' ? '#0e241c' : '#101725'};border:1px solid ${s[8] === 'me' ? '#8a3a44' : s[3] != null ? '#1d6b52' : 'rgba(255,255,255,.10)'}`)),
    abs(X0, 292, W - X0, 44, `<div class="row" style="height:100%;gap:7px;padding:0 10px 0 2px">${type('tap a card to talk to that station, or type to everybody')}${bt('Send', 'go')}</div>`),
    bar(bt('CQ', 'cq') + bt('HB', 'cq') + bt('Auto', 'on') + bt('Stop', 'red') + bt('Saved') + bt('Inbox') + bt('•••') + sp + seg(['Cards', 'Messages', 'Map'], 0) + bt('Band'))]),
});
})();
