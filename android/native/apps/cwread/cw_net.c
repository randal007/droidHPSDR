/* cw_net.c — see cw_net.h. GPL v3 or later. */
#include "cw_net.h"

#include <math.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* the files, built in: their paths come from the build */
#define TEXT_(x) #x
#define TEXT(x) TEXT_(x)
__asm__(".section .rodata\n.balign 16\ncw_narrow_a:\n.incbin \"" TEXT(CW_NARROW) "\"\ncw_narrow_b:\n.balign 16\ncw_modern_a:\n.incbin \"" TEXT(CW_MODERN) "\"\ncw_modern_b:\n.previous");
extern const uint8_t cw_narrow_a[] __attribute__((visibility("hidden"))), cw_narrow_b[] __attribute__((visibility("hidden")));
extern const uint8_t cw_modern_a[] __attribute__((visibility("hidden"))), cw_modern_b[] __attribute__((visibility("hidden")));

#define D 64                    /* narrow: width */
#define FF 128
#define HEADS 4
#define HD (D / HEADS)
#define DW 15
#define ROWS ((CWN_FRAMES + 1) / 2)
#define C1 64                   /* modern: its layers */
#define C2 144
#define GH 192

typedef struct {
  float ln1[2][D], f1a[D][FF], f1ab[FF], f1b[FF][D], f1bb[D];
  float ln2[2][D], qkv[D][3 * D], qkvb[3 * D], o[D][D], ob[D];
  float ln3[2][D], pin[D][2 * D], pinb[2 * D], dw[DW][D], dwb[D], pout[D][D], poutb[D];
  float ln4[2][D], f2a[D][FF], f2ab[FF], f2b[FF][D], f2bb[D];
  float ln5[2][D];
} block;
struct cw_net {
  float in0, in1, c0[12][9], g0[2][12], c1[24][12][9], g1[2][24];
  float proj[24][D], projb[D], lnin[2][D], turn[D / 2];
  block b[3];
  float lnout[2][D], cls[D][CWN_CLASSES], clsb[CWN_CLASSES];
  /* modern */
  float m1[5][CWM_FEATS][C1], m1b[C1], m2[5][C1][C2], m2b[C2], mdw[4][7][C2], mdwb[4][C2], mpw[4][C2][C2], mpwb[4][C2];
  float w0[C2][3 * GH], w1[GH][3 * GH], r0z[GH][2 * GH], r0h[GH][GH], r1z[GH][2 * GH], r1h[GH][GH], gb[2][4 * GH];   /* gb: update, reset, new; new's part inside the reset */
  float mo[GH][CWM_TOKENS], mob[CWM_TOKENS];
};

/* ---- the files: ONNX is protocol buffers; only the named tables of numbers are wanted from it ---- */

