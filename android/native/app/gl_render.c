/*
 * gl_render.c — the spectrum and waterfall, drawn on the GPU (GLES 3).
 *
 * History: a ring of spectrum rows in one R16F texture (newest row at
 * `head`), each row with its own frequency (meta texture), so when the VFO
 * moves the older rows stay where their signals really were.
 *
 * 3D view: the newest rows (depth_rows) as a receding perspective trapezoid,
 * painted back to front. Each row is a "curtain" from its ridge down to the
 * floor plus a ridge line (a screen-space ribbon, so it can be thicker than
 * GL's 1 px lines). The styles (Themes.kt has their names and the same colours) began as the round-2 mock-ups:
 *   0, 4, 5  lines (Night Signal, Midnight Gold, Sunset; in the shape of the X6100's look 3): ridge lines coloured by
 *      strength, a tint of the same colour in the curtains
 *   1  AetherSDR 3DSS: curtains coloured by strength, thin white ridge lines
 *   2  lit terrain: coloured curtains shaded by slope, glowing strong ridges
 *   3  wire: dark curtains, bright ridge lines
 * The geometry follows AetherSDR's dss_mesh.vert (back width, depth span,
 * ridge height, non-linear height, rows wider than the view so the
 * trapezoid has no empty wedges); the code is ours.
 *
 * 2D view (instead of 3D): deskHPSDR's panadapter, filled with a gradient,
 * with a peak-hold line that moves with the frequency.
 *
 * Waterfall: the ring texture again, one row per screen pixel, newest at
 * the top. Rows arrive ~30 times a second and frames 120: everything glides
 * between rows (frac) instead of stepping.
 *
 * Transmitting (M7, Randal's pick A): the plot shows the TX spectrum (your
 * own signal, orange, at its real frequency on the same axis) instead of
 * the 2D/3D view, and the same rows run down the waterfall (Randal,
 * 2026-12-06; it used to stop, dimmed). They come from transmitter.c's
 * display timer (transmit.c, droid_tx_row). The waterfall therefore has its
 * own ring (wf_*): the 2D/3D history stays receive only.
 *
 * Text (frequency axis, band names) is drawn by Compose over this surface.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <GLES3/gl3.h>
#include <time.h>

#include "droid_app.h"

#define TEXW 8192          /* = DROID_ROW_MAX */
#define NR 1024            /* rows of history (~34 s at 30 rows/s) */
#define WF_THEMES 8        /* waterfall colour themes, see the palettes */
#define STYLES 6           /* 3D looks */
#define LINES(s) ((s) == 0 || (s) > 3)

/* 2D background picture: a texture the app uploads (SpectrumView.kt), its size for the cover crop */
static GLuint bg_tex;
static int bg_w, bg_h;
static GLuint height_tex, meta_tex, peak_tex, pal_wf[WF_THEMES], pal_surf[STYLES], pal_line[STYLES], vao;
static GLuint prog_wf, prog_3d, prog_2d, prog_tx;
/* the newest TX spectrum row */
static GLuint tx_tex;
static float tx_buf[TEXW];
static uint16_t tx_half[TEXW];
static double tx_fmin, tx_hzpp;
static int tx_w;
static uint64_t tx_seq;
static int vw, vh;
static int head = -1, valid;
static uint64_t seq;
static double base_hz;                 /* meta frequencies are stored relative to this */
static double meta_cpu[NR][3];         /* fmin, hzpp, width: to re-base without loss */
static float meta_gpu[NR][4];
static uint16_t half_row[TEXW];

/* the waterfall's own ring: receive rows, and the transmitter's rows while on the air */
static GLuint wf_tex, wf_meta_tex;
static int wf_head = -1, wf_valid;
static double wf_base;
static double wf_meta_cpu[NR][4];      /* fmin, hzpp, width, 1 = receive / 2 = transmit */
static float wf_meta_gpu[NR][4];
#define TX_WF_DB 80.0f     /* TX rows are relative (0 = full drive): this many dB fill the colour range */

/* peak hold, kept at the newest row's frequency grid and shifted with it */
static float peak_db[TEXW], peak_tmp[TEXW];
static double peak_t[TEXW];             /* when each pixel was last raised, s */
static double peak_fmin, peak_hzpp;
static int peak_w;
static float hold_s = 2.0f, drop_db_s = 10.0f;

/* smooth motion: rows come ~30 times a second, frames 120 */
static double t_last_row, row_period = 1.0 / 30;

static double now_s(void) {
  struct timespec ts;
  clock_gettime(CLOCK_MONOTONIC, &ts);
  return ts.tv_sec + ts.tv_nsec * 1e-9;
}

/* ---- palettes (the mock-ups' colours) ---- */

