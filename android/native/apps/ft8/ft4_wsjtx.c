/*
 * ft4_wsjtx.c — see ft4_wsjtx.h. Each function names the Fortran routine it ports and keeps its variable names; the
 * porting rules are ft8_wsjtx.c's (its top). Checked against WSJT-X's own jt9 on 240 slots
 * off the air (2026-12-23): the same 1529 messages.
 *
 * The FT8 port is compiled inside this file, not beside it: the decoder for the code both modes use, the unpacking and
 * the FFTs are static in there, and that file stays as it came.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include "ft8_wsjtx.c"

#include "ft4_wsjtx.h"
#include "ft8/constants.h"

/* ft4_params.f90 */
#define F4_ND 87
#define F4_NN 103
#define F4_NSPS 576
#define F4_NFFT1 2304
#define F4_NH1 (F4_NFFT1 / 2)
#define F4_NHSYM ((FT4_NMAX - F4_NFFT1) / F4_NSPS)
#define F4_NDOWN 18
#define F4_NSS (F4_NSPS / F4_NDOWN)      /* 32 samples a symbol */
#define F4_NDMAX (FT4_NMAX / F4_NDOWN)   /* 4032 */
#define F4_MAXCAND 100
#define F4_NFRAME ((F4_NN + 2) * F4_NSPS)

static const int f4_icos[4][4] = { {0,1,3,2}, {1,0,2,3}, {2,3,1,0}, {3,2,0,1} };
static const int8_t f4_rvec[77] = {0,1,0,0,1,0,1,0,0,1,0,1,1,1,1,0,1,0,0,0,1,0,0,1,1,0,1,1,0,
  1,0,0,1,0,1,1,0,0,0,0,1,0,0,0,1,0,1,0,0,1,1,1,1,0,0,1,0,1,0,1,0,1,0,1,1,0,1,1,1,1,1,0,0,0,1,0,1};

/* The FFT plans: FT8's cache is just big enough for FT8's own */
static void *f4_plan(int which)
{
    static void *p[5];
    if (!p[which]) {
        switch (which) {
        case 0: p[0] = kiss_fftr_alloc(F4_NFFT1, 0, NULL, NULL); break;
        case 1: p[1] = kiss_fftr_alloc(FT4_NMAX, 0, NULL, NULL); break;
        case 2: p[2] = kiss_fft_alloc(F4_NDMAX, 1, NULL, NULL); break;
        case 3: p[3] = kiss_fft_alloc(FT4_NMAX, 0, NULL, NULL); break;
        case 4: p[4] = kiss_fft_alloc(FT4_NMAX, 1, NULL, NULL); break;
        }
        if (!p[which]) abort();
    }
    return p[which];
}
static void f4_r2c(int which, const float *in, cf *out) { kiss_fftr(f4_plan(which), in, (kiss_fft_cpx *)out); }
static void f4_c2c(int which, cf *c, cf *work, int n)
{
    kiss_fft(f4_plan(which), (kiss_fft_cpx *)c, (kiss_fft_cpx *)work);
    memcpy(c, work, sizeof(cf) * (size_t)n);
}

/* ---------------------------------------------------------- ft4_baseline.f90: s, sbase [1..NH1], nfa and nfb in bins */
static void ft4_baseline(float *s, int lowest, int nfa, int nfb, float *sbase)
{
    static double x[1001], y[1001];
    const int nseg = 10, npct = 10;
    const float df = 12000.0f / F4_NFFT1;
    double a[5];
    int ia = nint(lowest / df); if (nfa > ia) ia = nfa;
    int ib = nfb < F4_NH1 ? nfb : F4_NH1;
    for (int i = ia; i <= ib; i++) s[i] = 10.0f * log10f(s[i]);
    int nlen = (ib - ia + 1) / nseg, i0 = (ib - ia + 1) / 2, k = 0;
    for (int n = 1; n <= nseg; n++) {
        int ja = ia + (n - 1) * nlen, jb = ja + nlen - 1;
        float base = pctile(&s[ja], nlen, npct);
        for (int i = ja; i <= jb; i++)
            if (s[i] <= base) {
                if (k < 1000) k++;
                x[k] = i - i0;
                y[k] = s[i];
            }
    }
    polyfit(&x[1], &y[1], k, 5, a);
    for (int i = ia; i <= ib; i++) {
        double t = i - i0;
        sbase[i] = powf(10.0f, (float)(a[0] + t * (a[1] + t * (a[2] + t * (a[3] + t * a[4]))) + 0.65) / 10.0f);
    }
}