typedef struct { const uint8_t *p, *e; } piece;
static uint64_t varint(piece *s) {
  uint64_t v = 0;
  for (int k = 0; s->p < s->e && k < 64; k += 7) { uint8_t c = *s->p++; v |= (uint64_t)(c & 127) << k; if (c < 128) break; }
  return v;
}
static int field(piece *s, piece *in, uint64_t *v) {         /* the next one's number, 0 = no more; in: what's in it, when it's bytes */
  if (s->p >= s->e) return 0;
  uint64_t t = varint(s);
  *v = 0;
  in->p = in->e = s->p;
  switch (t & 7) {
    case 0: *v = varint(s); break;
    case 1: s->p += 8; break;
    case 5: s->p += 4; break;
    case 2: {
      uint64_t l = varint(s);
      if (l > (uint64_t)(s->e - s->p)) return 0;
      in->p = s->p;
      in->e = s->p += l;
      break;
    }
    default: return 0;
  }
  return (int)(t >> 3);
}
static int bad;
static piece table(piece file, const char *name, size_t bytes) {
  piece g, t, x, none = {NULL, NULL};
  uint64_t v;
  for (int f; (f = field(&file, &g, &v)); ) if (f == 7) for (int k; (k = field(&g, &t, &v)); ) if (k == 5) {
    piece raw = none;
    int it = 0;
    for (int i; (i = field(&t, &x, &v)); ) {
      if (i == 8) it = (size_t)(x.e - x.p) == strlen(name) && !memcmp(x.p, name, strlen(name));
      if (i == 9) raw = x;
    }
    if (it) { if (raw.p && (size_t)(raw.e - raw.p) == bytes) return raw; bad = 1; return none; }
  }
  bad = 1;
  return none;
}
static void get(piece f, const char *name, float *to, int n) {
  piece t = table(f, name, sizeof(float) * (size_t)n);
  if (t.p) memcpy(to, t.p, sizeof(float) * (size_t)n);
}
static void get_turned(piece f, const char *name, float *to, int rows, int cols) {       /* [rows][cols] there, [cols][rows] here */
  piece t = table(f, name, sizeof(float) * (size_t)(rows * cols));
  if (t.p) for (int i = 0; i < rows; i++) for (int j = 0; j < cols; j++) memcpy(&to[j * rows + i], t.p + 4 * (i * cols + j), 4);
}
static void get_int8(piece f, const char *name, const char *scales, float *to, int rows, int cols) {
  float s[24];
  get(f, scales, s, rows);
  piece t = table(f, name, (size_t)(rows * cols));
  if (t.p) for (int i = 0; i < rows * cols; i++) to[i] = (float)(int8_t)t.p[i] * s[i / cols];
}

