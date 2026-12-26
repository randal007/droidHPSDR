// Hellschreiber (Randal, 2026-12-26: "6 examples of the UI"). HE1-HE6, pictures only. The paper is real: a made-up contact sent and received by our own engine
// (hell_test scene FILE, window.HELL). hell-pictures.sh OUTDIR
'use strict';
(() => {
const W = 832, HH = 384, X0 = 40, ACC = '#3fd0ff', DIM = '#93a0b8', TXT = '#e9eef7', AMB = '#ffcf4a', GRN = '#4be08a', OR = '#ff8a3d';
const T = (t, s = 13, c = TXT, st = '') => `<span style="font-size:${s}px;color:${c};white-space:nowrap;${st}">${t}</span>`;
const C = { on: [ACC, 'rgba(63,208,255,.6)', 'rgba(63,208,255,.2)'], next: ['#ffe3cf', '#d96a25', '#53270f'], red: ['#fff', '#d05060', '#5a1a24'] };
const bt = (t, k = '', st = '', h = 32) => { const [c, b, f] = C[k] || [TXT, '#28344a', '#0f1624'];
  return `<div style="height:${h}px;padding:0 12px;border-radius:10px;display:flex;align-items:center;justify-content:center;font-size:13px;font-weight:600;color:${c};border:1px solid ${b};background:${f};white-space:nowrap;box-sizing:border-box;flex:none;${st}">${t}</div>`; };
const sp = '<div style="flex:1"></div>', row = (x, st = '') => `<div class="row" style="gap:7px;${st}">${x}</div>`, col = (x, st = '') => `<div class="col" style="gap:7px;${st}">${x}</div>`;
const sw = on => `<div style="width:42px;height:24px;flex:none;border-radius:12px;background:${on ? '#22c98a' : '#2a3650'};position:relative"><div style="position:absolute;top:3px;left:${on ? 21 : 3}px;width:18px;height:18px;border-radius:50%;background:#fff"></div></div>`;
const H = t => T(t, 10.5, DIM, 'letter-spacing:.8px;font-weight:600');
const line = (t, r, h = 36) => `<div class="row" style="min-height:${h}px;gap:8px;border-bottom:1px solid rgba(255,255,255,.06)">${T(t, 13)}${sp}${r}</div>`;
const hole = abs(10, 184, 16, 16, '', '', 'border-radius:50%;background:#000;box-shadow:0 0 0 1.5px #333;z-index:9');
const icon2 = `<div style="width:26px;height:26px;border-radius:7px;background:linear-gradient(135deg,#ff9a4a,#c43c1a);display:flex;align-items:center;justify-content:center;font-size:15px;font-weight:800;color:#fff">H</div>`;
const top = (extra, right) => abs(0, 0, W, 40, row(T('‹', 26, DIM) + icon2 + T('Hell', 16, TXT, 'font-weight:600') + bt('20 m · 14.0620', 'on', '', 27) + extra + sp + (right || T('1000 Hz', 12, DIM) + T('17 dB', 13, GRN) + meter(80, 7, 9.6, false)), `height:100%;padding:0 12px 0 ${X0}px`), '', 'background:rgba(8,12,22,.96)');
const macros = (y, wd = W) => abs(0, y, wd, 40, row(bt('Next: report K1ABC', 'next') + (wd < W ? ['CQ', 'Answer', '73'] : ['CQ', 'Answer', 'Report', '73', 'Contest']).map(t => bt(t)).join('') + sp + bt('Edit'), `height:100%;padding:0 12px 0 ${X0}px`));
const entry = (y, l = bt('•••') + bt('QSO')) => abs(0, y, W, 42, row(l + `<div style="flex:1;height:34px;border-radius:17px;background:#1a2028;display:flex;align-items:center;padding:0 15px">${T('text to send', 13, '#66717f')}</div>` + bt('Send', 'next', 'width:76px', 34), `height:100%;padding:0 12px 0 ${X0}px`));

// ---- the paper: window.HELL.cols = [phase, ours, 28 samples hex]
const LO = { dark: { bg: [7, 11, 18], ink: [235, 240, 248], me: [255, 200, 60] }, white: { bg: [244, 241, 232], ink: [22, 22, 26], me: [176, 60, 10] }, tape: { bg: [236, 224, 190], ink: [40, 26, 60], me: [170, 40, 20] } };
const ink = q => { const c = window.HELL.cols[q]; let s = 0; if (c) for (let i = 0; i < 28; i++) s += parseInt(c[2].substr(i * 2, 2), 16) / 63; return s / 28; };
const runs = () => { const c = window.HELL.cols, r = []; c.forEach((x, i) => { const l = r[r.length - 1]; if (l && l.me === !!x[1] && i === l.b) l.b++; else r.push({ me: !!x[1], a: i, b: i + 1 }); }); return r; };
function paint(cvs, o) {
  const s = 3.75, w = parseFloat(cvs.style.width), h = parseFloat(cvs.style.height); cvs.width = w * s; cvs.height = h * s;
  const g = cvs.getContext('2d'), L = LO[o.look], H_ = window.HELL, cw = o.rowH / 14 * H_.wide / 2 , gap = o.gap ?? 7, th = o.twice ? 2 : 1, lh = o.rowH * th + gap + (o.read ? 15 : 0), per = Math.floor((w - 2 * o.pad) / cw);
  const bg = o.clear ? null : L.bg; if (bg) { g.fillStyle = `rgb(${bg})`; g.fillRect(0, 0, cvs.width, cvs.height); }
  let strips = []; for (const r of runs()) { if (o.last && r.b < H_.cols.length - o.last) continue; for (let a = r.a; a < r.b;) { let b = Math.min(r.b, a + per); if (b < r.b) { let best = b, low = 9; for (let q = b; q > b - 34; q--) { const v = ink(q) + ink(q - 1) + ink(q - 2) + ink(q - 3); if (v < low - .15) { low = v; best = q; } } b = best; } strips.push({ me: r.me, a, b }); a = b; } }
  strips = strips.filter(x => x.b - x.a > 6);
  if (o.one) { const n = H_.cols.length; strips = [{ me: false, a: n - per - (o.back || 0), b: n - (o.back || 0) }]; }
  const show = strips.slice(-Math.max(1, Math.floor((h - (o.top || 4)) / lh)) - (o.skip || 0), o.skip ? -o.skip : undefined);
  const px = (q, i) => { const c = H_.cols[q]; return c ? parseInt(c[2].substr(i * 2, 2), 16) / 63 : 0; };
  show.forEach((st, n) => {
    const y0 = (o.top || 4) + n * lh, pw = Math.round((st.b - st.a) * cw * s), ph = Math.round(o.rowH * th * s), im = g.createImageData(pw, ph);
    for (let x = 0; x < pw; x++) { const q = st.a + Math.min(st.b - st.a - 1, Math.floor(x / s / cw)); const c0 = H_.cols[q];
      for (let y = 0; y < ph; y++) { let r = (ph - 1 - y) / ph * 28 * th, v; const mine = c0[1];
        if (o.twice) v = px(q + (r >= 28 ? 1 : 0), Math.floor(r) % 28);
        else { const p = c0[0] + Math.floor(r), k = Math.floor(p / 28); v = px(q + k, ((p % 28) + 28) % 28); }
        const ink = mine ? L.me : L.ink, j = (y * pw + x) * 4, B = L.bg; v = Math.min(1, v * 1.05);
        for (let k = 0; k < 3; k++) im.data[j + k] = B[k] + (ink[k] - B[k]) * v; im.data[j + 3] = o.clear ? Math.min(255, 60 + v * 255) : 255; } }
    g.putImageData(im, Math.round(o.pad * s), Math.round(y0 * s));
    if (o.read) { g.font = `500 ${11.5 * s}px Roboto`; g.fillStyle = st.me ? AMB : (o.look === 'dark' ? '#8fd8b0' : '#1d6b45'); g.fillText(o.read(st, n), (o.pad + 2) * s, (y0 + o.rowH * th + 12) * s); }
  });
}
const paper = (id, x, y, w, h) => `<canvas id="${id}" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px"></canvas>`;
// a waterfall with one Hell signal and its neighbours
function falls(cvs, o) {
  const s = 3.75, w = Math.round(parseFloat(cvs.style.width) * s), h = Math.round(parseFloat(cvs.style.height) * s); cvs.width = w; cvs.height = h;
  const g = cvs.getContext('2d'), im = g.createImageData(w, h); let sd = 5; const rnd = () => (sd = (sd * 16807) % 2147483647) / 2147483647;
  const hz = x => o.f0 + (o.f1 - o.f0) * x / w, sig = [[1000, 60, 1, .5], [1640, 9, .7, .9], [2230, 60, .45, .42]], pal = v => { v = Math.max(0, Math.min(1, v)); return v < .4 ? [6 + v * 40, 14 + v * 120, 34 + v * 260] : v < .75 ? [22 + (v - .4) * 620, 62 + (v - .4) * 420, 138 - (v - .4) * 220] : [239 + (v - .75) * 60, 209 + (v - .75) * 180, 61 + (v - .75) * 700]; };
  const row_ = Math.max(2, Math.round(s * 1.2)); for (let y = 0; y < h; y += row_) { const on = sig.map(q => rnd() < q[3]);
    for (let x = 0; x < w; x += 3) { let v = .10 + .17 * rnd(); sig.forEach((q, i) => { const d = (hz(x) - q[0]) / q[1]; v += on[i] * q[2] * (.55 * Math.exp(-d * d * 1.2) * (.55 + .6 * rnd()) + .5 * Math.exp(-d * d * 60)); });
      const c = pal(v); for (let a = 0; a < 3 && x + a < w; a++) for (let b = 0; b < row_ && y + b < h; b++) { const j = ((y + b) * w + x + a) * 4; im.data[j] = c[0]; im.data[j + 1] = c[1]; im.data[j + 2] = c[2]; im.data[j + 3] = 255; } } }
  g.putImageData(im, 0, 0);
  const X = f => (f - o.f0) / (o.f1 - o.f0) * w; g.fillStyle = 'rgba(255,150,80,.16)'; g.fillRect(X(878), 0, X(1122) - X(878), h); g.fillStyle = OR; g.fillRect(X(878), 0, 3, h); g.fillRect(X(1122), 0, 3, h);
  g.fillStyle = 'rgba(233,238,247,.75)'; g.font = `${10 * s}px Roboto`; for (const f of o.marks || [500, 1000, 1500, 2000, 2500]) g.fillText(f, X(f) - 12 * s, 11 * s);
}
const wf = (id, x, y, w, h) => `<canvas id="${id}" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px"></canvas>`;
const P = (html, canvases) => ({ html: abs(0, 0, W, HH, '', '', 'background:#060a12') + html + hole, canvases });
const paint_ = o => ({ custom: paint, ...o }), falls_ = o => ({ custom: falls, f0: 200, f1: 2800, ...o });
const mode = bt('Feld-Hell ▾', '', '', 27);
const RD = ['VE7XYZ DE K1ABC TNX FOR THE CALL UR RST 579 579', 'NAME JOHN QTH BOSTON, MA HW CPY? KN'];

Object.assign(LAYOUTS, {
  // like PSK31: waterfall above, paper below
  HE1: () => P(top(mode) + wf('w', 0, 40, W, 74) + paper('p', X0 - 6, 116, W - X0 - 4, 180) + macros(298) + entry(340),
    [['#w', falls_({})], ['#p', paint_({ look: 'dark', rowH: 27, pad: 6, gap: 8 })]]),
  // white paper, big, twice as the old machine printed it
  HE2: () => P(top(mode + bt('Line up', '', '', 27) + bt('Twice', 'on', '', 27)) + wf('w', 0, 40, W, 36) + paper('p', X0 - 6, 80, W - X0 - 4, 216) + macros(298) + entry(340),
    [['#w', falls_({ marks: [] })], ['#p', paint_({ look: 'white', rowH: 27, pad: 8, gap: 14, twice: true, top: 8 })]]),
  // paper, and under every strip what the phone read, callsigns to tap
  HE3: () => P(top(mode) + wf('w', 0, 40, W, 50) + paper('p', X0 - 6, 92, W - X0 - 4, 204) + macros(298) + entry(340),
    [['#w', falls_({ marks: [500, 1500, 2000, 2500] })], ['#p', paint_({ look: 'dark', rowH: 26, pad: 6, gap: 8, read: st => readOf(st) })]]),
  // paper left, everything to set on the right
  HE4: () => P(top('') + wf('w', 0, 40, 540, 58) + paper('p', X0 - 6, 100, 540 - X0, 196) + macros(298, 546) + entry(340) +
    abs(548, 40, 284, 298, col(H('MODE') + row(['Feld', 'FM 105', 'FM 245'].map((t, i) => bt(t, i ? '' : 'on', 'flex:1;padding:0', 30)).join('')) + row(['PSK 105', 'PSK 245', 'More ▾'].map(t => bt(t, '', 'flex:1;padding:0', 30)).join('')) +
      line('Line up by itself', sw(1), 32) + line('Black and white swapped', sw(0), 32) + line('Filter', row(bt('−', '', '', 26) + T('245 Hz', 13) + bt('+', '', '', 26)), 32) + line('Contrast', slider('', '', 62, 120), 32) + line('My letters', bt('Hell ▾', 'on', '', 26), 32), 'padding:10px 14px'), '', 'background:#0b111d;border-left:1px solid rgba(255,255,255,.08)'),
    [['#w', falls_({ f0: 400, f1: 2400, marks: [500, 1000, 1500, 2000] })], ['#p', paint_({ look: 'dark', rowH: 27, pad: 6, gap: 8 })]]),
  // the tape: one long strip running through, the page behind it
  HE5: () => P(top(mode) + wf('w', 0, 40, W, 62) + abs(0, 106, W, 84, '', '', 'background:#ece0be;box-shadow:0 5px 18px rgba(0,0,0,.6);border-top:2px dashed #b9a877;border-bottom:2px dashed #b9a877') + paper('t', 0, 116, W, 64) +
    paper('p', X0 - 6, 198, W - X0 - 4, 98) + macros(298) + entry(340),
    [['#w', falls_({})], ['#t', paint_({ look: 'tape', rowH: 58, pad: 0, one: true, top: 3, back: 0 })], ['#p', paint_({ look: 'dark', rowH: 17, pad: 6, gap: 7 })]]),
  // a chat: their strips left, mine right, as pieces of paper
  HE6: () => P(top(mode) + wf('w', 0, 40, W, 50) + chat() + macros(298) + entry(340), [['#w', falls_({ marks: [500, 1500, 2000, 2500] })], ...chatC()]),
});
// what was read: the texts, spread over the strips of their over
const SAID = ['CQ CQ CQ DE K1ABC K1ABC K1ABC PSE K', 'K1ABC DE VE7XYZ VE7XYZ KN', 'VE7XYZ DE K1ABC TNX FOR THE CALL UR RST 579 579 NAME JOHN QTH BOSTON, MA HW CPY? KN', 'K1ABC DE VE7XYZ UR RST 599 599 NAME BOB QTH NELSON BC FHC# 1234 BTU K1ABC DE VE7XYZ KN', 'VE7XYZ DE K1ABC ·· ··· ··· ··· NICE QSO 73 73 SK'];
const over = q => runs().filter(r => r.b - r.a > 40).findIndex(r => q >= r.a && q < r.b);
function readOf(st) { const i = over(st.a), r = runs().filter(x => x.b - x.a > 40)[i]; if (!r) return ''; const t = SAID[i], n = t.length, k = q => Math.round((q - r.a - 22) / (r.b - r.a - 44) * n); return t.slice(Math.max(0, k(st.a)), Math.min(n, k(st.b))); }
const BUB = [[2, 0], [3, 1], [4, 0]];
const cw = h => h / 14 * window.HELL.wide / 2;
function bubbles() { const R_ = runs().filter(r => r.b - r.a > 40), rh = 21; let y = 96; return BUB.map(([i, me]) => { const r = R_[i], per = Math.floor(610 / cw(rh)), lines = Math.ceil((r.b - r.a) / per), w = lines > 1 ? 626 : (r.b - r.a) * cw(rh) + 16, h = lines * (rh + 6) + 8, b = { r, me, per, y, w, h, x: me ? W - 12 - w : X0, rh }; y += h + 7; return b; }); }
const chat = () => bubbles().map((b, i) => `<canvas id="b${i}" style="left:${b.x}px;top:${b.y}px;width:${b.w}px;height:${b.h}px;border-radius:12px"></canvas>`).join('');
const chatC = () => bubbles().map((b, i) => ['#b' + i, { custom: (c, o) => { const all = window.HELL.cols, keep = window.HELL.cols; window.HELL.cols = all.slice(b.r.a, b.r.b); paint(c, { look: b.me ? 'dark' : 'white', rowH: b.rh, pad: 8, gap: 6, top: 7 }); window.HELL.cols = keep; } }]);
})();