static const char *PAL_X6100[] = { "#071a6e", "#0d2f9e", "#1747c8", "#1fa84a", "#cfd52a", "#f2862a", "#ff2d24", 0 };
static const char *PAL_X6100LINE[] = { "#0b3a1c", "#178a34", "#2fc04a", "#c9da2c", "#f39030", "#ff3a2a", "#ffd0c0", 0 };
static const char *PAL_AETHER[] = { "#071040", "#0e2cb8", "#1658f0", "#16c0ea", "#3ae060", "#f6e232", "#ff3a22", 0 };
/* waterfall themes: 0 Night Signal, 1 AetherSDR, 2 deskHPSDR classic, 3 ember, 4 ice, 5 grey, 6 Midnight Gold, 7 Sunset */
static const char *PAL_NIGHT[] = { "#06080b", "#161c23", "#2b3a47", "#1fb0d0", "#f4e04a", "#ff8a1f", "#ff2e2e", 0 };
static const char *PAL_NIGHTLINE[] = { "#2a3641", "#4a6072", "#2cc0e0", "#f6e65c", "#ff9a38", "#ff4a3a", "#ffd0c0", 0 };
static const char *PAL_GOLD[] = { "#05070f", "#0b1730", "#1b3a5e", "#5f6f78", "#d39a2e", "#ffcf5a", "#fff6d8", 0 };
static const char *PAL_GOLDLINE[] = { "#1a2c48", "#3f6288", "#8d9490", "#e0a63a", "#ffd067", "#fff0c0", "#ffffff", 0 };
static const char *PAL_SUNSET[] = { "#04040f", "#16104a", "#4b1a8a", "#a3259a", "#ef4f6e", "#ff9a4a", "#ffe9a0", 0 };
static const char *PAL_SUNSETLINE[] = { "#2a2070", "#6a35b0", "#bd3fb0", "#f55f80", "#ffa658", "#ffe08a", "#fff8dc", 0 };
/* how much of the colour the curtains have, by style (the line looks only) */
static const float FILL[STYLES] = { 0.25f, 0, 0, 0, 0.40f, 0.45f };
static const char *PAL_AETHER_WF[] = { "#010308", "#04112e", "#0a3a8c", "#0f86d0", "#2fe0e6", "#7cf59a", "#f6f27a", 0 };
static const char *PAL_DESK[] = { "#000818", "#00208a", "#0058e0", "#00c8e0", "#30e040", "#f0f020", "#ff3010", 0 };
static const char *PAL_EMBER[] = { "#020104", "#1c0636", "#560c5e", "#a3204c", "#e5532a", "#ffa828", "#fff3b8", 0 };
static const char *PAL_ICE[] = { "#010409", "#03142a", "#073a66", "#0f75a8", "#43b8d8", "#b0ecf4", "#ffffff", 0 };
static const char *PAL_GREY[] = { "#000000", "#1a1a1a", "#3a3a3a", "#6a6a6a", "#a0a0a0", "#d8d8d8", "#ffffff", 0 };

static GLuint make_palette(const char **stops) {
  int n = 0;
  unsigned char rgb[16][3], px[256 * 4];
  while (stops[n]) {
    unsigned v = (unsigned)strtoul(stops[n] + 1, NULL, 16);
    rgb[n][0] = v >> 16; rgb[n][1] = (v >> 8) & 255; rgb[n][2] = v & 255;
    n++;
  }
  for (int i = 0; i < 256; i++) {
    float x = i / 255.0f * (n - 1);
    int k = (int)x;
    if (k > n - 2) k = n - 2;
    float f = x - k;
    for (int c = 0; c < 3; c++) px[i * 4 + c] = (unsigned char)(rgb[k][c] + (rgb[k + 1][c] - rgb[k][c]) * f);
    px[i * 4 + 3] = 255;
  }
  GLuint t;
  glGenTextures(1, &t);
  glBindTexture(GL_TEXTURE_2D, t);
  glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, 256, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, px);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
  return t;
}

/* ---- shaders ---- */

#define COMMON \
  "uniform highp sampler2D uHeight;\n" \
  "uniform highp sampler2D uMeta;\n" \
  "uniform int uHead, uValid;\n" \
  "uniform highp float uViewLo, uViewSpan;\n" \
  "highp float rowDb(int age, highp float f) {\n" \
  "  if (age >= uValid) return -200.0;\n" \
  "  int r = (uHead - age + " "1024" ") % " "1024" ";\n" \
  "  highp vec4 m = texelFetch(uMeta, ivec2(r, 0), 0);\n" \
  "  highp float px = (f - m.x) / m.y;\n" \
  "  if (px < 0.5 || px > m.z - 0.5) return -200.0;\n" \
  "  return texture(uHeight, vec2(px / 8192.0, (float(r) + 0.5) / 1024.0)).r;\n" \
  "}\n" \
  /* a row and the two before it, averaged as power, each at its own \
   * frequency: smooth like deskHPSDR's averaging, but no smear when tuning */ \
  "highp float smoothDbAt(int age, highp float f) {\n" \
  "  highp float p = 0.0, n = 0.0;\n" \
  "  for (int k = 0; k < 3; k++) {\n" \
  "    highp float d = rowDb(age + k, f);\n" \
  "    if (d > -190.0) { p += exp2(d * 0.33219281); n += 1.0; }\n" \
  "  }\n" \
  "  return n > 0.0 ? log2(p / n) * 3.0103 : -200.0;\n" \
  "}\n"

static const char *WF_VS =
  "#version 300 es\n"
  "uniform vec4 uRect;\n"   /* x0, y0, x1, y1 in NDC */
  "out vec2 vUv;\n"
  "void main() {\n"
  "  vec2 c = vec2(gl_VertexID & 1, gl_VertexID >> 1);\n"
  "  vUv = c;\n"   /* y: 0 = top (newest) */
  "  gl_Position = vec4(mix(uRect.x, uRect.z, c.x), mix(uRect.w, uRect.y, c.y), 0.0, 1.0);\n"
  "}\n";

static const char *WF_FS =
  "#version 300 es\n"
  "precision highp float;\n"
  "precision highp int;\n"
  COMMON
  "uniform sampler2D uPal;\n"
  "uniform float uRowsShown, uLo, uHi, uFrac;\n"
  "in vec2 vUv;\n"
  "out vec4 o;\n"
  "void main() {\n"
  "  int age = int(max(vUv.y * uRowsShown - uFrac, 0.0));\n"
  "  float f = uViewLo + vUv.x * uViewSpan;\n"
  "  int r = (uHead - age + 1024) % 1024;\n"
  "  vec4 m = texelFetch(uMeta, ivec2(r, 0), 0);\n"
  "  if (age < uValid && m.w > 1.5) {\n"   /* a TX row: 0..1 already, and the colours' floor outside its span */
  "    float px = (f - m.x) / m.y;\n"
  "    float s = px < 0.5 || px > m.z - 0.5 ? 0.0 : texture(uHeight, vec2(px / 8192.0, (float(r) + 0.5) / 1024.0)).r;\n"
  "    o = vec4(texture(uPal, vec2(s, 0.5)).rgb, 1.0);\n"
  "    return;\n"
  "  }\n"
  "  float db = rowDb(age, f);\n"
  "  if (db < -190.0) { o = vec4(0.008, 0.016, 0.04, 1.0); return; }\n"
  "  o = vec4(texture(uPal, vec2(clamp((db - uLo) / (uHi - uLo), 0.0, 1.0), 0.5)).rgb, 1.0);\n"
  "}\n";