static void unpack(cw_net *n) {
  piece f = {cw_narrow_a, cw_narrow_b};
  get(f, "frontend_qdq_0_input_scale", &n->in0, 1);
  get(f, "frontend_qdq_1_input_scale", &n->in1, 1);
  get_int8(f, "frontend_qdq_0_weight_int8", "frontend_qdq_0_weight_scale", n->c0[0], 12, 9);
  get_int8(f, "frontend_qdq_1_weight_int8", "frontend_qdq_1_weight_scale", n->c1[0][0], 24, 12 * 9);
  get(f, "val_30", n->g0[0], 12); get(f, "val_32", n->g0[1], 12);
  get(f, "val_60", n->g1[0], 24); get(f, "val_62", n->g1[1], 24);
  get(f, "val_68", n->proj[0], 24 * D); get(f, "input_projection.bias", n->projb, D);
  get(f, "input_norm.weight", n->lnin[0], D); get(f, "input_norm.bias", n->lnin[1], D);
  get(f, "exp", n->turn, D / 2);
  static const char *V[3][5] = {{"val_152", "val_155", "val_160", "val_252", "val_255"}, {"val_261", "val_264", "val_268", "val_357", "val_360"}, {"val_366", "val_369", "val_373", "val_462", "val_465"}};
  for (int i = 0; i < 3; i++) {
    block *b = &n->b[i];
    char s[80];
#define N(w) (snprintf(s, sizeof s, "encoder.%d." w, i), s)
    get(f, N("ffn1.norm.weight"), b->ln1[0], D); get(f, N("ffn1.norm.bias"), b->ln1[1], D);
    get(f, V[i][0], b->f1a[0], D * FF); get(f, N("ffn1.linear1.bias"), b->f1ab, FF);
    get(f, V[i][1], b->f1b[0], D * FF); get(f, N("ffn1.linear2.bias"), b->f1bb, D);
    get(f, N("attn_norm.weight"), b->ln2[0], D); get(f, N("attn_norm.bias"), b->ln2[1], D);
    get(f, V[i][2], b->qkv[0], D * 3 * D); get(f, N("self_attn.in_proj_bias"), b->qkvb, 3 * D);
    get_turned(f, N("self_attn.out_proj.weight"), b->o[0], D, D); get(f, N("self_attn.out_proj.bias"), b->ob, D);
    get(f, N("conv_module.norm.weight"), b->ln3[0], D); get(f, N("conv_module.norm.bias"), b->ln3[1], D);
    get_turned(f, N("conv_module.pointwise_in.weight"), b->pin[0], 2 * D, D); get(f, N("conv_module.pointwise_in.bias"), b->pinb, 2 * D);
    get_turned(f, N("conv_module.depthwise.weight"), b->dw[0], D, DW); get(f, N("conv_module.depthwise.bias"), b->dwb, D);
    get_turned(f, N("conv_module.pointwise_out.weight"), b->pout[0], D, D); get(f, N("conv_module.pointwise_out.bias"), b->poutb, D);
    get(f, N("ffn2.norm.weight"), b->ln4[0], D); get(f, N("ffn2.norm.bias"), b->ln4[1], D);
    get(f, V[i][3], b->f2a[0], D * FF); get(f, N("ffn2.linear1.bias"), b->f2ab, FF);
    get(f, V[i][4], b->f2b[0], D * FF); get(f, N("ffn2.linear2.bias"), b->f2bb, D);
    get(f, N("final_norm.weight"), b->ln5[0], D); get(f, N("final_norm.bias"), b->ln5[1], D);
  }
  get(f, "output_norm.weight", n->lnout[0], D); get(f, "output_norm.bias", n->lnout[1], D);
  get(f, "val_471", n->cls[0], D * CWN_CLASSES); get(f, "classifier.bias", n->clsb, CWN_CLASSES);

  f = (piece){cw_modern_a, cw_modern_b};
  float *t = malloc(sizeof(float) * 3 * GH * GH);
  if (!t) { bad = 1; return; }
  get(f, "conv1.weight", t, C1 * CWM_FEATS * 5);              /* [out][in][k] there, [k][in][out] here */
  for (int o = 0; o < C1; o++) for (int i = 0; i < CWM_FEATS; i++) for (int k = 0; k < 5; k++) n->m1[k][i][o] = t[(o * CWM_FEATS + i) * 5 + k];
  get(f, "conv2.weight", t, C2 * C1 * 5);
  for (int o = 0; o < C2; o++) for (int i = 0; i < C1; i++) for (int k = 0; k < 5; k++) n->m2[k][i][o] = t[(o * C1 + i) * 5 + k];
  get(f, "conv1.bias", n->m1b, C1); get(f, "conv2.bias", n->m2b, C2);
  static const char *P[4][2] = {{"onnx::Conv_264", "onnx::Conv_265"}, {"onnx::Conv_267", "onnx::Conv_268"}, {"onnx::Conv_270", "onnx::Conv_271"}, {"onnx::Conv_273", "onnx::Conv_274"}};
  for (int i = 0; i < 4; i++) {
    char s[80];
    snprintf(s, sizeof s, "blocks.%d.dw.weight", i); get_turned(f, s, n->mdw[i][0], C2, 7);
    snprintf(s, sizeof s, "blocks.%d.dw.bias", i); get(f, s, n->mdwb[i], C2);
    get_turned(f, P[i][0], n->mpw[i][0], C2, C2); get(f, P[i][1], n->mpwb[i], C2);
  }
  get_turned(f, "onnx::GRU_308", n->w0[0], 3 * GH, C2); get_turned(f, "onnx::GRU_328", n->w1[0], 3 * GH, GH);
  static const char *R[2][2] = {{"onnx::GRU_309", "onnx::GRU_310"}, {"onnx::GRU_329", "onnx::GRU_330"}};
  for (int l = 0; l < 2; l++) {
    get(f, R[l][0], t, 3 * GH * GH);
    for (int o = 0; o < 3 * GH; o++) for (int i = 0; i < GH; i++) {
      float v = t[o * GH + i];
      if (o < 2 * GH) (l ? n->r1z : n->r0z)[i][o] = v; else (l ? n->r1h : n->r0h)[i][o - 2 * GH] = v;
    }
    get(f, R[l][1], t, 6 * GH);
    for (int o = 0; o < 4 * GH; o++) n->gb[l][o] = o < 2 * GH ? t[o] + t[3 * GH + o] : o < 3 * GH ? t[o] : t[2 * GH + o];
  }
  free(t);
  get(f, "onnx::MatMul_331", n->mo[0], GH * CWM_TOKENS); get(f, "out.bias", n->mob, CWM_TOKENS);
}
static cw_net *net;
static pthread_once_t once = PTHREAD_ONCE_INIT;
static void load(void) {
  cw_net *n = calloc(1, sizeof *n);
  if (!n) return;
  unpack(n);
  if (bad) free(n); else net = n;
}
const cw_net *cw_net_get(void) { pthread_once(&once, load); return net; }

