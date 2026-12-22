// The FT8 map with eye candy (Randal, 2026-12-21: the map was made for the X6100's small processor, the S26 can do
// far more). WM1-WM12, all in G2's frame. The base is a WebGL shader, as the phone would draw it; the pictures are
// NASA's (day: Blue Marble, night: Black Marble 2016) and Natural Earth's relief, in maps/nasa (not in git: README in
// map-candy.sh). ?t=0..1 moves the pulses (map-candy.sh makes a film of them). Pictures only.
'use strict';
(() => {
const F = () => window.FT8M;
const T = +(new URLSearchParams(location.search).get('t') || 0.62);
const D2 = Math.PI / 180;
const HOME = [49.5, -123, 'VE7NHW'];
const g4 = g => [(g.charCodeAt(1) - 65) * 10 - 90 + +g[3] + 0.5, (g.charCodeAt(0) - 65) * 20 - 180 + 2 * +g[2] + 1];
const ST = { K1ABC: 'FN42', W9XYZ: 'EN52', JA1XYZ: 'PM95', N4ABC: 'EM75', DL2ABC: 'JO62', VK3XYZ: 'QF22', KD9ABC: 'EN61', EA5XYZ: 'IM98', K0XYZ: 'EN34', W5ABC: 'EM12', ZL2ABC: 'RF80',
  VE3ABC: 'FN03', KB2XYZ: 'FN30', KH6ABC: 'BL11', AA4ABC: 'EM73', PY2XYZ: 'GG66', LU1ABC: 'GF05', W8XYZ: 'EN80', G4ABC: 'IO91', XE1ABC: 'EK09', KC1ABC: 'FN31', F5XYZ: 'JN18', KL7XYZ: 'BP51',
  N2ABC: 'FN20', OH2XYZ: 'KP20', W6XYZ: 'CM97', HL1ABC: 'PM37' };
const KINDS = { K1ABC: 'cq', JA1XYZ: 'cq', VK3XYZ: 'cq', ZL2ABC: 'cq', KH6ABC: 'cq', LU1ABC: 'cq', XE1ABC: 'cq', KL7XYZ: 'cq', W9XYZ: 'me', K0XYZ: 'old', W6XYZ: 'old' };
const SNR = { K1ABC: -3, W9XYZ: -11, JA1XYZ: -7, N4ABC: -15, VK3XYZ: 2, KD9ABC: -18, K0XYZ: -9, ZL2ABC: -21, VE3ABC: -12, KH6ABC: -6, AA4ABC: -16, LU1ABC: -19, W8XYZ: -14, XE1ABC: -8, KC1ABC: -22, KL7XYZ: -13, N2ABC: -17, W6XYZ: -10,
  DL2ABC: -20, EA5XYZ: -19, W5ABC: -9, KB2XYZ: -12, PY2XYZ: -17, G4ABC: -16, F5XYZ: -21, OH2XYZ: -23, HL1ABC: -20 };
const PAIRS = [['N4ABC', 'DL2ABC'], ['KD9ABC', 'EA5XYZ'], ['AA4ABC', 'PY2XYZ'], ['W8XYZ', 'G4ABC'], ['KC1ABC', 'F5XYZ'], ['N2ABC', 'OH2XYZ'], ['W6XYZ', 'HL1ABC'], ['VE3ABC', 'KB2XYZ']];
const COL = { cq: [60, 240, 110], me: [255, 221, 50], old: [165, 170, 180], other: [70, 190, 150], you: [255, 160, 40], qso: [255, 80, 65], link: [170, 205, 255] };
const rgba = (c, a) => `rgba(${c[0]},${c[1]},${c[2]},${a})`;
const kind = c => KINDS[c] || 'other';
// the sun, 2026-12-21 19:42 UTC
const SUN = [-23.44, -115.9];
const vec = (la, lo) => [Math.cos(la * D2) * Math.cos(lo * D2), Math.cos(la * D2) * Math.sin(lo * D2), Math.sin(la * D2)];
const merc = la => Math.log(Math.tan(Math.PI / 4 + la * D2 / 2)) / D2;
const turn = l => { while (l > 180) l -= 360; while (l < -180) l += 360; return l; };

// ---- projections: forward here, backward in the shader, the same numbers for both
const sub = (a, b) => a.map((v, i) => v - b[i]), dot = (a, b) => a.reduce((s, v, i) => s + v * b[i], 0);
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const norm = a => { const n = Math.hypot(...a); return a.map(v => v / n); };
function camera(o) { const z = norm(sub(o.at, o.eye)), x = norm(cross(z, [0, 0, 1])), y = cross(x, z); return { x, y, z }; }
// fwd(lat, lon, h): h = height over the ground, 0..1 (globe: earth radii; tilt: map degrees / 100)
function fwd(P, w, h) {
  if (P.proj === 0) return (la, lo) => ({ x: turn(lo - P.lon) * P.px + w / 2, y: -(merc(la) - P.merc) * P.px + h / 2, on: true });
  if (P.proj === 1) return (la, lo, up = 0) => {
    const dl = (lo - P.lon) * D2, a = la * D2, b = P.lat * D2, r = P.R * (1 + up);
    const x = Math.cos(a) * Math.sin(dl), y = Math.cos(b) * Math.sin(a) - Math.sin(b) * Math.cos(a) * Math.cos(dl), z = Math.sin(b) * Math.sin(a) + Math.cos(b) * Math.cos(a) * Math.cos(dl);
    return { x: P.cx + r * x, y: P.cy - r * y, on: z > 0 || Math.hypot(x, y) * (1 + up) > 1, z };
  };
  if (P.proj === 2) return (la, lo) => {
    const dl = (lo - HOME[1]) * D2, a = la * D2, b = HOME[0] * D2;
    const c = Math.acos(Math.max(-1, Math.min(1, Math.sin(b) * Math.sin(a) + Math.cos(b) * Math.cos(a) * Math.cos(dl))));
    const k = c < 1e-6 ? 1 : c / Math.sin(c);
    return { x: P.cx + P.R / Math.PI * k * Math.cos(a) * Math.sin(dl), y: P.cy - P.R / Math.PI * k * (Math.cos(b) * Math.sin(a) - Math.sin(b) * Math.cos(a) * Math.cos(dl)), on: true };
  };
  const c = camera(P);
  return (la, lo, up = 0) => { const p = sub([turn(lo - P.lon), merc(la), up * 100], P.eye), z = dot(p, c.z); return { x: w / 2 + P.f * dot(p, c.x) / z, y: h / 2 - P.f * dot(p, c.y) / z, on: z > 0, z }; };
}

const FS = `#version 300 es
precision highp float; precision highp int;
uniform sampler2D tDay, tNight, tRelief, tLand; uniform vec2 res; uniform float dpr; uniform int proj, style;
uniform vec4 v; uniform vec2 ctr; uniform float R; uniform vec3 eye, cx, cy, cz; uniform float focal; uniform vec3 sun;
uniform vec4 st[32]; uniform int nst; uniform float time;
out vec4 o;
const float D = 0.017453292519943295, PI = 3.14159265358979;
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
vec3 V(vec2 ll) { float a = ll.x * D, b = ll.y * D; return vec3(cos(a) * cos(b), cos(a) * sin(b), sin(a)); }
float lodOf(vec2 uv, sampler2D t) { vec2 d = fwidth(uv); d.x = min(d.x, fwidth(fract(uv.x + 0.5))); vec2 s = vec2(textureSize(t, 0)); return log2(max(max(d.x * s.x, d.y * s.y), 1e-4)); }
vec3 heat(float x) { x = clamp(x, 0., 1.); return x < .33 ? mix(vec3(.02,.05,.25), vec3(.0,.55,.65), x * 3.) : x < .66 ? mix(vec3(.0,.55,.65), vec3(.95,.8,.15), (x - .33) * 3.) : mix(vec3(.95,.8,.15), vec3(1.,.22,.1), (x - .66) * 3.); }
void main() {
  vec2 p = vec2(gl_FragCoord.x, res.y * dpr - gl_FragCoord.y) / dpr;
  vec2 ll; bool hit = true; float limb = 1., fog = 0., edge = 0., out_ = 0.;
  if (proj == 0) { ll.y = v.x + (p.x - res.x * .5) / v.z; float m = v.y - (p.y - res.y * .5) / v.z; ll.x = 2. * atan(exp(m * D)) / D - 90.; }
  else if (proj == 1) { vec2 q = vec2(p.x - ctr.x, ctr.y - p.y) / R; float r = dot(q, q); out_ = sqrt(r); hit = r < 1.; float z = sqrt(max(1. - r, 0.)); limb = z;
    float b = v.x * D; ll.x = asin(clamp(z * sin(b) + q.y * cos(b), -1., 1.)) / D; ll.y = v.y + atan(q.x, z * cos(b) - q.y * sin(b)) / D; }
  else if (proj == 2) { vec2 q = vec2(p.x - ctr.x, ctr.y - p.y); float r = length(q), c = r / R * PI; out_ = r / R; hit = c < PI; float b = v.x * D;
    ll.x = r < .001 ? v.x : asin(clamp(cos(c) * sin(b) + q.y * sin(c) * cos(b) / r, -1., 1.)) / D; ll.y = v.y + atan(q.x * sin(c), r * cos(b) * cos(c) - q.y * sin(b) * sin(c)) / D; }
  else { vec3 d = normalize(cx * (p.x - res.x * .5) + cy * (res.y * .5 - p.y) + cz * focal); hit = d.z < -.0005; float t = -eye.z / d.z; vec3 g = eye + d * t; ll.y = v.x + g.x; ll.x = 2. * atan(exp(g.y * D)) / D - 90.; hit = hit && abs(g.y) < 178.; fog = smoothstep(150., 420., t); edge = smoothstep(95., 178., g.y); }
  vec2 uv = vec2((ll.y + 180.) / 360., (90. - ll.x) / 180.);
  float lod = lodOf(uv, tNight);
  vec3 day = pow(textureLod(tDay, uv, lod - .6).rgb, vec3(2.2)), ngt = pow(textureLod(tNight, uv, lod).rgb, vec3(2.2));
  float rel = textureLod(tRelief, uv, lod).r, land = textureLod(tLand, uv, lod).r, near = textureLod(tLand, uv, max(lod, 0.) + 3.6).r, near2 = textureLod(tLand, uv, max(lod, 0.) + 5.2).r;
  float up = dot(V(ll), sun), dayK = smoothstep(-.16, .10, up);
  float depth = clamp(dot(day, vec3(.2, .4, .9)) * 3.2, 0., 1.);
  float lights = max(dot(ngt, vec3(.5, .4, .1)) - .012, 0.);
  float hill = (rel - .70) * 1.0;
  vec3 c;
  if (style == 0) {          // the earth as it is now: day, night, city lights, the grey line
    vec3 dd = pow(day, vec3(.92)) * 1.25 * (.55 + .45 * smoothstep(0., .5, up)); dd += land * hill * .10;
    vec3 nn = mix(vec3(.004, .010, .026) + depth * vec3(.0, .010, .03), vec3(.012, .017, .032) + hill * .02, land) + lights * vec3(1.5, 1.02, .52) * 3.4;
    c = mix(nn, dd, dayK); c += exp(-pow((up + .03) * 16., 2.)) * vec3(.030, .012, .006);
  } else if (style == 1 || style == 5) {   // dark relief
    vec3 sea = mix(vec3(.006, .012, .024), vec3(.014, .042, .075), depth) + near * (1. - land) * vec3(.006, .030, .045);
    vec3 gnd = vec3(.040, .046, .058) + hill * vec3(.16, .17, .19) + max(hill, 0.) * .05;
    c = mix(sea, max(gnd, vec3(.010)), land); c *= mix(.62, 1.12, dayK); c += lights * (1. - dayK) * vec3(1., .68, .33) * .9;
    if (style == 5) { float s = 0.; vec3 q = V(ll); for (int i = 0; i < nst; i++) { float a = acos(clamp(dot(q, st[i].xyz), -1., 1.)) / D; s += st[i].w * exp(-a * a / 90.); }
      s = 1. - exp(-s * .9); vec3 h = pow(heat(s), vec3(2.0)); c = mix(c, h * (.55 + .5 * land + hill), smoothstep(.05, .45, s) * .62); }
  } else if (style == 2) {   // neon
    c = vec3(.002, .006, .016) + near2 * vec3(.0, .018, .045); c = mix(c, vec3(.004, .020, .042) + hill * vec3(.0, .05, .08), land);
    float e = near * (1. - land) * 1.2; c += e * e * vec3(.0, .20, .34); vec2 g = abs(fract(ll / vec2(10., 20.)) - .5); vec2 w = fwidth(ll / vec2(10., 20.)); float l = max(smoothstep(.5 - 1.2 * w.x, .5, g.x), smoothstep(.5 - 1.2 * w.y, .5, g.y)); c += l * vec3(.0, .03, .055);
  } else if (style == 3) {   // land as dots
    c = mix(vec3(.004, .008, .018), vec3(.007, .014, .030), 1. - abs(p.y / res.y - .5) * 2.);
    float rows = 1.35; float la = (floor(ll.x / rows) + .5) * rows; float n = rows / max(cos(la * D), .12); n = 360. / floor(360. / n); float lo = (floor(ll.y / n) + .5) * n;
    vec2 dv = vec2((ll.x - la) / rows, (ll.y - lo) / n); float inL = step(.5, textureLod(tLand, vec2((lo + 180.) / 360., (90. - la) / 180.), 1.).r); float aa = fwidth(ll.x) / rows; float r = length(dv);
    float upc = dot(V(vec2(la, lo)), sun); float dk = smoothstep(-.12, .12, upc); float li = textureLod(tNight, vec2((lo + 180.) / 360., (90. - la) / 180.), 4.5).r;
    c += inL * smoothstep(.36 + aa, .36 - aa, r) * mix(vec3(.030, .055, .11) + li * li * vec3(1.9, 1.1, .4), vec3(.09, .27, .42), dk);
  } else if (style == 6) {   // city lights
    c = mix(vec3(.003, .009, .024) + depth * vec3(.002, .016, .040), vec3(.012, .019, .034) + hill * vec3(.05, .06, .085), land) + near * (1. - land) * vec3(.0, .012, .026) + lights * vec3(1.7, 1.15, .55) * 3.6;
  } else {                   // natural colours, calm
    float y = dot(day, vec3(.3, .55, .15)); vec3 lnd = mix(vec3(y), day, .85) * .62 + hill * .16 + .012; vec3 sea = mix(vec3(.006, .022, .050), vec3(.02, .085, .14), depth) + near * (1. - land) * vec3(.005, .035, .045); c = mix(sea, lnd, land); c *= mix(.45, 1.05, dayK); c += lights * (1. - dayK) * vec3(1., .7, .35) * 1.4;
  }
  if (proj == 1) {
    vec3 air = vec3(.10, .36, .95); float s = smoothstep(-.35, .3, dot(normalize(vec3(p.x - ctr.x, ctr.y - p.y, 0.)), normalize(eye)));
    if (hit) { c *= mix(.55, 1., pow(limb, .45)); c += air * pow(1. - limb, 2.6) * (.12 + .6 * s); }
    else { vec2 q = floor(p * 1.6); float h = hash(q); c = vec3(.002, .004, .010) + step(.9972, h) * vec3(.55, .6, .7) * hash(q + 7.) * smoothstep(1.02, 1.2, out_); c += air * exp(-(out_ - 1.) * 17.) * (.10 + .75 * s); }
  } else if (proj == 2 && !hit) c = vec3(.004, .006, .012);
  else if (proj == 2) c *= 1. - .35 * smoothstep(.86, 1., out_);
  else if (proj == 3) { vec3 sky = mix(vec3(.010, .030, .065), vec3(.002, .004, .012), clamp(1. - p.y / res.y * 3., 0., 1.)); vec3 dd = normalize(cx * (p.x - res.x * .5) + cy * (res.y * .5 - p.y) + cz * focal);
    if (style == 0) { float te = (178. - eye.y) / max(dd.y, 1e-4), hh = eye.z + dd.z * te; vec3 air = vec3(.10, .36, .95); vec2 q = floor(p * 1.6); float s = hash(q);
      if (hit) c = mix(c, air * .55, .80 * edge * edge * smoothstep(1., .5, -dd.z)); else c = vec3(.002, .004, .010) + step(.9965, s) * vec3(.55, .6, .7) * hash(q + 7.) * smoothstep(6., 30., hh) + air * (.55 * exp(-max(hh, 0.) / 5.) + .20 * exp(-max(hh, 0.) / 22.)); }
    else c = hit ? mix(c, sky, fog) : sky; }
  c = pow(max(c, 0.), vec3(1. / 2.2)); c += (hash(p * dpr) - .5) / 255.;
  o = vec4(c, 1.);
}`;

const img = src => new Promise((ok, no) => { const i = new Image(); i.onload = () => ok(i); i.onerror = no; i.src = src; });
const bytes = src => new Promise((ok, no) => { const x = new XMLHttpRequest(); x.open('GET', src); x.responseType = 'arraybuffer'; x.onload = () => ok(x.response); x.onerror = no; x.send(); });
// js8_map.bin: rings of points in Web Mercator units (2^24 a world)
async function vectors() {
  const b = await bytes('maps/nasa/js8_map.bin'), d = new DataView(b), n = d.getUint32(8, true), out = {};
  for (let i = 0; i < n; i++) {
    const a = 12 + i * 20, k = d.getUint8(a), det = d.getUint8(a + 1), rc = d.getUint32(a + 4, true), ro = d.getUint32(a + 12, true), po = d.getUint32(a + 16, true);
    const rings = [];
    for (let r = 0; r < rc; r++) { const f = d.getUint32(ro + r * 24, true), c = d.getUint32(ro + r * 24 + 4, true), pts = [];
      for (let j = f; j < f + c; j++) { const x = d.getInt32(po + j * 8, true) / 16777216 * 360 - 180, y = 180 - d.getInt32(po + j * 8 + 4, true) / 16777216 * 360; pts.push([2 * Math.atan(Math.exp(y * D2)) / D2 - 90, x]); }
      rings.push(pts); }
    out[k + '.' + det] = rings;
  }
  return out;
}
function landTexture(V) {
  const c = document.createElement('canvas'); c.width = 8192; c.height = 4096; const g = c.getContext('2d');
  g.fillStyle = '#000'; g.fillRect(0, 0, 8192, 4096);
  const fill = (rings, s) => { g.fillStyle = s; g.beginPath(); for (const r of rings) { r.forEach(([la, lo], i) => { const x = (lo + 180) / 360 * 8192, y = (90 - la) / 180 * 4096; i ? g.lineTo(x, y) : g.moveTo(x, y); }); g.closePath(); } g.fill('evenodd'); };
  fill(V['0.1'], '#fff'); fill(V['1.1'], '#000');
  g.fillStyle = '#fff'; g.fillRect(0, 4096 * 175 / 180, 8192, 200);
  return c;
}

function paint(P, o) {
  return async cvs => {
    const dpr = devicePixelRatio, w = cvs.clientWidth, h = cvs.clientHeight, W = Math.round(w * dpr), H = Math.round(h * dpr);
    cvs.width = W; cvs.height = H;
    const [V, day, night, relief] = await Promise.all([vectors(), img('maps/nasa/day.jpg'), img('maps/nasa/night.jpg'), img('maps/nasa/relief.jpg')]);
    const gc = document.createElement('canvas'); gc.width = W; gc.height = H;
    const gl = gc.getContext('webgl2', { preserveDrawingBuffer: true });
    const sh = (t, s) => { const x = gl.createShader(t); gl.shaderSource(x, s); gl.compileShader(x); if (!gl.getShaderParameter(x, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(x)); return x; };
    const pr = gl.createProgram(); gl.attachShader(pr, sh(gl.VERTEX_SHADER, '#version 300 es\nvoid main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,0,1);}')); gl.attachShader(pr, sh(gl.FRAGMENT_SHADER, FS)); gl.linkProgram(pr); gl.useProgram(pr);
    const U = n => gl.getUniformLocation(pr, n);
    [['tDay', day], ['tNight', night], ['tRelief', relief], ['tLand', landTexture(V)]].forEach(([n, s], i) => { gl.activeTexture(gl.TEXTURE0 + i); gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, s); gl.generateMipmap(gl.TEXTURE_2D); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE); gl.uniform1i(U(n), i); });
    gl.uniform2f(U('res'), w, h); gl.uniform1f(U('dpr'), dpr); gl.uniform1i(U('proj'), P.proj); gl.uniform1i(U('style'), o.style); gl.uniform1f(U('time'), T);
    gl.uniform3f(U('sun'), ...vec(...SUN));
    if (P.proj === 0) gl.uniform4f(U('v'), P.lon, P.merc, P.px, 0);
    if (P.proj === 1) { gl.uniform4f(U('v'), P.lat, P.lon, 0, 0); const q = fwd({ ...P, cx: 0, cy: 0, R: 1 }, 0, 0)(...SUN); gl.uniform3f(U('eye'), q.x, -q.y, 0.15); }
    if (P.proj === 2) gl.uniform4f(U('v'), HOME[0], HOME[1], 0, 0);
    if (P.proj === 1 || P.proj === 2) { gl.uniform2f(U('ctr'), P.cx, P.cy); gl.uniform1f(U('R'), P.R); }
    if (P.proj === 3) { const c = camera(P); gl.uniform4f(U('v'), P.lon, 0, 0, 0); gl.uniform3f(U('eye'), ...P.eye); gl.uniform3f(U('cx'), ...c.x); gl.uniform3f(U('cy'), ...c.y); gl.uniform3f(U('cz'), ...c.z); gl.uniform1f(U('focal'), P.f); }
    const sts = Object.keys(ST); sts.forEach((c, i) => gl.uniform4f(gl.getUniformLocation(pr, `st[${i}]`), ...vec(...g4(ST[c])), Math.max(0.15, (SNR[c] + 26) / 26))); gl.uniform1i(U('nst'), sts.length);
    gl.viewport(0, 0, W, H); gl.drawArrays(gl.TRIANGLES, 0, 3);
    const c = cvs.getContext('2d'); c.drawImage(gc, 0, 0); c.scale(dpr, dpr);
    overlay(c, V, P, o, w, h);
    document.title = 'done';
  };
}

const slerp = (a, b, n) => { const A = vec(...a), B = vec(...b), om = Math.acos(Math.max(-1, Math.min(1, dot(A, B)))), out = []; for (let i = 0; i <= n; i++) { const t = i / n, s0 = Math.sin((1 - t) * om) / Math.sin(om), s1 = Math.sin(t * om) / Math.sin(om), v = A.map((x, k) => x * s0 + B[k] * s1); out.push([Math.asin(v[2]) / D2, Math.atan2(v[1], v[0]) / D2]); } return { pts: out, om }; };
function overlay(c, V, P, o, w, h) {
  const f = fwd(P, w, h);
  c.lineJoin = c.lineCap = 'round';
  // borders and coasts, sharp, from the map's own data
  const lines = (rings, close) => { c.beginPath(); for (const r of rings) { let pen = false, last; const n = r.length + (close ? 1 : 0); for (let i = 0; i < n; i++) { const [la, lo] = r[i % r.length]; const q = f(la, lo);
    const ok = q.on && (P.proj !== 1 || q.z > 0.02) && (!last || Math.hypot(q.x - last.x, q.y - last.y) < w * 0.4) && q.x > -w && q.x < 2 * w && q.y > -h && q.y < 2 * h; if (ok && pen) c.lineTo(q.x, q.y); else c.moveTo(q.x, q.y); pen = ok; last = q; } } };
  const L = o.lines || {};
  if (L.coast) { lines(V['0.1'], true); if (L.glow) { c.save(); c.globalCompositeOperation = 'lighter'; c.shadowColor = L.glow; c.shadowBlur = 9 * devicePixelRatio; c.strokeStyle = L.coast; c.lineWidth = 0.7; c.stroke(); c.shadowBlur = 3 * devicePixelRatio; c.stroke(); c.restore(); } else { c.strokeStyle = L.coast; c.lineWidth = 0.5; c.stroke(); } }
  if (L.state) { c.strokeStyle = L.state; c.lineWidth = 0.35; lines(V['3.1']); c.stroke(); }
  if (L.border) { c.strokeStyle = L.border; c.lineWidth = 0.5; lines(V['2.1']); c.stroke(); }
  // you in the middle: rings and headings
  if (P.proj === 2) {
    c.font = '600 9.5px Roboto'; c.textAlign = 'center'; c.textBaseline = 'middle';
    for (const k of [2500, 5000, 10000, 15000]) { const r = k / 20015 * P.R; c.beginPath(); c.arc(P.cx, P.cy, r, 0, 7); c.strokeStyle = 'rgba(120,200,255,.26)'; c.lineWidth = 0.8; c.setLineDash([3, 4]); c.stroke(); c.setLineDash([]); const a = 100 * D2; c.fillStyle = 'rgba(170,215,255,.8)'; c.fillText(k.toLocaleString('en').replace(',', ' ') + ' km', P.cx + r * Math.sin(a), P.cy - r * Math.cos(a)); }
    for (let b = 0; b < 360; b += 30) { const s = Math.sin(b * D2), k = -Math.cos(b * D2); c.beginPath(); c.moveTo(P.cx + s * 22, P.cy + k * 22); c.lineTo(P.cx + s * P.R, P.cy + k * P.R); c.strokeStyle = 'rgba(120,200,255,.10)'; c.lineWidth = 0.7; c.stroke();
      const tx = Math.min((w / 2 - 20) / Math.max(Math.abs(s), 1e-6), (h / 2 - 11) / Math.max(Math.abs(k), 1e-6), P.R - 12); c.fillStyle = 'rgba(200,230,255,.75)'; if (tx > 40) c.fillText(String(b).padStart(3, '0') + '°', P.cx + s * tx, P.cy + k * tx); }
    if (o.beam) { const b0 = o.beam; const g = c.createRadialGradient(P.cx, P.cy, 0, P.cx, P.cy, P.R * .7); g.addColorStop(0, 'rgba(255,160,40,.42)'); g.addColorStop(1, 'rgba(255,160,40,0)'); c.fillStyle = g; c.beginPath(); c.moveTo(P.cx, P.cy); c.arc(P.cx, P.cy, P.R * .7, (b0 - 90 - 22) * D2, (b0 - 90 + 22) * D2); c.fill(); }
  }
  // paths: a soft wide glow, a bright core fading at the ends, and a pulse running along it
  const arc = (a, b, col, wd, phase, bright = 1) => {
    const { pts, om } = slerp(a, b, 90), lift = P.proj === 1 ? 0.05 + om * 0.13 : P.proj === 3 ? 0.04 + om * 0.13 : 0;
    const q = pts.map(([la, lo], i) => f(la, lo, lift * Math.sin(Math.PI * i / 90)));
    const seg = (i0, i1, st, lw) => { c.beginPath(); let pen = false; for (let i = i0; i <= i1; i++) { const p = q[i], ok = p.on && (!i || Math.abs(p.x - q[i - 1].x) < w * 0.4); if (ok && pen) c.lineTo(p.x, p.y); else c.moveTo(p.x, p.y); pen = p.on; } c.strokeStyle = st; c.lineWidth = lw; c.stroke(); };
    c.save(); c.globalCompositeOperation = 'lighter';
    if (P.proj === 3 || P.proj === 1) { c.restore(); c.save(); const g = pts.map(([la, lo]) => f(la, lo, 0)); c.beginPath(); g.forEach((p, i) => i && p.on ? c.lineTo(p.x, p.y) : c.moveTo(p.x, p.y)); c.strokeStyle = 'rgba(0,0,0,.28)'; c.lineWidth = wd * 1.6; c.stroke(); c.globalCompositeOperation = 'lighter'; }
    if (o.plain) { seg(0, 90, rgba(col, 0.6 * bright), wd); c.restore(); return; }
    seg(0, 90, rgba(col, 0.07 * bright), wd * 7); seg(0, 90, rgba(col, 0.13 * bright), wd * 3.4); seg(0, 90, rgba(col, 0.5 * bright), wd);
    const head = Math.floor(((T + phase) % 1) * 90);
    for (let k = 0; k < 22; k++) { const i = head - k; if (i < 1) break; const e = Math.pow(1 - k / 22, 2); seg(i - 1, i, rgba(col.map(v => v + (255 - v) * 0.6 * e), e * bright), wd * (0.8 + 1.5 * e)); }
    const p = q[head]; if (p && p.on) { const g = c.createRadialGradient(p.x, p.y, 0, p.x, p.y, wd * 7); g.addColorStop(0, rgba([255, 255, 255], 0.9 * bright)); g.addColorStop(0.2, rgba(col, 0.55 * bright)); g.addColorStop(1, rgba(col, 0)); c.fillStyle = g; c.fillRect(p.x - wd * 7, p.y - wd * 7, wd * 14, wd * 14); }
    c.restore();
  };
  PAIRS.forEach(([a, b], i) => arc(g4(ST[a]), g4(ST[b]), COL.link, 1.0, i * 0.37, 0.75));
  arc(g4(ST.W9XYZ), HOME, COL.qso, 1.7, 0.1);
  // stations
  const taken = [], box = (x, y, bw, bh) => ({ x, y, r: x + bw, b: y + bh }), hits = b => taken.some(t => b.x < t.r && b.r > t.x && b.y < t.b && b.b > t.y);
  const pos = {}; for (const n of Object.keys(ST)) { const q = f(...g4(ST[n])); if (q.on && (P.proj !== 1 || q.z > 0.03) && q.x > -4 && q.y > -4 && q.x < w + 4 && q.y < h + 4) pos[n] = q; }
  const hq = f(HOME[0], HOME[1]);
  const glow = (x, y, r, col, a) => { const g = c.createRadialGradient(x, y, 0, x, y, r); g.addColorStop(0, rgba(col, a)); g.addColorStop(0.35, rgba(col, a * 0.35)); g.addColorStop(1, rgba(col, 0)); c.save(); c.globalCompositeOperation = 'lighter'; c.fillStyle = g; c.fillRect(x - r, y - r, 2 * r, 2 * r); c.restore(); };
  const order = Object.keys(pos).sort((a, b) => ({ other: 0, old: 0, cq: 1, me: 2 })[kind(a)] - ({ other: 0, old: 0, cq: 1, me: 2 })[kind(b)]);
  if (P.proj === 3) order.sort((a, b) => pos[b].z - pos[a].z);
  const tops = {};
  for (const n of order) {
    const q = pos[n], k = kind(n), col = COL[k], big = k === 'cq' || k === 'me', s = (SNR[n] + 26) / 28;
    tops[n] = q;
    if (o.squares) { // the grid squares themselves, lit by how strong they are
      const [la, lo] = g4(ST[n]), z = o.squares, a = f(la - .5 * z, lo - z), b = f(la + .5 * z, lo + z); const g = c.createLinearGradient(0, b.y, 0, a.y); glow((a.x + b.x) / 2, (a.y + b.y) / 2, 20 + 14 * s, col, 0.35); c.fillStyle = rgba(col, 0.35 + 0.45 * s); c.fillRect(a.x, b.y, b.x - a.x, a.y - b.y); c.strokeStyle = rgba(col.map(v => v + (255 - v) * .5), 0.95); c.lineWidth = 0.9; c.strokeRect(a.x, b.y, b.x - a.x, a.y - b.y); taken.push(box(a.x, b.y, b.x - a.x, a.y - b.y)); continue;
    }
    if (o.beams) { // a column of light, as tall as its signal
      const t = f(...g4(ST[n]), (0.06 + 0.26 * s) * (o.tall || 1)), wd = big ? 3.4 : 2.4; tops[n] = t; const g = c.createLinearGradient(0, q.y, 0, t.y); g.addColorStop(0, rgba(col, 0.95)); g.addColorStop(1, rgba(col, 0.12)); c.save(); c.globalCompositeOperation = 'lighter'; c.lineCap = 'butt'; c.strokeStyle = rgba(col, 0.14); c.lineWidth = wd * 3.6; c.beginPath(); c.moveTo(q.x, q.y); c.lineTo(t.x, t.y); c.stroke(); c.strokeStyle = g; c.lineWidth = wd; c.stroke(); c.restore();
      c.save(); c.translate(q.x, q.y); c.scale(1, 0.5); glow(0, 0, 13, col, 0.75); c.restore(); glow(t.x, t.y, 6, col, 0.8); continue;
    }
    glow(q.x, q.y, big ? 17 : 10, col, big ? 0.75 : 0.55);
    if (big) { const r = 5 + 13 * ((T * 1.0 + (n.charCodeAt(0) * 0.17)) % 1); c.beginPath(); c.arc(q.x, q.y, r, 0, 7); c.strokeStyle = rgba(col, 0.7 * (1 - (r - 5) / 13)); c.lineWidth = 1.1; c.stroke(); }
    c.beginPath(); c.arc(q.x, q.y, big ? 3.3 : 2.3, 0, 7); c.fillStyle = rgba(col.map(v => v + (255 - v) * (big ? 0.35 : 0.15)), 1); c.fill();
    taken.push(box(q.x - 4, q.y - 4, 8, 8));
  }
  // you
  glow(hq.x, hq.y, 26, COL.you, 0.8); for (const p of [0, 0.5]) { const r = 6 + 20 * ((T + p) % 1); c.beginPath(); c.arc(hq.x, hq.y, r, 0, 7); c.strokeStyle = rgba(COL.you, 0.65 * (1 - (r - 6) / 20)); c.lineWidth = 1.2; c.stroke(); }
  c.beginPath(); c.arc(hq.x, hq.y, 4.6, 0, 7); c.fillStyle = '#ffb24a'; c.fill(); c.strokeStyle = '#fff'; c.lineWidth = 1.2; c.stroke(); taken.push(box(hq.x - 6, hq.y - 6, 12, 12));
  // names, where there's room
  c.textAlign = 'left'; c.textBaseline = 'alphabetic';
  const name = (q, t, col, fs, force) => { c.font = `700 ${fs}px Roboto`; const tw = c.measureText(t).width; for (const [x, y] of [[q.x + 8, q.y + fs * .36], [q.x - 8 - tw, q.y + fs * .36], [q.x - tw / 2, q.y + fs + 6], [q.x - tw / 2, q.y - 8]]) { const b = box(x, y - fs * .85, tw, fs * 1.05); if (!force && (hits(b) || b.x < 2 || b.r > w - 2 || b.y < 2 || b.b > h - 24)) continue; taken.push(b); c.save(); c.shadowColor = 'rgba(0,0,0,.95)'; c.shadowBlur = 4 * devicePixelRatio; c.fillStyle = col; c.fillText(t, x, y); c.fillText(t, x, y); c.restore(); return; } };
  name(hq, HOME[2], '#ffb24a', 13, true);
  if (tops.W9XYZ) name(tops.W9XYZ, 'W9XYZ', '#ffe04a', 11);
  if (o.pick !== false && tops.JA1XYZ) { const q = pos.JA1XYZ, t = 'JA1XYZ  CQ DX  −7 dB  7 560 km  az 305'; c.font = '600 11.5px Roboto'; const tw = c.measureText(t).width + 18, x = Math.max(4, Math.min(w - tw - 4, q.x - tw / 2)), y = q.y + 15;
    c.beginPath(); c.arc(q.x, q.y, 9.5, 0, 7); c.strokeStyle = '#fff'; c.lineWidth = 1.6; c.stroke(); c.fillStyle = 'rgba(8,14,26,.82)'; c.beginPath(); c.roundRect(x, y, tw, 21, 10.5); c.fill(); c.strokeStyle = rgba(COL.cq, .8); c.lineWidth = 1; c.stroke(); c.fillStyle = '#fff'; c.fillText(t, x + 9, y + 14.6); taken.push(box(x, y, tw, 21)); }
  if (o.names !== false) for (const n of order.filter(n => kind(n) === 'cq' && !(n === 'JA1XYZ' && o.pick !== false))) name(tops[n], n, '#d6f7dd', 11);
}

// ---- G2's frame
const pill = (t, st = '') => `<span style="background:rgba(8,14,26,.62);padding:2px 9px;border-radius:9px;${st}">${t}</span>`;
const dotk = (k, t) => `<span class="row" style="gap:5px"><i style="width:8px;height:8px;border-radius:50%;background:${rgba(COL[k], 1)};box-shadow:0 0 6px ${rgba(COL[k], .9)};display:block"></i>${t}</span>`;
const linek = (k, t) => `<span class="row" style="gap:5px"><i style="width:15px;height:2px;background:${rgba(COL[k], 1)};box-shadow:0 0 5px ${rgba(COL[k], .9)};display:block"></i>${t}</span>`;
const seg = on => `<div class="seg" style="width:204px;height:40px;align-items:stretch">${['List', 'Map', 'Split'].map(t => `<b style="display:flex;align-items:center;justify-content:center;font-size:12.5px" class="${t === on ? 'on' : ''}">${t}</b>`).join('')}</div>`;
const page = (id, P, o) => {
  const w = 788, h = 268, left = `<span class="tag acc" style="height:24px;font-size:12px;padding:0 9px">20 m · 14.074</span><span class="tag" style="height:24px;font-size:12px;padding:0 9px">USB-D</span><span class="dim" style="font-size:10.5px">NR off</span>`;
  const legend = `<div class="a row" style="left:44px;top:${44 + h - 22}px;width:${w}px;height:22px;gap:14px;padding:0 10px;background:linear-gradient(0deg,rgba(4,8,16,.85),rgba(4,8,16,.35));font-size:10.5px">${dotk('cq', 'CQ')}${dotk('me', 'calling you')}${dotk('old', 'worked')}${dotk('other', 'other')}${linek('qso', 'your QSO')}${linek('link', 'QSOs heard')}${dotk('you', 'you')}<div style="flex:1"></div><span style="border:1px solid rgba(255,255,255,.3);border-radius:9px;padding:0 9px">${o.modes || 'World · Auto · Close'}</span></div>`;
  const stat = `<div class="a" style="right:8px;top:50px;text-align:right;font-size:11px;line-height:1.75">${pill('20 m · 19:42:00 · 27 stations')}<br>${pill('9 CQ · 1 calling you · DX VK3XYZ 12 350 km')}</div>`;
  return F().page(id, '', [
    F().top(F().clock(), left),
    [cv('candy', 44, 44, w, h), ['#candy', { custom: paint(P, o) }]],
    legend + stat,
    abs(44, 312, 788, 24, `<div class="row" style="height:100%;gap:16px;padding:0 10px;font-size:12px"><span>TX 1500 Hz · odd</span><span>Auto-seq</span><span>QSO: <b style="color:#ffdd22">W9XYZ</b></span><span>next: <b style="color:${F().AMB}">R−11</b></span><div style="flex:1"></div><span class="dim">tap a station to pick · tap again to call</span></div>`, '', 'background:#0c0f16;border-top:1px solid rgba(255,255,255,.06)'),
    abs(44, 336, 788, 48, `<div class="row" style="gap:7px;padding:4px 8px">${F().bt('Enable TX', F().BRED, 92)}${F().bt('CQ', F().BACC, 62)}${F().bt('Halt', '', 62)}${F().bt('Auto ✓', F().BGRN, 74)}<div style="flex:1"></div>${seg('Map')}${F().bt('Band', '', 62)}</div>`, '', 'background:rgba(8,12,22,.97);border-top:1px solid rgba(255,255,255,.08)'),
  ]);
};
const FLAT = { proj: 0, lon: -78, merc: merc(24), px: 2.32 };
const FILM = new URLSearchParams(location.search).has('t');
const GLOBE = { proj: 1, lat: 34, lon: -112 + (FILM ? 38 * Math.sin(2 * Math.PI * T) : 0), cx: 394, cy: 138, R: 126 };   // turning in the film
const BIG = { proj: 1, lat: 18, lon: -108, cx: 394, cy: 330, R: 300 };
const TILT = { proj: 3, lon: -95, eye: [0, -118, 92], at: [0, 22, 0], f: 400 };
// the same camera by its angle over the ground (90 = straight down), its distance and what it looks at
const tilt = (el, dist, lon, y, f = 400) => ({ proj: 3, lon, eye: [0, y - dist * Math.cos(el * D2), dist * Math.sin(el * D2)], at: [0, y, 0], f });
const NOW = { border: 'rgba(255,255,255,.20)', state: 'rgba(255,255,255,.08)' };
const M3 = { modes: '3D · World · Auto · Close' };
const thin = { border: 'rgba(255,255,255,.22)', state: 'rgba(255,255,255,.10)' };
Object.assign(LAYOUTS, {
  WM1: () => page('WM1', FLAT, { style: 0, lines: { border: 'rgba(255,255,255,.20)', state: 'rgba(255,255,255,.08)' } }),
  WM2: () => page('WM2', FLAT, { style: 1, lines: { coast: 'rgba(150,200,235,.40)', ...thin } }),
  WM3: () => page('WM3', FLAT, { style: 6, lines: { border: 'rgba(150,190,255,.20)', state: 'rgba(150,190,255,.07)' } }),
  WM4: () => page('WM4', GLOBE, { style: 0, lines: { border: 'rgba(255,255,255,.20)' }, modes: 'Globe · World · Auto · Close' }),
  WM5: () => page('WM5', BIG, { style: 0, lines: { border: 'rgba(255,255,255,.22)', state: 'rgba(255,255,255,.08)' }, modes: 'Globe · World · Auto · Close' }),
  WM6: () => page('WM6', TILT, { style: 1, beams: 1, lines: { coast: 'rgba(150,200,235,.45)', ...thin }, modes: '3D · World · Auto · Close' }),
  WM7: () => page('WM7', FLAT, { style: 2, lines: { coast: 'rgba(70,215,255,.75)', glow: 'rgba(40,190,255,1)', border: 'rgba(60,170,230,.35)' } }),
  WM8: () => page('WM8', FLAT, { style: 3, lines: {} }),
  WM9: () => page('WM9', { proj: 2, cx: 394, cy: 126, R: 372 }, { style: 1, beam: 305, lines: { coast: 'rgba(150,200,235,.45)', ...thin }, modes: 'Beam · World · Auto · Close' }),
  WM10: () => page('WM10', FLAT, { style: 5, lines: { coast: 'rgba(190,215,235,.40)', ...thin } }),
  WM11: () => page('WM11', { proj: 0, lon: -98, merc: merc(40), px: 7.2 }, { style: 6, squares: 1, lines: { coast: 'rgba(120,180,240,.35)', border: 'rgba(170,200,255,.35)', state: 'rgba(170,200,255,.16)' } }),
  // round 2 (Randal: WM1's look, WM6's angle)
  WM13: () => page('WM13', tilt(34, 167, -95, 24), { style: 0, beams: 1, tall: 0.6, lines: NOW, ...M3 }),
  WM14: () => page('WM14', tilt(34, 167, -95, 24), { style: 0, lines: NOW, ...M3 }),
  WM15: () => page('WM15', tilt(50, 172, -92, 26), { style: 0, lines: NOW, ...M3 }),
  WM16: () => page('WM16', tilt(20, 135, -100, 34), { style: 0, beams: 1, tall: 0.45, lines: NOW, ...M3 }),
  WM17: () => page('WM17', tilt(36, 72, -100, 46), { style: 0, beams: 1, tall: 0.28, lines: NOW, ...M3 }),
  // the film: two fingers lay the map back, and up again
  WM18: () => { const k = (1 - Math.cos(2 * Math.PI * T)) / 2; return page('WM18', tilt(88 - 54 * k, 172 - 5 * k, -88 - 7 * k, 24), { style: 0, lines: NOW, ...M3 }); },
  WM12: () => page('WM12', FLAT, { style: 7, lines: { border: 'rgba(255,255,255,.28)', state: 'rgba(255,255,255,.11)' } }),
});
})();
