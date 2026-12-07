// Extras -> Spots (M8), 2026-12-07: DX cluster + Reverse Beacon Network calls on the spectrum, tap one to tune.
// U1-U4 four ways to show the calls, U5 the same in 3D, U6 a call tapped, U7 + U8 the Spots page two ways,
// U9 the list over the waterfall, U10 the cluster's own text window. Pictures only, invented calls.
'use strict';
(() => {
const H = window.M7H;
const { lbl } = H;
const F0 = 14.005e6, F1 = 14.069e6, V = 14.0364e6, FL = [-250, 250];
const W = 832, AX = 192;                                  // axis line: half of 384
const X = f => (f * 1e6 - F0) / (F1 - F0) * W;
const COL = { c: '#ffffff', r: '#ffe600', t: '#ff5cff' }; // deskHPSDR's colours: cluster white, RBN yellow, TCI magenta
// MHz, call, source, minutes ago, heard by, comment
const SP = [
  [14.0105, 'VK9LX', 'c', 2, 'VE6WQ', 'up 2, big pileup'], [14.0127, 'EA8RM', 'r', 0, 'W3LPL', 'CW 22 dB 28 wpm CQ'],
  [14.0182, 'JA1NUT', 'r', 1, 'VE7CC', 'CW 14 dB 25 wpm CQ'], [14.0231, 'ZL7IO', 'c', 4, 'K7RA', 'nice signal NW'],
  [14.0254, 'OH2BH', 'r', 0, 'VE6JY', 'CW 8 dB 30 wpm CQ'], [14.0307, 'PY2SEX', 'r', 1, 'N6TV', 'CW 19 dB 26 wpm CQ'],
  [14.0335, 'LZ1AB', 'r', 0, 'KM3T', 'CW 6 dB 24 wpm CQ'], [14.0364, '3B8XF', 'c', 1, 'N7UA', 'CQ NA, QSX up 1'],
  [14.0402, 'UA0ZK', 'r', 0, 'VE7CC', 'CW 17 dB 22 wpm CQ'], [14.0448, 'DL6KV', 'r', 1, 'K9LC', 'CW 11 dB 27 wpm CQ'],
  [14.0521, 'A35JP', 'c', 7, 'W6YA', 'loud'], [14.0573, 'K4NVA', 't', 3, 'logger', ''],
  [14.0606, 'VE3KTA', 'c', 9, 'VE7SV', 'POTA CA-0412'], [14.0652, 'N0SOT', 'r', 0, 'AC0C', 'CW 9 dB 18 wpm CQ'],
].filter(s => s[1] !== 'PY2SEX').concat([[14.0307, 'PY2RKG', 'r', 1, 'N6TV', 'CW 19 dB 26 wpm CQ']]).sort((a, b) => a[0] - b[0]);
const TUNED = '3B8XF';
const halo = 'text-shadow:0 0 3px #000,0 0 3px #000,0 1px 2px #000,0 0 6px #000';
const spec = () => ({ ...H.rxSpec(), f0: F0, f1: F1, vfo: V, filt: FL });
const pill = () => abs(250, 8, 332, 62, `<div class="row" style="gap:10px;justify-content:center;height:100%"><span class="tag vfoA">A</span>${fq(V, 34)}
  <div class="col" style="gap:3px"><span class="tag acc">CWU</span><span class="tag">500</span></div></div>`, 'glass');
const CH = [['BAND', '20m'], ['AF', '73'], ['NR', 'NR2', true], ['FILTER', '500'], ['STEP', '10 Hz'], ['TX', '40 %']];
const CHS = [['BAND', '20m'], ['SPOTS', '14', true], ['AF', '73'], ['NR', 'NR2'], ['FILTER', '500'], ['TX', '40 %']];
const main = (ch = CH) => H.meterCard() + H.tBtns() + pill() + H.chipRow('locked', ch);
const at = (x, y, inner, st = '') => `<div class="a" style="left:${x}px;top:${y}px;${st}">${inner}</div>`;
const stem = (x, y0, y1, c, a = .55) => at(x - .5, y0, '', `width:1px;height:${y1 - y0}px;background:linear-gradient(${c},transparent);opacity:${a}`);

// U1: deskHPSDR's: plain coloured text in rows
const plain = () => { const last = [-99, -99, -99, -99]; return SP.map(([f, t, s]) => { const x = X(f), wd = t.length * 7.6 + 6;
  let r = last.findIndex(e => x - wd / 2 > e); if (r < 0) r = 0; last[r] = x + wd / 2;
  return at(x - 50, 82 + r * 16, t, `width:100px;text-align:center;font-size:12.5px;font-weight:700;color:${COL[s]};${halo}`); }).join(''); };
// U2: tags on stems that reach down to the signal
const tags = (bottom = AX - 12, y0 = 80, scale = f => X(f)) => { const last = [-99, -99, -99]; return SP.map(([f, t, s]) => { const x = scale(f), wd = t.length * 7.2 + 18;
  let r = last.findIndex(e => x - wd / 2 > e); if (r < 0) r = 0; last[r] = x + wd / 2 + 2; const y = y0 + r * 25, on = t === TUNED;
  return stem(x, y + 21, bottom, COL[s]) + at(x - wd / 2, y, t, `width:${wd}px;height:21px;border-radius:11px;display:flex;align-items:center;justify-content:center;font-size:11.5px;font-weight:600;box-sizing:border-box;${on ? `background:${COL[s]};color:#081020` : `background:rgba(8,14,28,.82);color:${COL[s]};border:1px solid ${COL[s]}66`}`); }).join(''); };
// U3: calls standing upright at their signals, like flags
const flags = () => SP.map(([f, t, s]) => { const x = X(f); return at(x - 1, 82, '', `width:1px;height:${AX - 92}px;background:${COL[s]};opacity:.35`) +
  at(x + 1, AX - 14, t, `transform-origin:0 0;transform:rotate(-90deg);width:100px;font-size:13px;line-height:15px;font-weight:700;letter-spacing:.4px;color:${COL[s]};${halo}`); }).join('');
// U4: a lane of its own under the frequency scale; the spectrum stays clear
const lane = () => { const last = [-99, -99]; return abs(0, 214, W, 46, '', '', 'background:rgba(2,5,12,.72);border-bottom:1px solid rgba(255,255,255,.1)') + SP.map(([f, t, s]) => { const x = X(f), wd = t.length * 6.9 + 12;
  let r = last.findIndex(e => x - wd / 2 > e); if (r < 0) r = 1; last[r] = x + wd / 2 + 1; const y = 218 + r * 20, on = t === TUNED;
  return at(x - .5, 209, '', `width:1px;height:${y - 208}px;background:${COL[s]}`) + at(x - wd / 2, y, t, `width:${wd}px;height:18px;border-radius:5px;display:flex;align-items:center;justify-content:center;font-size:11px;font-weight:600;${on ? `background:${COL[s]};color:#081020` : `background:rgba(255,255,255,.1);color:${COL[s]}`}`); }).join(''); };
const key = (y = 300) => abs(10, y, null, null, `<span style="font-size:10.5px;${halo}"><b style="color:${COL.c}">■</b> DX cluster &nbsp; <b style="color:${COL.r}">■</b> Reverse Beacon &nbsp; <b style="color:${COL.t}">■</b> from a TCI program</span>`);

const tog = (t, on, sub = '') => `<div class="tog ${on ? 'on' : ''}" style="height:${sub ? 42 : 33}px;margin-top:5px"><span style="font-size:12.5px">${t}${sub ? `<span class="dim" style="display:block;font-size:10px;margin-top:2px">${sub}</span>` : ''}</span><s></s></div>`;
const dot = (c, t) => `<span class="row" style="gap:6px;font-size:11.5px"><i style="width:8px;height:8px;border-radius:50%;background:${c};box-shadow:0 0 8px ${c}"></i>${t}</span>`;
const fld = (l, v) => `<div class="row" style="justify-content:space-between;padding:0 11px;height:33px;margin-top:5px;border-radius:10px;background:rgba(255,255,255,.05)"><span class="dim" style="font-size:11px">${l}</span><span style="font-size:13px;font-weight:600;white-space:nowrap">${v}</span></div>`;
const segN = (items, i) => `<div style="display:flex;gap:2px;height:33px;background:rgba(255,255,255,.06);border-radius:10px;padding:2px;box-sizing:border-box">${items.map((s, k) => `<div style="flex:1;display:flex;align-items:center;justify-content:center;border-radius:8px;font-size:12px;white-space:nowrap;${k === i ? 'background:rgba(63,208,255,.25);color:#3fd0ff' : 'color:#8b97ad'}">${s}</div>`).join('')}</div>`;
const btn = (t, on) => `<div style="height:33px;border-radius:10px;display:flex;align-items:center;justify-content:center;font-size:12.5px;${on ? 'background:rgba(63,208,255,.25);color:#3fd0ff' : 'background:rgba(255,255,255,.08)'}">${t}</div>`;
const GRN = '#3ee07a';
const ago = m => m ? m + ' min' : 'now';
const line = ([f, t, s, m, by, c], wide, h = 30) => `<div class="row" style="height:${h}px;padding:0 9px;gap:9px;border-radius:9px;${t === TUNED ? 'background:rgba(63,208,255,.18)' : 'background:rgba(255,255,255,.04)'};margin-bottom:3px"><i style="width:4px;height:15px;border-radius:2px;background:${COL[s]}"></i><span style="width:62px;font-size:13.5px;font-weight:700">${t}</span><span style="width:58px;font-size:12.5px;font-weight:500">${(f * 1000).toFixed(1)}</span>${wide ? `<span class="dim" style="flex:1;font-size:11px;white-space:nowrap;overflow:hidden">${c}</span>` : '<span style="flex:1"></span>'}<span class="dim" style="font-size:10.5px;white-space:nowrap">${ago(m)}</span></div>`;
const recent = SP.slice().sort((a, b) => a[3] - b[3]);

Object.assign(LAYOUTS, {
  U1: () => ({ html: cv('c', 0, 0, W, 384) + plain() + main() + key(), canvases: [['#c', spec()]] }),
  U2: () => ({ html: cv('c', 0, 0, W, 384) + tags() + main() + key(), canvases: [['#c', spec()]] }),
  U3: () => ({ html: cv('c', 0, 0, W, 384) + flags() + main() + key(), canvases: [['#c', spec()]] }),
  U4: () => ({ html: cv('c', 0, 0, W, 384) + lane() + main() + key(), canvases: [['#c', spec()]] }),
  U5: () => ({ html: cv('c', 0, 0, W, 384) + tags(AX - 12) + main() + key(), canvases: [['#c', SPEC.look3(F0, F1, 0.5, { want: 7, bandplan: true, vfo: V, filt: FL })]] }),
  U6: () => ({ html: cv('c', 0, 0, W, 384) + tags() + main() + at(X(14.0364) - 23, 68, '', 'width:46px;height:46px;border-radius:50%;background:rgba(255,255,255,.16);border:2px solid rgba(255,255,255,.75)') +
    abs(266, 214, 300, null, `<div style="padding:10px 14px"><div class="row" style="justify-content:space-between"><span style="font-size:20px;font-weight:700">3B8XF</span><span class="dim" style="font-size:11px">DX cluster · 1 min ago</span></div>
      <div class="row" style="gap:10px;margin-top:3px;font-size:13px"><span>14 036.4 kHz</span><span class="dim">heard by N7UA</span></div><div style="font-size:12.5px;margin-top:4px;color:#ffd08a">CQ NA, QSX up 1</div></div>`, 'glass', 'background:rgba(10,14,26,.9)'), canvases: [['#c', spec()]] }),
  U7: () => ({ html: cv('c', 0, 0, W, 384) + H.panel('Spots', 'calls on your spectrum: tap one to tune to it', `
      <div class="row" style="gap:18px;margin-top:2px;align-items:flex-start">
        <div style="flex:1">
          <div class="row" style="justify-content:space-between">${lbl('DX CLUSTER', '2px 0 0')}${dot(GRN, 'connected')}</div>
          ${tog('DX cluster', true, 'stations other hams report')}
          ${fld('Your callsign', 'VE7NHW')}${fld('Address', 'dx.da0bcc.de : 7300')}
          <div style="margin-top:5px">${btn('Open the cluster window')}</div>
          ${lbl('ON THE SPECTRUM', '9px 0 4px')}
          ${segN(['5 min', '15 min', '30 min', '1 h', '12 h'], 1)}
          ${fld('Rows of calls', '−&nbsp;&nbsp; 6 &nbsp;&nbsp;+')}
        </div>
        <div style="flex:1">
          <div class="row" style="justify-content:space-between">${lbl('REVERSE BEACON NETWORK', '2px 0 0')}${dot(GRN, 'connected')}</div>
          ${tog('Reverse Beacon spots', true, 'automatic receivers around the world')}
          <div class="row" style="gap:5px"><div style="flex:1">${tog('CW', true)}</div><div style="flex:1">${tog('RTTY', true)}</div></div>
          ${tog('Only stations calling CQ', true)}
          ${fld('Address', 'telnet.reversebeacon.net : 7000')}
          ${lbl('WHEN YOU TAP A CALL', '9px 0 4px')}
          ${segN(['Tune', 'Tune and set the mode'], 1)}
          <div style="margin-top:5px">${btn('Clear all spots')}</div>
        </div>
      </div>`, 96, 640), canvases: [['#c', spec()]] }),
  U8: () => ({ html: cv('c', 0, 0, W, 384) + H.panel('Spots', 'tap a call to tune to it', `
      <div class="row" style="gap:18px;margin-top:4px;align-items:flex-start">
        <div style="flex:1.45"><div style="margin-bottom:6px">${segN(['This band', 'All bands', 'DX cluster', 'Reverse Beacon'], 0)}</div>
          ${recent.slice(0, 8).map(s => line(s, true)).join('')}</div>
        <div style="flex:1">
          <div class="row" style="justify-content:space-between">${lbl('SOURCES', '2px 0 0')}${dot(GRN, '2 connected')}</div>
          ${tog('DX cluster', true)}${tog('Reverse Beacon', true)}
          <div class="row" style="gap:5px"><div style="flex:1">${tog('CW', true)}</div><div style="flex:1">${tog('RTTY', true)}</div></div>
          ${tog('Only CQ', true)}
          ${lbl('CALLS STAY FOR', '8px 0 4px')}${segN(['5 m', '15 m', '1 h', '12 h'], 1)}
          ${fld('Rows on the spectrum', '−&nbsp; 6 &nbsp;+')}
          <div style="margin-top:5px">${btn('Callsign and addresses ›')}</div>
        </div>
      </div>`, 76, 680), canvases: [['#c', spec()]] }),
  U9: () => ({ html: cv('c', 0, 0, W, 384) + tags() + main(CHS) +
    abs(556, 76, 266, 244, `<div style="padding:8px 10px"><div class="row" style="justify-content:space-between;margin-bottom:6px"><span style="font-size:14px;font-weight:600">Spots · 20 m</span><span class="dim" style="font-size:11px">✕</span></div>${recent.slice(0, 6).map(s => line(s, false, 31)).join('')}</div>`, 'glass', 'background:rgba(10,14,26,.86);overflow:hidden'),
    canvases: [['#c', spec()]] }),
  U10: () => ({ html: cv('c', 0, 0, W, 384) + H.panel('DX cluster', 'dx.da0bcc.de : 7300 · VE7NHW', `
      <div style="margin-top:6px;height:258px;border-radius:10px;background:rgba(0,0,0,.5);padding:9px 12px;font:11.5px/19px 'Roboto Mono','DejaVu Sans Mono',monospace;white-space:pre;overflow:hidden">${
        ['<span class="dim">Hello VE7NHW, welcome to the DX cluster</span>', ...SP.filter(s => s[2] === 'c').concat(SP.filter(s => s[2] === 'c').map(s => [s[0] + 7.06, s[1].replace(/\d/, '5'), 'c', 0, s[4], 'tnx QSO'])).slice(0, 11).map((s, i) =>
          `<span style="color:${GRN}">DX de</span> ${(s[4] + ':').padEnd(9)}${(s[0] * 1000).toFixed(1).padStart(8)}  <b style="color:#fff">${s[1].padEnd(9)}</b> ${s[5].padEnd(26)}<span class="dim">18${32 + i}Z</span>`)].join('\n')}</div>
      <div class="row" style="gap:8px;margin-top:8px"><div style="flex:1;height:36px;border-radius:10px;background:rgba(255,255,255,.07);display:flex;align-items:center;padding:0 12px" class="dim">Type a cluster command, e.g. sh/dx 20</div><div style="width:90px">${btn('Send', true)}</div></div>`, 96, 640), canvases: [['#c', spec()]] }),
});
})();
