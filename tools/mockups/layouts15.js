// M8 step 1 (CAT), 2026-12-06: deskHPSDR's CAT server (rigctl.c, unchanged) on the phone.
// Q1 the CAT page, Q2 the TCI page, Q3 + Q4 MIDI, R1 + R2 OC outputs, R3 + R4 XVTR. Pictures only.
'use strict';
(() => {
const H = window.M7H;
const { lbl, seg, note } = H;
const GRN = '62,224,122', AMB = '255,179,65';
const V = 14.074e6;
const tog = (t, on, sub = '') => `<div class="tog ${on ? 'on' : ''}" style="height:${sub ? 44 : 34}px;margin-top:6px"><span style="font-size:12.5px">${t}${sub ? `<span class="dim" style="display:block;font-size:10px;margin-top:2px">${sub}</span>` : ''}</span><s></s></div>`;
const dot = (c, t) => `<span class="row" style="gap:6px;font-size:12px"><i style="width:9px;height:9px;border-radius:50%;background:rgb(${c});box-shadow:0 0 8px rgb(${c})"></i>${t}</span>`;
const seg2 = (a, b, i) => `<div class="row" style="gap:2px;height:34px;background:rgba(255,255,255,.06);border-radius:10px;padding:2px">${[a, b].map((t, k) => `<div style="flex:1;display:flex;align-items:center;justify-content:center;border-radius:8px;font-size:12px;${k === i ? 'background:rgba(63,208,255,.25);color:#3fd0ff' : 'color:#8b97ad'}">${t}</div>`).join('')}</div>`;
const segN = (items, i) => `<div style="display:flex;gap:2px;height:34px;background:rgba(255,255,255,.06);border-radius:10px;padding:2px;box-sizing:border-box">${items.map((s, k) => `<div style="flex:1;display:flex;align-items:center;justify-content:center;border-radius:8px;font-size:12px;${k === i ? 'background:rgba(63,208,255,.25);color:#3fd0ff' : 'color:#8b97ad'}">${s}</div>`).join('')}</div>`;
const btn = (t, on) => `<div style="margin-top:7px;height:34px;border-radius:10px;display:flex;align-items:center;justify-content:center;font-size:12.5px;${on ? 'background:rgba(63,208,255,.25);color:#3fd0ff' : 'background:rgba(255,255,255,.08)'}">${t}</div>`;
const dev = (n, how, c, st, b) => `<div class="row" style="justify-content:space-between;padding:6px 10px;border-radius:10px;background:rgba(255,255,255,.05);margin-bottom:5px"><div><div style="font-size:13px;font-weight:600">${n} <span class="dim" style="font-weight:400;font-size:10px">${how}</span></div><div style="margin-top:2px">${dot(c, st)}</div></div><span style="font-size:11.5px;color:#3fd0ff">${b}</span></div>`;
const map = (k, w, a, tx) => `<div class="row" style="justify-content:space-between;padding:8px 10px;border-radius:10px;background:rgba(255,255,255,.05);margin-bottom:5px;font-size:12.5px"><span>${k} <span class="dim" style="font-size:10.5px">${w}</span></span><span style="font-weight:600;${tx ? 'color:#ff6b6b' : ''}">${a}</span></div>`;
const rng = (t, v) => `<div class="row" style="justify-content:space-between;padding:5px 9px;border-radius:8px;background:rgba(255,255,255,.05);font-size:11px"><span class="dim">${t}</span><span>${v}</span></div>`;
const act = (t, on, tx) => `<div style="height:32px;border-radius:8px;display:flex;align-items:center;justify-content:center;font-size:11.5px;${on ? 'background:rgba(63,208,255,.25);color:#3fd0ff' : 'background:rgba(255,255,255,.06)'};${tx ? 'color:#ff6b6b' : ''}">${t}</div>`;
const rxSpec = () => ({ ...H.rxSpec(), f0: 14.055e6, f1: 14.095e6, vfo: V, filt: [100, 2900] });
const OCB = [['GEN', 0], ['136', 0], ['472', 0], ['160', 1], ['80', 66], ['60', 68], ['40', 68], ['30', 72], ['20', 72], ['17', 80], ['15', 80], ['12', 96], ['10', 96]];
const OCN = { 160: [0, 1], 80: [0, 1], 40: [0, 2], 20: [8, 12], 10: [0, 16] };
const dots = (m, c) => [0, 1, 2, 3, 4, 5, 6].map(k => `<i style="width:8px;height:8px;border-radius:50%;background:${m >> k & 1 ? c : 'rgba(255,255,255,.12)'}"></i>`).join('');
const pins = (m, c, dis) => `<div style="display:grid;grid-template-columns:repeat(7,1fr);gap:5px">${[0, 1, 2, 3, 4, 5, 6].map(k => `<div style="height:36px;border-radius:9px;display:flex;align-items:center;justify-content:center;font-size:14px;font-weight:600;opacity:${dis ? .5 : 1};${m >> k & 1 ? `background:${c}40;color:${c};box-shadow:inset 0 0 0 1px ${c}88` : 'background:rgba(255,255,255,.06);color:#8b97ad'}">${k + 1}</div>`).join('')}</div>`;
const oc = lock => {
  const rows = OCB.map(([b, m]) => { const [r, t] = lock ? [m, m] : (OCN[b] || [0, 0]); const on = b === '20';
    return `<div style="display:flex;align-items:center;gap:10px;height:19.5px;padding:0 9px;border-radius:7px;${on ? 'background:rgba(63,208,255,.2)' : ''}"><span style="width:32px;flex:none;font-size:12px;font-weight:600;${on ? 'color:#3fd0ff' : ''}">${b}</span><span style="display:flex;gap:4px;width:80px;flex:none">${dots(r, '#3ee07a')}</span><span style="display:flex;gap:4px;margin-left:8px">${dots(t, '#ff6b6b')}</span></div>`; }).join('');
  const [r, t] = lock ? [72, 72] : OCN[20];
  return { html: cv('c', 0, 0, 832, 384) + H.panel('OC outputs', 'seven switches that follow the band', `
      <div class="row" style="gap:20px;margin-top:4px;align-items:flex-start">
        <div style="width:236px;flex:none">
          <div style="display:flex;gap:10px;padding:0 9px 3px;font-size:10px;color:#8b97ad"><span style="width:32px;flex:none">BAND</span><span style="width:80px;flex:none;color:#3ee07a">RX 1–7</span><span style="margin-left:8px;color:#ff6b6b">TX 1–7</span></div>
          ${rows}
        </div>
        <div style="flex:1">
          ${lbl('FILTER BOARD', '0 0 4px')}${segN(['RX + TX + HPF', 'TX only', 'None'], lock ? 0 : 2)}
          <div style="font-size:11px;margin:6px 0 2px;line-height:14px;color:${lock ? '#8b97ad' : '#ffb341'}">${lock ? 'The filter board uses all seven, so they are only shown here.' : 'Choose None only if your radio has no filter board.'}</div>
          ${lbl('20 m, RECEIVE' + (lock ? '' : ' · on now: 4'), '7px 0 4px')}${pins(r, '#3ee07a', lock)}
          ${lbl('20 m, TRANSMIT', '8px 0 4px')}${pins(t, '#ff6b6b', lock)}
          ${lbl('ALL BANDS, ADDED DURING TUNE', '8px 0 4px')}${pins(lock ? 0 : 64, '#ffb341', lock)}
          <div class="row" style="gap:6px;margin-top:8px"><div style="flex:1">${rng('Full tune', '2800 ms')}</div><div style="flex:1">${rng('Memory tune', '550 ms')}</div></div>
        </div>
      </div>`, 96, 640), canvases: [['#c', rxSpec()]] };
};
const xv = (n, r, on) => `<div class="row" style="justify-content:space-between;padding:9px 11px;border-radius:10px;margin-bottom:5px;${on ? 'background:rgba(63,208,255,.2)' : 'background:rgba(255,255,255,.05)'}"><span style="font-size:13px;font-weight:600;${on ? 'color:#3fd0ff' : ''}">${n}</span><span class="dim" style="font-size:11.5px">${r}</span></div>`;
const fld = (l, v, u = '') => `<div class="row" style="justify-content:space-between;padding:0 11px;height:36px;border-radius:10px;background:rgba(255,255,255,.05);box-sizing:border-box"><span class="dim" style="font-size:11px">${l}</span><span style="font-size:14px;font-weight:600">${v} <span class="dim" style="font-size:10.5px;font-weight:400">${u}</span></span></div>`;
Object.assign(LAYOUTS, {
  Q1: () => ({
    html: cv('c', 0, 0, 832, 384) + H.panel('CAT control', 'lets a logger or digital program run the radio', `
      <div class="row" style="gap:20px;margin-top:4px;align-items:flex-start">
        <div style="flex:1">
          ${tog('CAT server', true, 'off until you turn it on')}
          ${lbl('WHO CAN CONNECT', '10px 0 4px')}${seg2('This phone only', 'My network too', 1)}
          <div style="margin-top:8px;padding:8px 10px;border-radius:10px;background:rgba(255,255,255,.05)">
            <div class="dim" style="font-size:10px">In the other program: Kenwood TS-2000, network</div>
            <div style="font-size:18px;font-weight:600;margin-top:3px">192.168.88.151 : 19090</div></div>
          <div style="margin-top:9px">${dot(GRN, '1 program connected · 192.168.88.5')}</div>
        </div>
        <div style="flex:1">
          ${tog('CAT may transmit', false, 'Transmit enabled and the TX timeout still apply')}
          ${tog('Auto report', false, 'sends frequency and mode changes by itself')}
          ${tog('Ignore CAT during TUNE', true, 'so a program can\'t drop the tune carrier')}
          ${tog('Debug log', false)}
        </div>
      </div>`, 96, 640),
    canvases: [['#c', rxSpec()]],
  }),
  // M8 step 2 (TCI): the same page, with the audio levels
  Q2: () => ({
    html: cv('c', 0, 0, 832, 384) + H.panel('TCI', 'control and audio for digital programs, no cables', `
      <div class="row" style="gap:20px;margin-top:4px;align-items:flex-start">
        <div style="flex:1">
          ${tog('TCI server', true, 'off until you turn it on')}
          ${lbl('WHO CAN CONNECT', '10px 0 4px')}${segN(['This phone only', 'My network too'], 1)}
          <div style="margin-top:8px;padding:8px 10px;border-radius:10px;background:rgba(255,255,255,.05)">
            <div class="dim" style="font-size:10px">In the other program: TCI server address</div>
            <div style="font-size:18px;font-weight:600;margin-top:3px">192.168.88.151 : 40001</div></div>
          <div style="margin-top:9px">${dot(GRN, '1 program connected')}</div>
          ${tog('TCI may transmit', false, 'and change the drive. Separate from CAT\'s switch')}
        </div>
        <div style="flex:1">
          ${lbl('AUDIO TO THE PROGRAM (receive)', '2px 0 4px')}${segN(['0 dB', '−3 dB', '−6 dB', '−12 dB'], 0)}
          ${lbl('AUDIO FROM THE PROGRAM (transmit)', '10px 0 4px')}${segN(['0 dB', '−3 dB'], 1)}
          ${tog('Report TX frequency only', false, 'for split: programs see where you transmit')}
          ${tog('RumLogNG compatibility', false, 'CW commands in capitals')}
          <div class="row" style="gap:6px"><div style="flex:1">${tog('I/Q swap', false)}</div><div style="flex:1">${tog('I/Q conjugate', false)}</div></div>
          ${tog('Debug log', false)}
        </div>
      </div>`, 96, 640),
    canvases: [['#c', rxSpec()]],
  }),
  // M8 step 3 (MIDI): Q3 the page, Q4 one control (a wheel)
  Q3: () => ({
    html: cv('c', 0, 0, 832, 384) + H.panel('MIDI', 'knobs, wheels and buttons, by Bluetooth or USB', `
      <div class="row" style="gap:20px;margin-top:4px;align-items:flex-start">
        <div style="flex:1">
          ${lbl('CONTROLLERS', '2px 0 4px')}
          ${dev('DJControl', 'Bluetooth', GRN, 'Connected', 'Disconnect')}
          ${dev('X-TOUCH MINI', 'USB', '139,151,173', 'Off', 'Connect')}
          ${btn('Find Bluetooth controllers')}
          ${tog('MIDI may transmit', false, 'PTT, TUNE, VOX, CW key, and the drive')}
          ${tog('Ignore controller pairs', false, 'for controllers that send everything twice')}
        </div>
        <div style="flex:1.15">
          <div class="row" style="justify-content:space-between">${lbl('WHAT EACH CONTROL DOES', '2px 0 4px')}<span class="dim" style="font-size:11px">Delete all</span></div>
          ${map('Wheel', 'CC 6 · ch 1', 'VFO')}
          ${map('Knob', 'CC 1 · ch 1', 'AF Gain')}
          ${map('Button', 'Note 10 · any ch', 'PTT', true)}
          ${map('Button', 'Note 29 · ch 1', 'Band 20')}
          ${btn('+ Add a control', true)}
        </div>
      </div>`, 96, 640),
    canvases: [['#c', rxSpec()]],
  }),
  Q4: () => ({
    html: cv('c', 0, 0, 832, 384) + H.panel('MIDI: add a control', 'turn or press it, then choose what it does', `
      <div class="row" style="gap:20px;margin-top:4px;align-items:flex-start">
        <div style="flex:1">
          <div style="padding:8px 12px;border-radius:10px;background:rgba(63,208,255,.12);border:1px solid rgba(63,208,255,.5)">
            <div class="dim" style="font-size:10px">This one moved</div>
            <div style="font-size:17px;font-weight:600;margin-top:2px">Controller 6 · channel 1</div>
            <div class="dim" style="font-size:11px;margin-top:2px">value 66, so far 61 to 68</div></div>
          ${lbl('IT IS A', '8px 0 4px')}${segN(['Button', 'Knob', 'Wheel'], 2)}
          ${lbl('LISTEN ON', '8px 0 4px')}${segN(['Channel 1', 'Any channel'], 0)}
          ${tog('Reverse direction', false)}
          ${lbl('WHEEL VALUES', '8px 0 4px')}
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:4px">${rng('Left', '0 – 63')}${rng('Right', '65 – 127')}${rng('Fast left', '–')}${rng('Fast right', '–')}</div>
        </div>
        <div style="flex:1.15">
          ${lbl('WHAT IT DOES', '2px 0 4px')}
          <div style="display:grid;grid-template-columns:1fr 1fr 1fr;gap:5px">${['VFO', 'VFO A', 'VFO B', 'AF Gain', 'RF Gain', 'AGC Gain', 'RIT', 'XIT', 'Squelch', 'IF Shift', 'IF Width', 'Filter Cut Low', 'Filter Cut High', 'Mic Gain', 'CW Speed'].map((t, k) => act(t, k === 0)).join('')}${['TX Drive', 'Tune Drv', 'VOX Level'].map((t, k) => act(t, false, k < 2)).join('')}</div>
          <div class="row" style="gap:6px;margin-top:10px"><div style="flex:1">${btn('Cancel')}</div><div style="flex:2">${btn('Save', true)}</div></div>
        </div>
      </div>`, 96, 640),
    canvases: [['#c', rxSpec()]],
  }),
  // M8 step 4 (OC outputs): R1 with the filter board (only shown), R2 with none (set by hand)
  R1: () => oc(true),
  R2: () => oc(false),
  // M8 step 5 (XVTR): R3 the page, R4 the screen on 2 m
  R3: () => ({
    html: cv('c', 0, 0, 832, 384) + H.panel('XVTR', 'bands above the radio, through a transverter', `
      <div class="row" style="gap:20px;margin-top:4px;align-items:flex-start">
        <div style="width:236px;flex:none">
          ${lbl('YOUR TRANSVERTER BANDS', '2px 0 4px')}
          ${xv('2 m', '144 – 148 MHz', true)}${xv('70 cm', '432 – 436 MHz')}
          ${btn('+ Add a band', true)}
          <div style="margin-top:12px;padding:8px 11px;border-radius:10px;border:1px solid rgba(255,179,65,.5);font-size:11px;line-height:15px;color:#ffb341">Never tested with a transverter. At your own risk.</div>
        </div>
        <div style="flex:1">
          ${lbl('START FROM', '2px 0 4px')}${segN(['4 m', '2 m', '1.25 m', '70 cm', '23 cm', 'Other'], 1)}
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:6px;margin-top:8px">
            ${fld('Name', '2 m')}${fld('LO', '116.000', 'MHz')}
            ${fld('From', '144.000', 'MHz')}${fld('To', '148.000', 'MHz')}
            ${fld('LO error', '0', 'Hz')}${fld('Gain', '0', 'dB')}</div>${tog('Disable PA', true, 'on: only the HL2\'s low-power output (RF1) transmits')}
          <div style="margin-top:8px;padding:8px 11px;border-radius:10px;background:rgba(62,224,122,.1);font-size:12px;color:#3ee07a">✓ The radio will tune 28.000 to 32.000 MHz</div>
          <div class="row" style="gap:6px;margin-top:2px"><div style="flex:1">${btn('<span style="color:#ff6b6b">Remove</span>')}</div><div style="flex:2">${btn('Save', true)}</div></div>
        </div>
      </div>`, 96, 640),
    canvases: [['#c', rxSpec()]],
  }),
  R4: () => ({
    html: cv('c', 0, 0, 832, 384) + H.meterCard() + H.tBtns() +
      abs(250, 8, 332, 62, `<div class="row" style="gap:10px;justify-content:center;height:100%"><span class="tag vfoA">A</span>${fq(144.2e6, 34)}
        <div class="col" style="gap:3px"><span class="tag acc">USB</span><span class="tag">2.8k</span></div><div class="col" style="font-size:10px;font-weight:700;color:#c9a8ff">XVTR</div></div>`, 'glass') +
      H.chipRow('rx', [['BAND', '2 m'], ['AF', '73'], ['NR', 'NR2', true], ['FILTER', '2.8k'], ['STEP', '10 Hz'], ['TX', '40 %']]),
    canvases: [['#c', { ...H.rxSpec(), f0: 144.18e6, f1: 144.22e6, vfo: 144.2e6, filt: [100, 2900], bandplan: false }]],
  }),
  R5: () => { const b = LAYOUTS.R3(); return { ...b, html: b.html + abs(0, 0, 832, 384, '', '', 'background:rgba(0,0,0,.6)') + abs(206, 74, 420, null, `<div style="padding:18px 20px">
      <div style="font-size:17px;font-weight:600;color:#ffb341">XVTR has never been tested</div>
      <div style="font-size:13px;line-height:19px;margin-top:9px">Nobody has tried this with a real transverter yet. Too much power can damage one, and the paddle keys the radio whatever the app says.<br><b>Proceed at your own risk.</b></div>
      <div class="row" style="gap:8px;margin-top:8px"><div style="flex:1">${btn('Cancel')}</div><div style="flex:1.4">${btn('I understand, go on', true)}</div></div></div>`, 'glass', 'border-radius:16px;background:rgba(14,18,30,.99);border:1px solid rgba(255,179,65,.6)') }; },
});
})();