/* TX spectrum (M7 pick A): the transmitter's analyzer row, relative dB (0 =
 * full drive, as deskHPSDR's TX panadapter), filled orange. */
static const char *TX_FS =
  "#version 300 es\n"
  "precision highp float;\n"
  "uniform highp sampler2D uTx;\n"
  "uniform vec3 uTxMeta;\n"   /* fmin relative to the view's left edge, hzpp, width */
  "uniform float uSpan, uLo, uHi;\n"
  "uniform vec2 uPlotPx;\n"
  "in vec2 vUv;\n"
  "out vec4 o;\n"
  "void main() {\n"
  "  vec3 c = mix(vec3(0.043, 0.016, 0.020), vec3(0.078, 0.031, 0.039), vUv.y);\n"
  "  float dbHere = uHi - vUv.y * (uHi - uLo);\n"
  "  float gridPx = abs(fract(dbHere / 20.0 + 0.5) - 0.5) * 20.0 / (uHi - uLo) * uPlotPx.y;\n"
  "  if (gridPx < 0.6) c += vec3(0.05);\n"
  "  float px = (vUv.x * uSpan - uTxMeta.x) / uTxMeta.y;\n"
  "  if (px >= 0.5 && px <= uTxMeta.z - 0.5) {\n"
  "    float db = texture(uTx, vec2(px / 8192.0, 0.5)).r;\n"
  "    float y = 1.0 - clamp((db - uLo) / (uHi - uLo), 0.0, 1.0);\n"
  "    if (vUv.y > y) c = mix(c, vec3(1.0, 0.55, 0.24), 0.62 * (1.0 - (vUv.y - y) / (1.0 - y + 0.001)) + 0.03);\n"
  "    float d = abs(vUv.y - y) * uPlotPx.y;\n"
  "    if (d < 1.8) c = mix(c, vec3(1.0, 0.82, 0.66), 1.0 - d / 1.8);\n"
  "  }\n"
  "  o = vec4(c, 1.0);\n"
  "}\n";

/* 2D spectrum: deskHPSDR's panadapter (filled, gradient by height, peak hold),
 * drawn per pixel from the newest rows. */
static const char *SP_FS =
  "#version 300 es\n"
  "precision highp float;\n"
  "precision highp int;\n"
  COMMON
  "uniform sampler2D uPal, uPeak;\n"
  "uniform float uLo, uHi;\n"
  "uniform vec2 uPlotPx;\n"
  "uniform vec3 uPeakMeta;\n"   /* fmin (relative), hzpp, width */
  "uniform int uPeakOn;\n"
  "uniform vec3 uPeakCol;\n"
  "uniform float uGrid;\n"   /* dB between grid lines */
  "uniform int uPreserve;\n"
  "uniform sampler2D uBg;\n"
  "uniform float uBgAlpha;\n"   /* 0: no picture */
  "uniform vec2 uBgScale;\n"
  "in vec2 vUv;\n"
  "out vec4 o;\n"
  "float yOf(float db) { return 1.0 - clamp((db - uLo) / (uHi - uLo), 0.0, 1.0); }\n"
  /* deskHPSDR's "Preserve Narrow Peaks" (rx_panadapter.c): each point is the
   * highest of itself and its two analyzer neighbours, so a carrier narrower
   * than a screen pixel still shows when zoomed out */
  "highp float rowDbP(int age, highp float f) {\n"
  "  highp float d = rowDb(age, f);\n"
  "  if (uPreserve == 0 || age >= uValid) return d;\n"
  "  highp float hz = texelFetch(uMeta, ivec2((uHead - age + 1024) % 1024, 0), 0).y;\n"
  "  return max(d, max(rowDb(age, f - hz), rowDb(age, f + hz)));\n"
  "}\n"
  /* deskHPSDR's display averaging ("Av. Time" over uAvgRows rows, each at its
   * own frequency: calm, and still no smear while tuning), in its four kinds:
   * 0 None, 1 Recursive (decaying weights, as power), 2 Time window (plain
   * mean, as power), 3 Log recursive (decaying weights, in dB: steady noise,
   * peaks stand out). The recursive kinds look back 2x Av. Time (max 32 rows). */
  "uniform int uAvgRows, uAvgMode;\n"
  "float avgDb(highp float f) {\n"
  "  if (uAvgMode == 0) return rowDbP(0, f);\n"
  "  bool rec = uAvgMode != 2;\n"
  "  int rows = rec ? min(uAvgRows * 2, 32) : uAvgRows;\n"
  "  highp float a = rec ? exp(-1.0 / float(max(uAvgRows, 1))) : 1.0;\n"
  "  highp float p = 0.0, n = 0.0, w = 1.0;\n"
  "  for (int k = 0; k < rows; k++) {\n"
  "    highp float d = rowDbP(k, f);\n"
  "    if (d > -190.0) { p += w * (uAvgMode == 3 ? d : exp2(d * 0.33219281)); n += w; }\n"
  "    w *= a;\n"
  "  }\n"
  "  if (n <= 0.0) return -200.0;\n"
  "  return uAvgMode == 3 ? p / n : log2(p / n) * 3.0103;\n"
  "}\n"
  "float traceY(float x) { return yOf(avgDb(uViewLo + x * uViewSpan)); }\n"
  "void main() {\n"
  "  vec2 px = 1.0 / uPlotPx;\n"
  "  float y0 = traceY(vUv.x), yl = traceY(vUv.x - px.x), yr = traceY(vUv.x + px.x);\n"
  "  vec3 c = mix(vec3(0.010, 0.020, 0.048), vec3(0.020, 0.040, 0.085), vUv.y);\n"
  /* a background picture under everything (Thetis-style), cropped to cover the plot */
  "  if (uBgAlpha > 0.0) c = mix(c, texture(uBg, vec2(0.5) + (vUv - vec2(0.5)) * uBgScale).rgb, uBgAlpha);\n"
  "  float db = uHi - vUv.y * (uHi - uLo);\n"
  "  float g = abs(fract(db / uGrid + 0.5) - 0.5) * uGrid;\n"   /* dB to the nearest grid line */
  "  if (g < (uHi - uLo) / uPlotPx.y * 0.6) c += vec3(0.035);\n"
  "  if (vUv.y > y0) {\n"
  "    vec3 f = texture(uPal, vec2(clamp(1.0 - vUv.y + 0.15, 0.0, 1.0), 0.5)).rgb;\n"
  "    c = mix(c, f, 0.55 * smoothstep(1.0, y0, vUv.y) + 0.12);\n"
  "  }\n"
  "  if (uPeakOn == 1) {\n"
  "    float pp = (uViewLo + vUv.x * uViewSpan - uPeakMeta.x) / uPeakMeta.y;\n"
  "    if (pp > 0.5 && pp < uPeakMeta.z - 0.5) {\n"
  "      float yp = yOf(texture(uPeak, vec2(pp / 8192.0, 0.5)).r);\n"
  "      c = mix(c, uPeakCol, 0.6 * (1.0 - smoothstep(0.6, 1.6, abs(vUv.y - yp) / px.y)));\n"
  "    }\n"
  "  }\n"
  "  float lo = min(y0, min(yl, yr)) - px.y, hi = max(y0, max(yl, yr)) + px.y;\n"
  "  if (vUv.y >= lo && vUv.y <= hi) {\n"
  "    vec3 lc = texture(uPal, vec2(clamp(1.0 - y0 + 0.35, 0.0, 1.0), 0.5)).rgb;\n"
  "    c = mix(lc, vec3(1.0), 0.35);\n"
  "  }\n"
  "  o = vec4(c, 1.0);\n"
  "}\n";

