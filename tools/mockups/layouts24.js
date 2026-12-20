// The FT8 screen, round 1 (Randal, 2026-12-20): the decoder works on the air (docs/APPS-PLAN.md); ten different
// screens for it. F1-F10. Pictures only. Transmit (step 2) is drawn so each layout has room for it.
// The camera hole (landscape, camera left: x 0-37 dp, y 181-203 dp) is drawn so nothing lands on it.
// shoot.sh OUT F1 F2 ...
'use strict';
(() => {
const W = 832, HH = 384;
const at = (x, y, inner, st = '') => `<div class="a" style="left:${x}px;top:${y}px;${st}">${inner}</div>`;
const hole = () => at(10, 184, '', 'width:16px;height:16px;border-radius:50%;background:#000;box-shadow:0 0 0 1.5px #333;z-index:9');
// the caption goes under the picture (ft8-captions.sh), not on it
const cap = () => '';
// the station sending a message: the last call after CQ, else the second word
const isCall = x => /^[A-Z0-9]{1,3}\d[A-Z0-9]{0,3}[A-Z]$/.test(x) && !/^[A-R]{2}\d\d$/.test(x);
const callOf = t => { const w = t.split(' '); if (w[0] === 'CQ') { const c = w.slice(1).filter(isCall); return c[c.length - 1] || ''; } return isCall(w[1] || '') ? w[1] : ''; };
const ACC = '#3fd0ff', GRN = '#6df0a0', RED = '#ff9b9b', AMB = '#ffb341';
const g = d => `<svg width="62%" height="62%" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`;
const ft8tile = (s = 30, r = 9) => `<div style="width:${s}px;height:${s}px;flex:none;border-radius:${r}px;display:flex;align-items:center;justify-content:center;background:linear-gradient(150deg,#1fa2ff,#1152c4);box-shadow:0 3px 10px rgba(0,0,0,.45),inset 0 1px 0 rgba(255,255,255,.25)">${g(`<text x="12" y="16" font-size="11" font-weight="700" fill="#fff" stroke="none" text-anchor="middle" font-family="Roboto">FT8</text>`)}</div>`;
const back = `<span style="color:#8b97ad;display:flex"><svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 5l-7 7 7 7"/></svg></span>`;
const bt = (t, st = '', w = 0, h = 40) => `<div style="height:${h}px;${w ? `width:${w}px;flex:none` : 'flex:1'};border-radius:12px;display:flex;align-items:center;justify-content:center;font-size:13px;font-weight:500;background:rgba(255,255,255,.08);white-space:nowrap;${st}">${t}</div>`;
const BACC = 'background:rgba(63,208,255,.22);color:#3fd0ff', BRED = 'background:rgba(255,77,77,.16);color:#ff8080;box-shadow:inset 0 0 0 1px rgba(255,77,77,.55)';
const BGRN = 'background:rgba(62,224,122,.2);color:#6df0a0';
// the slot clock: how far into this 15 s slot, the UTC time
const slotBar = (p = 0.62, w = 90) => `<div style="width:${w}px;height:7px;border-radius:4px;background:rgba(255,255,255,.1);overflow:hidden"><div style="width:${p * 100}%;height:100%;background:${ACC}"></div></div>`;
const top = (right, left = '') => abs(0, 0, W, 44, `<div class="row" style="height:100%;padding:0 12px 0 44px;gap:10px">${back}${ft8tile(28, 8)}
  <span style="font-size:15.5px;font-weight:600">FT8</span>${left || `<span class="tag acc" style="height:24px;font-size:12px;padding:0 9px">20 m · 14.074</span>`}<div style="flex:1"></div>${right}</div>`, '', 'background:rgba(8,12,22,.97);border-bottom:1px solid rgba(255,255,255,.09)');
const clock = (p = 0.62) => `<span class="dim" style="font-size:11.5px">decoded <b style="color:#e9eef7">27</b> · 1.9 s</span>${slotBar(p)}<span style="font-size:13px;font-weight:500">19:42:09</span>`;

// one slot as heard: snr, dt, audio Hz, message, where, km, kind (cq / me / new / '' / old = worked before)
const S = [
  [-3, 0.2, 1442, 'CQ K1ABC FN42', 'USA', 4010, 'cq'],
  [-11, 0.3, 1525, 'VE7NHW W9XYZ EN52', 'USA', 2590, 'me'],
  [-7, 0.1, 905, 'CQ DX JA1XYZ PM95', 'Japan', 7560, 'cq'],
  [-15, 0.2, 2215, 'DL2ABC N4ABC R-12', 'USA', 3700, ''],
  [2, 0.2, 640, 'CQ VK3XYZ QF22', 'Australia', 12350, 'new'],
  [-18, 0.4, 1770, 'EA5XYZ KD9ABC R-14', 'USA', 2780, ''],
  [-9, 0.1, 1210, 'W5ABC K0XYZ EN34', 'USA', 2200, 'old'],
  [-21, 0.5, 2560, 'CQ ZL2ABC RF80', 'New Zealand', 11500, 'cq'],
  [-12, 0.2, 380, 'KB2XYZ VE3ABC -09', 'Canada', 3350, ''],
  [-6, 0.0, 2010, 'CQ POTA KH6ABC BL11', 'Hawaii', 4350, 'cq'],
  [-16, 0.3, 1085, 'PY2XYZ AA4ABC RR73', 'USA', 3500, ''],
  [-19, 0.2, 2745, 'CQ LU1ABC GF05', 'Argentina', 11200, 'new'],
  [-14, 0.6, 1640, 'G4ABC W8XYZ 73', 'USA', 3150, ''],
  [-8, 0.2, 470, 'CQ XE1ABC EK09', 'Mexico', 3550, 'cq'],
  [-22, 0.3, 2380, 'F5XYZ KC1ABC FN31', 'USA', 3980, ''],
  [-13, 0.1, 1330, 'CQ KL7XYZ BP51', 'Alaska', 2350, 'cq'],
  [-17, 0.2, 790, 'OH2XYZ N2ABC -15', 'USA', 3850, ''],
  [-10, 0.4, 1905, 'HL1ABC W6XYZ CM97', 'USA', 1150, 'old'],
];
const KIND = { cq: GRN, me: RED, new: '#ffd27a', old: '#6f7a90', '': '#e9eef7' };
const BG = { cq: 'rgba(62,224,122,.11)', me: 'rgba(255,77,77,.22)', new: 'rgba(255,210,122,.12)', old: '', '': '' };
const sn = v => (v > 0 ? '+' : v < 0 ? '−' : '') + Math.abs(v);
const km = v => v.toLocaleString('en').replace(/,/g, ' ') + ' km';
const msg = t => t.replace(/-(\d\d)/g, '−$1');
const tagFor = k => k === 'new' ? `<span style="font-size:9px;font-weight:700;color:#1d1300;background:#ffd27a;border-radius:5px;padding:1px 5px;margin-left:6px">NEW</span>` : k === 'old' ? `<span style="font-size:9px;color:#8b97ad;border:1px solid #4a5468;border-radius:5px;padding:0 4px;margin-left:6px">worked</span>` : '';
// a list row: compact (WSJT-X-like columns) or roomy
const row = (s, o = {}) => {
  const [snr, dt, hz, t, where, d, k] = s, h = o.h || 26, fs = o.fs || 13.5;
  return `<div class="row" style="height:${h}px;padding:0 9px;gap:9px;border-radius:7px;font-size:${fs}px;background:${o.see ? (BG[k] || 'rgba(5,8,16,.0)') : BG[k]}">
    <span class="dim" style="width:26px;text-align:right;font-size:${fs - 1.5}px">${sn(snr)}</span>${o.dt ? `<span class="dim" style="width:24px;text-align:right;font-size:${fs - 2}px">${dt.toFixed(1)}</span>` : ''}${o.hz ? `<span class="dim" style="width:34px;text-align:right;font-size:${fs - 2}px">${hz}</span>` : ''}
    <span style="flex:1;font-weight:500;white-space:nowrap;color:${KIND[k]}">${msg(t)}${o.tags ? tagFor(k) : ''}</span>${o.where ? `<span class="dim" style="font-size:${fs - 2.5}px;white-space:nowrap">${where}${o.km && k !== 'me' ? ' · ' + km(d) : k === 'me' ? ' · calling you' : ''}</span>` : ''}</div>`;
};
const div = t => `<div class="row" style="gap:8px;height:18px;padding:0 9px;color:#5d6880;font-size:10px;letter-spacing:.6px"><div style="flex:1;height:1px;background:rgba(255,255,255,.08)"></div>${t}<div style="flex:1;height:1px;background:rgba(255,255,255,.08)"></div></div>`;

// the FT8 waterfall: audio 0..3000 Hz across, time downwards (newest at the top); each signal 50 Hz wide (8 tones),
// 12.6 s of each 15 s slot. slots[0] is the slot now arriving (only `part` of it so far).
function rnd(seed) { let s = seed >>> 0; return () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296); }
const PAL = ['#04103e', '#071a6e', '#0d2f9e', '#1747c8', '#1fa84a', '#cfd52a', '#f2862a', '#ff2d24'].map(h => [1, 3, 5].map(i => parseInt(h.substr(i, 2), 16)));
const lut = v => { v = Math.max(0, Math.min(0.999, v)) * (PAL.length - 1); const i = Math.floor(v), f = v - i, a = PAL[i], b = PAL[i + 1]; return [0, 1, 2].map(j => a[j] + (b[j] - a[j]) * f); };
const SLOTS = [S, S.map(s => [s[0] - 2, s[1], (s[2] * 1.37 + 211) % 2800 + 150, '', '', 0, '']), S.map(s => [s[0] + 1, s[1], s[2] + 8, '', '', 0, '']), S.map(s => [s[0] - 1, s[1], (s[2] * 1.37 + 211) % 2800 + 150, '', '', 0, ''])];
function ft8wf(o = {}) {
  return cvs => {
    const dpr = window.devicePixelRatio || 1, w = cvs.clientWidth, h = cvs.clientHeight;
    cvs.width = Math.round(w * dpr); cvs.height = Math.round(h * dpr);
    const c = cvs.getContext('2d'), W2 = cvs.width, H2 = cvs.height, img = c.createImageData(W2, H2), R = rnd(7);
    const f0 = o.f0 || 100, f1 = o.f1 || 3000, secs = o.secs || 52, part = o.part ?? 0.62, vert = !o.horiz;
    const grid = new Float32Array(W2 * H2);
    for (let i = 0; i < grid.length; i++) grid[i] = 0.12 + R() * 0.16;
    // time t seconds ago at row y (vertical) or column x (horizontal)
    const pxPerS = (vert ? H2 : W2) / secs, pxPerHz = (vert ? W2 : H2) / (f1 - f0);
    const now = 15 * part;   // seconds into the slot now arriving
    SLOTS.forEach((sl, n) => sl.forEach((s, j) => {
      const amp = Math.max(0.05, Math.min(1, (s[0] + 26) / 30));
      const t0 = now + n * 15 - 0.5 - s[1];   // seconds ago this signal started
      const Rs = rnd(1000 + j * 31 + n * 7);
      for (let sym = 0; sym < 79; sym++) {
        const ta = t0 - sym * 0.16; if (ta < 0) continue;
        const tone = sym < 7 || (sym >= 36 && sym < 43) || sym >= 72 ? [3, 1, 4, 0, 6, 5, 2][sym % 7] : Math.floor(Rs() * 8);
        const fz = s[2] + tone * 6.25;
        for (let k = -1; k <= 1; k++) {
          const a = fz + k * 2.2 - f0; if (a < 0 || a > f1 - f0) continue;
          const u = Math.round(a * pxPerHz), v0 = Math.round(ta * pxPerS), v1 = Math.round((ta + 0.16) * pxPerS);
          for (let v = Math.max(0, v0 - (v1 - v0)); v < v1 && v < (vert ? H2 : W2); v++) for (let du = -1; du <= 1; du++) {
            const uu = u + du; if (uu < 0 || uu >= (vert ? W2 : H2)) continue;
            const idx = vert ? v * W2 + uu : (H2 - 1 - uu) * W2 + (W2 - 1 - v);
            grid[idx] = Math.max(grid[idx], 0.25 + amp * (k ? 0.45 : 0.75) * (0.85 + R() * 0.15));
          }
        }
      }
    }));
    for (let i = 0; i < grid.length; i++) { const p = lut(grid[i]); img.data.set([p[0], p[1], p[2], 255], i * 4); }
    c.putImageData(img, 0, 0);
    c.scale(dpr, dpr);
    // slot boundaries
    c.strokeStyle = 'rgba(255,255,255,.22)'; c.setLineDash([3, 4]); c.lineWidth = 1;
    for (let n = 0; n < 5; n++) { const t = now + n * 15; if (vert) { const y = t / secs * h; c.beginPath(); c.moveTo(0, y); c.lineTo(w, y); c.stroke(); } else { const x = w - t / secs * w; c.beginPath(); c.moveTo(x, 0); c.lineTo(x, h); c.stroke(); } }
    c.setLineDash([]);
    if (o.axis !== false) {
      c.font = '500 9.5px Roboto'; c.fillStyle = 'rgba(220,230,245,.75)';
      for (let f = 500; f < f1; f += 500) { if (vert) { const x = (f - f0) / (f1 - f0) * w; c.fillText(String(f), x + 2, 10); c.fillStyle = 'rgba(255,255,255,.25)'; c.fillRect(x, 0, 1, 4); c.fillStyle = 'rgba(220,230,245,.75)'; } else { const y = h - (f - f0) / (f1 - f0) * h; c.fillText(String(f), 3, y - 2); } }
    }
    // the TX / RX markers on the audio axis
    if (o.rx) { const x = (o.rx - f0) / (f1 - f0); c.fillStyle = 'rgba(63,208,255,.18)'; c.strokeStyle = ACC; c.lineWidth = 1.5;
      if (vert) { c.fillRect(x * w, 0, 50 / (f1 - f0) * w, h); c.strokeRect(x * w, 0, 50 / (f1 - f0) * w, h); } else { const y = h - x * h; c.fillRect(0, y - 50 / (f1 - f0) * h, w, 50 / (f1 - f0) * h); c.strokeRect(0, y - 50 / (f1 - f0) * h, w, 50 / (f1 - f0) * h); } }
    if (o.tx) { const x = (o.tx - f0) / (f1 - f0); c.strokeStyle = '#ff4d4d'; c.lineWidth = 2;
      if (vert) { c.strokeRect(x * w, 1, 50 / (f1 - f0) * w, h - 2); } else { const y = h - x * h; c.strokeRect(1, y - 50 / (f1 - f0) * h, w - 2, 50 / (f1 - f0) * h); } }
    // callsign labels on the newest slot's traces
    if (o.labels) {
      c.font = '600 11px Roboto'; c.textBaseline = 'middle';
      const ends = [];   // each label row's right end, so labels never overlap
      [...S].sort((a, b) => a[2] - b[2]).forEach(s => {
        const call = callOf(s[3]);
        if (!call) return;
        const x = (s[2] - f0) / (f1 - f0) * w, tw = c.measureText(call).width + 10, col = KIND[s[6]];
        let rw = 0; while ((ends[rw] ?? -99) > x - 3) rw++;
        ends[rw] = x + tw;
        const yy = 24 + rw * 19;
        c.fillStyle = 'rgba(4,7,14,.78)'; c.beginPath(); c.roundRect(x - 2, yy - 8, tw, 16, 5); c.fill();
        c.strokeStyle = col; c.lineWidth = s[6] === 'me' ? 1.6 : 0.8; c.stroke();
        c.fillStyle = col; c.fillText(call, x + 3, yy);
      });
    }
  };
}
const wf = (id, x, y, w, h, o) => [cv(id, x, y, w, h), ['#' + id, { custom: ft8wf(o) }]];
const page = (id, t, parts, extra = '') => {
  let html = '', cvs = [];
  for (const p of parts) { if (Array.isArray(p)) { html += p[0]; cvs.push(p[1]); } else html += p; }
  return { html: abs(0, 0, W, HH, '', '', 'background:#060a12') + html + extra + hole() + cap(id, t), canvases: cvs };
};
// the QSO panel used by several: who, the five steps, what goes out next
const qso = (w = 300) => `<div style="padding:10px 14px;width:${w}px">
  <div class="row" style="justify-content:space-between"><div><div class="lbl">TALKING TO</div><div style="font-size:22px;font-weight:600;margin-top:1px">W9XYZ</div><div class="dim" style="font-size:11px">USA · EN52 · 2 590 km</div></div>
  <div style="text-align:right;font-size:11px;line-height:1.55" class="dim">they hear you <b style="color:${GRN}">−8</b><br>you hear them <b style="color:${GRN}">−11</b></div></div>
  <div class="row" style="gap:4px;margin:9px 0 3px">${[1, 1, 2, 0, 0].map(s => `<div style="flex:1;height:5px;border-radius:3px;background:${s === 1 ? '#3ee07a' : s === 2 ? AMB : 'rgba(255,255,255,.12)'}"></div>`).join('')}</div>
  <div class="row dim" style="justify-content:space-between;font-size:9.5px"><span>grid</span><span>report</span><span>R+report</span><span>RR73</span><span>73</span></div>
  <div class="row" style="justify-content:space-between;font-size:12px;margin-top:7px"><span class="dim">sending next</span><b style="font-weight:600;color:${AMB}">W9XYZ VE7NHW R−11</b></div></div>`;
// the audio level, which says plainly when it's too low (the meters rule)
const level = (w = 150, v = 0.55) => `<div style="width:${w}px"><div class="row" style="justify-content:space-between;font-size:10px"><span class="lbl">AUDIO IN</span><b style="color:${GRN};font-size:10.5px">OK</b></div>
  <div style="position:relative;height:9px;border-radius:5px;margin-top:4px;background:linear-gradient(90deg,rgba(255,179,65,.35) 0 25%,rgba(62,224,122,.3) 25% 80%,rgba(255,77,77,.35) 80%)"><div style="position:absolute;left:0;top:0;bottom:0;width:${v * 100}%;border-radius:5px;background:linear-gradient(90deg,#ffb341,#3ee07a)"></div></div>
  <div class="row dim" style="justify-content:space-between;font-size:8.5px;margin-top:2px"><span>LOW</span><span>OK</span><span>HIGH</span></div></div>`;

// round 2 (layouts25.js) draws with these
window.FT8M = { at, hole, top, row, div, bt, BACC, BRED, BGRN, ft8wf, wf, page, S, KIND, BG, qso, level, sn, km, msg, callOf, ft8tile, slotBar, clock, back, ACC, GRN, RED, AMB };
Object.assign(LAYOUTS, {
  // F1: WSJT-X's own layout: all decodes left, your frequency and your QSO right, the waterfall above
  F1: () => page('F1', 'like WSJT-X: band activity · your frequency', [
    top(clock()),
    wf('w', 44, 44, 788, 64, { part: 0.62, rx: 1500, tx: 1500, secs: 34 }),
    abs(44, 110, 470, 230, `<div style="padding:4px 4px 0"><div class="row lbl" style="gap:9px;padding:2px 9px 3px"><span style="width:26px;text-align:right">dB</span><span style="width:24px;text-align:right">DT</span><span style="width:34px;text-align:right">Hz</span><span>BAND ACTIVITY</span></div>
      ${div('19:42:00')}${S.slice(0, 7).map(s => row(s, { h: 24, fs: 13, dt: 1, hz: 1 })).join('')}</div>`, '', 'background:#070b14;border-right:1px solid rgba(255,255,255,.07)'),
    abs(514, 110, 318, 230, `<div style="padding:4px"><div class="lbl" style="padding:2px 9px 3px">YOUR FREQUENCY · 1500 Hz</div>
      ${row([-14, 0.2, 1508, 'CQ VE7NHW CN89', '', 0, ''], { h: 24, fs: 13 }).replace('#e9eef7', AMB)}${row(S[1], { h: 24, fs: 13 })}${row([-9, 0.3, 1505, 'W9XYZ VE7NHW −11', '', 0, ''], { h: 24, fs: 13 }).replace('#e9eef7', AMB)}${row([-8, 0.3, 1525, 'VE7NHW W9XYZ R−08', '', 0, 'me'], { h: 24, fs: 13 })}
      <div class="row dim" style="gap:6px;font-size:11px;padding:8px 9px 0"><span style="color:${AMB}">■</span> sent by you <span style="color:${RED};margin-left:8px">■</span> to you</div></div>`, '', 'background:#080d17'),
    abs(44, 340, 788, 44, `<div class="row" style="gap:7px;padding:2px 8px">${bt('Enable TX', BRED, 96)}${bt('CQ', BACC, 70)}${bt('Halt', '', 70)}${bt('Auto-seq ✓', BGRN, 100)}${bt('TX even', '', 84)}<div style="flex:1"></div>${bt('Band', '', 70)}${bt('Depth: Deep', '', 104)}${bt('Erase', '', 70)}</div>`, '', 'background:rgba(8,12,22,.97);border-top:1px solid rgba(255,255,255,.08)'),
  ]),
  // F2: one big list, made for a finger: tap a CQ to answer it
  F2: () => page('F2', 'one big list · tap a CQ to answer', [
    top(clock()),
    wf('w', 44, 44, 788, 38, { part: 0.62, rx: 1500, tx: 1500, secs: 20, axis: false }),
    abs(44, 86, 788, 34, `<div class="row" style="gap:6px;padding:4px 10px">${['All 27', 'CQ 9', 'New 2', 'To me 1', 'Near (< 3 000 km) 7'].map((t, i) => `<span style="height:26px;display:flex;align-items:center;padding:0 12px;border-radius:13px;font-size:12px;${i === 0 ? 'background:rgba(63,208,255,.2);color:#3fd0ff;font-weight:600' : 'background:rgba(255,255,255,.07)'}">${t}</span>`).join('')}<div style="flex:1"></div><span class="dim" style="font-size:11px">sort: newest · SNR · distance</span></div>`),
    abs(44, 120, 788, 264, `<div style="padding:0 6px">${row(S[1], { h: 32, fs: 15, where: 1, km: 1, tags: 1 })}${div('19:42:00 · 27 heard')}${[S[0], S[2], S[4], S[3], S[7], S[9], S[6]].map(s => row(s, { h: 32, fs: 15, where: 1, km: 1, tags: 1 })).join('')}</div>`, '', 'background:#060a12'),
    abs(682, 318, 140, 56, `<div class="row" style="height:100%;justify-content:center;gap:9px;font-size:17px;font-weight:700;color:#04121a"><span style="font-size:20px">📣</span>Call CQ</div>`, '', 'border-radius:28px;background:linear-gradient(150deg,#5fe0ff,#1fa2ff);box-shadow:0 8px 24px rgba(0,0,0,.55)'),
  ]),
  // F3: the X6100's look: the list see-through over a full waterfall
  F3: () => page('F3', 'see-through list over the whole waterfall', [
    wf('w', 0, 0, W, HH, { part: 0.62, rx: 1500, tx: 1500, secs: 60 }),
    top(clock()).replace('rgba(8,12,22,.97)', 'rgba(8,12,22,.62)'),
    abs(44, 52, 430, 278, `<div style="padding:5px">${div('19:42:00')}${S.slice(0, 10).map(s => row(s, { h: 25, fs: 13.5, see: 1, where: 1 })).join('')}</div>`, '', 'background:rgba(0,0,0,.55);border-radius:14px;border:1px solid rgba(255,255,255,.12)'),
    abs(44, 336, 776, 42, `<div class="row" style="gap:7px">${bt('CQ', BACC, 76)}${bt('Stop', BRED, 76)}${bt('Auto ✓', BGRN, 84)}<div style="flex:1"></div>${bt('20 m', '', 70)}${bt('List 55 %', '', 92)}</div>`),
  ]),
  // F4: callsigns written on the waterfall where each signal is; tap one to call it
  F4: () => page('F4', 'callsigns on the waterfall · tap one', [
    top(clock()),
    wf('w', 44, 44, 788, 258, { part: 0.62, rx: 1525, tx: 1500, secs: 34, labels: 1 }),
    abs(44, 302, 788, 82, `<div class="row" style="gap:12px;padding:8px 12px;height:100%">
      <div style="width:250px"><div class="lbl">PICKED</div><div class="row" style="gap:8px;margin-top:2px"><span style="font-size:20px;font-weight:600;color:${RED}">W9XYZ</span><span class="dim" style="font-size:11px">−11 dB · EN52 · 2 590 km</span></div><div style="font-size:12px;margin-top:2px;color:${RED}">VE7NHW W9XYZ EN52 <span class="dim">· calling you</span></div></div>
      <div style="flex:1;font-size:11.5px;line-height:1.55" class="dim">CQ K1ABC FN42 · CQ DX JA1XYZ PM95 · CQ VK3XYZ QF22 · DL2ABC N4ABC R−12 · W5ABC K0XYZ EN34 · CQ POTA KH6ABC BL11 …</div>
      ${bt('Answer', BACC, 92, 48)}${bt('CQ', '', 64, 48)}${bt('Stop', BRED, 64, 48)}</div>`, '', 'background:rgba(8,12,22,.97);border-top:1px solid rgba(255,255,255,.08)'),
  ]),
  // F5: cards: the stations calling CQ, biggest first; your QSO on the right
  F5: () => {
    const card = s => { const call = s[3].split(' ').slice(-2)[0], grid = s[3].split(' ').pop(); return `<div style="padding:8px 10px;border-radius:12px;background:rgba(255,255,255,.055);box-shadow:inset 0 0 0 1px ${s[6] === 'new' ? 'rgba(255,210,122,.45)' : 'rgba(255,255,255,.06)'}">
      <div class="row" style="justify-content:space-between"><span style="font-size:17px;font-weight:600;color:${s[6] === 'new' ? '#ffd27a' : GRN}">${call}</span><span style="font-size:12px;font-weight:600">${sn(s[0])}</span></div>
      <div class="dim" style="font-size:11px;margin-top:1px">${s[4]} · ${grid}</div><div class="row" style="justify-content:space-between;margin-top:5px"><span style="font-size:11px">${km(s[5])}</span>${s[3].includes(' DX ') ? '<span class="tag amb">DX only</span>' : s[3].includes('POTA') ? '<span class="tag grn">POTA</span>' : s[6] === 'new' ? '<span class="tag amb">NEW</span>' : ''}</div>
      <div style="height:4px;border-radius:2px;background:rgba(255,255,255,.08);margin-top:6px"><div style="height:100%;width:${Math.max(8, (s[0] + 24) / 28 * 100)}%;border-radius:2px;background:${GRN}"></div></div></div>`; };
    const cq = S.filter(s => s[3].startsWith('CQ'));
    return page('F5', 'cards: who is calling CQ · your QSO beside', [
      top(clock()),
      abs(44, 50, 500, 330, `<div style="padding:4px 8px"><div class="row" style="justify-content:space-between;margin-bottom:6px"><span class="lbl" style="color:${ACC}">CALLING CQ · ${cq.length}</span><span class="dim" style="font-size:10.5px">tap to answer · by distance</span></div>
        <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:7px">${[...cq].sort((a, b) => b[5] - a[5]).slice(0, 9).map(card).join('')}</div></div>`),
      abs(552, 50, 272, 330, `${qso(272)}<div style="padding:0 14px"><div class="lbl" style="margin:8px 0 4px">CALLING YOU</div>${row(S[1], { h: 26, fs: 12.5 })}
        <div class="row" style="gap:7px;margin-top:12px">${bt('CQ', BACC)}${bt('Stop', BRED)}</div><div class="row" style="gap:7px;margin-top:7px">${bt('All decodes')}${bt('Log')}</div></div>`, '', 'background:#0a101c;border-radius:14px;border:1px solid rgba(255,255,255,.08)'),
    ]);
  },
  // F6: radar: the stations heard this slot around you, by direction and distance
  F6: () => {
    const cx = 230, cy = 214, R = 146;
    const brg = { USA: 95, Japan: 305, Australia: 238, 'New Zealand': 222, Canada: 75, Hawaii: 245, Argentina: 140, Mexico: 140, Alaska: 330 };
    const dots = S.map((s, i) => { const b = (brg[s[4]] + (i * 37) % 22 - 11) * Math.PI / 180, r = Math.min(1, Math.sqrt(s[5] / 13000)) * R; const x = cx + Math.sin(b) * r, y = cy - Math.cos(b) * r; const call = callOf(s[3]);
      return `<div class="a" style="left:${x - 5}px;top:${y - 5}px;width:10px;height:10px;border-radius:50%;background:${KIND[s[6]]};box-shadow:0 0 8px ${KIND[s[6]]}"></div>${s[6] === 'cq' || s[6] === 'new' || s[6] === 'me' ? `<div class="a" style="left:${x + 7}px;top:${y - 8}px;font-size:10.5px;font-weight:600;color:${KIND[s[6]]};text-shadow:0 0 3px #000">${call}</div>` : ''}`; }).join('');
    const rings = [2000, 5000, 10000].map(d => { const r = Math.sqrt(d / 13000) * R; return `<div class="a" style="left:${cx - r}px;top:${cy - r}px;width:${2 * r}px;height:${2 * r}px;border-radius:50%;border:1px dashed rgba(63,208,255,.25)"></div><div class="a dim" style="left:${cx + 3}px;top:${cy - r + 1}px;font-size:9px">${d / 1000}k km</div>`; }).join('');
    return page('F6', 'radar: who you hear, by direction and distance', [
      top(clock()),
      abs(44, 44, 400, 340, '', '', 'background:radial-gradient(circle at 186px 170px,#0c1a30 0,#060a12 70%)'),
      rings + `<div class="a" style="left:${cx - R}px;top:${cy}px;width:${2 * R}px;height:1px;background:rgba(63,208,255,.15)"></div><div class="a" style="left:${cx}px;top:${cy - R}px;width:1px;height:${2 * R}px;background:rgba(63,208,255,.15)"></div>` +
      ['N', 'E', 'S', 'W'].map((t, i) => `<div class="a dim" style="left:${cx + Math.sin(i * Math.PI / 2) * (R + 10) - 4}px;top:${cy - Math.cos(i * Math.PI / 2) * (R + 10) - 7}px;font-size:10px;font-weight:600">${t}</div>`).join('') +
      `<div class="a" style="left:${cx - 6}px;top:${cy - 6}px;width:12px;height:12px;border-radius:50%;background:#fff;box-shadow:0 0 10px #fff"></div><div class="a" style="left:${cx - 70}px;top:${cy + 8}px;font-size:10.5px;font-weight:600;text-shadow:0 0 3px #000">you · CN89</div>` + dots,
      abs(444, 50, 382, 330, `<div style="padding:4px">${div('19:42:00')}${S.slice(0, 10).map(s => row(s, { h: 25, fs: 13, where: 1 })).join('')}
        <div class="row" style="gap:7px;margin-top:8px;padding:0 4px">${bt('CQ', BACC)}${bt('Stop', BRED)}${bt('Last 30 min')}</div></div>`, '', 'background:#080d17;border-radius:14px;border:1px solid rgba(255,255,255,.07)'),
    ]);
  },
  // F7: the QSO as a chat: CQ callers on the left, the conversation with one station on the right
  F7: () => {
    const bub = (t, sub, me) => `<div style="align-self:${me ? 'flex-end' : 'flex-start'};max-width:80%;padding:6px 11px;border-radius:14px;${me ? 'border-bottom-right-radius:4px;background:rgba(255,179,65,.22)' : 'border-bottom-left-radius:4px;background:rgba(255,255,255,.09)'}"><div style="font-size:14px;font-weight:500;line-height:1.25">${t}</div><div class="dim" style="font-size:9.5px;margin-top:1px;text-align:${me ? 'right' : 'left'}">${sub}</div></div>`;
    const cq = S.filter(s => s[3].startsWith('CQ')).slice(0, 8);
    return page('F7', 'the QSO as a chat · CQ callers on the left', [
      top(clock()),
      abs(44, 44, 250, 340, `<div style="padding:6px"><div class="lbl" style="padding:2px 6px 5px;color:${ACC}">CALLING CQ</div>${cq.map(s => { const c = s[3].split(' ').slice(-2)[0]; return `<div class="row" style="gap:8px;height:34px;padding:0 8px;border-radius:9px"><span style="flex:1;font-size:14px;font-weight:600;color:${KIND[s[6]]}">${c}</span><span class="dim" style="font-size:10.5px">${s[4]}</span><span style="font-size:11.5px;width:28px;text-align:right">${sn(s[0])}</span></div>`; }).join('')}</div>`, '', 'background:#080d17;border-right:1px solid rgba(255,255,255,.08)'),
      abs(294, 44, 538, 56, `<div class="row" style="gap:10px;padding:0 14px;height:100%"><div style="width:34px;height:34px;border-radius:50%;background:#2a1820;display:flex;align-items:center;justify-content:center;font-size:12px;font-weight:700;color:${RED}">W9</div><div><div style="font-size:15px;font-weight:600">W9XYZ</div><div class="dim" style="font-size:10.5px">USA · EN52 · 2 590 km · first contact</div></div><div style="flex:1"></div><span class="tag grn">QSO 3 of 5</span></div>`, '', 'background:#0a101c;border-bottom:1px solid rgba(255,255,255,.07)'),
      abs(294, 100, 538, 232, `<div class="col" style="gap:6px;padding:10px 14px;height:100%;justify-content:flex-end">${bub('CQ VE7NHW CN89', '19:41:15 · sent', true)}${bub('VE7NHW W9XYZ EN52', '19:41:30 · −11 dB', false)}${bub('W9XYZ VE7NHW −11', '19:41:45 · sent', true)}${bub('VE7NHW W9XYZ R−08', '19:42:00 · −9 dB', false)}${bub('W9XYZ VE7NHW RR73 <span style="opacity:.55">▍</span>', 'sending at 19:42:15', true)}</div>`, '', 'background:#060a12'),
      abs(294, 332, 538, 52, `<div class="row" style="gap:7px;padding:6px 10px">${bt('CQ', BACC, 70)}${bt('Stop', BRED, 70)}${bt('Auto ✓', BGRN, 80)}<div style="flex:1"></div>${bt('Log it', '', 84)}${bt('All decodes', '', 108)}</div>`, '', 'background:#0a101c;border-top:1px solid rgba(255,255,255,.08)'),
    ]);
  },
  // F8: by slot: the :00/:30 stations and the :15/:45 stations in two columns (who transmits when)
  F8: () => {
    const ev = S.filter((s, i) => i % 2 === 0), od = S.filter((s, i) => i % 2 === 1);
    return page('F8', 'two columns: even and odd slots', [
      top(`<span class="dim" style="font-size:11.5px">you send in <b style="color:${AMB}">odd</b> slots</span>${slotBar()}<span style="font-size:13px;font-weight:500">19:42:09</span>`),
      abs(44, 50, 386, 290, `<div style="padding:4px"><div class="row" style="justify-content:space-between;padding:2px 9px 4px"><span class="lbl" style="color:${ACC}">EVEN · :00 :30</span><span class="tag acc">receiving now</span></div>${div('19:42:00')}${ev.map(s => row(s, { h: 25, fs: 13.5, where: 1 })).join('')}</div>`, '', 'background:#080d17;border-radius:14px;box-shadow:inset 0 0 0 1.5px rgba(63,208,255,.35)'),
      abs(438, 50, 386, 290, `<div style="padding:4px"><div class="row" style="justify-content:space-between;padding:2px 9px 4px"><span class="lbl" style="color:${AMB}">ODD · :15 :45</span><span class="dim" style="font-size:10.5px">next: you send</span></div>${div('19:41:45')}${od.map(s => row(s, { h: 25, fs: 13.5, where: 1 })).join('')}</div>`, '', 'background:#080d17;border-radius:14px;border:1px solid rgba(255,255,255,.07)'),
      abs(44, 344, 780, 40, `<div class="row" style="gap:7px">${bt('CQ', BACC, 76)}${bt('Stop', BRED, 76)}${bt('Auto ✓', BGRN, 84)}${bt('Swap slots', '', 108)}<div style="flex:1"></div>${bt('20 m', '', 70)}${bt('Waterfall', '', 100)}</div>`),
    ]);
  },
  // F9: keep the radio's own screen: the spectrum and its controls up top, FT8 in the lower half
  F9: () => {
    const H = window.M7H;
    return { html: cv('c', 0, 0, W, 212) + abs(250, 6, 332, 48, `<div class="row" style="gap:10px;justify-content:center;height:100%"><span class="tag vfoA">A</span>${fq(14.074e6, 28)}<span class="tag acc">USB</span><span class="tag">3.0k</span></div>`, 'glass') +
      abs(0, 208, W, 176, `<div class="row" style="height:30px;padding:0 12px 0 44px;gap:10px;border-bottom:1px solid rgba(255,255,255,.07)">${ft8tile(22, 6)}<span style="font-size:13.5px;font-weight:600">FT8</span><span class="dim" style="font-size:11px">27 heard</span>${slotBar(0.62, 80)}<span style="font-size:12px">19:42:09</span><div style="flex:1"></div><span class="dim" style="font-size:11px">drag up for more · down to close</span><div class="handle" style="width:40px;height:4px"></div></div>
        <div class="row" style="align-items:flex-start;gap:0"><div style="flex:1;padding:3px 4px 0 40px">${S.slice(0, 6).map(s => row(s, { h: 25, fs: 13.5, where: 1 })).join('')}</div>
        <div class="col" style="width:200px;gap:7px;padding:8px 12px">${bt('CQ', BACC, 176)}${bt('Stop', BRED, 176)}${bt('Auto ✓', BGRN, 176)}</div></div>`, '', 'background:rgba(8,12,22,.95);border-top:1px solid rgba(63,208,255,.35);border-radius:16px 16px 0 0') +
      `<div class="a" style="left:0;top:0;width:${W}px;height:200px;pointer-events:none"></div>` + hole() + cap('F9', 'the radio screen stays: FT8 slides up from below'),
      canvases: [['#c', { ...H.rxSpec(), f0: 14.071e6, f1: 14.0775e6, vfo: 14.074e6, filt: [100, 3000] }]] };
  },
  // F10: the A5 idea refined: list left, a status panel right (slot clock, decoder, the audio level, bands)
  F10: () => page('F10', 'list + status: slot clock, audio level, bands', [
    top(`<span class="tag grn" style="height:22px">receiving</span>`),
    wf('w', 44, 44, 476, 62, { part: 0.62, rx: 1500, tx: 1500, secs: 34, axis: false }),
    abs(44, 106, 476, 278, `<div style="padding:4px">${div('19:42:00')}${S.slice(0, 9).map(s => row(s, { h: 27, fs: 14, where: 1, tags: 1 })).join('')}</div>`, '', 'background:#070b14'),
    abs(520, 44, 312, 340, `<div style="padding:10px 14px">
      <div class="row" style="gap:14px"><div style="width:74px;height:74px;border-radius:50%;background:conic-gradient(${ACC} 0 62%,rgba(255,255,255,.1) 62%);display:flex;align-items:center;justify-content:center"><div style="width:60px;height:60px;border-radius:50%;background:#0a101c;display:flex;flex-direction:column;align-items:center;justify-content:center"><b style="font-size:19px;font-weight:600">5.7</b><span class="dim" style="font-size:9px">s left</span></div></div>
      <div style="font-size:12px;line-height:1.6"><div><span class="dim">UTC</span> <b style="font-weight:500">19:42:09</b></div><div><span class="dim">last slot</span> <b style="font-weight:500">27 decoded</b> <span class="dim">in 1.9 s</span></div><div><span class="dim">clock</span> <b style="font-weight:500;color:${GRN}">in step</b> <span class="dim">(DT +0.2)</span></div></div></div>
      <div style="margin-top:12px">${level(284)}</div>
      <div class="lbl" style="margin:12px 0 5px">BAND</div><div style="display:grid;grid-template-columns:repeat(6,1fr);gap:5px">${['160', '80', '40', '30', '20', '17', '15', '12', '10', '6', '2', 'more'].map(b => `<div style="height:30px;border-radius:8px;display:flex;align-items:center;justify-content:center;font-size:12px;${b === '20' ? 'background:rgba(63,208,255,.22);color:#3fd0ff;font-weight:600' : 'background:rgba(255,255,255,.07)'}">${b}</div>`).join('')}</div>
      <div class="row" style="gap:7px;margin-top:12px">${bt('CQ', BACC)}${bt('Stop', BRED)}${bt('Depth: Deep')}</div></div>`, '', 'background:#0a101c;border-left:1px solid rgba(255,255,255,.08)'),
  ]),
});
})();