/* -------------------------------------------------------- getcandidates4.f90: [0] the frequency, [1] how strong.
 * lowest: WSJT-X's 200 Hz; half of that for FT2, whose audio is read at half its frequency */
static int getcandidates4(const float *dd, float fa, float fb, float syncmin, int nfqso, int lowest, float candidate[][2])
{
    static float window[F4_NFFT1], x[F4_NFFT1], savg[F4_NH1 + 1], savsm[F4_NH1 + 1], sbase[F4_NH1 + 1];
    static cf cx[F4_NH1 + 1];
    static int first = 1;
    float ct[F4_MAXCAND][2];
    if (first) {                                             /* nuttal_window.f90 */
        const float pi = 4.0f * atanf(1.0f);
        for (int i = 0; i < F4_NFFT1; i++)
            window[i] = 0.3635819f - 0.4891775f * cosf(2 * pi * i / F4_NFFT1) + 0.1365995f * cosf(4 * pi * i / F4_NFFT1) -
                        0.0106411f * cosf(6 * pi * i / F4_NFFT1);
        first = 0;
    }
    const float df = 12000.0f / F4_NFFT1, fac = 1.0f / 300.0f;
    memset(savg, 0, sizeof savg);
    memset(savsm, 0, sizeof savsm);
    memset(sbase, 0, sizeof sbase);
    for (int j = 0; j < F4_NHSYM; j++) {
        int ia = j * F4_NSPS;
        if (ia + F4_NFFT1 > FT4_NMAX) break;
        for (int i = 0; i < F4_NFFT1; i++) x[i] = fac * dd[ia + i] * window[i];
        f4_r2c(0, x, cx);
        for (int i = 1; i <= F4_NH1; i++) savg[i] += crealf(cx[i]) * crealf(cx[i]) + cimagf(cx[i]) * cimagf(cx[i]);
    }
    for (int i = 1; i <= F4_NH1; i++) savg[i] /= F4_NHSYM;
    for (int i = 8; i <= F4_NH1 - 7; i++) {
        float s = 0;
        for (int q = -7; q <= 7; q++) s += savg[i + q];
        savsm[i] = s / 15.0f;
    }
    int nfa = (int)(fa / df), nfb = (int)(fb / df);
    if (nfa < nint(lowest / df)) nfa = nint(lowest / df);
    if (nfb > nint(4910.0f / df)) nfb = nint(4910.0f / df);
    if (nfb - nfa < 100) return 0;                           /* droidHPSDR: under 500 Hz there's no baseline to fit */
    ft4_baseline(savg, lowest, nfa, nfb, sbase);
    for (int i = nfa; i <= nfb; i++) if (!(sbase[i] > 0)) return 0;
    for (int i = nfa; i <= nfb; i++) savsm[i] /= sbase[i];
    const float f_offset = -1.5f * 12000.0f / F4_NSPS;
    int ncand = 0;
    for (int i = nfa + 1; i <= nfb - 1; i++) {
        if (!(savsm[i] >= savsm[i - 1] && savsm[i] >= savsm[i + 1] && savsm[i] >= syncmin)) continue;
        float den = savsm[i - 1] - 2 * savsm[i] + savsm[i + 1], del = 0;
        if (den != 0.0f) del = 0.5f * (savsm[i - 1] - savsm[i + 1]) / den;
        float fpeak = (i + del) * df + f_offset;
        if (fpeak < lowest || fpeak > 4910.0f) continue;
        ct[ncand][0] = fpeak;
        ct[ncand][1] = savsm[i] - 0.25f * (savsm[i - 1] - savsm[i + 1]) * del;
        if (++ncand == F4_MAXCAND) break;
    }
    int n = 0;                                               /* those at the RX frequency first */
    for (int pass = 0; pass < 2; pass++)
        for (int i = 0; i < ncand; i++)
            if ((fabsf(ct[i][0] - nfqso) <= 20.0f) == (pass == 0)) { candidate[n][0] = ct[i][0]; candidate[n++][1] = ct[i][1]; }
    return ncand;
}