static const char *T3_VS =
  "#version 300 es\n"
  "precision highp float;\n"
  "precision highp int;\n"
  COMMON
  "uniform int uAge, uCols, uPass;\n"
  "uniform float uDepth, uBackW, uDepthSpan, uRidge, uZc, uFloor, uRange, uCRange, uSpan;\n"
  "uniform vec2 uPlotPx;\n"            /* 3D area size in pixels */
  "uniform vec2 uRectY;\n"             /* NDC y of the 3D area's top and bottom */
  "uniform float uLineHalf;\n"         /* ridge ribbon half width, px */
  "out float vS, vC, vEdge, vShade, vRib;\n"
  "float smoothDb(float f) { return smoothDbAt(uAge, f); }\n"
  "float strength(float fu) {\n"
  "  float db = smoothDb(uViewLo + fu * uViewSpan);\n"
  "  return clamp((db - uFloor) / uRange, 0.0, 1.0);\n"
  "}\n"
  "vec2 ridge(float mu) {\n"
  "  float fu = 0.5 + (mu - 0.5) * uSpan;\n"
  "  float ws = mix(1.0, uBackW, uDepth);\n"
  "  float base = mix(1.0, 1.0 - uDepthSpan, uDepth);\n"
  "  return vec2(0.5 + (fu - 0.5) * ws, base - pow(strength(fu), uZc) * uRidge * ws);\n"
  "}\n"
  "void main() {\n"
  "  int c = gl_VertexID / 2, side = gl_VertexID % 2;\n"
  "  float du = 1.0 / float(uCols - 1);\n"
  "  float mu = float(c) * du;\n"
  "  float fu = 0.5 + (mu - 0.5) * uSpan;\n"
  "  float db = smoothDb(uViewLo + fu * uViewSpan);\n"
  "  vS = clamp((db - uFloor) / uRange, 0.0, 1.0);\n"
  "  vC = clamp((db - uFloor) / uCRange, 0.0, 1.0);\n"
  "  vec2 p = ridge(mu);\n"
  "  vec2 a = ridge(max(mu - du, 0.0)) * uPlotPx, b = ridge(min(mu + du, 1.0)) * uPlotPx;\n"
  "  vec2 t = b - a;\n"
  "  vShade = clamp(0.5 + (b.y - a.y) / max(length(t), 0.001) * 0.9, 0.0, 1.0);\n"
  "  vRib = 0.0; vEdge = 0.0;\n"
  "  if (uPass == 0) {\n"
  "    if (side == 1) { p.y = 1.0; vEdge = 1.0; }\n"
  "  } else {\n"
  "    vec2 n = length(t) > 0.001 ? normalize(vec2(-t.y, t.x)) : vec2(0.0, 1.0);\n"
  "    float sgn = side == 1 ? 1.0 : -1.0;\n"
  "    p += n * sgn * uLineHalf / uPlotPx;\n"
  "    vRib = sgn;\n"
  "  }\n"
  "  gl_Position = vec4(p.x * 2.0 - 1.0, mix(uRectY.x, uRectY.y, p.y), 0.0, 1.0);\n"
  "}\n";

