// M8 step 1 (CAT), 2026-12-06: deskHPSDR's CAT server (rigctl.c, unchanged) on the phone.
// Q1 the page, Q2 the main screen while a program is connected. Pictures only.
'use strict';
(() => {
const H = window.M7H;
const { lbl, seg, note } = H;
const GRN = '62,224,122', AMB = '255,179,65';
const V = 14.074e6;
const tog = (t, on, sub = '') => `<div class="tog ${on ? 'on' : ''}" style="height:${sub ? 44 : 34}px;margin-top:6px"><span style="font-size:12.5px">${t}${sub ? `<span class="dim" style="display:block;font-size:10px;margin-top:2px">${sub}</span>` : ''}</span><s></s></div>`;
const dot = (c, t) => `<span class="row" style="gap:6px;font-size:12px"><i style="width:9px;height:9px;border-radius:50%;background:rgb(${c});box-shadow:0 0 8px rgb(${c})"></i>${t}</span>`;
const seg2 = (a, b, i) => `<div class="row" style="gap:2px;height:34px;background:rgba(255,255,255,.06);border-radius:10px;padding:2px">${[a, b].map((t, k) => `<div style="flex:1;display:flex;align-items:center;justify-content:center;border-radius:8px;font-size:12px;${k === i ? 'background:rgba(63,208,255,.25);color:#3fd0ff' : 'color:#8b97ad'}">${t}</div>`).join('')}</div>`;
const rxSpec = () => ({ ...H.rxSpec(), f0: 14.055e6, f1: 14.095e6, vfo: V, filt: [100, 2900] });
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
});
})();