/* ------------------------------------------------------- ft4_downsample.f90: to 666.67 samples/s around f0 */
static void ft4_downsample(const float *dd, int newdata, float f0, cf *c)
{
    static float window[F4_NDMAX];
    static cf cx[FT4_NMAX / 2 + 1], c1[F4_NDMAX];
    static int first = 1;
    const float df = 12000.0f / FT4_NMAX, baud = 12000.0f / F4_NSPS;
    if (first) {
        static float w[F4_NDMAX];
        const float pi = 4.0f * atanf(1.0f);
        int iwt = (int)(0.5f * baud / df), iwf = (int)(4 * baud / df), iws = (int)(baud / df);
        memset(w, 0, sizeof w);
        for (int i = 0; i < iwt; i++) {
            w[i] = 0.5f * (1 + cosf(pi * (iwt - 1 - i) / iwt));
            w[iwt + iwf + i] = 0.5f * (1 + cosf(pi * i / iwt));
        }
        for (int i = iwt; i < iwt + iwf; i++) w[i] = 1.0f;
        for (int i = 0; i < F4_NDMAX; i++) window[i] = w[(i + iws) % F4_NDMAX];   /* cshift(window,iws) */
        first = 0;
    }
    if (newdata) f4_r2c(1, dd, cx);
    int i0 = nint(f0 / df);
    memset(c1, 0, sizeof c1);
    if (i0 >= 0 && i0 <= FT4_NMAX / 2) c1[0] = cx[i0];
    for (int i = 1; i <= F4_NDMAX / 2; i++) {
        if (i0 + i >= 0 && i0 + i <= FT4_NMAX / 2) c1[i] = cx[i0 + i];
        if (i0 - i >= 0 && i0 - i <= FT4_NMAX / 2) c1[F4_NDMAX - i] = cx[i0 - i];
    }
    for (int i = 0; i < F4_NDMAX; i++) c1[i] *= window[i] / F4_NDMAX;
    kiss_fft(f4_plan(2), (kiss_fft_cpx *)c1, (kiss_fft_cpx *)c);
}

/* ------------------------------------------------------------- sync4d.f90, itwk = 1: the sync's power at i0 */
static float sync4d(const cf *cd0, int i0, const cf *ctwk)
{
    static cf cs[4][2 * F4_NSS];
    static int first = 1;
    const float fac = 1.0f / (2.0f * F4_NSS);
    enum { NP = F4_NDMAX };
    if (first) {
        const float twopi = 8.0f * atanf(1.0f);
        for (int a = 0; a < 4; a++) {
            float phi = 0;
            int k = 0;
            for (int i = 0; i < 4; i++)
                for (int j = 0; j < F4_NSS / 2; j++) {
                    cs[a][k++] = cosf(phi) + I * sinf(phi);
                    phi = fmodf(phi + 2 * twopi * f4_icos[a][i] / (float)F4_NSS, twopi);
                }
        }
        first = 0;
    }
    float sync = 0;
    for (int a = 0; a < 4; a++) {
        int i1 = i0 + 33 * a * F4_NSS;
        float re = 0, im = 0;
        /* every second sample, 4 symbols: whole if it's in the slot; the first and the last sync also in part */
        int from = 0, to = 2 * F4_NSS, at = i1;
        if (i1 < 0) {
            int npts = (i1 + 4 * F4_NSS - 1) / 2;
            if (a != 0 || npts <= 16) continue;
            from = 2 * F4_NSS - npts - 1;
            at = -2 * from;
        } else if (i1 + 4 * F4_NSS - 1 > NP - 1) {
            int npts = (NP - i1) / 2;
            if (a != 3 || npts <= 16) continue;
            to = npts;
        }
        for (int k = from; k < to; k++) {
            cf t = cs[a][k] * ctwk[k], d = cd0[at + 2 * k];
            re += crealf(d) * crealf(t) + cimagf(d) * cimagf(t);
            im += cimagf(d) * crealf(t) - crealf(d) * cimagf(t);
        }
        sync += sqrtf(re * fac * re * fac + im * fac * im * fac);
    }
    return sync;
}