static const char *T3_FS =
  "#version 300 es\n"
  "precision highp float;\n"
  "precision highp int;\n"
  "uniform sampler2D uSurf, uLine;\n"
  "uniform int uPass, uStyle;\n"
  "uniform float uDepth, uFill;\n"
  "in float vS, vC, vEdge, vShade, vRib;\n"
  "out vec4 o;\n"
  "const vec3 BG = vec3(0.012, 0.024, 0.055);\n"
  "void main() {\n"
  "  float fade = 1.0 - uDepth;\n"
  "  if (uPass == 0) {\n"
  "    vec3 c = texture(uSurf, vec2(vC, 0.5)).rgb;\n"
  "    if (uStyle == 0) { o = vec4(mix(BG, c, uFill * smoothstep(0.0, 0.25, vC) * (1.0 - 0.75 * vEdge) * (1.0 - 0.6 * uDepth)), 1.0); return; }\n"
  "    if (uStyle == 3) { o = vec4(BG, 1.0); return; }\n"
  "    if (uStyle == 1) c *= mix(1.0, 0.6, vEdge);\n"
  "    else c *= 0.45 + 1.1 * vShade + 0.15 * fade;\n"
  "    c = mix(c, BG, clamp(uDepth * (uStyle == 1 ? 0.35 : 0.5), 0.0, 1.0));\n"
  "    o = vec4(c, 1.0);\n"
  "    return;\n"
  "  }\n"
  "  float cov = 1.0 - smoothstep(0.35, 1.0, abs(vRib));\n"
  "  if (uStyle == 1) {\n"
  "    float a = (0.10 + 0.42 * fade) * (vS < 0.035 ? 0.42 : 1.0);\n"
  "    o = vec4(vec3(0.925, 0.94, 0.98), a * cov);\n"
  "    return;\n"
  "  }\n"
  "  vec3 lc = texture(uLine, vec2(vC, 0.5)).rgb;\n"
  "  float a = uStyle == 2 ? (vC > 0.35 ? 0.6 * fade : 0.0) : uStyle == 3 ? 0.25 + 0.75 * fade : 1.0 - 0.78 * pow(uDepth, 0.8);\n"
  "  o = vec4(lc, a * cov);\n"
  "}\n";

static GLuint compile(GLenum type, const char *src) {
  GLuint s = glCreateShader(type);
  glShaderSource(s, 1, &src, NULL);
  glCompileShader(s);
  GLint ok;
  glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
  if (!ok) {
    char log[2048];
    glGetShaderInfoLog(s, sizeof log, NULL, log);
    droid_log("shader compile failed: %s", log);
  }
  return s;
}

static GLuint link(const char *vs, const char *fs) {
  GLuint p = glCreateProgram();
  glAttachShader(p, compile(GL_VERTEX_SHADER, vs));
  glAttachShader(p, compile(GL_FRAGMENT_SHADER, fs));
  glLinkProgram(p);
  GLint ok;
  glGetProgramiv(p, GL_LINK_STATUS, &ok);
  if (!ok) {
    char log[2048];
    glGetProgramInfoLog(p, sizeof log, NULL, log);
    droid_log("shader link failed: %s", log);
  }
  return p;
}

#define U(p, n) glGetUniformLocation(p, n)

/* ---- float -> half for the R16F upload ---- */

static uint16_t to_half(float f) {
  union { float f; uint32_t u; } v = { f };
  uint32_t sign = (v.u >> 16) & 0x8000;
  int exp = (int)((v.u >> 23) & 0xff) - 127 + 15;
  uint32_t man = v.u & 0x7fffff;
  if (exp <= 0) return (uint16_t)sign;
  if (exp >= 31) return (uint16_t)(sign | 0x7bff);
  return (uint16_t)(sign | (exp << 10) | (man >> 13));
}

static void rebase(double hz) {
  base_hz = hz;
  for (int r = 0; r < NR; r++) {
    meta_gpu[r][0] = (float)(meta_cpu[r][0] - base_hz);
    meta_gpu[r][1] = (float)meta_cpu[r][1];
    meta_gpu[r][2] = (float)meta_cpu[r][2];
    meta_gpu[r][3] = 1.0f;
  }
  glBindTexture(GL_TEXTURE_2D, meta_tex);
  glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, NR, 1, GL_RGBA, GL_FLOAT, meta_gpu);
}

/* one row into the waterfall's ring: w half floats, dBm, or for a TX row 0..1 of the colour range */
static void wf_push(const uint16_t *h, int w, double fmin, double hzpp, int is_tx) {
  wf_head = (wf_head + 1) % NR;
  if (wf_valid < NR) wf_valid++;
  glBindTexture(GL_TEXTURE_2D, wf_tex);
  glTexSubImage2D(GL_TEXTURE_2D, 0, 0, wf_head, w, 1, GL_RED, GL_HALF_FLOAT, h);
  wf_meta_cpu[wf_head][0] = fmin;
  wf_meta_cpu[wf_head][1] = hzpp;
  wf_meta_cpu[wf_head][2] = w;
  wf_meta_cpu[wf_head][3] = is_tx ? 2.0 : 1.0;
  int all = wf_valid == 1 || fabs(fmin - wf_base) > 2e6;
  if (all) wf_base = fmin;
  for (int r = all ? 0 : wf_head; r < (all ? NR : wf_head + 1); r++) {
    wf_meta_gpu[r][0] = (float)(wf_meta_cpu[r][0] - wf_base);
    wf_meta_gpu[r][1] = (float)wf_meta_cpu[r][1];
    wf_meta_gpu[r][2] = (float)wf_meta_cpu[r][2];
    wf_meta_gpu[r][3] = (float)wf_meta_cpu[r][3];
  }
  glBindTexture(GL_TEXTURE_2D, wf_meta_tex);
  if (all) glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, NR, 1, GL_RGBA, GL_FLOAT, wf_meta_gpu);
  else glTexSubImage2D(GL_TEXTURE_2D, 0, wf_head, 0, 1, 1, GL_RGBA, GL_FLOAT, wf_meta_gpu[wf_head]);
}

/* a row arrived: the waterfall glides at the rate they come */
static void row_tick(void) {
  double t = now_s();
  if (t_last_row > 0) {
    double d = t - t_last_row;
    if (d > 0.005 && d < 0.5) row_period += (d - row_period) * 0.05;
  }
  t_last_row = t;
}