/* ---- sums ---- */

/* out += in x w, w [n][m] */
static inline void add_mul(const float *restrict in, const float *restrict w, float *restrict out, int n, int m) {
  int i = 0;
  for (; i + 4 <= n; i += 4) {
    float a = in[i], b = in[i + 1], c = in[i + 2], d = in[i + 3];
    const float *restrict r = w + i * m;
    if (a == 0 && b == 0 && c == 0 && d == 0) continue;       /* after a ReLU */
    for (int j = 0; j < m; j++) out[j] += a * r[j] + b * r[j + m] + c * r[j + 2 * m] + d * r[j + 3 * m];
  }
  for (; i < n; i++) for (int j = 0; j < m; j++) out[j] += in[i] * w[i * m + j];
}
static void linear(const float *in, const float *w, const float *bias, float *out, int rows, int n, int m) {
  for (int t = 0; t < rows; t++) { memcpy(out + t * m, bias, sizeof(float) * (size_t)m); add_mul(in + t * n, w, out + t * m, n, m); }
}
/* e^x, to 2e-7 or so; a loop the compiler turns into vectors */
static inline float ex(float x) {
  x = x < -87.0f ? -87.0f : x > 88.0f ? 88.0f : x;
  float k = x * 1.44269504f + 12582912.0f, r = k - 12582912.0f;             /* rounded: the integer is in k's low bits */
  union { float f; int32_t i; } u = {.f = k}, v;
  v.i = (int32_t)((uint32_t)(u.i - 0x4B400000 + 127) << 23);
  r = x - r * 0.693145752f - r * 1.42860677e-6f;
  return v.f * (1 + r * (1 + r * (0.5f + r * (0.166666493f + r * (0.0416664853f + r * (0.00833315011f + r * 0.00139304355f))))));
}
static inline float sigmoid(float x) { return 1 / (1 + ex(-x)); }
static void swish(float *x, int n) { for (int i = 0; i < n; i++) x[i] *= sigmoid(x[i]); }
static void norm(const float *in, const float w[2][D], float *out, int rows) {
  for (int t = 0; t < rows; t++, in += D, out += D) {
    float m = 0, v = 0;
    for (int i = 0; i < D; i++) m += in[i];
    m /= D;
    for (int i = 0; i < D; i++) v += (in[i] - m) * (in[i] - m);
    v = 1 / sqrtf(v / D + 1e-5f);
    for (int i = 0; i < D; i++) out[i] = (in[i] - m) * v * w[0][i] + w[1][i];
  }
}

/* ---- narrow: a Conformer ---- */

typedef struct {
  float a[12 * (ROWS + 2) * 2], b[24 * ROWS], x[ROWS][D], t[ROWS][D], h[ROWS * 3 * D], g[ROWS + DW][D], k[HD][ROWS], s[ROWS];
} work;