/* ------------------------------------------------------- get_ft4_bitmetrics.f90; 0 = bad sync */
static int get_ft4_bitmetrics(const cf *cd, float bm[3][2 * F4_NN])
{
    static const int gray[4] = {0, 1, 3, 2};
    static cf cs[F4_NN][4];
    int nsync = 0;
    for (int k = 0; k < F4_NN; k++) {
        cf c[F4_NSS];
        memcpy(c, cd + k * F4_NSS, sizeof c);
        c2c(c, F4_NSS, -1);
        memcpy(cs[k], c, sizeof cs[k]);
    }
    for (int a = 0; a < 4; a++)
        for (int k = 0; k < 4; k++) {
            const cf *c = cs[33 * a + k];
            int ip = 0;
            float m = cabsf(c[0]);
            for (int t = 1; t < 4; t++) { float v = cabsf(c[t]); if (v > m) { m = v; ip = t; } }
            nsync += ip == f4_icos[a][k];
        }
    if (nsync < 8) return 0;
    for (int nseq = 0; nseq < 3; nseq++) {                   /* 1, 2 and 4 symbols together */
        const int nsym = 1 << nseq, nt = 1 << (2 * nsym), ibmax = 2 * nsym - 1;
        for (int ks = 0; ks + nsym <= F4_NN; ks += nsym) {
            float s2[256], one[8], zero[8];
            if (nsym == 1) for (int i = 0; i < 4; i++) s2[i] = cabsf(cs[ks][gray[i]]);
            else {
                cf two[2][16];
                for (int h = 0; h < nsym / 2; h++)
                    for (int i = 0; i < 16; i++) two[h][i] = cs[ks + 2 * h][gray[i >> 2]] + cs[ks + 2 * h + 1][gray[i & 3]];
                if (nsym == 2) for (int i = 0; i < 16; i++) s2[i] = cabsf(two[0][i]);
                else for (int i = 0; i < 256; i++) {
                    cf z = two[0][i >> 4] + two[1][i & 15];
                    s2[i] = crealf(z) * crealf(z) + cimagf(z) * cimagf(z);   /* the root after the maximum: 206 instead of 25000 */
                }
            }
            for (int b = 0; b <= ibmax; b++) one[b] = zero[b] = 0;
            for (int i = 0; i < nt; i++)
                for (int b = 0; b <= ibmax; b++) {
                    float *m = (i >> b) & 1 ? &one[b] : &zero[b];
                    if (s2[i] > *m) *m = s2[i];
                }
            for (int ib = 0; ib <= ibmax; ib++) {
                float o = one[ibmax - ib], z = zero[ibmax - ib];
                bm[nseq][2 * ks + ib] = nsym == 4 ? sqrtf(o) - sqrtf(z) : o - z;
            }
        }
    }
    for (int i = 204; i < 206; i++) bm[1][i] = bm[2][i] = bm[0][i];
    for (int i = 200; i < 204; i++) bm[2][i] = bm[1][i];
    for (int q = 0; q < 3; q++) normalizebmet(bm[q], 2 * F4_NN);
    return 1;
}