static void peak_update(const droid_row *row) {
  double t = now_s();
  if (peak_w != row->width || fabs(peak_hzpp - row->hzpp) > 1e-6) {
    for (int i = 0; i < row->width; i++) {
      peak_db[i] = row->db[i];
      peak_t[i] = t;
    }
  } else {
    /* move the held peaks to this row's frequency grid */
    int shift = (int)lround((row->fmin - peak_fmin) / row->hzpp);
    static double tt[TEXW];
    for (int i = 0; i < row->width; i++) {
      int j = i + shift;
      peak_tmp[i] = (j >= 0 && j < peak_w) ? peak_db[j] : -200.0f;
      tt[i] = (j >= 0 && j < peak_w) ? peak_t[j] : t;
    }
    float dt = (float)row_period;
    for (int i = 0; i < row->width; i++) {
      float v = peak_tmp[i];
      if (t - tt[i] > hold_s) v -= drop_db_s * dt;
      if (row->db[i] >= v) {
        v = row->db[i];
        tt[i] = t;
      }
      peak_db[i] = v;
      peak_t[i] = tt[i];
    }
  }
  peak_w = row->width;
  peak_fmin = row->fmin;
  peak_hzpp = row->hzpp;
  for (int i = 0; i < row->width; i++) half_row[i] = to_half(peak_db[i]);
  glBindTexture(GL_TEXTURE_2D, peak_tex);
  glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, row->width, 1, GL_RED, GL_HALF_FLOAT, half_row);
}

static void take_row(const droid_row *row, void *ctx) {
  (void)ctx;
  row_tick();
  peak_update(row);
  head = (head + 1) % NR;
  if (valid < NR) valid++;
  for (int i = 0; i < row->width; i++) half_row[i] = to_half(row->db[i]);
  glBindTexture(GL_TEXTURE_2D, height_tex);
  glTexSubImage2D(GL_TEXTURE_2D, 0, 0, head, row->width, 1, GL_RED, GL_HALF_FLOAT, half_row);
  wf_push(half_row, row->width, row->fmin, row->hzpp, 0);
  meta_cpu[head][0] = row->fmin;
  meta_cpu[head][1] = row->hzpp;
  meta_cpu[head][2] = row->width;
  if (valid == 1 || fabs(row->fmin - base_hz) > 2e6) {
    rebase(row->fmin);
  } else {
    float m[4] = { (float)(row->fmin - base_hz), (float)row->hzpp, (float)row->width, 1.0f };
    memcpy(meta_gpu[head], m, sizeof m);
    glBindTexture(GL_TEXTURE_2D, meta_tex);
    glTexSubImage2D(GL_TEXTURE_2D, 0, head, 0, 1, 1, GL_RGBA, GL_FLOAT, m);
  }
}

void droid_gl_init(void) {
  /* A new EGL context: everything is created again, history restarts. */
  bg_tex = 0;   /* the app uploads its picture again */
  head = -1;
  valid = 0;
  seq = 0;
  memset(meta_cpu, 0, sizeof meta_cpu);
  wf_head = -1;
  wf_valid = 0;
  memset(wf_meta_cpu, 0, sizeof wf_meta_cpu);

  glGenTextures(1, &height_tex);
  glBindTexture(GL_TEXTURE_2D, height_tex);
  glTexImage2D(GL_TEXTURE_2D, 0, GL_R16F, TEXW, NR, 0, GL_RED, GL_HALF_FLOAT, NULL);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);

  glGenTextures(1, &meta_tex);
  glBindTexture(GL_TEXTURE_2D, meta_tex);
  glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA32F, NR, 1, 0, GL_RGBA, GL_FLOAT, NULL);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);

  glGenTextures(1, &wf_tex);
  glBindTexture(GL_TEXTURE_2D, wf_tex);
  glTexImage2D(GL_TEXTURE_2D, 0, GL_R16F, TEXW, NR, 0, GL_RED, GL_HALF_FLOAT, NULL);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);

  glGenTextures(1, &wf_meta_tex);
  glBindTexture(GL_TEXTURE_2D, wf_meta_tex);
  glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA32F, NR, 1, 0, GL_RGBA, GL_FLOAT, NULL);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);

  glGenTextures(1, &tx_tex);
  glBindTexture(GL_TEXTURE_2D, tx_tex);
  glTexImage2D(GL_TEXTURE_2D, 0, GL_R16F, TEXW, 1, 0, GL_RED, GL_HALF_FLOAT, NULL);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
  tx_w = 0;
  tx_seq = 0;

  glGenTextures(1, &peak_tex);
  glBindTexture(GL_TEXTURE_2D, peak_tex);
  glTexImage2D(GL_TEXTURE_2D, 0, GL_R16F, TEXW, 1, 0, GL_RED, GL_HALF_FLOAT, NULL);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
  peak_w = 0;

  const char **wf[WF_THEMES] = { PAL_NIGHT, PAL_AETHER_WF, PAL_DESK, PAL_EMBER, PAL_ICE, PAL_GREY, PAL_GOLD, PAL_SUNSET };
  for (int i = 0; i < WF_THEMES; i++) pal_wf[i] = make_palette(wf[i]);
  pal_surf[0] = pal_wf[0];
  pal_surf[1] = make_palette(PAL_AETHER);
  pal_surf[2] = pal_surf[3] = make_palette(PAL_X6100);
  pal_surf[4] = pal_wf[6];
  pal_surf[5] = pal_wf[7];
  pal_line[0] = make_palette(PAL_NIGHTLINE);
  pal_line[1] = pal_line[2] = pal_line[3] = make_palette(PAL_X6100LINE);
  pal_line[4] = make_palette(PAL_GOLDLINE);
  pal_line[5] = make_palette(PAL_SUNSETLINE);

  prog_wf = link(WF_VS, WF_FS);
  prog_3d = link(T3_VS, T3_FS);
  prog_2d = link(WF_VS, SP_FS);
  prog_tx = link(WF_VS, TX_FS);
  glGenVertexArrays(1, &vao);
  droid_log("GL: %s / %s", glGetString(GL_RENDERER), glGetString(GL_VERSION));
}

void droid_gl_resize(int w, int h) {
  vw = w;
  vh = h;
  glViewport(0, 0, w, h);
}

