// Remote operation (M10) section 3d, 2026-12-13: where the waterfall's quality over the link is set.
// J1 on the Remote page, J2 in the Display sheet, J3 Auto plus the three, J4 one for home and one for away.
// Figures measured on the simulator (two screens a row): Light 1024 points 15 rows/s, Medium 1024 / 30,
// Full 2048 / 30 (Direct's). Pictures only; addresses invented.
'use strict';
(() => {
const H = window.M7H;
const { lbl, note } = H;
const GRN = '#3ee07a', ACC = '#3fd0ff';
const fld = (l, v, st = '') => `<div class="row" style="justify-content:space-between;padding:0 11px;height:33px;margin-top:5px;border-radius:10px;background:rgba(255,255,255,.05);${st}"><span class="dim" style="font-size:11px">${l}</span><span style="font-size:13px;font-weight:600;white-space:nowrap">${v}</span></div>`;
const seg = (items, i, h = 34) => `<div style="display:flex;gap:2px;height:${h}px;background:rgba(255,255,255,.06);border-radius:10px;padding:2px;box-sizing:border-box">${items.map((s, k) => `<div style="flex:1;display:flex;flex-direction:column;align-items:center;justify-content:center;border-radius:8px;font-size:12.5px;white-space:nowrap;line-height:1.15;${k === i ? `background:rgba(63,208,255,.25);color:${ACC};font-weight:600` : 'color:#8b97ad'}">${s}</div>`).join('')}</div>`;
const btn = (t, kind = '', st = '') => `<div style="height:36px;border-radius:10px;display:flex;align-items:center;justify-content:center;font-size:13px;font-weight:500;${kind === 'on' ? `background:rgba(63,208,255,.25);color:${ACC}` : 'background:rgba(255,255,255,.08)'};${st}">${t}</div>`;
const dot = (c, t, fs = 11.5) => `<span class="row" style="gap:6px;font-size:${fs}px"><i style="width:8px;height:8px;border-radius:50%;background:${c};box-shadow:0 0 8px ${c}"></i>${t}</span>`;
const small = (t, m = '5px 0 0') => `<div class="dim" style="font-size:10.5px;line-height:1.35;margin:${m}">${t}</div>`;
const q3 = (i, h = 44) => seg([
  'Light<span style="font-size:9.5px;font-weight:400;opacity:.8">70 MB/h</span>',
  'Medium<span style="font-size:9.5px;font-weight:400;opacity:.8">140 MB/h</span>',
  'Full<span style="font-size:9.5px;font-weight:400;opacity:.8">260 MB/h</span>'], i, h);
const spec = () => H.rxSpec();
const back = () => cv('c', 0, 0, 832, 384);
const linkOk = () => `<div style="margin-top:7px;padding:7px 10px;border-radius:10px;background:rgba(62,224,122,.07);border:1px solid rgba(62,224,122,.25)">
  <div class="row" style="justify-content:space-between">${dot(GRN, 'Connected · 38 ms · home WiFi')}</div>
  <div class="dim" style="margin-top:4px;font-size:10.5px">HL2 with IO board · receive only</div></div>`;
const serverCol = () => `${lbl('THE SERVER', '6px 0 0')}${fld('Home address', '192.168.1.20')}${fld('Away (Tailscale)', '100.104.107.5')}${fld('Pairing key', '•••• •••• •••• 7Q2K')}`;

// J1: on the Remote page, under the connection
const j1 = () => H.panel('Discovery', 'where the radio is', `
  <div style="margin-top:8px">${seg(['Direct: the radio on this phone\'s cable or WiFi', 'Remote: through the shack PC'], 1)}</div>
  <div class="row" style="gap:18px;margin-top:6px;align-items:flex-start">
    <div style="flex:1">${serverCol()}</div>
    <div style="flex:1">
      ${lbl('THE RADIO', '6px 0 0')}${linkOk()}
      ${lbl('WATERFALL OVER THE LINK', '10px 0 5px')}${q3(2)}
      ${small('Full is what you see on a cable. Light saves mobile data: a blurrier, slower waterfall, the same sound.')}
      <div class="row" style="gap:8px;margin-top:8px"><div style="flex:1">${btn('Disconnect', 'on')}</div><div style="flex:1">${btn('Scan a new key')}</div></div>
    </div>
  </div>`, 96, 640);

// J2: in the Display sheet, a row that's there only in Remote
const j2 = () => H.panel('Display', 'how the spectrum and waterfall look', `
  <div class="row" style="gap:6px;margin-top:8px">${['Spectrum', 'Waterfall', 'Levels', 'Peaks', 'Background'].map((t, k) => `<div style="padding:5px 12px;border-radius:9px;font-size:12px;${k === 1 ? `background:rgba(63,208,255,.2);color:${ACC}` : 'color:#8b97ad;background:rgba(255,255,255,.05)'}">${t}</div>`).join('')}</div>
  <div class="row" style="gap:18px;margin-top:8px;align-items:flex-start">
    <div style="flex:1">
      ${lbl('STYLE', '4px 0 5px')}${seg(['2D', '3D'], 1)}
      ${lbl('THEME', '10px 0 5px')}${seg(['Strength', 'Ocean', 'Fire', 'Mono'], 0)}
      ${lbl('SPEED', '10px 0 5px')}${seg(['Slow', 'Normal', 'Fast'], 1)}
    </div>
    <div style="flex:1;padding:8px 10px;border-radius:12px;border:1px solid rgba(63,208,255,.35);background:rgba(63,208,255,.05)">
      ${lbl('OVER THE LINK · ONLY IN REMOTE', '0 0 5px')}${q3(1)}
      ${small('How much of the waterfall the shack PC sends. Medium: half the detail across, every row.')}
      ${small('Now: 0.31 Mbit/s · 140 MB an hour', '6px 0 0')}
    </div>
  </div>`, 96, 640);

// J3: Auto picks by where you are and how the link is doing; the three to pin it
const j3 = () => H.panel('Discovery', 'where the radio is', `
  <div style="margin-top:8px">${seg(['Direct: the radio on this phone\'s cable or WiFi', 'Remote: through the shack PC'], 1)}</div>
  <div class="row" style="gap:18px;margin-top:6px;align-items:flex-start">
    <div style="flex:1">${serverCol()}</div>
    <div style="flex:1">
      ${lbl('THE RADIO', '6px 0 0')}${linkOk()}
      ${lbl('WATERFALL OVER THE LINK', '10px 0 5px')}
      ${seg(['Auto', 'Light', 'Medium', 'Full'], 0, 36)}
      <div style="margin-top:6px;padding:6px 10px;border-radius:10px;background:rgba(255,255,255,.04)">${dot(ACC, 'Auto: Full now (home WiFi)', 11)}</div>
      ${small('Auto: Full at home, Medium on Tailscale, Light when the link struggles (rows held up). The sound comes first either way.')}
    </div>
  </div>`, 96, 640);

// J4: one for home WiFi, one for away
const j4 = () => H.panel('Discovery', 'where the radio is', `
  <div style="margin-top:8px">${seg(['Direct: the radio on this phone\'s cable or WiFi', 'Remote: through the shack PC'], 1)}</div>
  <div class="row" style="gap:18px;margin-top:6px;align-items:flex-start">
    <div style="flex:1">${serverCol()}</div>
    <div style="flex:1">
      ${lbl('THE RADIO', '6px 0 0')}${linkOk()}
      ${lbl('WATERFALL · AT HOME', '10px 0 5px')}${q3(2, 40)}
      ${lbl('WATERFALL · AWAY (TAILSCALE)', '8px 0 5px')}${q3(0, 40)}
      ${small('The phone uses the one for the way it connected (now: at home).')}
    </div>
  </div>`, 96, 640);

Object.assign(LAYOUTS, {
  J1: () => ({ html: back() + j1(), canvases: [['#c', spec()]] }),
  J2: () => ({ html: back() + j2(), canvases: [['#c', spec()]] }),
  J3: () => ({ html: back() + j3(), canvases: [['#c', spec()]] }),
  J4: () => ({ html: back() + j4(), canvases: [['#c', spec()]] }),
});
})();
