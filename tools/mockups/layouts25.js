// The FT8 screen, round 2 (Randal, 2026-12-20): "leaning towards F1, or something like OpenX6100's FT8", and the
// GridTracker-style world map from the OpenX6100 apps must be one switch away (List / Map / Split), its code shared
// with the other apps, as the waterfall's. The mode goes to USB-D (DIGU) and the noise filters off while FT8 is open.
// The map is drawn by OpenX6100's own map code (ft8-maps.py: run it before shoot.sh). G1-G8. Pictures only.
'use strict';
(() => {
const F = () => window.FT8M;
const W = 832, HH = 384;
// the map: OpenX6100's look (squares, legend, red path for your QSO, grey for others', the picked one's red box)
const MK = { cq: '#22dd33', me: '#ffdd22', worked: '#9a9a9a', other: '#1f8a2a', you: '#ff9d1a' };
function stationKinds() {
  const k = {};
  for (const s of F().S) { const c = F().callOf(s[3]); if (!c) continue; k[c] = s[6] === 'me' ? 'me' : s[6] === 'old' ? 'worked' : s[6] === 'cq' || s[6] === 'new' ? 'cq' : 'other'; }
  return k;
}
function mapView(view, x, y, o = {}) {
  const M = window.FT8MAP[view], kinds = stationKinds(), sq = o.sq || 8;
  const pl = segs => segs.map(sg => { let d = ''; for (let i = 0; i < sg.length; i += 2) d += (i ? 'L' : 'M') + sg[i] + ' ' + sg[i + 1]; return d; }).join(' ');
  let svg = `<svg class="a" style="left:0;top:0" width="${M.w}" height="${M.h}" viewBox="0 0 ${M.w} ${M.h}">`;
  for (const p of M.others) svg += `<path d="${pl(p)}" fill="none" stroke="rgba(220,220,225,.55)" stroke-width="1.2"/>`;
  svg += `<path d="${pl(M.qso)}" fill="none" stroke="#ff4a3d" stroke-width="2"/>`;
  svg += '</svg>';
  let marks = '';
  const lab = (px, py, t, col, st = '') => `<div class="a" style="left:${px}px;top:${py}px;font-size:${o.fs || 11}px;font-weight:700;color:${col};text-shadow:0 0 3px #000,0 0 3px #000;white-space:nowrap;${st}">${t}</div>`;
  for (const [c, [px, py]] of Object.entries(M.st)) {
    if (px < 0 || py < 0 || px > M.w || py > M.h) continue;
    const kd = kinds[c] || 'other';
    marks += `<div class="a" style="left:${px - sq / 2}px;top:${py - sq / 2}px;width:${sq}px;height:${sq}px;background:${MK[kd]};box-shadow:0 0 0 1px rgba(0,0,0,.6)"></div>`;
    if (o.labels && (kd === 'me' || (o.labels === 'all' && kd === 'cq'))) marks += lab(px + sq / 2 + 3, py - 8, c, kd === 'me' ? MK.me : '#cfeed2');
  }
  const [hx, hy] = M.home;
  marks += `<div class="a" style="left:${hx - sq / 2 - 1}px;top:${hy - sq / 2 - 1}px;width:${sq + 2}px;height:${sq + 2}px;background:${MK.you};box-shadow:0 0 0 1px #000"></div>` + lab(hx + sq / 2 + 4, hy - 9, 'VE7NHW', MK.you, 'font-size:' + ((o.fs || 11) + 2) + 'px');
  if (o.pick) {   // the picked station: red box and its details, OpenX6100's way
    const [px, py] = M.st[o.pick];
    marks += `<div class="a" style="left:${px - sq / 2 - 5}px;top:${py - sq / 2 - 5}px;width:${sq + 10}px;height:${sq + 10}px;border:2px solid #ff3b30;box-sizing:border-box"></div>`;
    marks += `<div class="a" style="left:${px - 70}px;top:${py + sq / 2 + 7}px;padding:2px 7px;background:#7a1414;font-size:${(o.fs || 11) + 1}px;font-weight:700;white-space:nowrap">${o.pickText}</div>`;
  }
  let legend = '';
  if (o.legend) legend = `<div class="a row" style="left:0;top:${M.h - 22}px;width:${M.w}px;height:22px;gap:14px;padding:0 10px;background:rgba(10,10,14,.78);font-size:10.5px">
    ${[['cq', 'CQ'], ['me', 'calling you'], ['worked', 'worked'], ['other', 'other']].map(([k, t]) => `<span class="row" style="gap:5px"><i style="width:9px;height:9px;background:${MK[k]};display:block"></i>${t}</span>`).join('')}
    <span class="row" style="gap:5px"><i style="width:14px;height:2px;background:#ff4a3d;display:block"></i>your QSO</span><span class="row" style="gap:5px"><i style="width:14px;height:2px;background:#ddd;display:block"></i>QSOs heard</span>
    <span class="row" style="gap:5px"><i style="width:9px;height:9px;background:${MK.you};display:block"></i>you</span><div style="flex:1"></div>
    <span style="border:1px solid rgba(255,255,255,.3);border-radius:4px;padding:0 6px">World · Auto · Close</span></div>`;
  let stat = '';
  if (o.stat) stat = `<div class="a" style="right:8px;top:6px;text-align:right;font-size:11px;line-height:1.55"><span style="background:rgba(10,10,14,.75);padding:1px 6px">FT8 20m · decoded 19:42:00 · 27 stations</span><br><span style="background:rgba(10,10,14,.75);padding:1px 6px">9 CQ · 1 calling you · 2 worked · DX VK3XYZ 12 350 km</span></div>`;
  return `<div class="a" style="left:${x}px;top:${y}px;width:${M.w}px;height:${M.h}px;overflow:hidden;background:#232227"><img src="maps/${view}.png" style="position:absolute;left:0;top:0;width:${M.w}px;height:${M.h}px">${svg}${marks}${legend}${stat}</div>`;
}
// the mode tag: DIGU (USB-D) and a note that NR is off while FT8 is open
const left = () => `<span class="tag acc" style="height:24px;font-size:12px;padding:0 9px">20 m · 14.074</span><span class="tag" style="height:24px;font-size:12px;padding:0 9px">USB-D</span><span class="dim" style="font-size:10.5px">NR off</span>`;
const topBar = (right) => F().top(right || F().clock(), left());
// List / Map / Split, the same switch on every layout
const seg = on => `<div class="seg" style="width:204px;height:40px;align-items:stretch">${['List', 'Map', 'Split'].map(t => `<b style="display:flex;align-items:center;justify-content:center;font-size:12.5px" class="${t === on ? 'on' : ''}">${t}</b>`).join('')}</div>`;
const bottom = (on, extra = '') => abs(44, 336, 788, 48, `<div class="row" style="gap:7px;padding:4px 8px">${F().bt('Enable TX', F().BRED, 92)}${F().bt('CQ', F().BACC, 62)}${F().bt('Halt', '', 62)}${F().bt('Auto ✓', F().BGRN, 74)}${extra}<div style="flex:1"></div>${seg(on)}${F().bt('Band', '', 62)}</div>`, '', 'background:rgba(8,12,22,.97);border-top:1px solid rgba(255,255,255,.08)');
// OpenX6100's list: whole rows coloured (green CQ, red calling you, blue sent by you), km and dB on the right
const XC = { cq: 'rgba(24,130,30,.62)', me: 'rgba(150,12,12,.78)', tx: 'rgba(16,30,170,.8)', new: 'rgba(24,130,30,.62)', old: '', '': '' };
const xrow = (s, h = 25, fs = 14, kind) => { const k = kind || s[6]; return `<div class="row" style="height:${h}px;padding:0 10px;gap:10px;font-size:${fs}px;font-weight:600;background:${XC[k]};border-bottom:1px solid rgba(0,0,0,.35);${k === 'old' ? 'color:#9aa3b2' : ''}">
  <span style="flex:1;white-space:nowrap">${F().msg(s[3])}</span><span style="width:96px;text-align:right">${s[5] && k !== 'tx' ? F().km(s[5]) : ''}</span><span style="width:56px;text-align:right">${k === 'tx' ? '' : F().sn(s[0]) + ' dB'}</span></div>`; };
const XS = () => { const S = F().S; return [S[0], S[3], S[2], S[1], [0, 0, 1500, 'W9XYZ VE7NHW −11', '', 0, 'tx'], S[4], S[6], S[7], S[9], S[8], S[10]]; };
const pg = (id, parts) => F().page(id, '', parts);

Object.assign(LAYOUTS, {
  // G1: F1, tidied: one bottom row for every view, the List/Map/Split switch, USB-D and NR off in the top bar
  G1: () => pg('G1', [
    topBar(),
    F().wf('w', 44, 44, 788, 60, { part: 0.62, rx: 1500, tx: 1500, secs: 32 }),
    abs(44, 106, 476, 230, `<div style="padding:3px 4px 0"><div class="row lbl" style="gap:9px;padding:2px 9px 3px"><span style="width:26px;text-align:right">dB</span><span style="width:24px;text-align:right">DT</span><span style="width:34px;text-align:right">Hz</span><span>BAND ACTIVITY</span></div>
      ${F().div('19:42:00')}${F().S.slice(0, 7).map(s => F().row(s, { h: 25, fs: 13.5, dt: 1, hz: 1 })).join('')}</div>`, '', 'background:#070b14;border-right:1px solid rgba(255,255,255,.07)'),
    abs(520, 106, 312, 230, `<div style="padding:3px 4px"><div class="lbl" style="padding:2px 9px 3px">YOUR FREQUENCY · 1500 Hz</div>
      ${F().row([-14, 0.2, 1508, 'CQ VE7NHW CN89', '', 0, ''], { h: 25, fs: 13.5 }).replace('#e9eef7', F().AMB)}${F().row(F().S[1], { h: 25, fs: 13.5 })}${F().row([-9, 0.3, 1505, 'W9XYZ VE7NHW −11', '', 0, ''], { h: 25, fs: 13.5 }).replace('#e9eef7', F().AMB)}${F().row([-8, 0.3, 1525, 'VE7NHW W9XYZ R−08', '', 0, 'me'], { h: 25, fs: 13.5 })}
      <div class="row dim" style="gap:6px;font-size:11px;padding:10px 9px 0"><span style="color:${F().AMB}">■</span> sent by you <span style="color:${F().RED};margin-left:8px">■</span> to you</div></div>`, '', 'background:#080d17'),
    bottom('List'),
  ]),
  // G2: the same with the switch on Map: the whole content area is OpenX6100's map
  G2: () => pg('G2', [
    topBar(),
    mapView('full', 44, 44, { labels: 'all', legend: 1, stat: 1, pick: 'JA1XYZ', pickText: 'JA1XYZ  CQ DX  −7 dB  7 560 km  az 305', fs: 11 }),
    abs(44, 312, 788, 24, `<div class="row" style="height:100%;gap:16px;padding:0 10px;font-size:12px"><span>TX 1500 Hz · odd</span><span>Auto-seq</span><span>QSO: <b style="color:#ffdd22">W9XYZ</b></span><span>next: <b style="color:${F().AMB}">R−11</b></span><div style="flex:1"></div><span class="dim">tap a square to pick · tap again to call</span></div>`, '', 'background:#0c0f16;border-top:1px solid rgba(255,255,255,.06)'),
    bottom('Map'),
  ]),
  // G3: Split, OpenX6100's way: the map on top, its coloured list under it
  G3: () => pg('G3', [
    topBar(),
    mapView('split', 44, 44, { labels: 'me', sq: 7, fs: 10.5 }),
    abs(44, 168, 788, 168, `${XS().slice(0, 6).map(s => xrow(s, 28, 14.5, s[6] === 'tx' ? 'tx' : undefined)).join('')}`, '', 'background:#0a0d14'),
    bottom('Split'),
  ]),
  // G4: OpenX6100's list view: a waterfall strip and the whole-row colours
  G4: () => pg('G4', [
    topBar(),
    F().wf('w', 44, 44, 788, 72, { part: 0.62, rx: 1500, tx: 1500, secs: 34 }),
    abs(44, 116, 788, 220, `${XS().slice(0, 8).map(s => xrow(s, 27.5, 14.5, s[6] === 'tx' ? 'tx' : undefined)).join('')}`, '', 'background:#0a0d14'),
    bottom('List'),
  ]),
  // G5: F1 with the map instead of "your frequency": all decodes left, the map and your QSO right
  G5: () => pg('G5', [
    topBar(),
    F().wf('w', 44, 44, 376, 60, { part: 0.62, rx: 1500, tx: 1500, secs: 32, axis: false }),
    abs(44, 104, 376, 232, `<div style="padding:3px 4px">${F().div('19:42:00')}${F().S.slice(0, 8).map(s => F().row(s, { h: 26, fs: 13.5 })).join('')}</div>`, '', 'background:#070b14;border-right:1px solid rgba(255,255,255,.07)'),
    mapView('side', 420, 44, { labels: 'me', sq: 7, fs: 10.5 }),
    abs(420, 224, 412, 112, F().qso(412).replace('padding:10px 14px', 'padding:6px 14px'), '', 'background:#0a101c;border-top:1px solid rgba(255,255,255,.08)'),
    bottom('Split'),
  ]),
  // G6: Map with the list see-through over its left side (OpenX6100's see-through list, on the map)
  G6: () => pg('G6', [
    topBar(),
    mapView('full', 44, 44, { labels: 'all', legend: 0, stat: 0, fs: 11 }),
    abs(44, 44, 788, 292, '', '', 'background:linear-gradient(90deg,rgba(0,0,0,.0) 0,rgba(0,0,0,0) 100%)'),
    abs(52, 52, 380, 276, `<div style="padding:4px">${F().div('19:42:00')}${F().S.slice(0, 10).map(s => F().row(s, { h: 25, fs: 13, see: 1 })).join('')}</div>`, '', 'background:rgba(0,0,0,.55);border-radius:12px;border:1px solid rgba(255,255,255,.12)'),
    bottom('Map'),
  ]),
  // G7: F1's two lists with the waterfall made taller, and Split puts the map in the waterfall's place
  G7: () => pg('G7', [
    topBar(),
    mapView('split', 44, 44, { labels: 'me', sq: 7, fs: 10.5 }),
    abs(44, 168, 476, 168, `<div style="padding:3px 4px">${F().S.slice(0, 6).map(s => F().row(s, { h: 26, fs: 13.5, dt: 1, hz: 1 })).join('')}</div>`, '', 'background:#070b14;border-right:1px solid rgba(255,255,255,.07)'),
    abs(520, 168, 312, 168, `<div style="padding:3px 4px"><div class="lbl" style="padding:2px 9px 3px">YOUR FREQUENCY · 1500 Hz</div>${F().row(F().S[1], { h: 25, fs: 13.5 })}${F().row([-9, 0.3, 1505, 'W9XYZ VE7NHW −11', '', 0, ''], { h: 25, fs: 13.5 }).replace('#e9eef7', F().AMB)}${F().row([-8, 0.3, 1525, 'VE7NHW W9XYZ R−08', '', 0, 'me'], { h: 25, fs: 13.5 })}</div>`, '', 'background:#080d17'),
    bottom('Split'),
  ]),
  // G8: OpenX6100's list with F10's status column (slot clock, audio level that says LOW/OK/HIGH)
  G8: () => pg('G8', [
    topBar(`<span class="tag grn" style="height:22px">receiving</span>`),
    F().wf('w', 44, 44, 560, 64, { part: 0.62, rx: 1500, tx: 1500, secs: 32, axis: false }),
    abs(44, 108, 560, 228, `${XS().slice(0, 8).map(s => xrow(s, 28.5, 14, s[6] === 'tx' ? 'tx' : undefined)).join('')}`, '', 'background:#0a0d14'),
    abs(604, 44, 228, 292, `<div style="padding:10px 12px">
      <div class="row" style="gap:12px"><div style="width:62px;height:62px;border-radius:50%;background:conic-gradient(${F().ACC} 0 62%,rgba(255,255,255,.1) 62%);display:flex;align-items:center;justify-content:center"><div style="width:50px;height:50px;border-radius:50%;background:#0a101c;display:flex;flex-direction:column;align-items:center;justify-content:center"><b style="font-size:16px;font-weight:600">5.7</b><span class="dim" style="font-size:8.5px">s left</span></div></div>
      <div style="font-size:11.5px;line-height:1.6"><div><span class="dim">UTC</span> <b style="font-weight:500">19:42:09</b></div><div><b style="font-weight:500">27</b> <span class="dim">in 1.9 s</span></div><div><span class="dim">clock</span> <b style="font-weight:500;color:${F().GRN}">in step</b></div></div></div>
      <div style="margin-top:12px">${F().level(204)}</div>
      <div class="lbl" style="margin:12px 0 5px">TALKING TO</div><div style="font-size:19px;font-weight:600">W9XYZ <span class="dim" style="font-size:11px;font-weight:400">−11 · EN52</span></div>
      <div class="row" style="justify-content:space-between;font-size:11.5px;margin-top:5px"><span class="dim">next</span><b style="font-weight:600;color:${F().AMB}">W9XYZ VE7NHW R−11</b></div></div>`, '', 'background:#0a101c;border-left:1px solid rgba(255,255,255,.08)'),
    bottom('List'),
  ]),
});
})();