static float quant(float x, float s) { float q = nearbyintf(x / s); return (q < 0 ? 0 : q > 255 ? 255 : q) * s; }
static void groups(float *x, int ch, int per, int n, const float *scale, const float *shift) {
  for (int g = 0; g < ch / per; g++) {
    float *p = x + g * per * n;
    double m = 0, v = 0;
    for (int i = 0; i < per * n; i++) m += p[i];
    m /= per * n;
    for (int i = 0; i < per * n; i++) v += (p[i] - m) * (p[i] - m);
    float k = (float)(1 / sqrt(v / (per * n) + 1e-5));
    for (int c = 0; c < per; c++) for (int i = 0; i < n; i++) {
      float y = (p[c * n + i] - (float)m) * k * scale[g * per + c] + shift[g * per + c];
      p[c * n + i] = y > 0 ? y : 0;
    }
  }
}

static void feed_forward(work *w, int R, const float ln[2][D], const float *a, const float *ab, const float *b, const float *bb) {
  norm(w->x[0], ln, w->t[0], R);
  linear(w->t[0], a, ab, w->h, R, D, FF);
  swish(w->h, R * FF);
  linear(w->h, b, bb, w->t[0], R, FF, D);
  for (int t = 0; t < R; t++) for (int i = 0; i < D; i++) w->x[t][i] += 0.5f * w->t[t][i];
}
static void attention(work *w, int R, const block *b) {
  norm(w->x[0], b->ln2, w->t[0], R);
  linear(w->t[0], b->qkv[0], b->qkvb, w->h, R, D, 3 * D);
  memset(w->t, 0, sizeof(float) * (size_t)(R * D));
  for (int h = 0; h < HEADS; h++) {
    for (int t = 0; t < R; t++) for (int i = 0; i < HD; i++) w->k[i][t] = 0.25f * w->h[t * 3 * D + D + h * HD + i];
    for (int t = 0; t < R; t++) {
      const float *q = &w->h[t * 3 * D + h * HD];
      float *restrict s = w->s, top = -1e30f, sum = 0;
      for (int u = 0; u < R; u++) s[u] = 0;
      for (int i = 0; i < HD; i += 4) for (int u = 0; u < R; u++) s[u] += q[i] * w->k[i][u] + q[i + 1] * w->k[i + 1][u] + q[i + 2] * w->k[i + 2][u] + q[i + 3] * w->k[i + 3][u];
      for (int u = 0; u < R; u++) top = s[u] > top ? s[u] : top;
      for (int u = 0; u < R; u++) s[u] = ex(s[u] - top);
      for (int u = 0; u < R; u++) sum += s[u];
      sum = 1 / sum;
      float *o = &w->t[t][h * HD];
      for (int u = 0; u < R; u++) { float p = s[u] * sum; if (p > 1e-9f) for (int i = 0; i < HD; i++) o[i] += p * w->h[u * 3 * D + 2 * D + h * HD + i]; }
    }
  }
  for (int t = 0; t < R; t++) { for (int i = 0; i < D; i++) w->x[t][i] += b->ob[i]; add_mul(w->t[t], b->o[0], w->x[t], D, D); }
}
static void convolution(work *w, int R, const block *b) {
  norm(w->x[0], b->ln3, w->t[0], R);
  linear(w->t[0], b->pin[0], b->pinb, w->h, R, D, 2 * D);
  memset(w->g, 0, sizeof(float) * D * (DW / 2));
  memset(w->g[DW / 2 + R], 0, sizeof(float) * D * (DW / 2));
  for (int t = 0; t < R; t++) { const float *p = w->h + t * 2 * D; for (int i = 0; i < D; i++) w->g[DW / 2 + t][i] = p[i] * sigmoid(p[D + i]); }
  for (int t = 0; t < R; t++) {
    float *o = w->t[t];
    memcpy(o, b->dwb, sizeof(float) * D);
    for (int k = 0; k < DW; k++) for (int i = 0; i < D; i++) o[i] += w->g[t + k][i] * b->dw[k][i];
  }
  swish(w->t[0], R * D);
  for (int t = 0; t < R; t++) { for (int i = 0; i < D; i++) w->x[t][i] += b->poutb[i]; add_mul(w->t[t], b->pout[0], w->x[t], D, D); }
}

