// The Apps box (Randal, 2026-12-06): the X6100 project's apps, built in and redrawn for the phone.
// A1 the menu, A2-A4 three ways to show the apps, A5 FT8, A6 JS8, A7 SSTV. Pictures only.
'use strict';
(() => {
const H = window.M7H;
const V = 14.074e6;
const rx = () => ({ ...H.rxSpec(), f0: 14.055e6, f1: 14.095e6, vfo: V, filt: [100, 2900] });
const look3 = () => SPEC.look3(14.055e6, 14.095e6, 0.5, { want: 7, bandplan: true });
const g = d => `<svg width="62%" height="62%" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`;
const tx = (t, s = 9) => g(`<text x="12" y="${12 + s * 0.36}" font-size="${s}" font-weight="700" fill="#fff" stroke="none" text-anchor="middle" font-family="Roboto">${t}</text>`);
// name, what it does, two colours, picture
const APP = {
  ft8: ['FT8', 'FT8, FT4 and FT2', '#1fa2ff', '#1152c4', tx('FT8', 11)],
  js8: ['JS8', 'keyboard chat, weak signals', '#22c98a', '#0a7a5e', g('<path d="M4 5h16v11H10l-4 4v-4H4z"/><path d="M8 9h8M8 12.3h5"/>')],
  psk: ['PSK31', 'keyboard chat', '#9b6bff', '#5a2fc0', g('<path d="M2 12c2-6 4-6 6 0s4 6 6 0"/><path d="M14 12c2 6 4 6 8 0"/>')],
  rtty: ['RTTY', 'teletype', '#ff9a3d', '#c2571a', g('<path d="M2 16h4V8h4v8h4V8h4v8h4"/>')],
  oli: ['Olivia', 'chat in heavy noise', '#b6c93a', '#6c7f12', g('<path d="M4 18v-3M8 18V9M12 18v-6M16 18V6M20 18v-8"/>')],
  jtty: ['JTTY', 'keyboard chat', '#f06ba8', '#a82a6b', g('<rect x="3" y="7" width="18" height="10" rx="2"/><path d="M7 11h.01M11 11h.01M15 11h.01M8 14h8"/>')],
  wspr: ['WSPR', 'who can hear whom', '#31c7d9', '#0e7386', g('<circle cx="12" cy="12" r="2"/><path d="M7.5 16.5a6.4 6.4 0 0 1 0-9M16.5 7.5a6.4 6.4 0 0 1 0 9M4.6 19.4a10.5 10.5 0 0 1 0-14.8M19.4 4.6a10.5 10.5 0 0 1 0 14.8"/>')],
  sstv: ['SSTV', 'send and get pictures', '#ff5f7a', '#b3213f', g('<rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="8.5" cy="10" r="1.6"/><path d="M4 18l5.5-5 3.5 3 3-2.5 4 4"/>')],
  fax: ['WeFax', 'weather maps', '#5c9dff', '#2b4fa8', g('<path d="M7 17a4 4 0 0 1 .6-7.9 5.2 5.2 0 0 1 10 1.4A3.4 3.4 0 0 1 17.4 17z"/>')],
  nav: ['NAVTEX', 'sea warnings', '#2fb5a6', '#136a66', g('<circle cx="12" cy="5" r="2"/><path d="M12 7v13M8 11h8M4 14c0 4 4 6 8 6s8-2 8-6"/>')],
  dsc: ['DSC', 'ship calls', '#7f93b5', '#3f506f', g('<path d="M3 16h18l-2.5 4h-13z"/><path d="M6 16v-5h9l3 5M9 11V6h3v5"/>')],
  cw: ['CW reader', 'Morse to text', '#ffc93d', '#c08a10', g('<path d="M3 12h1M8 12h7M19 12h1"/>')],
  swr: ['SWR scan', 'antenna check', '#ff7a4d', '#b53a1c', g('<path d="M4 5c3 0 4 13 8 13S17 5 20 5"/><path d="M3 20h18"/>')],
  rec: ['Recorder', 'record what you hear', '#ff4d4d', '#9c1d1d', g('<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="3.4" fill="#fff"/>')],
  chan: ['Channels', 'saved frequencies', '#8d7bff', '#4a3cb0', g('<path d="M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01"/>')],
  log: ['Log', 'all your contacts', '#a8845c', '#654626', g('<path d="M5 4h12a2 2 0 0 1 2 2v14H7a2 2 0 0 1-2-2z"/><path d="M9 9h6M9 13h6"/>')],
};
const tile = (k, s = 46, r = 14) => `<div style="width:${s}px;height:${s}px;flex:none;border-radius:${r}px;display:flex;align-items:center;justify-content:center;background:linear-gradient(150deg,${APP[k][2]},${APP[k][3]});box-shadow:0 4px 12px rgba(0,0,0,.45),inset 0 1px 0 rgba(255,255,255,.25)">${APP[k][4]}</div>`;
const big = (k, s = 46) => `<div class="col" style="align-items:center;gap:5px;width:76px">${tile(k, s)}<span style="font-size:11.5px;font-weight:500;white-space:nowrap">${APP[k][0]}</span></div>`;
const card = k => `<div class="row" style="gap:10px;padding:7px 10px;border-radius:12px;background:rgba(255,255,255,.055)">${tile(k, 36, 11)}<div><div style="font-size:13.5px;font-weight:600">${APP[k][0]}</div><div class="dim" style="font-size:10.5px;margin-top:1px;white-space:nowrap">${APP[k][1]}</div></div></div>`;
const sect = t => `<div class="lbl" style="margin:0 0 7px;color:#3fd0ff">${t}</div>`;
const main = () => H.meterCard() + H.tBtns() + abs(250, 8, 332, 62, `<div class="row" style="gap:10px;justify-content:center;height:100%"><span class="tag vfoA">A</span>${fq(V, 34)}
  <div class="col" style="gap:3px"><span class="tag acc">USB</span><span class="tag">2.8k</span></div></div>`, 'glass');
const CH = [['BAND', '20m'], ['APPS', '16', true], ['AF', '73'], ['NR', 'NR2'], ['FILTER', '2.8k'], ['TX', '40 %']];
const mb = (t, on) => `<div style="height:36px;border-radius:9px;display:flex;align-items:center;justify-content:center;font-size:12px;${on ? 'background:rgba(63,208,255,.25);color:#3fd0ff;font-weight:600;box-shadow:inset 0 0 0 1px rgba(63,208,255,.6)' : 'background:rgba(255,255,255,.07)'}">${t}</div>`;
const COLS = [['SDR Device', 'Screen', 'Display', 'Meter', 'XVTR', 'Discovery'], ['VFO', 'Band', 'BandStack', 'Mode', 'Memory'], ['RX', 'RX Filter', 'Noise', 'AGC'],
  ['TX', 'PA', 'TX audio', 'VOX', 'PureSignal', 'CW'], ['DSP', 'WDSP EQ', 'Ant', 'OC Output', 'Extras'], ['Toolbar', 'CAT', 'TCI', 'MIDI']];
// the bar every app has at the top: back, name, frequency, and what the app is doing
const appBar = (k, freq, mode, right) => abs(0, 0, 832, 46, `<div class="row" style="height:100%;padding:0 12px;gap:11px"><span style="font-size:22px;color:#8b97ad;transform:rotate(180deg);display:flex">${icon('chev', 22, 2)}</span>${tile(k, 30, 9)}
  <span style="font-size:16px;font-weight:600">${APP[k][0]}</span><span style="width:8px"></span>${fq(freq, 22)}<span class="tag acc">${mode}</span><div style="flex:1"></div>${right}</div>`, '', 'background:rgba(8,12,22,.97);border-bottom:1px solid rgba(255,255,255,.09)');
const bt = (t, st = '', w = 0) => `<div style="height:42px;${w ? `width:${w}px` : 'flex:1'};border-radius:12px;display:flex;align-items:center;justify-content:center;font-size:13px;font-weight:500;background:rgba(255,255,255,.08);${st}">${t}</div>`;
const ACC = 'background:rgba(63,208,255,.22);color:#3fd0ff', REDB = 'background:rgba(255,77,77,.16);color:#ff8080;box-shadow:inset 0 0 0 1px rgba(255,77,77,.55)';
const ftLine = ([snr, msg, where, c]) => `<div class="row" style="height:27px;padding:0 10px;gap:10px;border-radius:8px;font-size:13.5px;${c === 'me' ? 'background:rgba(255,77,77,.22)' : c === 'cq' ? 'background:rgba(62,224,122,.12)' : ''}"><span class="dim" style="width:26px;text-align:right;font-size:12px">${snr}</span><span style="flex:1;font-weight:500;white-space:nowrap;color:${c === 'cq' ? '#6df0a0' : c === 'me' ? '#ff9b9b' : '#e9eef7'}">${msg}</span><span class="dim" style="font-size:11px;white-space:nowrap">${where}</span></div>`;
const bub = (t, sub, me) => `<div style="align-self:${me ? 'flex-end' : 'flex-start'};max-width:78%;padding:7px 11px;border-radius:14px;${me ? 'border-bottom-right-radius:4px;background:rgba(34,201,138,.26)' : 'border-bottom-left-radius:4px;background:rgba(255,255,255,.09)'}"><div style="font-size:13.5px;line-height:1.3">${t}</div><div class="dim" style="font-size:9.5px;margin-top:2px;text-align:${me ? 'right' : 'left'}">${sub}</div></div>`;
const stn = (c, sub, t, on, n) => `<div class="row" style="gap:9px;padding:6px 9px;border-radius:11px;${on ? 'background:rgba(34,201,138,.2)' : ''}"><div style="width:30px;height:30px;border-radius:50%;background:#1a2740;display:flex;align-items:center;justify-content:center;font-size:11px;font-weight:600;color:#8fd">${c.slice(0, 2)}</div><div style="flex:1;min-width:0"><div style="font-size:13px;font-weight:600">${c}</div><div class="dim" style="font-size:10px;white-space:nowrap">${sub}</div></div><div class="col" style="align-items:flex-end;gap:3px"><span class="dim" style="font-size:9.5px">${t}</span>${n ? `<span style="font-size:9.5px;background:#22c98a;color:#04150e;border-radius:8px;padding:1px 6px;font-weight:700">${n}</span>` : ''}</div></div>`;
// a made-up picture for SSTV: sunset and hills; part = how much has arrived
function scene(seed, part = 1) {
  return cvs => {
    const dpr = window.devicePixelRatio || 1, w = cvs.clientWidth, h = cvs.clientHeight;
    cvs.width = w * dpr; cvs.height = h * dpr;
    const c = cvs.getContext('2d'); c.scale(dpr, dpr);
    const P = [['#1b2a6b', '#ff8a4c', '#ffd27a', '#233'], ['#0f6fbf', '#8fd0ff', '#eaf6ff', '#1e5a34'], ['#2a1046', '#b0386e', '#ffb06a', '#180c26'], ['#0b1c3a', '#27588f', '#9fd2e8', '#0d2a2a']][seed % 4];
    const gr = c.createLinearGradient(0, 0, 0, h * 0.8); gr.addColorStop(0, P[0]); gr.addColorStop(0.7, P[1]); gr.addColorStop(1, P[2]);
    c.fillStyle = gr; c.fillRect(0, 0, w, h);
    c.fillStyle = 'rgba(255,245,210,.95)'; c.beginPath(); c.arc(w * (0.3 + 0.13 * seed), h * 0.5, h * 0.09, 0, 7); c.fill();
    for (let k = 0; k < 3; k++) {
      c.fillStyle = P[3]; c.globalAlpha = 0.45 + 0.27 * k; c.beginPath(); c.moveTo(0, h);
      for (let x = 0; x <= w; x += 2) c.lineTo(x, h * (0.62 + 0.11 * k) + Math.sin(x / w * (5 + k * 2) + seed * 2 + k) * h * 0.06);
      c.lineTo(w, h); c.fill();
    }
    c.globalAlpha = 1;
    c.strokeStyle = '#101010'; c.lineWidth = h / 110; c.beginPath(); c.moveTo(w * 0.78, h * 0.9); c.lineTo(w * 0.78, h * 0.22);
    c.moveTo(w * 0.66, h * 0.26); c.lineTo(w * 0.9, h * 0.26); c.moveTo(w * 0.69, h * 0.33); c.lineTo(w * 0.87, h * 0.33); c.stroke();
    c.font = `700 ${h * 0.1}px Roboto`; c.fillStyle = '#fff'; c.strokeStyle = 'rgba(0,0,0,.7)'; c.lineWidth = h / 60;
    const t = ['CQ SSTV', 'K1ABC', 'VK2XYZ', 'JA1XYZ'][seed % 4]; c.strokeText(t, w * 0.05, h * 0.15); c.fillText(t, w * 0.05, h * 0.15);
    if (part < 1) {
      c.fillStyle = '#0b0f18'; c.fillRect(0, h * part, w, h);
      c.fillStyle = '#ff5f7a'; c.fillRect(0, h * part - 1, w, 2);
    }
  };
}

Object.assign(LAYOUTS, {
  // the menu, with the Apps button
  A1: () => ({
    html: cv('c', 0, 0, 832, 384) + H.dim() + abs(20, 18, 792, 348, `<div style="padding:12px 14px">
      <div class="row" style="justify-content:space-between;margin-bottom:8px"><span style="font-size:16px;font-weight:500">droidHPSDR - Menu</span><span class="dim" style="font-size:11px">eth0 · 192 kHz</span></div>
      <div style="display:grid;grid-template-columns:repeat(4,1fr);gap:6px">${mb('Close')}${mb('Restart Protocol P1')}${mb('Iconify')}${mb(`<span class="row" style="gap:8px">${icon('grid', 17, 2)} Apps</span>`, true)}</div>
      <div style="height:1px;background:rgba(255,255,255,.1);margin:8px 0"></div>
      <div style="display:grid;grid-template-columns:repeat(6,1fr);gap:6px">${COLS.map(c => `<div class="col" style="gap:5px">${c.map(t => mb(t).replace('36px', '33px')).join('')}</div>`).join('')}</div></div>`, 'glass', 'border-radius:18px;background:rgba(12,17,30,.95)'),
    canvases: [['#c', rx()]],
  }),
  // 1: a page of cards, by what they're for
  A2: () => ({
    html: cv('c', 0, 0, 832, 384) + H.dim() + abs(20, 10, 792, 364, `<div style="padding:12px 16px">
      <div class="row" style="justify-content:space-between;margin-bottom:10px"><span style="font-size:17px;font-weight:500">Apps</span><span class="dim" style="font-size:10.5px">hold one to put it on the bottom row</span></div>
      <div style="display:grid;grid-template-columns:2fr 1fr 1fr;gap:16px">
        <div>${sect('TALK')}<div style="display:grid;grid-template-columns:1fr 1fr;gap:7px">${['ft8', 'js8', 'psk', 'rtty', 'oli', 'jtty', 'wspr', 'sstv'].map(card).join('')}</div></div>
        <div>${sect('LISTEN')}<div class="col" style="gap:7px">${['fax', 'nav', 'dsc', 'cw'].map(card).join('')}</div></div>
        <div>${sect('TOOLS')}<div class="col" style="gap:7px">${['swr', 'rec', 'chan', 'log'].map(card).join('')}</div></div>
      </div>
      <div class="row" style="gap:10px;margin-top:14px;padding:9px 12px;border-radius:12px;background:rgba(255,255,255,.055);justify-content:space-between"><span style="font-size:12.5px"><b style="font-weight:600">My station</b> <span class="dim" style="margin-left:8px">VE7NHW · CN89 · used by every app</span></span><span style="color:#3fd0ff;font-size:12px">Change</span></div></div>`, 'glass', 'border-radius:18px;background:rgba(10,14,26,.96)'),
    canvases: [['#c', rx()]],
  }),
  // 2: like the phone's own app screen, over the live waterfall
  A3: () => ({
    html: cv('c', 0, 0, 832, 384) + abs(0, 0, 832, 384, '', '', 'background:rgba(4,7,14,.55);backdrop-filter:blur(5px)') +
      abs(0, 10, 832, 34, `<div class="row" style="justify-content:center;gap:12px;height:100%">${fq(V, 20)}<span class="tag acc">USB</span><span class="tag grn">receiving</span></div>`) +
      abs(76, 56, 680, 300, `<div style="display:grid;grid-template-columns:repeat(8,1fr);row-gap:26px;justify-items:center">${['ft8', 'js8', 'psk', 'rtty', 'oli', 'jtty', 'wspr', 'sstv'].map(k => big(k, 58)).join('')}${['fax', 'nav', 'dsc', 'cw', 'swr', 'rec', 'chan', 'log'].map(k => big(k, 58)).join('')}</div>`) +
      abs(216, 282, 400, 78, `<div class="row" style="gap:16px;justify-content:center;height:100%">${['ft8', 'js8', 'sstv', 'fax', 'log'].map(k => tile(k, 50, 15)).join('')}</div>`, 'glass', 'border-radius:24px') +
      abs(216, 364, 400, 14, '<div class="dim" style="text-align:center;font-size:10px">your favourites</div>'),
    canvases: [['#c', look3()]],
  }),
  // 3: a row that slides up over the waterfall; the radio stays usable
  A4: () => ({
    html: cv('c', 0, 0, 832, 384) + main() + H.chipRow('rx', CH) +
      abs(10, 222, 812, 98, `<div style="padding:10px 14px"><div class="row" style="gap:5px;justify-content:space-between">${['ft8', 'js8', 'psk', 'rtty', 'sstv', 'wspr', 'fax', 'nav', 'cw', 'rec'].map(k => big(k, 46)).join('')}</div></div>`, 'glass', 'border-radius:20px;background:rgba(10,16,30,.82)') +
      abs(780, 222, 42, 98, `<div class="row" style="height:100%;justify-content:flex-end;padding-right:6px;color:#8b97ad">${icon('chev', 20, 2)}</div>`, '', 'background:linear-gradient(90deg,rgba(10,16,30,0),rgba(10,16,30,.95));border-radius:0 20px 20px 0'),
    canvases: [['#c', look3()]],
  }),
  // FT8
  A5: () => ({
    html: appBar('ft8', V, 'FT8', `<span class="dim" style="font-size:12px">heard <b style="color:#e9eef7">23</b></span><div style="width:104px;height:8px;border-radius:4px;background:rgba(255,255,255,.1);overflow:hidden"><div style="width:62%;height:100%;background:#3fd0ff"></div></div><span style="font-size:13px">18:42:09</span>`) +
      cv('w', 0, 46, 832, 92) +
      abs(0, 46, 832, 92, '', '', 'background:linear-gradient(180deg,transparent 70%,rgba(5,7,13,.85))') +
      abs(404, 46, 16, 92, '<div style="position:absolute;top:2px;left:-9px;font-size:10px;font-weight:700;background:#ff4d4d;border-radius:5px;padding:1px 6px">TX</div>', '', 'border-left:2px solid #ff4d4d;border-right:2px solid #ff4d4d;background:rgba(255,77,77,.2)') +
      abs(0, 138, 500, 246, `<div style="padding:6px 8px">${[['−3', 'CQ K1ABC FN42', '🇺🇸 USA · 3 990 km', 'cq'], ['−11', 'VE7NHW W9XYZ −08', '🇺🇸 USA · calling you', 'me'], ['−7', 'CQ DX JA1XYZ PM95', '🇯🇵 Japan · 7 560 km', 'cq'], ['−15', 'DL1ABC G4XYZ RR73', '🇬🇧 England', ''], ['+2', 'CQ VK2ABC QF56', '🇦🇺 Australia · new!', 'cq'], ['−18', 'EA5XYZ N5ABC R−14', '🇺🇸 USA', ''], ['−9', 'W9XYZ K4ABC EM73', '🇺🇸 USA', ''], ['−21', 'CQ ZL1ABC RF73', '🇳🇿 New Zealand', 'cq']].map(ftLine).join('')}</div>`, '', 'background:#070b14') +
      abs(500, 138, 332, 246, `<div style="padding:10px 14px">
        <div class="row" style="justify-content:space-between"><div><div class="lbl">TALKING TO</div><div style="font-size:24px;font-weight:600;margin-top:2px">W9XYZ</div></div><div style="text-align:right;font-size:11px;line-height:1.5" class="dim">they hear you <b style="color:#6df0a0">−8</b><br>you hear them <b style="color:#6df0a0">−11</b></div></div>
        <div class="row" style="gap:4px;margin:9px 0 4px">${[1, 1, 2, 0, 0].map(s => `<div style="flex:1;height:5px;border-radius:3px;background:${s === 1 ? '#3ee07a' : s === 2 ? '#ffb341' : 'rgba(255,255,255,.12)'}"></div>`).join('')}</div>
        <div class="row" style="justify-content:space-between;font-size:12px"><span class="dim">sending next</span><b style="font-weight:600;color:#ffb341">W9XYZ VE7NHW R−11</b></div>
        <div class="row" style="gap:7px;margin-top:12px">${bt('CQ', ACC)}${bt('CQ only')}${bt('Map')}</div>
        <div class="row" style="gap:7px;margin-top:7px">${bt('Log')}${bt('Band')}${bt('Stop', REDB)}</div></div>`, '', 'background:#0a101c;border-left:1px solid rgba(255,255,255,.08)'),
    canvases: [['#w', { f0: 14.074e6, f1: 14.0771e6, parts: [{ kind: 'wf2d', h: 1, pal: 'x6100', lo: -119, hi: -78 }], axis: 'none', dt: 0.42, res: 1 }]],
  }),
  // JS8, as a chat app
  A6: () => ({
    html: appBar('js8', 14.078e6, 'JS8 · Normal', `<span class="tag grn">heartbeat 8:12</span><span class="tag">Inbox 2</span><span class="ico" style="width:30px">${icon('dots', 22, 2.4)}</span>`) +
      abs(0, 46, 252, 338, `<div style="padding:8px">${[['@ALLCALL', 'everyone on this frequency', 'now', 0, 3], ['W9XYZ', '−8 dB · 2 590 km', '1 min', 1], ['K1ABC', '−14 dB · 3 990 km', '4 min', 0, 1], ['VE3XYZ', '−17 dB · 3 360 km', '9 min'], ['N5ABC', '−21 dB · 2 890 km', '12 min'], ['KH6XYZ', '−19 dB · 4 350 km', '26 min']].map(a => stn(...a)).join('')}</div>`, '', 'background:#080d17;border-right:1px solid rgba(255,255,255,.08)') +
      cv('w', 252, 46, 580, 54) +
      abs(252, 100, 580, 222, `<div class="col" style="gap:7px;padding:10px 14px;height:100%;justify-content:flex-end">
        ${bub('W9XYZ DE VE7NHW HELLO, HOW COPY?', '18:38', true)}${bub('GOOD COPY, SNR −08. NAME IS BOB, MADISON WI', '18:40 · −8 dB', false)}${bub('TNX BOB. RUNNING A PHONE AND A HERMES LITE', '18:41 · sent', true)}${bub('A PHONE? WOW, FB! WHAT ANTEN<span style="opacity:.5">▍</span>', 'arriving now…', false)}</div>`, '', 'background:#060a12') +
      abs(252, 322, 580, 62, `<div class="row" style="gap:8px;padding:9px 12px">
        ${bt('SNR?', '', 58)}${bt('Grid?', '', 58)}<div style="flex:1;height:42px;border-radius:21px;background:rgba(255,255,255,.08);display:flex;align-items:center;padding:0 16px;font-size:13.5px">A DIPOLE AT 10 M<span style="color:#3fd0ff">▏</span><span style="flex:1"></span><span class="dim" style="font-size:10.5px">30 s on the air</span></div>${bt('Send', 'background:#22c98a;color:#04150e;font-weight:700', 78)}</div>`, '', 'background:#0a101c;border-top:1px solid rgba(255,255,255,.08)'),
    canvases: [['#w', { f0: 14.078e6, f1: 14.081e6, parts: [{ kind: 'wf2d', h: 1, pal: 'x6100', lo: -119, hi: -80 }], axis: 'none', dt: 0.5, res: 1 }]],
  }),
  // SSTV
  A7: () => ({
    html: appBar('sstv', 14.23e6, 'USB', '<span class="tag amb">receiving · Scottie 1 · 64 %</span>') +
      abs(0, 46, 832, 338, '', '', 'background:#070b14') + cv('p', 14, 58, 400, 314) +
      abs(430, 56, 390, 20, '<div class="lbl">RECEIVED TODAY</div>') +
      cv('g1', 430, 78, 186, 112) + cv('g2', 626, 78, 186, 112) + cv('g3', 430, 200, 186, 112) +
      abs(626, 200, 186, 112, '<div class="col" style="height:100%;align-items:center;justify-content:center;gap:6px;color:#ff8a9d"><span style="font-size:30px;line-height:1">+</span><span style="font-size:12px">Send a picture</span><span class="dim" style="font-size:10px">camera or gallery</span></div>', '', 'border-radius:10px;border:1.5px dashed rgba(255,95,122,.55);background:rgba(255,95,122,.07)') +
      abs(430, 324, 382, 48, `<div class="row" style="gap:7px">${bt('Save')}${bt('Share')}${bt('Reply with this')}${bt('Mode: Auto')}</div>`),
    canvases: [['#p', { custom: scene(0, 0.64) }], ['#g1', { custom: scene(1) }], ['#g2', { custom: scene(2) }], ['#g3', { custom: scene(3) }]],
  }),
});
})();
