// "Report a bug / Request a feature", 2026-12-19 (Randal): a ☰ menu entry (right side, near the bottom) that opens
// a page for bug reports (with the app's logs) and feature requests, sent on as a GitHub issue (way A: the app fills
// in GitHub's new-issue page; the person taps Submit). RP1-RP2: where the button goes; RP3-RP5: the page; RP6: after.
// Pictures only. Ids have two letters (every single letter is taken): shoot.sh OUT RP1 RP2 ...
'use strict';
(() => {
const H = window.M7H;
const W = 832;
const AMB = '255,179,65', ACC = '63,208,255';
const halo = 'text-shadow:0 0 3px #000,0 0 3px #000,0 1px 2px #000';
const cap = (id, t) => abs(0, 368, W, null, `<span style="font-size:10.5px;color:#c9d2e2;${halo}"><b style="color:#fff">${id}</b> · ${t}</span>`, '', 'text-align:center');
const spec = () => ({ ...H.rxSpec(), f0: 14.115e6, f1: 14.175e6 });
const BUG = '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><rect x="7" y="8" width="10" height="12" rx="5"/><path d="M9 8a3 3 0 016 0M12 11v8M7 13H3M21 13h-4M7 17l-3 2M17 17l3 2M7.5 10L5 8M16.5 10L19 8"/></svg>';
const BULB = '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M9 18h6M10 21h4M12 3a6 6 0 00-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0012 3z"/></svg>';

// ---- the menu as it is (Screen.kt MainMenu), with a place for the new button ----
const mb = (t, st = '') => `<div style="height:31px;border-radius:10px;display:flex;align-items:center;justify-content:center;gap:6px;font-size:12px;font-weight:500;background:#0f1624;border:1px solid rgba(255,255,255,.1);${st}">${t}</div>`;
const rep = (t, st = '') => mb(t, `color:rgb(${AMB});border-color:rgba(${AMB},.55);background:rgba(${AMB},.08);${st}`);
const COLS = [['SDR Device', 'Screen', 'Display', 'Meter', 'XVTR', 'Discovery'], ['VFO', 'Band', 'BandStack', 'Mode', 'Memory'],
  ['RX', 'RX Filter', 'Noise', 'AGC'], ['TX', 'PA', 'TX audio', 'VOX', 'PureSignal', 'CW'], ['DSP', 'WDSP EQ', 'Ant', 'OC Output', 'Spots'],
  ['Toolbar', 'CAT', 'TCI', 'MIDI']];
const menu = (lastCol, bottom) => abs(6, 8, 820, 352, `<div class="col" style="gap:6px;padding:12px">
  <div class="row" style="justify-content:space-between"><span style="font-size:16px;font-weight:500">DroidHPSDR - Menu</span><span class="dim" style="font-size:11px">eth0 · 192 kHz · lost 0 · ADC overloads 0</span></div>
  <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:6px">${mb('Close')}${mb('Restart Protocol P1')}${mb('Minimize')}</div>
  <div style="height:1px;background:rgba(255,255,255,.1)"></div>
  <div style="display:grid;grid-template-columns:repeat(6,1fr);gap:6px;align-items:start">${COLS.map((c, i) =>
    `<div class="col" style="gap:6px">${c.map(t => mb(t)).join('')}${i === 5 ? lastCol : ''}</div>`).join('')}</div>
  <div style="height:1px;background:rgba(255,255,255,.1)"></div>
  ${bottom}</div>`, 'glass', 'border-radius:18px;background:rgba(12,17,30,.95)');
const bottomAs = (mid) => `<div style="display:grid;grid-template-columns:1fr 1fr 1fr;gap:6px;align-items:center"><span></span>${mid}<span class="dim" style="font-size:10px;text-align:right">Transmit: M7 step 1 (voice, drive, TUNE)</span></div>`;

// ---- the page (a wide sheet, like CAT or TCI) ----
const field = (label, text, h = 30, ph = false) => `${H.lbl(label, '6px 0 3px')}<div style="min-height:${h}px;padding:7px 10px;border-radius:10px;background:#0b1120;border:1px solid rgba(255,255,255,.12);font-size:12px;line-height:1.4;${ph ? 'color:#5d6880' : ''}">${text}</div>`;
const chk = (on, t, sub = '') => `<div class="row" style="gap:8px;font-size:11.5px;min-height:24px"><span style="width:16px;height:16px;border-radius:4px;${on ? `background:rgb(${ACC});color:#04101a` : 'border:1.5px solid #6b7690'};display:flex;align-items:center;justify-content:center;font-size:11px;font-weight:700">${on ? '✓' : ''}</span><span>${t}${sub ? ` <span class="dim" style="font-size:10px">${sub}</span>` : ''}</span></div>`;
const go = (t) => `<div class="row" style="height:36px;justify-content:center;gap:8px;border-radius:12px;background:rgba(${ACC},.22);color:rgb(${ACC});font-weight:600;font-size:13px;box-shadow:inset 0 0 0 1px rgba(${ACC},.6)">${t}</div>`;
const sheet = (title, body, sub = '') => H.dim() + abs(56, 10, 720, 364, `<div class="col" style="gap:2px;padding:11px 16px">
  <div class="row" style="justify-content:space-between"><span style="font-size:16px;font-weight:500">${title}</span><span class="row" style="gap:12px"><span class="dim" style="font-size:10.5px">${sub}</span><span class="dim" style="font-size:16px">✕</span></span></div>${body}</div>`, 'glass', 'border-radius:18px;background:rgba(10,14,26,.96);overflow:hidden');
const kind = (on) => H.seg([`Bug report`, `Feature request`], on, 30).replace('Bug report', `<span class="row" style="gap:6px;justify-content:center">${BUG} Bug report</span>`).replace('Feature request', `<span class="row" style="gap:6px;justify-content:center">${BULB} Feature request</span>`);
const setup = 'DroidHPSDR 0.9 (c70b39d2) · Galaxy S26 Ultra · Android 17 · Direct, USB Ethernet · HL2+ · IO board';
const LOG = [
  '14:31:58 RX:WDSP SetAnalyzer id=0 afft_size=65536 bin_width=2.930 Hz',
  '14:32:03 netcheck: eth0 · 0 lost · jitter 0.4 ms',
  '14:32:10 vfo: band 20m → 17m',
  '14:32:10 hl2: IO board 0x1D band 7',
  `14:32:11 radio <span style="color:rgb(${AMB})">[address]</span>:1024 started, 192 kHz`,
  '14:32:14 audio: AAudio out 48000 Hz, 256 frames',
  '14:32:19 W/droid: spectrum rows late 3x',
];
const logBox = (n, h = 96) => `<div style="height:${h}px;overflow:hidden;padding:6px 9px;border-radius:10px;background:#060a14;border:1px solid rgba(255,255,255,.1);font:10px/1.45 'Roboto Mono',monospace;color:#9fb0c8">${LOG.slice(-n).join('<br>')}</div>`;
const fine = (t) => `<div class="dim" style="font-size:10px;line-height:1.35;margin-top:4px">${t}</div>`;

const L22 = {
  // RP1: the right column has room under MIDI: the button goes there, in amber so it's found
  RP1: () => ({ html: cv('c', 0, 0, W, 384) + H.dim() + menu(rep(`${BUG} Report bug / idea`), bottomAs(mb('About'))) + cap('RP1', 'under MIDI, right column'),
    canvases: [['#c', spec()]] }),
  // RP2: next to About in the bottom row (things about the app itself)
  RP2: () => ({ html: cv('c', 0, 0, W, 384) + H.dim() + menu('', `<div style="display:grid;grid-template-columns:1fr 1fr 1fr;gap:6px;align-items:center"><span></span><div style="display:grid;grid-template-columns:1fr 1.4fr;gap:6px">${mb('About')}${rep(`${BUG} Report bug / idea`)}</div><span class="dim" style="font-size:10px;text-align:right">Transmit: M7 step 1 (voice, drive, TUNE)</span></div>`) + cap('RP2', 'bottom row, next to About'),
    canvases: [['#c', spec()]] }),

  // RP3: one page, the kind on top; the log on the right, with what's in it
  RP3: () => ({ html: cv('c', 0, 0, W, 384) + sheet('Report a bug or ask for a feature', `${kind('Bug report')}
    <div style="display:grid;grid-template-columns:1.1fr 1fr;gap:14px">
      <div>${field('TITLE', 'Waterfall leans while I drag on 17 m')}${field('WHAT HAPPENED', 'Zoomed in 4x, dragging slowly: the FT8 signals lean to the right. Fine at zoom 1.', 66)}${field('HOW TO MAKE IT HAPPEN (if you know)', 'Zoom 4x, FFT 64k, drag', 30)}</div>
      <div>${H.lbl('SENT WITH IT', '6px 0 3px')}${chk(true, 'This app\'s log', '1,240 lines, this run')}${chk(true, 'Link check log')}${chk(true, 'Last crash', 'none since 12-17')}
        ${H.lbl('LOG, END OF IT', '6px 0 3px')}${logBox(6, 84)}${fine(`Addresses are taken out (<span style="color:rgb(${AMB})">[address]</span>): a GitHub issue is public.`)}</div></div>
    <div style="margin-top:6px">${go('Continue on GitHub ›')}</div>${fine(setup + ' · goes in too')}`, 'needs a free GitHub account') + cap('RP3', 'one page: kind on top, logs on the right'),
    canvases: [['#c', spec()]] }),
  // RP3b: the same page for a feature: no log part
  RP3b: () => ({ html: cv('c', 0, 0, W, 384) + sheet('Report a bug or ask for a feature', `${kind('Feature request')}
    ${field('TITLE', 'A button to swap VFO A and B')}${field('WHAT IT SHOULD DO, AND WHAT YOU\'D USE IT FOR', 'Split on DX pileups: one tap to swap, instead of retyping.', 96)}
    <div style="margin-top:10px">${go('Continue on GitHub ›')}</div>${fine('DroidHPSDR 0.9 (c70b39d2) · Galaxy S26 Ultra · Direct · goes in too')}`, 'needs a free GitHub account') + cap('RP3b', 'RP3 for a feature: no logs'),
    canvases: [['#c', spec()]] }),

  // RP4: first a choice, two big cards; then the form (as RP3 without the switch)
  RP4: () => {
    const card = (ic, t, s) => `<div class="col" style="gap:8px;padding:22px 18px;border-radius:16px;background:rgba(255,255,255,.05);border:1px solid rgba(255,255,255,.12);align-items:center;text-align:center">
      <span style="transform:scale(2.3);margin:14px 0 10px;color:rgb(${AMB})">${ic}</span><span style="font-size:16px;font-weight:600">${t}</span><span class="dim" style="font-size:11px;line-height:1.4">${s}</span></div>`;
    return { html: cv('c', 0, 0, W, 384) + sheet('Report a bug or ask for a feature', `<div style="display:grid;grid-template-columns:1fr 1fr;gap:16px;margin-top:18px">
      ${card(BUG, 'Something doesn\'t work', 'A bug report. The app\'s logs go with it, addresses taken out.')}${card(BULB, 'I\'d like it to…', 'A feature request: what it should do and what you\'d use it for.')}</div>
      ${fine('<div style="text-align:center;margin-top:16px">Both end on DroidHPSDR\'s GitHub page, where anyone can read them. You need a free GitHub account to send.</div>')}`) + cap('RP4', 'first pick one, then the form'),
      canvases: [['#c', spec()]] };
  },

  // RP5: the log shown first, big, so people see what they send (bug only); a step bar on top
  RP5: () => ({ html: cv('c', 0, 0, W, 384) + sheet('Bug report · 2 of 2: what goes with it', `
    <div class="row" style="gap:8px;margin:4px 0 2px">${chk(true, 'This app\'s log')}${chk(true, 'Link check log')}${chk(false, 'Last crash', '(none)')}<span style="flex:1"></span><span class="dim" style="font-size:10.5px">Remote: the server's log too</span></div>
    ${logBox(7, 150)}${fine(`Addresses are taken out (<span style="color:rgb(${AMB})">[address]</span>), and so is the server's pairing key. A GitHub issue is public.`)}
    <div style="display:grid;grid-template-columns:1fr 2fr;gap:8px;margin-top:8px">${mb('‹ Back')}${go('Continue on GitHub ›')}</div>`) + cap('RP5', 'step 2: see the log, then send'),
    canvases: [['#c', spec()]] }),

  // RP6: what happens after "Continue": the file is saved, GitHub opens with everything filled in
  RP6: () => ({ html: cv('c', 0, 0, W, 384) + H.dim() + abs(176, 70, 480, 220, `<div class="col" style="gap:8px;padding:16px 18px">
      <span style="font-size:16px;font-weight:500">Almost there</span>
      <div style="font-size:12px;line-height:1.5">GitHub opens with your report filled in, and the end of the log.<br>
      The whole log is saved in <b>Downloads</b> as<br><span style="font:11px 'Roboto Mono',monospace;color:rgb(${ACC})">DroidHPSDR-log-2026-12-19-1432.txt</span><br>
      On GitHub, tap <b>📎 attach files</b> under the box and pick it, then <b>Submit</b>.</div>
      <div style="display:grid;grid-template-columns:1fr 2fr;gap:8px;margin-top:6px">${mb('Cancel')}${go('Open GitHub ›')}</div></div>`, 'glass', 'border-radius:18px;background:rgba(10,14,26,.97)') + cap('RP6', 'after Continue (bug report)'),
    canvases: [['#c', spec()]] }),
};
Object.assign(LAYOUTS, L22);
})();