int cwn_run(const cw_net *n, const float (*in)[3], int F, float (*out)[CWN_CLASSES]) {
  static _Thread_local work *w;
  if (!w && !(w = malloc(sizeof *w))) return 0;               /* this thread's, kept */
  if (F > CWN_FRAMES) F = CWN_FRAMES;
  int R = (F + 1) / 2;
  if (R < 1) return 0;
  /* two small convolutions over time and the 3 bins, their input in 256 steps as in the file */
  float *a = w->a;
  for (int c = 0; c < 12; c++) for (int t = 0; t < R; t++) for (int f = 0; f < 2; f++) {
    float v = 0;
    for (int i = 0; i < 3; i++) for (int j = 0; j < 3; j++) {
      int y = 2 * t + i - 1, x = 2 * f + j - 1;
      if (y >= 0 && y < F && x >= 0 && x < 3) v += n->c0[c][i * 3 + j] * quant(in[y][x], n->in0);
    }
    a[(c * R + t) * 2 + f] = v;
  }
  groups(a, 12, 2, R * 2, n->g0[0], n->g0[1]);
  for (int i = 0; i < 12 * R * 2; i++) a[i] = quant(a[i], n->in1);
  float *b = w->b;
  for (int c = 0; c < 24; c++) for (int t = 0; t < R; t++) {
    float v = 0;
    for (int s = 0; s < 12; s++) for (int i = 0; i < 3; i++) {
      int y = t + i - 1;
      if (y < 0 || y >= R) continue;
      const float *k = &n->c1[c][s][i * 3], *p = &a[(s * R + y) * 2];
      v += k[1] * p[0] + k[2] * p[1];
    }
    b[c * R + t] = v;
  }
  groups(b, 24, 3, R, n->g1[0], n->g1[1]);
  for (int t = 0; t < R; t++) {
    float v[24];
    for (int c = 0; c < 24; c++) v[c] = b[c * R + t];
    linear(v, n->proj[0], n->projb, w->t[t], 1, 24, D);
  }
  norm(w->t[0], n->lnin, w->x[0], R);
  for (int t = 0; t < R; t++) for (int i = 0; i < D / 2; i++) { w->x[t][2 * i] += sinf(t * n->turn[i]); w->x[t][2 * i + 1] += cosf(t * n->turn[i]); }
  for (int k = 0; k < 3; k++) {
    const block *l = &n->b[k];
    feed_forward(w, R, l->ln1, l->f1a[0], l->f1ab, l->f1b[0], l->f1bb);
    attention(w, R, l);
    convolution(w, R, l);
    feed_forward(w, R, l->ln4, l->f2a[0], l->f2ab, l->f2b[0], l->f2bb);
    norm(w->x[0], l->ln5, w->t[0], R);
    memcpy(w->x, w->t, sizeof(float) * (size_t)(R * D));
  }
  norm(w->x[0], n->lnout, w->t[0], R);
  linear(w->t[0], n->cls[0], n->clsb, out[0], R, D, CWN_CLASSES);
  for (int t = 0; t < R; t++) {
    float *o = out[t], top = o[0], sum = 0;
    for (int i = 1; i < CWN_CLASSES; i++) top = o[i] > top ? o[i] : top;
    for (int i = 0; i < CWN_CLASSES; i++) sum += ex(o[i] - top);
    sum = logf(sum) + top;
    for (int i = 0; i < CWN_CLASSES; i++) o[i] -= sum;
  }
  return R;
}

/* ---- modern: convolutions, then two GRU layers; it runs along with the sound ---- */

