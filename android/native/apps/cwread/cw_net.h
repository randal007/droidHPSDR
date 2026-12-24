/*
 * cw_net.h — the CW reader's two neural networks, run in plain C (cw_net.c): e04's DeepCW "narrow" and SP9EPS's Modern CW Decoder v7
 * (third_party/deepcw-engine, third_party/modern-cw-decoder; the files are built in as they came). GPL v3 or later.
 */
#pragma once
#ifdef __cplusplus
extern "C" {
#endif

#define CWN_FRAMES 801          /* the narrow one's longest piece: 12 s */
#define CWN_CLASSES 42          /* "," "." "/" 0-9 "?" A-Z space, blank */
#define CWM_FEATS 23
#define CWM_TOKENS 49           /* blank, space, A-Z 0-9 / ? . , = + - <SK> <KN> <AS> <ERR> */

typedef struct cw_net cw_net;
typedef struct cwm_state cwm_state;

const cw_net *cw_net_get(void);             /* any thread; the first call unpacks them; NULL: they're not what's expected */

/* a piece of spectrogram, 3 bins every 15 ms, already ln(1 + size / noise): (frames + 1) / 2 rows of ln P, one every 30 ms; returns the rows */
int cwn_run(const cw_net *n, const float (*in)[3], int frames, float (*out)[CWN_CLASSES]);

/* a frame every 4 ms; 1: a row came out (every 4th; the first belongs to frame 54, when 109 have gone in), its scores before the softmax */
cwm_state *cwm_new(const cw_net *n);
void cwm_reset(cwm_state *s);
int cwm_push(cwm_state *s, const float in[CWM_FEATS], float out[CWM_TOKENS]);
#ifdef __cplusplus
}
#endif
