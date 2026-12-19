// "Not in Remote", 2026-12-19 (Randal): in Remote, what can't work there is greyed out, with a note if there's room.
// Four ways to show it (I1-I4), each on the Transmit panel (TX chip: HL2+ jack, Mic Boost) and on the CW drawer
// (I1b-I4b: everything but Pitch and Zero beat). Pictures only.
'use strict';
(() => {
const H = window.M7H;
const W = 832;
const AMB = '255,179,65';
const OFF = 'opacity:.36';
const CH = [['BAND', '20m'], ['AF', '62'], ['NR', 'NR2', true], ['FILTER', '2.7k'], ['STEP', '100 Hz'], ['TX', '35 %']];
const back = () => cv('c', 0, 0, W, 384) + H.meterCard() + H.tBtns() + H.pill() + H.chipRow('rx', CH);
const scr = (body, id, t) => ({ html: back() + body + cap(id, t), canvases: [['#c', { ...H.rxSpec(), f0: 14.115e6, f1: 14.175e6 }]] });
const halo = 'text-shadow:0 0 3px #000,0 0 3px #000,0 1px 2px #000';
const cap = (id, t) => abs(0, 300, 470, null, `<span style="font-size:11px;color:#c9d2e2;${halo}"><b style="color:#fff">${id}</b> · ${t}</span>`, '', 'text-align:center');

// the pieces, each with a "greyed" form; how the note shows is the style's
const seg3 = (items, on, offIdx, offMark = '') => `<div class="seg" style="height:30px;align-items:center">${items.map((t, i) =>
  `<b class="${t === on ? 'on' : ''}" style="font-size:11px;${i === offIdx ? OFF + ';text-decoration:line-through' : ''}">${t}${i === offIdx ? offMark : ''}</b>`).join('')}</div>`;
const tog = (t, on, sub, st = '', right = '<s></s>') => `<div class="tog ${on ? 'on' : ''}" style="height:32px;${st}"><span style="font-size:12px">${t}${sub ? `<span class="dim" style="font-size:9.5px;margin-left:6px">${sub}</span>` : ''}</span>${right}</div>`;
const sl = (l, v, p, st = '') => `<div style="${st}">${slider(l, v, p, '100%').replace('width:100%px', 'width:100%')}</div>`;
const note = (t) => `<div style="font-size:9.5px;color:rgba(${AMB},.85);margin:2px 2px 0;line-height:1.3">${t}</div>`;
const tag = `<span style="font-size:8.5px;font-weight:600;letter-spacing:.5px;padding:2px 6px;border-radius:6px;background:rgba(${AMB},.16);color:rgb(${AMB});opacity:1">NOT IN REMOTE</span>`;
const tagS = `<span style="font-size:7.5px;font-weight:600;padding:1px 4px;border-radius:5px;background:rgba(${AMB},.16);color:rgb(${AMB});margin-left:4px">REMOTE</span>`;
const toast = (t) => abs(120, 236, 400, null, `<div class="row" style="gap:8px;font-size:11.5px">${t}</div>`, 'glass', `padding:9px 12px;border-color:rgba(${AMB},.5);background:rgba(10,14,26,.94)`);
const banner = (t) => `<div style="margin:6px 0 4px;padding:7px 9px;border-radius:10px;background:rgba(${AMB},.10);border:1px solid rgba(${AMB},.35);font-size:10px;line-height:1.35;color:#f1dcb8">${t}</div>`;

// ---- the Transmit panel (TxPanel: right top, 290 dp, scrolls) ----
const txPanel = (micSeg, boost, extra = '') => abs(534, 8, 290, 312, `<div class="col" style="gap:4px;padding:10px 12px">
  <div class="row" style="justify-content:space-between"><span style="font-size:15px;font-weight:500">Transmit</span><span class="dim" style="font-size:16px">✕</span></div>
  ${extra}
  ${sl('DRIVE', '35 % · ≈1.7 W', 35)}
  ${tog('Per band', true)}
  ${H.lbl('MICROPHONE', '4px 0 2px')}${micSeg}
  ${sl('MIC GAIN', '+18 dB', 48)}
  ${boost}
  <div class="col" style="gap:4px;margin-top:4px;padding:8px;border-radius:12px;border:1px solid rgba(255,210,122,.6)">
    ${H.lbl('TUNE', '0')}${sl('TUNE DRIVE', '10 % · ≈0.5 W', 10)}
    <div class="row" style="height:34px;justify-content:center;border-radius:12px;background:#0f1624;border:1px solid rgba(255,77,77,.6);color:#ff8a8a;font-weight:600;font-size:13px">TUNE</div></div>
  </div>`, 'glass', 'border-radius:16px;background:rgba(10,14,26,.92);overflow:hidden');
const MICS = ['HL2+ jack', 'Phone', 'Bluetooth'];

// ---- the CW drawer (CwDrawer: right edge, 340 dp, full height) ----
const stepper = (v, u, st) => `<div class="row" style="gap:8px;${st}"><div class="btn" style="width:44px;height:34px;font-size:18px">−</div>
  <div style="flex:1;text-align:center"><span style="font-size:22px;font-weight:500">${v}</span> <span class="dim">${u}</span></div><div class="btn" style="width:44px;height:34px;font-size:18px">+</div></div>`;
const cwDrawer = (o) => abs(492, 0, 340, 384, `<div class="col" style="gap:5px;padding:12px 14px">
  <div class="row" style="justify-content:space-between"><span style="font-size:17px;font-weight:500">CW keyer</span>${o.status}</div>
  ${o.top || ''}
  <div style="${o.offSt}">${H.lbl('SPEED', '4px 0 2px')}${stepper(22, 'WPM', '')}${o.n1 || ''}</div>
  <div style="${o.offSt}">${H.lbl('PADDLE', '4px 0 2px')}${H.seg(['Iambic A', 'Iambic B', 'Straight'], 'Iambic B', 30)}</div>
  ${sl('Pitch · sidetone and receive offset', '600 Hz', 55)}
  <div style="${o.offSt}" class="col">${sl('Sidetone level', '64', 50)}<div style="height:5px"></div>${sl('Hang time · back to receive after', '300 ms', 30)}</div>
  <div class="row" style="gap:6px;margin-top:2px"><div class="btn" style="flex:1;height:34px">Zero beat</div><div class="btn" style="flex:1;height:34px;${o.setSt || ''}">Settings ›${o.setMark || ''}</div></div>
  ${o.bottom || ''}
  </div>`, '', 'height:384px;border-radius:18px 0 0 18px;background:rgba(9,12,22,.94);border:1px solid rgba(255,255,255,.09)');
const dimL = () => abs(0, 0, 492, 384, '', '', 'background:rgba(0,0,0,.33)');
const dot = (c, t) => `<span class="row" style="gap:6px;font-size:10.5px"><span style="width:7px;height:7px;border-radius:50%;background:${c}"></span>${t}</span>`;

const L21 = {
  // I1: greyed, and a short amber line under each greyed control saying why
  I1: () => scr(txPanel(seg3(MICS, 'Phone', 0) + note('HL2+ jack: not in Remote, the shack PC always uses this phone\'s mic'),
    `<div style="${OFF}">${tog('Mic Boost', false, '+20 dB, HL2+ jack')}</div>` + note('Not in Remote: HL2+ jack only')),
    'I1', 'greyed + a line under it: why'),
  I1b: () => scr(dimL() + cwDrawer({ status: dot('#8b97ad', 'Not in Remote'), offSt: OFF, setSt: OFF,
    n1: '', top: note('The paddle and sidetone are at the shack: CW keying from Remote comes later. Pitch and Zero beat still work.') }),
    'I1b', 'greyed + one line at the top: why'),

  // I2: greyed, a small amber NOT IN REMOTE tag where the switch was; a tap on it says why (a toast)
  I2: () => scr(txPanel(seg3(MICS, 'Phone', 0),
    tog('<span style="opacity:.36">Mic Boost</span>', false, '<span style="opacity:.6">+20 dB, HL2+ jack</span>', '', tag)) +
    toast(`<span style="color:rgb(${AMB});font-weight:600;white-space:nowrap">Not in Remote</span><span class="dim">Mic Boost is for the HL2+ jack; the shack PC uses this phone's mic</span>`),
    'I2', 'a tag on the control; tap it: why'),
  I2b: () => scr(dimL() + cwDrawer({ status: tag, offSt: OFF, setSt: OFF }) +
    toast(`<span style="color:rgb(${AMB});font-weight:600;white-space:nowrap">Not in Remote</span><span class="dim">the paddle and sidetone are at the shack</span>`),
    'I2b', 'a tag in the title; tap a grey control: why'),

  // I3: greyed controls without words; one amber box at the top of the panel lists them and says why
  I3: () => scr(txPanel(seg3(MICS, 'Phone', 0), `<div style="${OFF}">${tog('Mic Boost', false, '+20 dB, HL2+ jack')}</div>`,
    banner('<b style="color:rgb(255,179,65)">Remote</b> · greyed: the HL2+ jack and Mic Boost. The shack PC always uses this phone\'s mic.')),
    'I3', 'one box at the top lists what\'s greyed'),
  I3b: () => scr(dimL() + cwDrawer({ status: dot('#8b97ad', 'Remote'), offSt: OFF, setSt: OFF,
    top: banner('<b style="color:rgb(255,179,65)">Remote</b> · the paddle and sidetone are at the shack, so the keyer is greyed. Pitch and Zero beat still work.') }),
    'I3b', 'one box at the top'),

  // I4: no extra rows: the control's own small text turns into the reason, the switch hatched
  I4: () => {
    const hatch = `<s style="${OFF};background:repeating-linear-gradient(45deg,rgba(255,255,255,.18) 0 3px,transparent 3px 6px)"></s>`;
    return scr(txPanel(seg3(MICS, 'Phone', 0),
      tog('<span style="opacity:.45">Mic Boost</span>', false, `<span style="color:rgba(${AMB},.85)">not in Remote</span>`, '', hatch)),
      'I4', 'the control\'s own small text says "not in Remote"');
  },
  I4b: () => scr(dimL() + cwDrawer({ status: `<span style="font-size:10.5px;color:rgba(${AMB},.9)">not in Remote · at the shack</span>`, offSt: OFF, setSt: OFF }),
    'I4b', 'the status line says it'),
};
Object.assign(LAYOUTS, L21);
})();
