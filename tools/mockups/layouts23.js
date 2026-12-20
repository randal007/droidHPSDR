// The Apps box, round 2 (Randal, 2026-12-19): A2 (picked 2026-12-06) built now, with the apps not built yet shown
// as "coming soon" and FT8 the first one that works; plus the web page card (deskHPSDR's Extras → web window).
// AP1-AP5: five ways to show "coming soon". Pictures only. shoot.sh OUT AP1 AP2 ...
'use strict';
(() => {
const g = d => `<svg width="62%" height="62%" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`;
const tx = (t, s = 9) => g(`<text x="12" y="${12 + s * 0.36}" font-size="${s}" font-weight="700" fill="#fff" stroke="none" text-anchor="middle" font-family="Roboto">${t}</text>`);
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
  web: ['ATU-100', 'web page · your tuner', '#5b6b85', '#2c374b', g('<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>')],
};
const READY = new Set(['ft8', 'web']);
const TALK = ['ft8', 'js8', 'psk', 'rtty', 'oli', 'jtty', 'wspr', 'sstv'], LISTEN = ['fax', 'nav', 'dsc', 'cw'], TOOLS = ['swr', 'rec', 'chan', 'log'];
const grad = k => `linear-gradient(150deg,${APP[k][2]},${APP[k][3]})`;
const tile = (k, s, r, st = '') => `<div style="width:${s}px;height:${s}px;flex:none;border-radius:${r}px;display:flex;align-items:center;justify-content:center;background:${grad(k)};box-shadow:0 4px 12px rgba(0,0,0,.45),inset 0 1px 0 rgba(255,255,255,.25);${st}">${APP[k][4]}</div>`;
const sect = t => `<div class="lbl" style="margin:0 0 7px;color:#3fd0ff">${t}</div>`;
const SOON = '<span style="font-size:9px;font-weight:600;letter-spacing:.04em;color:#ffd27a;background:rgba(255,179,65,.14);border:1px solid rgba(255,179,65,.4);border-radius:6px;padding:1px 5px;margin-left:6px;vertical-align:2px">SOON</span>';
// style: 'dim' (greyed + SOON tag), 'sub' (subtitle says coming soon), 'outline' (outlined icon, dim), 'badge' (full colour, corner badge)
function card(k, style) {
  const ready = READY.has(k);
  let t = tile(k, 36, 11), name = APP[k][0], sub = APP[k][1], wrap = 'background:rgba(255,255,255,.055)';
  if (!ready && style === 'dim') { t = tile(k, 36, 11, 'filter:grayscale(1);opacity:.45'); wrap += ';opacity:.6'; name += SOON; }
  if (!ready && style === 'sub') { t = tile(k, 36, 11, 'filter:grayscale(1);opacity:.35'); sub = '<span style="color:#ffb341">coming soon</span>'; wrap = 'background:rgba(255,255,255,.03)'; }
  if (!ready && style === 'outline') { t = `<div style="width:36px;height:36px;flex:none;border-radius:11px;display:flex;align-items:center;justify-content:center;box-shadow:inset 0 0 0 1.5px rgba(255,255,255,.28);opacity:.6">${APP[k][4]}</div>`; wrap = 'background:transparent;box-shadow:inset 0 0 0 1px rgba(255,255,255,.08)'; name = `<span style="color:#8b97ad">${name}</span>`; sub = 'coming soon'; }
  let badge = '';
  if (!ready && style === 'badge') badge = '<div style="position:absolute;top:-5px;right:-5px;font-size:8.5px;font-weight:700;color:#04150e;background:#ffb341;border-radius:7px;padding:1px 5px">SOON</div>';
  if (ready) wrap = 'background:rgba(63,208,255,.10);box-shadow:inset 0 0 0 1px rgba(63,208,255,.45)';
  return `<div class="row" style="position:relative;gap:10px;padding:7px 10px;border-radius:12px;${wrap}">${t}<div><div style="font-size:13.5px;font-weight:600;white-space:nowrap">${name}</div><div class="dim" style="font-size:10.5px;margin-top:1px;white-space:nowrap">${sub}</div></div>${badge}</div>`;
}
const station = (extra = '') => `<div class="row" style="gap:10px;padding:9px 12px;border-radius:12px;background:rgba(255,255,255,.055);justify-content:space-between"><span style="font-size:12.5px"><b style="font-weight:600">My station</b> <span class="dim" style="margin-left:8px">VE7NHW · CN89 · used by every app</span></span>${extra}<span style="color:#3fd0ff;font-size:12px">Change</span></div>`;
const head = note => `<div class="row" style="justify-content:space-between;margin-bottom:10px"><span style="font-size:17px;font-weight:500">Apps</span><span class="dim" style="font-size:10.5px">${note}</span></div>`;
const box = inner => cv('c', 0, 0, 832, 384) + window.M7H.dim() + abs(20, 10, 792, 364, `<div style="padding:12px 16px">${inner}</div>`, 'glass', 'border-radius:18px;background:rgba(10,14,26,.96)');
// A2's grid; the web page card as a fifth tool
const grid = style => `<div style="display:grid;grid-template-columns:2fr 1fr 1fr;gap:16px">
  <div>${sect('TALK')}<div style="display:grid;grid-template-columns:1fr 1fr;gap:7px">${TALK.map(k => card(k, style)).join('')}</div></div>
  <div>${sect('LISTEN')}<div class="col" style="gap:7px">${LISTEN.map(k => card(k, style)).join('')}</div></div>
  <div>${sect('TOOLS')}<div class="col" style="gap:7px">${TOOLS.map(k => card(k, style)).join('')}</div></div></div>`;
const rx = () => ({ ...window.M7H.rxSpec(), f0: 14.055e6, f1: 14.095e6, vfo: 14.074e6, filt: [100, 2900] });
const webRow = `<div class="row" style="gap:8px;padding:5px 10px 5px 6px;border-radius:10px;background:rgba(63,208,255,.10);box-shadow:inset 0 0 0 1px rgba(63,208,255,.45)">${tile('web', 26, 8)}<span style="font-size:12px;font-weight:600">ATU-100</span><span class="dim" style="font-size:10px">web page</span></div>`;
const L = (inner) => () => ({ html: box(inner), canvases: [['#c', rx()]] });
Object.assign(LAYOUTS, {
  // greyed, with a small SOON tag; the web page card in the My station row
  AP1: L(head('FT8 first · the others are coming') + grid('dim') + `<div style="margin-top:12px">${station(webRow)}</div>`),
  // the subtitle says "coming soon"; web page as its own row under the grid
  AP2: L(head('tap one that works · the rest are coming soon') + grid('sub') + `<div class="row" style="gap:8px;margin-top:12px"><div style="flex:1">${station()}</div>${webRow.replace('padding:5px 10px 5px 6px', 'padding:8px 12px 8px 8px')}</div>`),
  // outlined, not coloured: colour = works
  AP3: L(head('coloured = works · outlined = coming soon') + grid('outline') + `<div style="margin-top:12px">${station(webRow)}</div>`),
  // full colour with a corner badge
  AP4: L(head('SOON = not built yet') + grid('badge') + `<div style="margin-top:12px">${station(webRow)}</div>`),
  // ready ones first in their own row, the rest in a dim "coming soon" block
  AP5: L(head('') + `${sect('READY')}<div style="display:grid;grid-template-columns:repeat(4,1fr);gap:7px">${['ft8', 'web'].map(k => card(k, 'dim')).join('')}</div>
    <div style="margin-top:12px">${sect('COMING SOON')}</div><div style="display:grid;grid-template-columns:repeat(4,1fr);gap:6px;opacity:.55">${[...TALK.slice(1), ...LISTEN, ...TOOLS].map(k => `<div class="row" style="gap:8px;padding:5px 8px;border-radius:10px;background:rgba(255,255,255,.04)">${tile(k, 24, 7, 'filter:grayscale(1)')}<span style="font-size:12px;white-space:nowrap">${APP[k][0]}</span></div>`).join('')}</div>
    <div style="margin-top:12px">${station()}</div>`),
});
})();
