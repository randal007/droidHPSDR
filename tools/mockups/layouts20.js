// Step buttons, 2026-12-15 (Randal): two buttons that move the frequency down / up by the STEP chip's step,
// see-through so they hide little. O1-O12: twelve places for them on the main screen. The camera hole
// (landscape, camera left: x 0-37 dp, y 181-203 dp) is drawn so nothing lands on it. Pictures only.
'use strict';
(() => {
const H = window.M7H;
const W = 832;
const VX = 416;                                            // the VFO line: centred, as the app keeps it (no CTUN)
const SPEC = () => ({ ...H.rxSpec(), f0: 14.115e6, f1: 14.175e6 });   // 14.145 in the middle
const CH = [['BAND', '20m'], ['AF', '73'], ['NR', 'NR2', true], ['FILTER', '2.8k'], ['STEP', '1 kHz'], ['TX', '40 %']];
const main = (chips = CH, pill = H.pill()) => H.meterCard() + H.tBtns() + pill + (chips ? H.chipRow('locked', chips) : '');
const at = (x, y, inner, st = '') => `<div class="a" style="left:${x}px;top:${y}px;${st}">${inner}</div>`;
const chev = (dir, s = 22, a = 0.9) => `<svg width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="rgba(255,255,255,${a})" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round">${dir < 0 ? '<path d="M15 5l-7 7 7 7"/>' : '<path d="M9 5l7 7-7 7"/>'}</svg>`;
// the button: dark glass at about 35 %, a thin light edge, the chevron
const GL = 'background:rgba(10,16,30,.36);border:1px solid rgba(255,255,255,.20);backdrop-filter:blur(3px);box-sizing:border-box;display:flex;align-items:center;justify-content:center';
const round = (x, y, dir, d = 52, st = '') => at(x, y, chev(dir, d * 0.44), `width:${d}px;height:${d}px;border-radius:50%;${GL};${st}`);
const tab = (x, y, dir, w, h, r, st = '') => at(x, y, chev(dir, 24), `width:${w}px;height:${h}px;border-radius:${r};${GL};${st}`);
const hole = () => at(10, 184, '', 'width:16px;height:16px;border-radius:50%;background:#000;box-shadow:0 0 0 1.5px #333');
const halo = 'text-shadow:0 0 3px #000,0 0 3px #000,0 1px 2px #000';
const cap = (id, t) => at(0, 228, `<span style="font-size:11px;color:#c9d2e2;${halo}"><b style="color:#fff">${id}</b> · ${t}</span>`, `width:${W}px;text-align:center`);
const scr = (body, id, t, chips) => ({ html: cv('c', 0, 0, W, 384) + main(chips) + body + hole() + cap(id, t), canvases: [['#c', SPEC()]] });

// a chip row with the STEP chip carrying its own arrows (O4)
const chipArrows = () => abs(10, 328, 812, 46, `<div class="row" style="gap:7px">${CH.slice(0, 4).map(([l, v, on]) => chip(l, v, on)).join('')}
  <div class="row glass" style="height:46px;border-radius:14px;overflow:hidden">
    <div style="width:44px;height:100%;display:flex;align-items:center;justify-content:center;border-right:1px solid rgba(255,255,255,.12)">${chev(-1, 22)}</div>
    <div class="chip" style="background:none;border:none;min-width:70px">STEP<b>1 kHz</b></div>
    <div style="width:44px;height:100%;display:flex;align-items:center;justify-content:center;border-left:1px solid rgba(255,255,255,.12)">${chev(1, 22)}</div></div>
  ${chip('TX', '40 %')}<div style="flex:1"></div>${H.ptt('locked')}</div>`);

// the frequency pill with the arrows built into its ends (O2)
const pillArrows = () => abs(214, 8, 404, 62, `<div class="row" style="height:100%">
  <div style="width:52px;height:100%;display:flex;align-items:center;justify-content:center;border-right:1px solid rgba(255,255,255,.12)">${chev(-1, 24)}</div>
  <div class="row" style="flex:1;gap:10px;justify-content:center"><span class="tag vfoA">A</span>${fq(14.145e6, 34)}
    <div class="col" style="gap:3px"><span class="tag acc">USB</span><span class="tag">2.8k</span></div></div>
  <div style="width:52px;height:100%;display:flex;align-items:center;justify-content:center;border-left:1px solid rgba(255,255,255,.12)">${chev(1, 24)}</div></div>`, 'glass');

// a capsule under the pill: the step between the arrows; a tap on the middle picks the step (O10)
const capsule = () => at(316, 78, `<div class="row" style="height:100%">
  <div style="width:56px;display:flex;justify-content:center">${chev(-1, 20)}</div>
  <div style="flex:1;text-align:center;font-size:13px;font-weight:600;color:#e9eef7">1 kHz</div>
  <div style="width:56px;display:flex;justify-content:center">${chev(1, 20)}</div></div>`, `width:200px;height:38px;border-radius:19px;${GL};justify-content:stretch`);

// the edges of the waterfall as tap zones: no button, a faint chevron (O9)
const edge = (x, dir) => at(x, 200, `<div style="opacity:.55">${chev(dir, 26)}</div>`, `width:58px;height:122px;display:flex;align-items:center;justify-content:center;background:linear-gradient(${dir < 0 ? '90deg' : '270deg'},rgba(255,255,255,.10),transparent)`);

// ---- round 2 (Randal, 2026-12-15: O4 yes; plus a pair under the VFO box, split, each lined up with one of its
// edges, with its own switch in Screen -> SHOW ON SCREEN). Every round-2 picture has O4's chip row too.
const PL = 266, PR = 566, PB = 70;                         // the VFO box: left and right edges, bottom
const r2 = (body, id, t) => ({ html: cv('c', 0, 0, W, 384) + H.meterCard() + H.tBtns() + H.pill() + chipArrows() + body + hole() + cap(id, t), canvases: [['#c', SPEC()]] });
const box = (x, y, w, h, dir, r, inner = chev(dir, 20), st = '') => at(x, y, inner, `width:${w}px;height:${h}px;border-radius:${r};${GL};${st}`);
const stepTxt = (dir, t) => `<span class="row" style="gap:4px;font-size:12px;font-weight:600;color:#e9eef7">${dir < 0 ? chev(-1, 16) + t : t + chev(1, 16)}</span>`;
const sheet = () => H.panel('Screen', 'what the main screen shows', `
  <div class="row" style="gap:14px;margin-top:6px;align-items:flex-start">
    <div style="flex:1">${H.lbl('FFT SIZE (finer = narrower bins, slower)')}${H.seg(['Auto', '1k', '2k'], 'Auto', 30)}<div style="height:4px"></div>${H.seg(['4k', '8k', '16k'], '', 30)}
      ${H.lbl('ZOOM', '10px 0 4px')}<div class="col" style="gap:5px">${H.tog('Save zoom level', true, 'start at the last span')}${H.tog('Preserve narrow peaks', true)}</div></div>
    <div style="flex:1">${H.lbl('SHOW ON SCREEN')}<div class="col" style="gap:5px">
      ${H.tog('Meter', true)}${H.tog('VFO pill', true)}
      ${H.tog('Step arrows under the VFO', true, '', 'box-shadow:inset 0 0 0 1.5px rgba(63,208,255,.8)')}
      ${H.tog('Bottom row', true)}${H.tog('Band plan bar', true)}${H.tog('Info bar', false)}${H.tog('Frequency axis', true)}</div>
      <div class="dim" style="font-size:10.5px;margin-top:6px">The arrows on the STEP chip are always there. Full screen: always.</div></div></div>`);

Object.assign(LAYOUTS, {
  // round 2: the split pair under the VFO box
  O13: () => r2(round(PL, PB + 8, -1, 40) + round(PR - 40, PB + 8, 1, 40), 'O13', 'round, 40 dp, each under a corner of the VFO box'),
  O14: () => r2(box(PL, PB + 6, 64, 34, -1, '17px') + box(PR - 64, PB + 6, 64, 34, 1, '17px'), 'O14', 'short capsules, lined up with the box edges'),
  O15: () => r2(box(PL + 1, PB, 86, 30, -1, '0 0 8px 16px', chev(-1, 20), 'border-top:none') + box(PR - 87, PB, 86, 30, 1, '0 0 16px 8px', chev(1, 20), 'border-top:none'),
    'O15', 'tabs hanging from the box\'s bottom corners, as part of it'),
  O16: () => r2(box(PL, PB + 6, 100, 36, -1, '12px') + box(PR - 100, PB + 6, 100, 36, 1, '12px'), 'O16', 'wide: each a third of the box, the VFO line runs through the gap'),
  O17: () => r2(box(PL, PB + 6, 74, 32, -1, '16px', stepTxt(-1, '1k')) + box(PR - 74, PB + 6, 74, 32, 1, '16px', stepTxt(1, '1k')), 'O17', 'with the step on them: what a tap does'),
  O18: () => r2(round(PL + 3, PB + 8, -1, 34, 'background:rgba(10,16,30,.22);border-color:rgba(255,255,255,.14)') +
    round(PR - 37, PB + 8, 1, 34, 'background:rgba(10,16,30,.22);border-color:rgba(255,255,255,.14)'), 'O18', 'small and fainter (about 22 %)'),
  O19: () => r2(box(PL, PB + 6, 300, 32, 0, '16px', `<div class="row" style="width:100%;justify-content:space-between;padding:0 14px">${chev(-1, 20)}<span class="dim" style="font-size:10.5px">step 1 kHz</span>${chev(1, 20)}</div>`, 'background:rgba(10,16,30,.18)'),
    'O19', 'one strip as wide as the box, arrows at its ends (the middle shows the step)'),
  O20: () => r2(round(PL - 52, 13, -1, 44) + round(PR + 8, 13, 1, 44), 'O20', 'for comparison: beside the box, not under it (O1, a bit smaller)'),
  O21: () => r2(round(PL, PB + 8, -1, 40, 'background:rgba(63,208,255,.35);border-color:rgba(63,208,255,.9);box-shadow:0 0 14px rgba(63,208,255,.5)') + round(PR - 40, PB + 8, 1, 40) +
    at(PL + 48, PB + 16, '<span style="font-size:12px;font-weight:600;color:#3fd0ff;text-shadow:0 0 3px #000,0 0 3px #000">−1 kHz</span>'), 'O21', 'O13 while the left one is held: it lights up, the step shows'),
  O22: () => ({ html: cv('c', 0, 0, W, 384) + H.meterCard() + H.tBtns() + H.pill() + chipArrows() + sheet(), canvases: [['#c', SPEC()]] }),
  O1: () => scr(round(200, 13, -1) + round(580, 13, 1), 'O1', 'either side of the frequency'),
  O2: () => ({ html: cv('c', 0, 0, W, 384) + H.meterCard() + H.tBtns() + pillArrows() + H.chipRow('locked', CH) + hole() + cap('O2', 'built into the ends of the frequency box'), canvases: [['#c', SPEC()]] }),
  O3: () => scr(tab(0, 214, -1, 40, 96, '0 14px 14px 0') + tab(792, 214, 1, 40, 96, '14px 0 0 14px'), 'O3', 'tabs on the screen edges, under the camera hole'),
  O4: () => ({ html: cv('c', 0, 0, W, 384) + H.meterCard() + H.tBtns() + H.pill() + chipArrows() + hole() + cap('O4', 'on the STEP chip itself'), canvases: [['#c', SPEC()]] }),
  O5: () => scr(round(14, 262, -1, 56) + round(762, 262, 1, 56), 'O5', 'one under each thumb: bottom corners'),
  O6: () => scr(round(700, 266, -1) + round(764, 266, 1), 'O6', 'both together, right thumb, over PTT'),
  O7: () => scr(round(14, 266, -1) + round(78, 266, 1), 'O7', 'both together, left thumb, over BAND'),
  O8: () => scr(round(VX - 70, 150, -1, 44) + round(VX + 26, 150, 1, 44), 'O8', 'at the VFO line on the scale (they follow it with CTUN)'),
  O9: () => scr(edge(0, -1) + edge(W - 58, 1), 'O9', 'no buttons: tap the waterfall\'s left or right edge'),
  O10: () => scr(capsule(), 'O10', 'a capsule under the frequency: arrows and the step; tap the step to pick another'),
  O11: () => scr(round(720, 64, -1, 46) + round(774, 64, 1, 46), 'O11', 'top right, under 2D and the menu'),
  O12: () => scr(round(VX - 84, 262, -1) + round(VX + 32, 262, 1), 'O12', 'bottom middle, either side of the VFO line'),
});
})();