/* -------------------------------------- subtractft4.f90 and gen_ft4wave.f90 (icmplx = 1), itone[103] */
#define F4_NFILT 1400
static void subtractft4(float *dd, const int *itone, float f0, float dt)
{
    static cf cref[F4_NFRAME], cfilt[FT4_NMAX], cw[FT4_NMAX], work[FT4_NMAX];
    static float pulse[3 * F4_NSPS], dphi[(F4_NN + 2) * F4_NSPS];
    static int first = 1;
    const float twopi = 8.0f * atanf(1.0f);
    if (first) {
        float window[F4_NFILT + 1], sum = 0;
        for (int i = 1; i <= 3 * F4_NSPS; i++) pulse[i - 1] = gfsk_pulse(1.0f, (i - 1.5f * F4_NSPS) / (float)F4_NSPS);
        for (int j = -F4_NFILT / 2; j <= F4_NFILT / 2; j++) {
            float c = cosf(twopi / 2 * j / F4_NFILT);
            sum += window[j + F4_NFILT / 2] = c * c;
        }
        memset(work, 0, sizeof work);
        for (int i = 0; i <= F4_NFILT; i++) work[i] = window[i] / sum;
        for (int i = 0; i < FT4_NMAX; i++) cw[i] = work[(i + F4_NFILT / 2 + 1) % FT4_NMAX];
        f4_c2c(3, cw, work, FT4_NMAX);
        for (int i = 0; i < FT4_NMAX; i++) cw[i] *= 1.0f / FT4_NMAX;
        first = 0;
    }
    memset(dphi, 0, sizeof dphi);
    for (int j = 0; j < F4_NN; j++)
        for (int q = 0; q < 3 * F4_NSPS; q++) dphi[j * F4_NSPS + q] += twopi / F4_NSPS * pulse[q] * itone[j];
    float phi = 0;
    for (int j = 0; j < F4_NFRAME; j++) {
        cref[j] = cosf(phi) + I * sinf(phi);
        phi = fmodf(phi + dphi[j] + twopi * f0 / 12000.0f, twopi);
    }
    for (int i = 0; i < F4_NSPS; i++) {
        float c = cosf(twopi * i / (2.0f * F4_NSPS));
        cref[i] *= (1.0f - c) / 2.0f;
        cref[(F4_NN + 1) * F4_NSPS + i] *= (1.0f + c) / 2.0f;
    }
    const int nstart = (int)(dt * 12000 + 1 - F4_NSPS);
    memset(cfilt, 0, sizeof cfilt);
    for (int i = 0; i < F4_NFRAME; i++) {
        int id = nstart - 1 + i;                             /* 0-based */
        if (id >= 0 && id < FT4_NMAX) cfilt[i] = dd[id] * conjf(cref[i]);
    }
    f4_c2c(3, cfilt, work, FT4_NMAX);
    for (int i = 0; i < FT4_NMAX; i++) cfilt[i] *= cw[i];
    f4_c2c(4, cfilt, work, FT4_NMAX);
    for (int i = 0; i < F4_NFRAME; i++) {
        int j = nstart - 1 + i;
        if (j >= 0 && j < FT4_NMAX) dd[j] -= 2 * crealf(cfilt[i] * cref[i]);
    }
}

/* -------------------------------------------------- what's known beforehand: ft4_decode.f90's apbits */
static void ft4apset(const wsx_params_t *p, int *apbits)
{
    memset(apbits, 0, sizeof(int) * 174);
    apbits[0] = apbits[29] = 99;
    if (strlen(p->mycall) < 3) return;
    int nohis = strlen(p->hiscall) < 3;
    const char *his = nohis ? p->mycall : p->hiscall;
    char msg[64], chk[64];
    int8_t b[77], m91[91], m96[96] = {0}, cw[174];
    ftx_message_t m;
    ftx_message_offsets_t off;
    snprintf(msg, sizeof msg, "%s %s RR73", p->mycall, his);
    if (ftx_message_encode(&m, NULL, msg) != FTX_MESSAGE_RC_OK || ftx_message_get_i3(&m) != 1) return;
    if (ftx_message_decode(&m, NULL, chk, &off) != FTX_MESSAGE_RC_OK || strcmp(chk, msg)) return;
    for (int i = 0; i < 77; i++) b[i] = (int8_t)(((m.payload[i / 8] >> (7 - i % 8)) & 1) ^ f4_rvec[i]);
    memcpy(m96, b, 77);
    int crc = get_crc14(m96, 96);
    memcpy(m91, b, 77);
    for (int i = 0; i < 14; i++) m91[77 + i] = (int8_t)((crc >> (13 - i)) & 1);
    encode174_91_nocrc(m91, cw);
    for (int i = 0; i < 174; i++) apbits[i] = 2 * cw[i] - 1;
    if (nohis) apbits[29] = 99;
}

