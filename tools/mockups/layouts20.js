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

Object.assign(LAYOUTS, {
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