struct cwm_state {
  const cw_net *n;
  float in[5][CWM_FEATS], a[5][C1], b[4][7][C2], h[2][GH];
  int in_n, a_n, b_n[4];
};
cwm_state *cwm_new(const cw_net *n) {
  cwm_state *s = n ? calloc(1, sizeof *s) : NULL;
  if (s) s->n = n;
  return s;
}
void cwm_reset(cwm_state *s) { const cw_net *n = s->n; memset(s, 0, sizeof *s); s->n = n; }

/* the rows a layer still needs: one more; 1: there are k of them */
static int more(float *to, int *n, const float *row, int width, int k) {
  if (*n == k) { memmove(to, to + width, sizeof(float) * (size_t)(width * (k - 1))); (*n)--; }
  memcpy(to + *n * width, row, sizeof(float) * (size_t)width);
  return ++*n == k;
}
static void skip(float *to, int *n, int width, int rows) { *n -= rows; memmove(to, to + rows * width, sizeof(float) * (size_t)(width * *n)); }

static void gru(const float *in, int m, const float *w, const float *rz, const float *rh, const float *bias, float *h) {
  float g[3 * GH], u[GH];
  memcpy(g, bias, sizeof g);
  add_mul(in, w, g, m, 3 * GH);
  add_mul(h, rz, g, GH, 2 * GH);
  for (int i = 0; i < 2 * GH; i++) g[i] = sigmoid(g[i]);
  float c[GH];
  memcpy(c, bias + 3 * GH, sizeof c);
  add_mul(h, rh, c, GH, GH);
  for (int i = 0; i < GH; i++) { float v = g[2 * GH + i] + g[GH + i] * c[i], e = ex(-2 * (v < -20 ? -20 : v)); u[i] = (1 - e) / (1 + e); }
  for (int i = 0; i < GH; i++) h[i] = g[i] * h[i] + (1 - g[i]) * u[i];
}

int cwm_push(cwm_state *s, const float in[CWM_FEATS], float out[CWM_TOKENS]) {
  const cw_net *n = s->n;
  if (!more(s->in[0], &s->in_n, in, CWM_FEATS, 5)) return 0;
  float a[C1];
  memcpy(a, n->m1b, sizeof a);
  for (int k = 0; k < 5; k++) add_mul(s->in[k], n->m1[k][0], a, CWM_FEATS, C1);
  for (int i = 0; i < C1; i++) a[i] = a[i] > 0 ? a[i] : 0;
  skip(s->in[0], &s->in_n, CWM_FEATS, 2);
  if (!more(s->a[0], &s->a_n, a, C1, 5)) return 0;
  float x[C2], y[C2];
  memcpy(x, n->m2b, sizeof x);
  for (int k = 0; k < 5; k++) add_mul(s->a[k], n->m2[k][0], x, C1, C2);
  for (int i = 0; i < C2; i++) x[i] = x[i] > 0 ? x[i] : 0;
  skip(s->a[0], &s->a_n, C1, 2);
  for (int l = 0; l < 4; l++) {
    if (!more(s->b[l][0], &s->b_n[l], x, C2, 7)) return 0;
    memcpy(y, n->mdwb[l], sizeof y);
    for (int k = 0; k < 7; k++) for (int i = 0; i < C2; i++) y[i] += s->b[l][k][i] * n->mdw[l][k][i];
    for (int i = 0; i < C2; i++) x[i] = n->mpwb[l][i] + s->b[l][3][i];
    add_mul(y, n->mpw[l][0], x, C2, C2);
    for (int i = 0; i < C2; i++) x[i] = x[i] > 0 ? x[i] : 0;
  }
  gru(x, C2, n->w0[0], n->r0z[0], n->r0h[0], n->gb[0], s->h[0]);
  gru(s->h[0], GH, n->w1[0], n->r1z[0], n->r1h[0], n->gb[1], s->h[1]);
  memcpy(out, n->mob, sizeof(float) * CWM_TOKENS);
  add_mul(s->h[1], n->mo[0], out, GH, CWM_TOKENS);
  return 1;
}