/* unpack77 as ft8b above does it, less what is FT8's alone; the payload to m */
static int f4_unpack(const int8_t *b, ftx_message_t *m, char *msg37)
{
    char text[64];
    ftx_message_offsets_t off;
    int n3 = b[71] * 4 + b[72] * 2 + b[73], i3 = b[74] * 4 + b[75] * 2 + b[76];
    if (i3 > 5 || (i3 == 0 && n3 > 6) || (i3 == 0 && n3 == 2)) return 0;
    memset(m, 0, sizeof *m);
    bits_to_payload(b, m->payload);
    int ok = i3 == 5 ? unpack_i3_5(b, text) : i3 == 0 && n3 == 1 ? unpack_dxped(b, text)
                     : ftx_message_decode(m, &lk_if, text, &off) == FTX_MESSAGE_RC_OK;
    if (ok && (i3 == 1 || i3 == 2) && !std_ok_like_jt9(b, text)) ok = 0;
    if (ok && strncmp(text, "CQ <", 4) == 0) ok = 0;
    unpack77_save(m, b, i3);
    return ok && snprintf(msg37, 38, "%s", text) < 38;
}

/* -------------------------------------------------------------------- ft4_decode.f90, ncontest = 0 */
void ft4_decode_slot(const float *iwave, int lowest, const wsx_params_t *p, wsx_callback_t cb, void *ctx)
{
    static const int8_t mcq0[29] = {0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1,0,0};
    static const int nappasses[6] = {2, 2, 2, 2, 2, 3};
    static const int naptypes[6][4] = {{1,2,0,0}, {2,3,0,0}, {2,3,0,0}, {3,6,0,0}, {3,6,0,0}, {3,1,2,0}};
    static float dd[FT4_NMAX], candidate[F4_MAXCAND][2], bitmetrics[3][2 * F4_NN];
    static cf cd2[F4_NDMAX], cbb[F4_NDMAX], cd[F4_NN * F4_NSS], ctwk2[33][2 * F4_NSS];
    static char decodes[F4_MAXCAND][38];
    static int first = 1;
    const float fs = 12000.0f / F4_NDOWN;
    int apbits[174], ndecodes = 0, nd1 = 0;

    if (first) {
        cf one[2 * F4_NSS];
        for (int i = 0; i < 2 * F4_NSS; i++) one[i] = 1.0f;
        for (int idf = -16; idf <= 16; idf++) {
            float a[5] = {(float)idf, 0, 0, 0, 0};
            twkfreq1(one, 2 * F4_NSS, fs / 2.0f, a, ctwk2[idf + 16]);
        }
        first = 0;
    }
    g_hash = p->hash_if;
    ft4apset(p, apbits);
    if (strlen(p->hiscall) >= 3) save_hash_call(p->hiscall);
    if (strlen(p->mycall) >= 3) save_hash_call(p->mycall);
    memcpy(dd, iwave, sizeof dd);

    const int nsp = p->ndepth == 1 ? 1 : 3, dosubtract = p->ndepth > 1, doosd = p->ndepth > 2;
    const int prog = p->nqso_progress < 0 || p->nqso_progress > 5 ? 0 : p->nqso_progress;
    for (int isp = 1; isp <= nsp; isp++) {
        if (isp == 2) { if (ndecodes == 0) break; nd1 = ndecodes; }
        else if (isp == 3 && ndecodes - nd1 == 0) break;
        int ncand = getcandidates4(dd, (float)p->nfa, (float)p->nfb, 1.2f, p->nfqso, lowest, candidate);
        int dobigfft = 1;
        for (int icand = 0; icand < ncand; icand++) {
            const float f0 = candidate[icand][0], snr = candidate[icand][1] - 1.0f;
            ft4_downsample(dd, dobigfft, f0, cd2);
            dobigfft = 0;
            float sum2 = 0;
            for (int i = 0; i < F4_NDMAX; i++) sum2 += crealf(cd2[i]) * crealf(cd2[i]) + cimagf(cd2[i]) * cimagf(cd2[i]);
            sum2 /= (float)FT4_NMAX / F4_NDOWN;
            if (sum2 > 0) for (int i = 0; i < F4_NDMAX; i++) cd2[i] /= sqrtf(sum2);
            float smax = -99, smax1 = 0;
            int nharderror = -1;
            for (int iseg = 1; iseg <= 3; iseg++) {          /* where in time, in three parts */
                int ibest = -1, idfbest = 0;
                if (iseg == 2) smax1 = smax;
                for (int isync = 1; isync <= 2; isync++) {
                    int idfmin = -12, idfmax = 12, idfstp = 3, ibstp = 4;
                    int ibmin = iseg == 1 ? 108 : iseg == 2 ? 560 : -344, ibmax = iseg == 1 ? 560 : iseg == 2 ? 1012 : 108;
                    if (isync == 2) {
                        idfmin = idfbest - 4; idfmax = idfbest + 4; idfstp = 1;
                        ibmin = ibest - 5; ibmax = ibest + 5; ibstp = 1;
                    }
                    ibest = -1; idfbest = 0; smax = -99;
                    for (int idf = idfmin; idf <= idfmax; idf += idfstp)
                        for (int istart = ibmin; istart <= ibmax; istart += ibstp) {
                            float sync = sync4d(cd2, istart, ctwk2[idf + 16]);
                            if (sync > smax) { smax = sync; ibest = istart; idfbest = idf; }
                        }
                }
                if (iseg == 1) smax1 = smax;
                if (smax < 1.2f) continue;
                if (iseg > 1 && smax < smax1) continue;
                const float f1 = f0 + (float)idfbest;
                if (f1 <= 10.0f || f1 >= 4990.0f) continue;
                ft4_downsample(dd, dobigfft, f1, cbb);
                sum2 = 0;
                for (int i = 0; i < F4_NDMAX; i++) sum2 += crealf(cbb[i]) * crealf(cbb[i]) + cimagf(cbb[i]) * cimagf(cbb[i]);
                sum2 /= (float)F4_NSS * F4_NN;
                if (sum2 > 0) for (int i = 0; i < F4_NDMAX; i++) cbb[i] /= sqrtf(sum2);
                for (int i = 0; i < F4_NN * F4_NSS; i++) cd[i] = ibest + i >= 0 && ibest + i < F4_NDMAX ? cbb[ibest + i] : 0;
                if (!get_ft4_bitmetrics(cd, bitmetrics)) continue;
                static const int8_t hs[4][8] = {{0,0,0,1,1,0,1,1}, {0,1,0,0,1,1,1,0}, {1,1,1,0,0,1,0,0}, {1,0,1,1,0,0,0,1}};
                int nsync_qual = 0;
                for (int a = 0; a < 4; a++)
                    for (int i = 0; i < 8; i++) nsync_qual += (bitmetrics[0][66 * a + i] >= 0) == hs[a][i];
                if (nsync_qual < 20) continue;

                float llrs[3][174], apmag = 0;
                for (int q = 0; q < 3; q++)
                    for (int s = 0; s < 3; s++)
                        for (int i = 0; i < 58; i++) llrs[q][58 * s + i] = 2.83f * bitmetrics[q][8 + 66 * s + i];
                for (int i = 0; i < 174; i++) if (fabsf(llrs[0][i]) > apmag) apmag = fabsf(llrs[0][i]);
                apmag *= 1.1f;
                const int npasses = p->ndepth == 1 || !p->lapon ? 3 : 3 + nappasses[prog];
                for (int ipass = 1; ipass <= npasses; ipass++) {
                    float llr[174], dmin = 0;
                    int8_t apmask[174] = {0}, message91[91], cw[174];
                    int iaptype = 0, ntype;
                    memcpy(llr, llrs[ipass <= 3 ? ipass - 1 : 2], sizeof llr);
                    if (ipass > 3) {
                        iaptype = naptypes[prog][ipass - 4];
                        if (iaptype >= 3 && fabsf(f1 - p->nfqso) > 80) continue;
                        if (iaptype >= 2 && apbits[0] > 1) continue;
                        if (iaptype >= 3 && apbits[29] > 1) continue;
                        const int n = iaptype <= 2 ? 29 : iaptype == 3 ? 58 : 77;
                        for (int i = 0; i < n; i++) {
                            apmask[i] = 1;
                            llr[i] = apmag * (iaptype == 1 ? 2 * (mcq0[i] ^ f4_rvec[i]) - 1 : apbits[i]);
                        }
                    }
                    decode174_91(llr, !doosd ? -1 : fabsf(p->nfqso - f1) <= 80 ? 3 : 2, 2, apmask, message91, cw, &ntype, &nharderror, &dmin);
                    int any = 0;
                    for (int i = 0; i < 77; i++) any |= nharderror >= 0 && message91[i];
                    if (nharderror < 0 || !any) continue;
                    int8_t b[77];
                    ftx_message_t m;
                    char message[38];
                    for (int i = 0; i < 77; i++) b[i] = message91[i] ^ f4_rvec[i];
                    if (!f4_unpack(b, &m, message)) break;
                    if (dosubtract) {
                        uint8_t t[FT4_NN];
                        int i4tone[F4_NN];
                        ft4_encode(m.payload, t);            /* with the ramps before and after */
                        for (int i = 0; i < F4_NN; i++) i4tone[i] = t[i + 1];
                        subtractft4(dd, i4tone, f1, ibest / 666.67f);
                    }
                    int dupe = 0;
                    for (int i = 0; i < ndecodes; i++) dupe |= !strcmp(decodes[i], message);
                    if (dupe || ndecodes >= F4_MAXCAND) break;
                    snprintf(decodes[ndecodes++], sizeof decodes[0], "%s", message);
                    float xsnr = snr > 0 ? 10 * log10f(snr) - 14.8f : -21.0f;
                    if (cb) cb(ctx, smax, nint(xsnr > -21.0f ? xsnr : -21.0f), ibest / 666.67f - 0.5f, f1, message, iaptype,
                               1.0f - (nharderror + dmin) / 60.0f);
                    break;
                }
                if (nharderror >= 0) break;
            }
        }
    }
}

/* ------------------------------------------------------------------------------------------------- FT2 */
void ft4_from_ft2(const float *in, float *out)
{
    enum { HALF = 32 };                                      /* a half-band low pass, 64 taps between the samples */
    static float h[HALF];
    static int first = 1;
    if (first) {
        const double pi = 3.14159265358979;
        double sum = 0;
        for (int k = 0; k < HALF; k++) {
            double t = k + 0.5, w = 0.42 + 0.5 * cos(pi * t / HALF) + 0.08 * cos(2 * pi * t / HALF);
            h[k] = (float)(sin(pi * t) / (pi * t) * w);
            sum += 2 * h[k];
        }
        for (int k = 0; k < HALF; k++) h[k] /= (float)sum;
        first = 0;
    }
    for (int i = 0; i < FT2_NMAX; i++) {
        float s = 0;
        for (int k = 0; k < HALF; k++) s += h[k] * ((i - k >= 0 ? in[i - k] : 0) + (i + 1 + k < FT2_NMAX ? in[i + 1 + k] : 0));
        out[2 * i] = in[i];
        out[2 * i + 1] = s;
    }
}