static void bind_common(GLuint p, const droid_view *v) {
  glActiveTexture(GL_TEXTURE0);
  glBindTexture(GL_TEXTURE_2D, height_tex);
  glUniform1i(U(p, "uHeight"), 0);
  glActiveTexture(GL_TEXTURE1);
  glBindTexture(GL_TEXTURE_2D, meta_tex);
  glUniform1i(U(p, "uMeta"), 1);
  glUniform1i(U(p, "uHead"), head < 0 ? 0 : head);
  glUniform1i(U(p, "uValid"), valid);
  glUniform1f(U(p, "uViewLo"), (float)(v->view_lo - base_hz));
  glUniform1f(U(p, "uViewSpan"), (float)(v->view_hi - v->view_lo));
}

/* The waterfall reads its own ring instead of the 2D/3D history. */
static void bind_waterfall(const droid_view *v) {
  bind_common(prog_wf, v);
  glActiveTexture(GL_TEXTURE0);
  glBindTexture(GL_TEXTURE_2D, wf_tex);
  glActiveTexture(GL_TEXTURE1);
  glBindTexture(GL_TEXTURE_2D, wf_meta_tex);
  glUniform1i(U(prog_wf, "uHead"), wf_head < 0 ? 0 : wf_head);
  glUniform1i(U(prog_wf, "uValid"), wf_valid);
  glUniform1f(U(prog_wf, "uViewLo"), (float)(v->view_lo - wf_base));
}

/* Transmitting: the newest TX row, for the orange spectrum and the waterfall. */
static void take_tx_row(const droid_view *v) {
  int w = droid_tx_row(tx_buf, TEXW, &tx_fmin, &tx_hzpp, &tx_seq);
  if (w <= 0) return;
  /* a TX row is 6-24 kHz wide: zoomed out many points share a screen pixel and the shaders read one
   * of them, so a carrier could fall between. Keep each pixel's strongest point. */
  double view_hzpp = vw > 0 ? (v->view_hi - v->view_lo) / vw : 0;
  int k = tx_hzpp > 0 ? (int)(view_hzpp / tx_hzpp) : 1;
  if (k > w / 8) k = w / 8;
  if (k > 1) {
    int n = w / k;
    for (int i = 0; i < n; i++) {
      float m = tx_buf[i * k];
      for (int j = 1; j < k; j++) if (tx_buf[i * k + j] > m) m = tx_buf[i * k + j];
      tx_buf[i] = m;
    }
    w = n;
    tx_hzpp *= k;
  }
  for (int i = 0; i < w; i++) tx_half[i] = to_half(tx_buf[i]);
  glBindTexture(GL_TEXTURE_2D, tx_tex);
  glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, w, 1, GL_RED, GL_HALF_FLOAT, tx_half);
  tx_w = w;
  for (int i = 0; i < w; i++) {
    float s = (tx_buf[i] + TX_WF_DB) / TX_WF_DB;
    half_row[i] = to_half(!(s > 0.0f) ? 0.0f : s > 1.0f ? 1.0f : s);   /* a NaN counts as nothing */
  }
  wf_push(half_row, w, tx_fmin, tx_hzpp, 1);
  row_tick();
}

