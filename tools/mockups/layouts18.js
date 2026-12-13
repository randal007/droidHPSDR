// Remote operation (M10) section 2c, round 1, 2026-12-13: the Remote page and what the phone shows
// while it runs the radio through droidhpsdr-server on the PC. B1-B3 three ways to lay out
// Discovery with Direct + Remote, B4 pairing the first time, B5 every message the page can show,
// B6 the main screen while remote, B7 the link lost. Pictures only; addresses invented.
'use strict';
(() => {
const H = window.M7H;
const { lbl, note } = H;
const GRN = '#3ee07a', AMB = '#ffb341', REDC = '#ff6b6b', ACC = '#3fd0ff';
const sh = 'text-shadow:0 1px 3px #000,0 0 8px rgba(0,0,0,.9)';
const fld = (l, v, st = '') => `<div class="row" style="justify-content:space-between;padding:0 11px;height:33px;margin-top:5px;border-radius:10px;background:rgba(255,255,255,.05);${st}"><span class="dim" style="font-size:11px">${l}</span><span style="font-size:13px;font-weight:600;white-space:nowrap">${v}</span></div>`;
const seg = (items, i, h = 34) => `<div style="display:flex;gap:2px;height:${h}px;background:rgba(255,255,255,.06);border-radius:10px;padding:2px;box-sizing:border-box">${items.map((s, k) => `<div style="flex:1;display:flex;align-items:center;justify-content:center;border-radius:8px;font-size:12.5px;white-space:nowrap;${k === i ? `background:rgba(63,208,255,.25);color:${ACC};font-weight:600` : 'color:#8b97ad'}">${s}</div>`).join('')}</div>`;
const btn = (t, kind = '', st = '') => `<div style="height:36px;border-radius:10px;display:flex;align-items:center;justify-content:center;font-size:13px;font-weight:500;${
  kind === 'on' ? `background:rgba(63,208,255,.25);color:${ACC}` : kind === 'go' ? 'background:rgba(62,224,122,.22);color:#3ee07a' : 'background:rgba(255,255,255,.08)'};${st}">${t}</div>`;
const dot = (c, t, fs = 11.5) => `<span class="row" style="gap:6px;font-size:${fs}px"><i style="width:8px;height:8px;border-radius:50%;background:${c};box-shadow:0 0 8px ${c}"></i>${t}</span>`;
const tog = (t, on, sub = '') => `<div class="tog ${on ? 'on' : ''}" style="height:${sub ? 42 : 33}px;margin-top:5px"><span style="font-size:12.5px">${t}${sub ? `<span class="dim" style="display:block;font-size:10px;margin-top:2px">${sub}</span>` : ''}</span><s></s></div>`;
const small = (t, m = '5px 0 0') => `<div class="dim" style="font-size:10.5px;line-height:1.35;margin:${m}">${t}</div>`;
const card = (inner, on, st = '') => `<div style="flex:1;border-radius:14px;padding:10px 12px;${on ? `background:rgba(63,208,255,.08);border:1px solid rgba(63,208,255,.55);box-shadow:0 0 18px rgba(63,208,255,.15)` : 'background:rgba(255,255,255,.035);border:1px solid rgba(255,255,255,.08)'};${st}">${inner}</div>`;
const spec = () => H.rxSpec();
const back = () => cv('c', 0, 0, 832, 384);

// the status block of a connected server (B1, B2)
const linkOk = () => `<div style="margin-top:7px;padding:7px 10px;border-radius:10px;background:rgba(62,224,122,.07);border:1px solid rgba(62,224,122,.25)">
  <div class="row" style="justify-content:space-between">${dot(GRN, 'Connected to the shack PC')}<span class="dim" style="font-size:11px">48 ms · home WiFi</span></div>
  <div class="dim" style="margin-top:4px;font-size:10.5px">HL2+ with IO board found · receive only</div><div class="dim" style="margin-top:2px;font-size:10.5px">server and app both 0.9.4</div></div>`;

// B1: one Discovery sheet, a Direct | Remote switch at the top
const b1 = () => H.panel('Discovery', 'where the radio is', `
  <div style="margin-top:8px">${seg(['Direct: the radio on this phone\'s cable or WiFi', 'Remote: through the shack PC'], 1)}</div>
  <div class="row" style="gap:18px;margin-top:6px;align-items:flex-start">
    <div style="flex:1">
      ${lbl('THE SERVER', '6px 0 0')}
      ${fld('Home address', '192.168.1.20 : 50100')}
      ${fld('Away (Tailscale)', '100.104.107.5 : 50100')}
      ${fld('Pairing key', '•••• •••• •••• 7Q2K')}
      ${small('The phone tries the home address first, then Tailscale.')}
    </div>
    <div style="flex:1">
      ${lbl('THE RADIO', '6px 0 0')}
      ${linkOk()}
      <div class="row" style="gap:8px;margin-top:8px"><div style="flex:1">${btn('Disconnect')}</div><div style="flex:1">${btn('Scan a new key')}</div></div>
      ${small('Disconnecting lets go of the HL2, so deskHPSDR on the PC can use it.')}
    </div>
  </div>`, 96, 640);

// B2: two cards side by side, Direct and Remote, each with its own button
const b2 = () => H.panel('Discovery', 'tap Start on the one you want', `
  <div class="row" style="gap:12px;margin-top:10px;align-items:stretch">
    ${card(`<div class="row" style="justify-content:space-between"><span style="font-size:15px;font-weight:600">Direct</span>${dot('#6b778c', 'off')}</div>
      ${small('The HL2 on this phone\'s Ethernet adapter or WiFi, as today.', '3px 0 2px')}
      ${fld('Ethernet adapter', '169.254.19.221')}${fld('On WiFi', 'radio\'s IP')}
      <div style="margin-top:8px">${btn('Start radio')}</div>
      <div style="margin-top:6px">${btn('Demo band')}</div>`, false)}
    ${card(`<div class="row" style="justify-content:space-between"><span style="font-size:15px;font-weight:600">Remote</span>${dot(GRN, 'connected · 48 ms')}</div>
      ${small('The HL2 at home, run by the shack PC. Works anywhere with Tailscale.', '3px 0 2px')}
      ${fld('Server', 'Shack PC · 192.168.1.20')}${fld('Pairing key', '•••• 7Q2K')}
      <div style="margin-top:8px">${btn('Disconnect', 'on')}</div>
      <div class="row" style="gap:14px;margin-top:8px;font-size:10.5px"><span class="dim">HL2+ · IO board</span><span class="dim">0.9.4 both</span><span class="dim">receive only</span></div>`, true)}
  </div>`, 96, 640);

// B3: a list of saved places, tap one to connect
const place = (icon, name, sub, state, on) => `<div class="row" style="gap:12px;height:56px;padding:0 12px;border-radius:12px;margin-top:6px;${on ? 'background:rgba(63,208,255,.12);border:1px solid rgba(63,208,255,.45)' : 'background:rgba(255,255,255,.045);border:1px solid transparent'}">
  <span style="font-size:22px;width:28px;text-align:center">${icon}</span>
  <div style="flex:1"><div style="font-size:14px;font-weight:600">${name}</div><div class="dim" style="font-size:10.5px;margin-top:2px">${sub}</div></div>${state}</div>`;
const b3 = () => H.panel('Discovery', 'tap a radio to start it', `
  ${place('🏠', 'Shack PC (remote)', 'home 192.168.1.20 · away 100.104.107.5 (Tailscale) · paired', dot(GRN, 'connected · 48 ms'), true)}
  ${place('🔌', 'HL2 on the Ethernet adapter', 'direct · 169.254.19.221', `<span class="dim" style="font-size:11px">no adapter</span>`, false)}
  ${place('📶', 'HL2 on WiFi', 'direct · type its address once', `<span class="dim" style="font-size:11px">›</span>`, false)}
  ${place('🎧', 'Demo band', 'the test recording, sound on the phone', `<span class="dim" style="font-size:11px">›</span>`, false)}
  <div class="row" style="gap:8px;margin-top:10px"><div style="flex:1">${btn('+ Add a remote server')}</div><div style="flex:1">${btn('Disconnect', 'on')}</div></div>
  ${small('Hold a line to edit it or forget it. The radio\'s settings live on the server; the look of the screen stays on the phone.', '7px 0 0')}`, 96, 640);

// a made-up QR code (a pattern, not a real code)
const qr = (x, y, s) => { let h = ''; const n = 25, c = s / n; let seed = 7;
  const rnd = () => (seed = (seed * 9301 + 49297) % 233280) / 233280;
  const finder = (i, j) => [[0, 0], [n - 7, 0], [0, n - 7]].some(([a, b]) => i >= a && i < a + 7 && j >= b && j < b + 7);
  const fon = (i, j) => { for (const [a, b] of [[0, 0], [n - 7, 0], [0, n - 7]]) { const u = i - a, v = j - b; if (u >= 0 && u < 7 && v >= 0 && v < 7) return u === 0 || u === 6 || v === 0 || v === 6 || (u >= 2 && u <= 4 && v >= 2 && v <= 4); } return false; };
  for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) if (finder(i, j) ? fon(i, j) : rnd() < .48) h += `<u style="position:absolute;left:${i * c}px;top:${j * c}px;width:${c + .3}px;height:${c + .3}px;background:#0b1020"></u>`;
  return abs(x, y, s, s, h, '', 'background:#fff;outline:8px solid #fff'); };
const brackets = (x, y, s, c = ACC) => [[0, 0, 'top', 'left'], [1, 0, 'top', 'right'], [0, 1, 'bottom', 'left'], [1, 1, 'bottom', 'right']].map(([a, b, v, hz]) =>
  abs(x + a * (s - 28), y + b * (s - 28), 28, 28, '', '', `border-${v}:3px solid ${c};border-${hz}:3px solid ${c};border-radius:4px`)).join('');

// B4: pairing the first time: point the camera at the server's page
const b4 = () => H.panel('Add a remote server', 'once per phone', `
  <div class="row" style="gap:16px;margin-top:8px;align-items:flex-start">
    <div style="width:250px;height:250px;border-radius:14px;background:linear-gradient(160deg,#2a2f3a,#14161c);position:relative;overflow:hidden"></div>
    <div style="flex:1">
      <div style="font-size:14px;font-weight:600">Scan the code on the server's page</div>
      ${small('On the PC: open the droidHPSDR server page (its icon), <b style="color:#dfe6f2">Connect a phone</b>. The code holds both addresses and the pairing key; the key itself never crosses the internet.', '4px 0 8px')}
      ${lbl('OR TYPE THEM', '6px 0 0')}
      ${fld('Address', '192.168.1.20')}${fld('Pairing key (from the page)', '____ ____ ____ ____', 'opacity:.75')}
      <div class="row" style="gap:8px;margin-top:9px"><div style="flex:1">${btn('Cancel')}</div><div style="flex:1">${btn('Connect', 'go')}</div></div>
    </div>
  </div>`, 96, 640) + abs(124, 84, 250, 250, '', '', 'background:radial-gradient(circle at 50% 45%,rgba(255,255,255,.12),transparent 70%)') +
  qr(186, 130, 126) + brackets(166, 110, 166) + abs(124, 300, 250, 24, `<div style="text-align:center;font-size:11px;${sh}">camera · hold the phone over the code</div>`);

// B5: every message the Remote page can show, in one picture
const msg = (c, head, body) => `<div class="row" style="gap:10px;align-items:flex-start;padding:6px 10px;border-radius:10px;margin-top:4px;background:rgba(255,255,255,.04)">
  <i style="margin-top:4px;width:9px;height:9px;border-radius:50%;flex:none;background:${c};box-shadow:0 0 7px ${c}"></i>
  <div><div style="font-size:12.5px;font-weight:600">${head}</div><div class="dim" style="font-size:10.5px;margin-top:1px">${body}</div></div></div>`;
const b5 = () => H.panel('Remote: what the page can say', 'one line under the server, in place of "Connected"', `
  <div class="row" style="gap:12px;margin-top:4px;align-items:flex-start">
    <div style="flex:1">
      ${msg(ACC, 'Connecting to the shack PC…', 'home address first, then Tailscale')}
      ${msg(GRN, 'Connected · 48 ms · home WiFi', 'HL2+ with IO board · receive only')}
      ${msg(AMB, 'deskHPSDR has the radio', 'close deskHPSDR on the PC; the phone never takes it over')}
      ${msg(AMB, 'Another phone is using it', 'one phone at a time: "Pixel 9" connected 18:20')}
    </div>
    <div style="flex:1">
      ${msg(REDC, 'Server not answering', 'is the PC on? away from home: is Tailscale on, on both?')}
      ${msg(REDC, 'The key doesn\'t match', 'the server got a new key: scan its code again')}
      ${msg(REDC, 'Versions don\'t match', 'app 0.9.4, server 0.9.3: update the server')}
      ${msg(AMB, 'The server can\'t find the HL2', 'power, cable, or the radio\'s address in the server\'s settings')}
    </div>
  </div>`, 96, 640, 12, 362);

// main-screen pieces while remote: the right info block says where the radio is
const infoRemote = (state = 'ok') => abs(180, 14, 84, 54, `<div class="col" style="gap:2px;align-items:center;font-size:10.5px;${sh}"><span style="font-size:15px;font-weight:500">18:42</span><span class="dim">UTC</span></div>`) +
  abs(570, 14, 148, 54, `<div class="col" style="gap:3px;align-items:center;font-size:10.5px;${sh}"><span class="dim">SFI 142 · A 6 · K 2</span>${
    state === 'ok' ? `<span class="row" style="gap:5px;color:${GRN}"><i style="width:7px;height:7px;border-radius:50%;background:${GRN}"></i>REMOTE · 48 ms</span><span class="dim" style="font-size:9.5px">shack PC · Tailscale</span>`
      : `<span class="row" style="gap:5px;color:${AMB}"><i style="width:7px;height:7px;border-radius:50%;background:${AMB}"></i>REMOTE · lost</span><span class="dim" style="font-size:9.5px">trying again (3)</span>`}</div>`);
const CH = [['BAND', '20m'], ['AF', '73'], ['NR', 'NR2', true], ['FILTER', '2.8k'], ['STEP', '10 Hz'], ['TX', '40 %']];

const b6 = () => H.meterCard() + H.tBtns() + H.pill() + infoRemote('ok') + H.chipRow('locked', CH) +
  note(20, 150, 340, `<b style="color:#ffd27a">While remote, the screen is the same</b><br><span class="dim">only the block top right changes: REMOTE, the delay, and which way it's connected (home WiFi or Tailscale), where Direct shows the HL2's address. Tap it for the Remote page. PTT stays locked (receive only until section 7).</span>`);

const b7 = () => H.meterCard() + H.tBtns() + H.pill() + infoRemote('lost') + H.chipRow('locked', CH) +
  abs(0, 76, 832, 246, '', '', 'background:rgba(0,0,0,.55);backdrop-filter:saturate(.4)') +
  abs(226, 160, 380, 62, `<div class="row" style="gap:12px;height:100%;padding:0 14px"><span style="font-size:22px">📡</span><div><div style="font-size:13px;font-weight:600">Link to the shack PC lost</div><div class="dim" style="font-size:10.5px;margin-top:2px">trying again every 2 s · the radio is in receive</div></div></div>`, 'glass', `border-color:rgba(255,179,65,.7);background:rgba(30,20,6,.9)`) +
  note(20, 240, 380, `<b style="color:#ffd27a">The link drops</b><br><span class="dim">the spectrum freezes and dims (no black), a card says so, and the phone keeps trying by itself: home WiFi, then Tailscale. Nothing to tap. The server keeps the HL2 for a while, then lets go.</span>`);

Object.assign(LAYOUTS, {
  B1: () => ({ html: back() + b1(), canvases: [['#c', spec()]] }),
  B2: () => ({ html: back() + b2(), canvases: [['#c', spec()]] }),
  B3: () => ({ html: back() + b3(), canvases: [['#c', spec()]] }),
  B4: () => ({ html: back() + b4(), canvases: [['#c', spec()]] }),
  B5: () => ({ html: back() + b5(), canvases: [['#c', spec()]] }),
  B6: () => ({ html: back() + b6(), canvases: [['#c', spec()]] }),
  B7: () => ({ html: back() + b7(), canvases: [['#c', spec()]] }),
});
})();