void droid_gl_draw(const droid_view *v) {
  droid_rows_pull(&seq, take_row, NULL);
  static int was_on_air;
  const int on_air = droid_tx_on_air() || droid_tx_remote_on_air();   /* Remote: the server's TX rows */
  if (on_air && !was_on_air) {   /* not a row left over from the last transmission */
    tx_seq = droid_tx_rows_count();
    tx_w = 0;
  }
  was_on_air = on_air;
  if (on_air) take_tx_row(v);

  glDisable(GL_DEPTH_TEST);
  glClearColor(0.004f, 0.008f, 0.03f, 1.0f);
  glClear(GL_COLOR_BUFFER_BIT);
  if (vw <= 0 || vh <= 0 || valid == 0) return;
  glBindVertexArray(vao);

  float split_ndc = 1.0f - 2.0f * (float)v->split;   /* NDC y where the waterfall starts */
  const int theme = v->wf_theme < 0 || v->wf_theme >= WF_THEMES ? 0 : v->wf_theme;
  hold_s = v->peak_hold_s;
  drop_db_s = v->peak_drop_db_s;
  /* how far we are between rows: older rows glide back instead of stepping */
  float frac = (float)((now_s() - t_last_row) / row_period);
  frac = frac < 0 ? 0 : frac > 1 ? 1 : frac;

  /* ---- waterfall ---- */
  glDisable(GL_BLEND);
  glUseProgram(prog_wf);
  bind_waterfall(v);
  glUniform1f(U(prog_wf, "uFrac"), frac);
  glActiveTexture(GL_TEXTURE2);
  glBindTexture(GL_TEXTURE_2D, pal_wf[theme]);
  glUniform1i(U(prog_wf, "uPal"), 2);
  float wf_px = (float)vh * (1.0f - (float)v->split);
  glUniform1f(U(prog_wf, "uRowsShown"), wf_px > NR ? NR : wf_px);
  glUniform1f(U(prog_wf, "uLo"), v->wf_lo);
  glUniform1f(U(prog_wf, "uHi"), v->wf_hi);
  glUniform4f(U(prog_wf, "uRect"), -1.0f, -1.0f, 1.0f, split_ndc);
  glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);

  float plot_h = (float)vh * (float)v->split;

  /* ---- transmitting: the TX spectrum instead of the 2D/3D view ---- */
  if (on_air) {
    glUseProgram(prog_tx);
    glActiveTexture(GL_TEXTURE0);
    glBindTexture(GL_TEXTURE_2D, tx_tex);
    glUniform1i(U(prog_tx, "uTx"), 0);
    glUniform3f(U(prog_tx, "uTxMeta"), (float)(tx_fmin - v->view_lo), (float)tx_hzpp, (float)tx_w);
    glUniform1f(U(prog_tx, "uSpan"), (float)(v->view_hi - v->view_lo));
    glUniform1f(U(prog_tx, "uLo"), -100.0f);   /* full drive is 0 dB; a little headroom above */
    glUniform1f(U(prog_tx, "uHi"), 10.0f);
    glUniform2f(U(prog_tx, "uPlotPx"), (float)vw, plot_h);
    glUniform4f(U(prog_tx, "uRect"), -1.0f, split_ndc, 1.0f, 1.0f);
    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    return;
  }

  /* ---- 2D spectrum ---- */
  if (v->flat) {
    glUseProgram(prog_2d);
    bind_common(prog_2d, v);
    glActiveTexture(GL_TEXTURE2);
    glBindTexture(GL_TEXTURE_2D, pal_wf[theme]);
    glUniform1i(U(prog_2d, "uPal"), 2);
    glActiveTexture(GL_TEXTURE3);
    glBindTexture(GL_TEXTURE_2D, peak_tex);
    glUniform1i(U(prog_2d, "uPeak"), 3);
    glUniform1i(U(prog_2d, "uPeakOn"), v->peak_hold && peak_w > 0);
    glUniform3f(U(prog_2d, "uPeakMeta"), (float)(peak_fmin - base_hz), (float)peak_hzpp, (float)peak_w);
    glUniform1i(U(prog_2d, "uAvgRows"), v->avg_rows < 1 ? 1 : v->avg_rows > 32 ? 32 : v->avg_rows);
    glUniform1i(U(prog_2d, "uAvgMode"), v->avg_mode < 0 || v->avg_mode > 3 ? 3 : v->avg_mode);
    glUniform1f(U(prog_2d, "uGrid"), v->grid_db < 2.0f ? 10.0f : v->grid_db);
    glUniform1i(U(prog_2d, "uPreserve"), v->preserve != 0);
    glUniform3f(U(prog_2d, "uPeakCol"), v->peak_rgb[0], v->peak_rgb[1], v->peak_rgb[2]);
    if (bg_tex && v->bg_alpha > 0.0f && bg_w > 0 && bg_h > 0) {
      /* cover: the picture fills the plot, cropped on the long side */
      float plot_a = (float)vw / plot_h, img_a = (float)bg_w / bg_h;
      glActiveTexture(GL_TEXTURE4);
      glBindTexture(GL_TEXTURE_2D, bg_tex);
      glUniform1i(U(prog_2d, "uBg"), 4);
      glUniform2f(U(prog_2d, "uBgScale"), img_a > plot_a ? plot_a / img_a : 1.0f, img_a > plot_a ? 1.0f : img_a / plot_a);
      glUniform1f(U(prog_2d, "uBgAlpha"), v->bg_alpha);
    } else {
      glUniform1f(U(prog_2d, "uBgAlpha"), 0.0f);
    }
    glUniform1f(U(prog_2d, "uLo"), v->pan_lo);
    glUniform1f(U(prog_2d, "uHi"), v->pan_hi);
    glUniform2f(U(prog_2d, "uPlotPx"), (float)vw, plot_h);
    glUniform4f(U(prog_2d, "uRect"), -1.0f, split_ndc, 1.0f, 1.0f);
    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    return;
  }

  /* ---- 3D ---- */
  const int style = v->style < 0 || v->style >= STYLES ? 0 : v->style;
  int depth = v->depth_rows < 10 ? 10 : v->depth_rows > NR - 4 ? NR - 4 : v->depth_rows;
  /* the line looks recede gently, as in the picked mock-up; the terrain styles use AetherSDR's depth */
  const float back_w = LINES(style) ? 0.8f : 0.6f, span = 1.0f / back_w;
  int cols = (int)(vw * 0.5f * span);
  if (cols > 2400) cols = 2400;
  glUseProgram(prog_3d);
  bind_common(prog_3d, v);
  glActiveTexture(GL_TEXTURE2);
  glBindTexture(GL_TEXTURE_2D, pal_surf[style]);
  glUniform1i(U(prog_3d, "uSurf"), 2);
  glActiveTexture(GL_TEXTURE3);
  glBindTexture(GL_TEXTURE_2D, pal_line[style]);
  glUniform1i(U(prog_3d, "uLine"), 3);
  glUniform1i(U(prog_3d, "uCols"), cols);
  glUniform1i(U(prog_3d, "uStyle"), LINES(style) ? 0 : style);
  glUniform1f(U(prog_3d, "uFill"), FILL[style]);
  glUniform1f(U(prog_3d, "uBackW"), back_w);
  glUniform1f(U(prog_3d, "uSpan"), span);
  glUniform1f(U(prog_3d, "uDepthSpan"), LINES(style) ? 0.70f : 0.58f);
  glUniform1f(U(prog_3d, "uRidge"), LINES(style) ? 0.62f : 0.46f);
  glUniform1f(U(prog_3d, "uZc"), LINES(style) ? 1.0f : 0.6f);
  glUniform1f(U(prog_3d, "uFloor"), v->floor_db);
  glUniform1f(U(prog_3d, "uRange"), v->range_db);
  glUniform1f(U(prog_3d, "uCRange"), v->range_db * 0.9f);
  glUniform2f(U(prog_3d, "uPlotPx"), (float)vw, plot_h);
  glUniform2f(U(prog_3d, "uRectY"), 1.0f, split_ndc);
  glUniform1f(U(prog_3d, "uLineHalf"), style == 1 ? 0.9f : 1.6f);
  GLint u_age = U(prog_3d, "uAge"), u_depth = U(prog_3d, "uDepth"), u_pass = U(prog_3d, "uPass");
  glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
  int rows = valid < depth ? valid : depth;
  for (int i = rows - 1; i >= 0; i--) {
    glUniform1i(u_age, i);
    glUniform1f(u_depth, ((float)i + frac) / (depth - 1));
    glDisable(GL_BLEND);
    glUniform1i(u_pass, 0);
    glDrawArrays(GL_TRIANGLE_STRIP, 0, cols * 2);
    glEnable(GL_BLEND);
    glUniform1i(u_pass, 1);
    glDrawArrays(GL_TRIANGLE_STRIP, 0, cols * 2);
  }
  glDisable(GL_BLEND);
}

/* The app's background picture for the 2D view: a texture it made in this GL context (0 = none). */
void droid_gl_set_background(unsigned tex, int w, int h) {
  bg_tex = tex;
  bg_w = w;
  bg_h = h;
}
