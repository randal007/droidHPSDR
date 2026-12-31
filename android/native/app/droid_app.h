/*
 * droid_app.h — what the app's native parts share: the radio core
 * (radio_core.c), the display hook (display_bridge.c), the GPU renderer
 * (gl_render.c) and the JNI bridge (jni_bridge.c).
 *
 * No Compose, GL or JNI types here: radio_core.c and display_bridge.c only
 * talk to upstream deskHPSDR code; gl_render.c and jni_bridge.c only read
 * what is declared below.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#ifndef DROID_APP_H
#define DROID_APP_H
#include <stdatomic.h>
#include <stdint.h>

/* ---- spectrum rows: display_bridge.c fills, the renderer drains ---- */

#define DROID_ROW_MAX 8192   /* most pixels per row: zoomed rows keep ~4 screens of data */
#define DROID_ROW_QUEUE 64   /* rows kept for a renderer that fell behind */

typedef struct {
  float db[DROID_ROW_MAX]; /* dBm per pixel, calibrated like upstream's panadapter */
  int width;               /* pixels in this row */
  double fmin;             /* Hz at the left edge of pixel 0 */
  double hzpp;             /* Hz per pixel */
  double mid;              /* Hz: the middle of the screen (the dial; the row's own middle is the radio's centre) */
  uint64_t seq;            /* 1, 2, 3, ... */
} droid_row;

/* Calls fn for every row newer than *seq, oldest first, and advances *seq.
 * Rows older than the queue are skipped. Returns how many rows it passed. */
int droid_rows_pull(uint64_t *seq, void (*fn)(const droid_row *row, void *ctx), void *ctx);

/* Queues one spectrum row (db[i] + offset) for the renderer: from
 * rx_panadapter_update(), or from the demo (demo.c). */
void droid_rows_push(const float *db, float offset, int width, double fmin, double hzpp, double mid);
void droid_meter_set(double dbm);

/* Demo band (demo.c): a made-up 20 m band fed to the renderer while there is
 * no radio, for working on the display. Never runs while the radio does. */
void droid_demo_start(void);
void droid_demo_stop(void);
void droid_demo_set_frequency(long long hz);
void droid_demo_set_fps(int fps);

/* S-meter in dBm, corrected like upstream's (rx_update_display). */
double droid_meter_dbm(void);
unsigned long long droid_rows_count(void);

/* Peak labels, upstream's way (display_bridge.c); returns how many. */
int droid_peaks(double view_lo, double view_hi, double pb_lo, double pb_hi, int num, int divider, int hide_noise,
                double percentile, double *f, float *d);

/* Noise floor of the newest row (20th percentile), dBm: the display's auto levels. */
double droid_noise_floor(void);

/* ---- radio core (radio_core.c), RECEIVE ONLY ---- */

typedef struct {
  long long freq;      /* Hz */
  int mode;            /* upstream mode number (modeUSB, ...) */
  double lna_db;       /* HL2 LNA gain, -12..48 */
  int codec;           /* 1: demodulated audio to the HL2+ speaker */
  int sample_rate;     /* 48000, 96000, 192000 or 384000 */
  int pixels;          /* spectrum pixels per row */
  int fps;             /* spectrum rows per second */
  char radio_ip[64];   /* empty: broadcast discovery */
  char props_dir[256]; /* where deskHPSDR's <MAC>.props file lives */
  char playback[512];  /* an IQ recording (WAV) to play instead of the radio; freq = its centre */
} droid_start_opts;

/* playback.c: an IQ recording in place of the radio (the demo band) */
int droid_playback_open(const char *path, int *sample_rate, char *msg, int msglen);
void droid_playback_run(void);
void droid_playback_stop(void);
extern atomic_int droid_playback_on;
extern atomic_int droid_speaker_mute;   /* playback.c: the HL2+ speaker silent (the server, while remote) */
/* the HL2 discovery found this run (NULL before): radio points at the recording while one plays */
struct _DISCOVERED;
struct _DISCOVERED *droid_real_radio(void);

/* Discovery, receiver set-up as radio.c does for an HL2, stream start.
 * Returns 0 when streaming, else a negative error (see radio_core.c). */
int droid_radio_start(const droid_start_opts *o, char *msg, int msglen);
void droid_radio_stop(void);
int droid_radio_running(void);
void droid_hl2_poll(void);   /* hl2.c: the radio's loop, each pass (the IO board's detection, once a second) */

/* Requests from the UI. They queue and run on the radio's own loop thread,
 * the one that plays GTK's main loop for upstream code. */
void droid_set_frequency(long long hz);
void droid_set_mode(int mode);
void droid_set_filter(int low, int high);
void droid_set_volume_db(double db);   /* -40..0 */
void droid_set_lna_db(double db);      /* -12..48 */
void droid_set_phone_audio(int on);    /* also play on the phone (deskHPSDR's local audio) */
void droid_set_zoom(int zoom);         /* upstream's zoom, 1..16 */
void droid_set_fps(int fps);           /* spectrum rows per second */
void droid_set_window(int type);       /* FFT window, Screen menu order */
void droid_set_detector(int det);      /* 0 Peak, 1 Average, 2 Rosenfell, 3 Sample */
void droid_set_pan_fft(int size);
/* M6: the HL2 settings of the SDR Device sheet (radio_core.c, on the radio loop) */
enum { HL2_CODEC, HL2_FILTER_BOARD, HL2_HPF, HL2_PPM, HL2_ADC_CAL, HL2_FORCE_IOB,
       HL2_SPLIT_OFF_BAND, HL2_REGION_60M, HL2_IARU_REGION };
void droid_hl2_set(int field, double v);
void droid_hl2_settings(double *v);   /* hl2.c: the values now, HL2_IARU_REGION + 1 of them, in that order */
/* ANT menu: a band's RX antenna (0 ANT1, 1 ANT2, 2 ANT3, 3 EXT1, 4 EXT2, 5 XVTR) */
int droid_band_rx_ant(int band);
void droid_set_band_rx_ant(int band, int ant);
void droid_set_rit_step(int hz);       /* 1, 10 or 100 (vfo.c, per mode) */
int droid_channels_60m(long long *freq, long long *width, int max);   /* the region's 60 m channels */
/* hl2.c: IO board detection, and HL2 setup over UDP 1025 (errors as text) */
void droid_hl2_info(int *iob, int *pico, char *lpf, int lpf_len, int *gateware);
int droid_hl2_read_flags(int *flags, char *error, int error_len);
int droid_hl2_set_dhcp(char *error, int error_len);
int droid_hl2_set_mac(int a, int b, char *error, int error_len);
int droid_hl2_reboot(char *error, int error_len);      /* Screen menu FFT size: 0 Auto, 16384 .. 262144 */

/* M4, receive operating: each runs deskHPSDR's own vfo.c / store.c call */
void droid_filter_preset(int index);   /* vfo_filter_changed(): 0..9 presets, 10/11 Var1/Var2 */
void droid_band(int band);             /* vfo_band_changed(): same band again = next stack entry */
void droid_bandstack(int entry);       /* vfo_bandstack_changed() */
void droid_vfo_op(int op);             /* 0 A>B, 1 B>A, 2 A<>B, 3 split on/off */
void droid_rit(int on, long long hz);  /* vfo_rit_onoff() / vfo_rit_value() */
void droid_ctun(int on);               /* vfo_ctun_update() */
void droid_lock(int on);               /* vfo.c's 'locked' */
void droid_step(int hz);               /* VFO A's tuning step */
void droid_memory(int store, int slot);/* store_memory_slot() / recall_memory_slot() */
void droid_agc(int agc);               /* rx->agc + rx_set_agc() */
void droid_save(void);                 /* write the props file (radio.c's save order) */

/* M5, receive DSP (dsp.c): deskHPSDR's Noise menu, notch, squelch, RX EQ,
 * DSP menu. Fields are numbered (dsp.c's enum = Dsp in Radio.kt). */
void droid_dsp_set(int field, double value);   /* queued to the loop thread */
void droid_dsp_apply(int field, double value); /* on the loop thread */
void droid_dsp_get(double *out);               /* droid_dsp_count() values */
int droid_dsp_count(void);

/* M7, transmit (transmit.c): numbered like dsp.c's fields (Tx in Radio.kt).
 * Settings are set with droid_tx_set (queued to the loop thread); everything,
 * live state included (TXS_*), comes back from droid_tx_get. */
enum {
  TX_ENABLED, TX_TIMEOUT, TX_PTT, TX_TUNE, TX_DRIVE, TX_TUNE_DRIVE, TX_TUNE_USE_DRIVE, TX_DRIVE_PER_BAND,
  TX_MIC_GAIN, TX_MIC_BOOST, TX_MIC_LOCAL, TX_FILTER_LOW, TX_FILTER_HIGH, TX_USE_RX_FILTER, TX_SWR_PROT,
  TX_SWR_ALARM, TX_OUT_OF_BAND, TX_MUTE_RX, TX_PA, TX_PA_POWER,
  TX_PA_CAL0 = 20,                 /* + band number (band.h), 24 bands */
  TX_INHIBIT_EN = 44,              /* radio_menu.c "Enable external TxInhibit Input" */
  TX_XIT_ON, TX_XIT,               /* the TX VFO's XIT (vfo.c) */
  TX_PA_FILE,                      /* 1: save the PA calibration, 2: load it (band.c) */
  TXS_ON_AIR = 48, TXS_FWD, TXS_REV, TXS_SWR, TXS_ALC, TXS_MIC, TXS_HIGH_SWR, TXS_SECONDS, TXS_TIMEOUTS,
  TXS_REFUSED, TXS_RADIO_PTT, TXS_UNDERRUN, TXS_OVERRUN, TXS_OUT_OF_BAND, TXS_MAX_W, TXS_PICO,
  TXS_INHIBITED, TXS_PA_FILE_OK,
  TXS_VOX_PEAK,                    /* vox.c's detector level (DEXP), 0..1: the mic bar of the VOX page */
  TXS_VOX_REFUSED,                 /* times VOX was refused out of band (the UI says so when it grows) */
  TXS_TX_MODE,                     /* the TX VFO's mode: the per-mode settings are that mode's */
  TXS_SCREEN_PTT,                  /* the screen PTT holds MOX (not the radio's PTT: CW's PADDLE label) */
  /* a digital app's own drive (Randal, 2026-12-26: automatic, or by hand as VARA has it). Set: app number (app_tx.h) * 1000 + drive,
   * drive 0 = the radio's again; read: a sum over all of them, so the phone sees when the core has lost them (AppDrive.kt) */
  TX_APP_DRIVE = 70,
  TX_APP_TUNE,                     /* set: app number * 10000 + Hz: a steady tone there with that app's drive, 10 s at most; 0 = off. Read: the app's number */
  TXS_LIVE_END = 72,               /* the live fields are TXS_ON_AIR .. TXS_LIVE_END-1 */
  /* M7 step 2, the TX audio chain (tx_menu.c, equalizer_menu.c, vox_menu.c, the TX monitor).
   * deskHPSDR keeps the ones marked "per mode" in mode_settings[] (copy_mode_settings). */
  TXA_COMP = 72,                   /* speech processor, per mode */
  TXA_COMP_LEVEL,                  /* 0..20 dB, per mode */
  TXA_LEV, TXA_LEV_GAIN,           /* leveler on, 0..15 dB, per mode */
  TXA_LEV_DECAY,                   /* 0..500 ms */
  TXA_CESSB,
  TXA_PHROT,                       /* phase rotator, per mode */
  TXA_PHROT_STAGES, TXA_PHROT_FREQ,  /* 1..15, 1..500 Hz */
  TXA_CFC, TXA_CFC_EQ,             /* CFC ("Use Pre-CFC") and its post EQ ("Use Post-CFC"), per mode */
  TXA_EQ,                          /* TX equalizer, per mode */
  TXA_CTFMODE,
  TXA_DEXP,                        /* the noise gate (DEXP), per mode, like all its settings: */
  TXA_DEXP_TRIGGER,                /* -40..-10 dB */
  TXA_DEXP_EXP,                    /* 0..30 dB */
  TXA_DEXP_ATTACK, TXA_DEXP_RELEASE, TXA_DEXP_HOLD, TXA_DEXP_TAU,   /* ms */
  TXA_DEXP_HYST,                   /* 0.05..0.95 */
  TXA_DEXP_FILTER, TXA_DEXP_FILTER_LOW, TXA_DEXP_FILTER_HIGH,       /* side channel filter, Hz */
  TXA_VOX,                         /* vox_enabled: off at every start (Randal) */
  TXA_VOX_THRESH,                  /* 0..1 (vox_menu.c's 0..1000 / 1000) */
  TXA_VOX_HANG,                    /* ms */
  TXA_MON, TXA_MON_GAIN, TXA_MON_POST,   /* the TX monitor: on, dB, 1 = after WDSP */
  TXA_ADDGAIN, TXA_ADDGAIN_GAIN,   /* "Local Mic PreAmp Gain", 1..20 dB */
  TXA_EQ_GAIN0 = 104,              /* 13: [0] the added gain, [1..12] the points; per mode */
  TXA_EQ_FREQ0 = TXA_EQ_GAIN0 + 13,
  TXA_CFC_FREQ0 = TXA_EQ_FREQ0 + 13,   /* 13: [0] unused */
  TXA_CFC_LVL0 = TXA_CFC_FREQ0 + 13,   /* [0] Pre Comp, 0..20 dB */
  TXA_CFC_POST0 = TXA_CFC_LVL0 + 13,   /* [0] Post Gain, -20..20 dB */
  /* M7 step 4, PureSignal (puresignal.c, deskHPSDR's ps_menu.c). Events: ENABLE, RESET, RESUME, TWOTONE, NOISE. */
  TXP_FIRST = TXA_CFC_POST0 + 13,
  TXP_ENABLE = TXP_FIRST,          /* tx_ps_onoff(): restarts the stream with the feedback receivers */
  TXP_RESET,                       /* "OFF": PS reset */
  TXP_RESUME,                      /* "Restart" */
  TXP_TWOTONE, TXP_NOISE,          /* the calibration sources: they key the radio until switched off */
  TXP_NOISE_LEVEL,                 /* -12..+3 dB */
  TXP_AUTO,                        /* Auto Attenuate */
  TXP_ATT,                         /* TX ATT, -29..+31 dB on an HL2, kept per band */
  TXP_MON,                         /* the TX spectrum shows the feedback (transmitter->feedback) */
  TXP_ONESHOT,
  TXP_TOLERANCE,                   /* 0 Strict, 1 Medium, 2 Relaxed */
  TXP_DELAY,                       /* TX delay, ns */
  TXP_SETPK,
  TXP_ZERO_WARN,                   /* radio.c ps_zero_att_warning */
  TXP_VOICE_ATT,                   /* droidHPSDR: Auto Attenuate on voice too, as Thetis (off: as deskHPSDR) */
  TXP_END,
  /* live, read-only */
  TXPS_FEEDBACK = TXP_END,         /* GetPSInfo: info[4], the feedback level */
  TXPS_COR_COUNT,                  /* info[5] */
  TXPS_SLN_CHECK,                  /* info[6] */
  TXPS_DG_COUNT,                   /* info[13] */
  TXPS_CORRECTING,                 /* info[14] */
  TXPS_STATE,                      /* info[15]: 0 RESET .. 9 TURNON */
  TXPS_GETPK,                      /* GetPSMaxTX */
  TXPS_WARN,                       /* times the "TX ATT is 0" warning is due (grows: the UI shows it) */
  TXPS_GEN_REFUSED,                /* times Two Tone / Noise was refused (reason: TXS_REFUSED) */
  TXPS_BAND,                       /* the TX VFO's band: TX ATT is kept per band */
  TXPS_END,
  /* M7 step 3, CW (cw.c, deskHPSDR's cw_menu.c) for the HL2+'s keyer. Events: ZB_START, REARM. */
  TXC_FIRST = TXPS_END,
  TXC_SPEED = TXC_FIRST,           /* 1..60 WPM */
  TXC_MODE,                        /* 0 straight, 1 iambic A, 2 iambic B */
  TXC_WEIGHT,                      /* 0..100 */
  TXC_SPACING,                     /* enforce letter spacing */
  TXC_REVERSED,                    /* keys reversed */
  TXC_HANG,                        /* the radio's hang time (break-in delay), 0..1000 ms */
  TXC_PTT_DELAY,                   /* RF after the amplifier's PTT, 0..255 ms (old_protocol.c caps it at 900 / speed) */
  TXC_SIDE_LEVEL,                  /* sidetone level 0..127 */
  TXC_PITCH,                       /* sidetone frequency = the CW pitch, 100..1000 Hz */
  TXC_ZB_CORR,                     /* zero beat correction, -50..50 Hz (active receiver) */
  TXC_ZB_START,                    /* zero beat now */
  TXC_REARM,                       /* arm the keyer again after the TX timeout disarmed it */
  TXC_END,
  /* live, read-only */
  TXCS_ARMED = TXC_END,            /* the radio's keyer is armed (CW mode, transmitting allowed) */
  TXCS_LOCK,                       /* why it isn't (TXR_*) */
  TXCS_ZB_ACTIVE,                  /* a zero beat is listening */
  TXCS_ZB_DONE,                    /* zero beats finished (grows) */
  TXCS_ZB_HZ,                      /* how far the last one moved the VFO, Hz (0: no clear tone / already on it) */
  TXCS_CW,                         /* the TX mode is CWU / CWL */
  TXCS_END,
  TX_COUNT = TXCS_END
};
enum { CW_ZB_REFUSED = 99999 };   /* TXCS_ZB_HZ: the zero beat couldn't start (not CW on RX, or transmitting) */
/* PureSignal's AmpView data (droid_ps_disp): float offsets */
enum { PSD_SAMPLES = 4096, PSD_POINTS = 512, PSD_X = 3, PSD_YM = PSD_X + PSD_SAMPLES, PSD_YC = PSD_YM + PSD_SAMPLES,
       PSD_YS = PSD_YC + PSD_SAMPLES, PSD_XM_COR = PSD_YS + PSD_SAMPLES, PSD_YM_COR = PSD_XM_COR + PSD_POINTS,
       PSD_XA_COR = PSD_YM_COR + PSD_POINTS, PSD_YA_COR = PSD_XA_COR + PSD_POINTS, PSD_COUNT = PSD_YA_COR + PSD_POINTS };
/* puresignal.c */
void droid_ps_create(int pixels);              /* with the transmitter: the feedback receivers */
void droid_ps_save(void);
void droid_ps_sample_rate(int rate);           /* the receivers' rate changed (stream stopped) */
void droid_ps_started(void);                   /* loop thread, after a start: PS back on if it was */
void droid_ps_refused(void);                   /* the screen shows why (TXS_REFUSED) */
void droid_ps_voice_att(int wanted, int off);         /* ps_voice_att.c, from droid_ps_poll */
void droid_ps_store_att(void);                 /* TX ATT into the band's settings */
void droid_ps_line(char *buf, int size);       /* for the log, once a second on the air; empty with PS off */
void droid_ps_poll(void);                      /* loop thread: Two Tone / Noise end with the transmission */
void droid_ps_generators_off(void);
int droid_ps_apply(int field, double v);       /* 1 if it was a PS field */
void droid_ps_get(double *out);
int droid_ps_disp(float *out, int max);        /* AmpView, PSD_COUNT floats */
/* PureSignal only over the USB Ethernet link (Randal, 2026-12-13, after DL1BZ's advice): netcheck.c */
const void *droid_tx_buffer(const void *buf, size_t len, unsigned char copy[1032]);   /* tx_buffer.c: a packet to the radio, with a longer TX buffer in CW when it isn't wired */
int droid_ps_link_ok(void);                    /* 1: the phone runs the radio over USB Ethernet */
int droid_ps_link_refused(void);               /* times PS was refused because of the link (puresignal.c) */
int droid_ps_is_on(void);                      /* transmitter->puresignal, for netcheck.c */
struct _transmitter;
void droid_ps_onoff(struct _transmitter *tx, int on);   /* tx_ps_onoff() for actions.c / rigctl.c: refuses "on" off Ethernet */
void droid_netcheck_set_link(int ethernet, const char *dir);   /* before each start; the log goes to dir */
/* droidhpsdr-server only (NULL in the app): called at every start with the interface deskHPSDR's discovery found
 * the HL2 on ("TCP" or "" if none), before the stream starts and radio.c switches PureSignal back on */
extern void (*droid_radio_found_hook)(const char *iface);
void droid_netcheck_poll(void);                /* loop thread: the log, the summary */
void droid_netcheck_reset(void);               /* "New check" */
void droid_netcheck_link_lost(void);
void droid_netcheck_forget(void);              /* the user's Stop: a pending dropout is forgotten */           /* the USB Ethernet went away: a dropout until data comes again */
void droid_netcheck_get(double *out);          /* NC_COUNT values, Native.netCheck */
enum { NC_LINK_OK, NC_REFUSED, NC_HAVE, NC_LEVEL, NC_RATE, NC_GAP, NC_BURST, NC_SECS, NC_TX_SECS, NC_WORST_GAP,
       NC_WORST_BURST, NC_LOST, NC_UNDERRUNS, NC_OVERRUNS, NC_FIFO_MIN, NC_MARGINAL, NC_BAD, NC_WINDOWS, NC_OUTAGES,
       NC_WORST_OUTAGE /* s */, NC_BOOST /* 0 off, 1 on, 2 refused */, NC_BOOST_NICE,
       /* the last 10 s, for the main screen's link line: */
       NC_R_HAVE, NC_R_GAP /* ms */, NC_R_LOST, NC_R_DRY /* TX buffer under/overflows */, NC_R_TX,
       NC_R_FIFO /* ms over the last 2 s, -1 none */, NC_R_DROP /* s, a dropout ended */, NC_R_STALL /* no data now */,
       NC_COUNT };
void droid_netcheck_set_boost(int on);         /* test switch: the receive thread's priority */
/* cw.c */
void droid_cw_create(void);                    /* with the transmitter: radio.c's props entries */
void droid_cw_save(void);
/* ---- M8 step 2, TCI (tci_app.c): deskHPSDR's TCI server ---- */
enum { TCIF_ON, TCIF_NET, TCIF_PORT, TCIF_TX, TCIF_RX_GAIN, TCIF_TX_GAIN, TCIF_TX_ONLY, TCIF_IQ_SWAP, TCIF_IQ_CONJ,
       TCIF_UPPER, TCIF_DEBUG };                                                     /* Native.tciSet, Tci.kt */
enum { TCIS_ON, TCIS_CLIENTS, TCIS_ERROR, TCIS_REFUSED, TCIS_HELD, TCIS_COUNT };     /* Native.tciGet */
void droid_tci_set(int field, double v);       /* any thread: queued to the loop thread */
void droid_tci_apply(int field, double v);     /* loop thread */
void droid_tci_operator(void);                 /* the operator presses PTT or TUNE: no program owns that */
void droid_tci_poll(void);                     /* loop thread, every round */
void droid_tci_stop(void);                     /* radio_core.c's stop */
void droid_tci_timeout(void);                  /* transmit.c: the TX timeout fires */
void droid_tci_get(double *o);                 /* TCIS_COUNT values */
void droid_spots_take(char *b, size_t size);   /* the spots a TCI program sent since the last call (Spots.kt) */
int droid_tci_mox(void *data);
int droid_tci_sending_cw(void);
int droid_tci_keyed(void);                     /* a TCI program has the radio transmitting */
int droid_net_ok(int fd);                      /* cat.c: a connection from the phone or the operator's network */
void droid_dsp_update_anf(void);               /* dsp.c */

/* ---- M8 step 5, transverter bands (xvtr.c): deskHPSDR's XVTR menu ---- */
int droid_xvtr_set(int slot, const char *title, long long min, long long max, long long lo, long long error, int gain,
                   int disable_pa, double pa_cal);   /* any thread; 0: the radio can't tune that */
void droid_xvtr_get(char *out, size_t len);    /* for the page, as text */
void droid_xvtr_poll(void);                    /* loop thread, every round */
void droid_xvtr_check(void);                   /* loop thread: after anything that may have tuned */
void droid_xvtr_drive(int now);                /* loop thread: the drive level follows the TX band */
int droid_xvtr_reachable(long long f);         /* loop thread: the radio can tune f, through a transverter band or itself */

/* ---- M8 step 4, the OC outputs (oc.c): deskHPSDR's OC menu ---- */
enum { OC_RX, OC_TX, OC_TUNE, OC_FULL_MS, OC_MEMORY_MS, OC_USE_MEMORY, OC_ALL_OFF };   /* Native.ocSet, Oc.kt */
void droid_oc_set(int field, int band, int value);   /* any thread: queued to the loop thread; RX, TX, TUNE: the bits to change over */
void droid_oc_apply(int field, int band, int value); /* loop thread */
void droid_oc_poll(void);                      /* loop thread, every round */
void droid_oc_board(int choice);               /* the filter board: 0 RX + TX + HPF, 1 TX only, 2 none */
void droid_oc_get(char *out, size_t len);      /* for the page, as text */
void droid_oc_restore(void);                   /* radio_core.c: the props file */
void droid_oc_save(void);

/* ---- M8 step 3, MIDI (midi_app.c): deskHPSDR's MIDI layers 2 and 3 ---- */
#define MIDI_DEVICES 4                         /* controllers at once; Midi.kt numbers them */
enum { MIDIF_TX, MIDIF_PAIRS };                /* Native.midiSet, Midi.kt */
enum { MIDI_ASSIGN = 19, MIDI_LEARNED = 7 };   /* ints: droid_midi_assign(), droid_midi_learned() */
void droid_midi_open(int dev);                 /* any thread: a controller is there */
void droid_midi_bytes(int dev, const unsigned char *p, int n, long long when);   /* what it sends, and when (droid_cwp_now()'s clock); 0: its CW key and PTT come another way (server/key_net.c) */
void droid_midi_gone(int dev);                 /* it went away: what it held on the air ends */
void droid_midi_set(int field, double v);      /* any thread */
int droid_midi_refused(void);                  /* times "MIDI may transmit" was missing */
int droid_midi_assign(const int *v);           /* 1 = done */
void droid_midi_delete(int event, int channel, int note);
void droid_midi_clear(void);
void droid_midi_list(char *out, size_t len);   /* the assignments, as text */
void droid_midi_actions(char *out, size_t len);
void droid_midi_learn(int on);
void droid_midi_learned(int *o);
void droid_midi_poll(void);                    /* loop thread, every round */
void droid_midi_reset(void);                   /* radio_core.c's start and stop */
void droid_midi_operator(void);                /* PTT or TUNE on the screen */
void droid_midi_tx_off(void);                  /* transmit.c's droid_tx_off_now() */
int droid_midi_ptt(void);                      /* a controller has the radio transmitting */
void droid_midi_save(void);                    /* radio_core.c: the props file */
void droid_midi_restore(void);
int droid_midi_learning(void);                 /* the page is learning a control: nothing keys */
void droid_midi_cw_ptt(int down);              /* cw_play.c: the keyer's PTT, to the loop thread; 2: let go, but nothing to end */
int droid_midi_cw_begins(void);                /* a press of it is still on its way there */
int droid_midi_cw_on(void);                    /* the keyer's PTT has the radio */

/* ---- a MIDI keyer's key presses at their own time (cw_play.c); times: CLOCK_MONOTONIC, us; any thread ---- */
enum { CWP_KEY, CWP_PTT };
long long droid_cwp_now(void);
void droid_cwp_event(long long due, int kind, int down);
void droid_cwp_horizon(long long us);          /* what the key did is known up to here; 0: always (Direct) */
void droid_cwp_drop(int all);                  /* the key up, nothing waits; all 0: but an over just beginning stays */
void droid_cwp_poll(void);                     /* loop thread, every round */
int droid_cwp_idle(void);                      /* nothing waits, the key is up */
/* the phone's own sidetone in Remote (cw_side.c, Android only) */
void droid_cw_side_ready(int hz, int level);   /* again and again while a keyer is there */
void droid_cw_side_key(int down);
void droid_cw_side_close(void);
void droid_cwp_counts(unsigned *pressed, unsigned *cut, unsigned *missed);

/* ---- M8 step 1, CAT (cat.c): deskHPSDR's CAT server ---- */
enum { CAT_ON, CAT_NET, CAT_PORT, CAT_TX, CAT_REPORT, CAT_TUNE_BLOCK, CAT_DEBUG };   /* Native.catSet, Cat.kt */
enum { CATS_ON, CATS_CLIENTS, CATS_ERROR, CATS_REFUSED, CATS_HELD, CATS_COUNT };              /* Native.catGet */
void droid_cat_set(int field, double v);       /* any thread: queued to the loop thread */
void droid_cat_apply(int field, double v);     /* loop thread */
void droid_cat_poll(void);                     /* loop thread, every round */
int droid_tx_operator_ptt(void);               /* transmit.c: the screen's or the radio's PTT is held */
void droid_cat_operator(void);                 /* the operator presses PTT or TUNE: no program owns that */
void droid_cat_timeout(void);                  /* transmit.c: the TX timeout fires */
void droid_cat_stop(void);                     /* radio_core.c's stop */
void droid_cat_get(double *o);                 /* CATS_COUNT values */
int droid_tx_refuse_reason(void);              /* transmit.c: why a press can't transmit now; 0 = it may */
void droid_tx_stopped(int on);                 /* transmit.c: nothing transmits from a stop to the next start's first round */
void droid_ps_resumed(void);                   /* puresignal.c: PS runs again (after TUNE), whatever its OFF button said */
void droid_tx_pa_allow(int allow);             /* transmit.c: the PA is on only while transmitting is allowed */
void droid_cw_poll(void);                      /* loop thread: arm the radio's keyer only while TX is allowed */
void droid_cw_timeout(void);                   /* the TX timeout fired: in CW, disarm the keyer */
void droid_cw_released(void);
void droid_cw_start(void);                     /* loop thread's start */
int droid_cw_starting(void);                   /* the radio has only just started: a key that is down was so before */
int droid_mox_request(void *data);             /* transmit.c: ext_mox_update() for all but the radio's own PTT */
int droid_in_band(void);                       /* cw.c: band.c's TransmitAllowed(), not asked again for the same */
void droid_cw_hold(void);                      /* a key or PTT held at the radio has to be let go */
int droid_cw_stuck(void);                      /* the key is held down: the PA is off until it lets go */
void droid_cw_off(void);                       /* back to receive / stop: keyer disarmed until the next poll */
void droid_tx_enabled_now(int on);             /* "Transmit enabled", from any thread, even while stopped */
int droid_cw_apply(int field, double v);       /* 1 if it was a CW field */
void droid_cw_get(double *out);
int droid_tx_blocked(void);                    /* transmit.c: Transmit enabled off, demo band, or no transmitter */
/* why the last PTT / TUNE did not transmit */
enum { TXR_NONE, TXR_DISABLED, TXR_INHIBIT, TXR_CW, TXR_BAND, TXR_TIMEOUT, TXR_KEY, TXR_MOVED, TXR_LINK, TXR_SWR /* an app's TUNE only */ };
int droid_app_tuning(void);                    /* whose TUNE is on the air (app_tx.h's numbers); 0 = none of theirs */
int droid_app_tune_ok(double v);               /* TX_APP_TUNE would start: asked before the apps give up the radio */
void droid_tx_set(int field, double value);    /* queued to the loop thread */
void droid_tx_apply(int field, double value);  /* on the loop thread */
void droid_tx_get(double *out);                /* TX_COUNT values */
void droid_tx_create(int pixels);              /* radio_core.c start: upstream's transmitter */
void droid_tx_save(void);                      /* radio_core.c save: its props */
void droid_tx_off_now(void);                   /* back to receive, now */
void droid_tx_program_off(void);               /* the same for a program's own over (CAT, TCI): the apps' waiting ones stay */
void droid_phone_beep(int n);                  /* phone_beep.c: 1-3 beeps on the phone */
void droid_tx_off_hold(int why);               /* ...and what holds PTT has to let go first (TXR_TIMEOUT, TXR_BAND, TXR_MOVED, TXR_LINK) */
/* The remote server's limits (remote section 6; the app leaves them as they are): the highest drive in %, and the
 * longest transmission in s (0: none; the TX page's timeout can't go over it, and its "off" becomes it). */
extern atomic_int droid_drive_cap, droid_tx_time_cap;
/* The server, every tick: 1 while the phone hasn't been heard for a second (or there is none). Holds the radio out of
 * transmit like "Transmit enabled" off, so nothing starts only to be cut a tick later (code review). */
extern atomic_int droid_link_silent;
void droid_tx_link_lost(void);
int droid_tx_time_limit(void);                 /* the TX timeout that applies, s; 0 = none */
void droid_tx_cap_changed(void);               /* the server, any thread: droid_drive_cap changed: apply it to what's on the air */                 /* the server, any thread: the phone went quiet: back to receive, held */
void droid_tx_poll(void);                      /* loop thread: PTT repeats, the timeout */
void droid_tx_ptt_seen(void);                  /* a screen PTT repeat (any thread) */
/* 1 while transmitting: the renderer shows the TX spectrum (M7 pick A), also in the waterfall */
int droid_tx_on_air(void);
/* the phone mic's AAudio device (0: default) and whether it is a Bluetooth headset (audio_aaudio.c) */
void droid_mic_route(int device_id, int bluetooth);
int droid_mic_device(int *bluetooth);           /* the device droid_mic_route chose (0: default) */
unsigned droid_mic_frames(void);   /* frames the phone mic delivered so far */
float droid_mic_peak(void);        /* its loudest sample since the last call (0..1) */
unsigned long long droid_tx_rows_count(void);   /* TX spectrum rows so far: data flows while transmitting too */
/* the newest TX spectrum row (transmit.c); -1 when there is none newer than *seq */
int droid_tx_row(float *db, int max, double *fmin, double *hzpp, uint64_t *seq);
void droid_tx_row_push(const float *db, int w, double fmin, double hzpp);   /* a TX row (also the server's, Remote) */
void droid_tx_set_remote_on_air(int on);   /* Remote: the server transmits; the drawing only */
int droid_tx_remote_on_air(void);

/* HL2 ADC auto gain (autogain.c, from rigctl.c): start/stop the thread */
void droid_autogain_run(int run);

/* lists for the UI: deskHPSDR's tables, read on the loop thread's data */
int droid_filters(int mode, char titles[][16], int *lo, int *hi, int max);
int droid_bands(char titles[][16], long long *fmin, long long *fmax, int max);
int droid_bandstack_entries(int band, long long *freq, int *mode, int *filter, int max, int *current);
int droid_memories(long long *freq, int *mode, int max);

typedef struct {
  long long freq;
  int mode;
  int filter_low, filter_high;   /* Hz relative to freq */
  int sample_rate;
  double meter_dbm;
  unsigned lost_packets;
  int adc_overloads;
  double lna_db, volume_db;
  double noise_floor;
  int phone_audio;
  int zoom;
  long long freq_b;
  int mode_b;
  int rit_on, ctun, locked, split, step, band, bandstack, filter, agc;
  long long rit;
  unsigned long long rows;   /* spectrum rows so far: data is arriving while this grows */
  int running;
  int rit_step;
} droid_status;
void droid_get_status(droid_status *s);

/* The VFO frequency the radio was on age_us ago (radio_core.c keeps a short
 * history), for labelling spectrum rows with the frequency of their data. */
long long droid_freq_ago(int64_t age_us);
/* Did the receiver's centre move between age_us + span_us and age_us ago? */
int droid_freq_moved(int64_t age_us, int64_t span_us);
/* How long a time of samples one spectrum row is made of, waiting and the way to the radio included (display_bridge.c). */
int64_t droid_row_span_us(void);
/* VFO A's CTUN is on only to keep the radio's centre still while tuning (radio_core.c, "hold"): for the user it's off. */
int droid_holding(void);
void droid_program_step(int steps);   /* vfo.c's vfo_step() for programs, whether the centre is held or not */
void droid_hold_settle(void);    /* an ordinary VFO again, before something saves, copies or replaces it */
void droid_notch_follow(void);   /* after receiver.c's rx_set_notch() */
/* CW: deskHPSDR shows the spectrum and filter edges shifted by the sidetone
 * pitch, so a CW signal you hear at the pitch sits on the VFO line
 * (rx_panadapter.c, receiver.c rx_set_filter). +pitch in CWU, -pitch in CWL. */
int droid_cw_shift(void);

/* How old a spectrum row's data is when it is drawn, microseconds. */
extern int droid_row_delay_us;

/* WDSP's FFT wisdom: slow the first time (about 11 s on the S26 Ultra). */
int droid_wisdom(const char *dir);
const char *droid_wisdom_status(void);

/* ---- GPU renderer (gl_render.c), called on the GL thread ---- */

typedef struct {
  double view_lo, view_hi;   /* Hz at the left and right screen edges */
  double split;              /* 0..1: where the 3D (or 2D) view ends and the waterfall starts */
  int style;                 /* 0 Night Signal, 1 AetherSDR curtains, 2 lit terrain, 3 wire, 4 Midnight Gold, 5 Sunset */
  float floor_db, range_db;  /* 3D: dBm at the floor and the dB to a full ridge */
  float wf_lo, wf_hi;        /* waterfall colour range, dBm */
  int flat;                  /* 1: 2D spectrum instead of the 3D view */
  float pan_lo, pan_hi;      /* 2D: dBm at the bottom and the top */
  int wf_theme;              /* waterfall (and 2D fill) colours, see gl_render.c */
  int depth_rows;            /* 3D history depth in rows */
  int peak_hold;             /* 2D: draw the peak-hold line */
  float peak_hold_s, peak_drop_db_s;   /* hold time, then fall rate */
  int avg_rows;              /* 2D: rows averaged (deskHPSDR's Av. Time x fps) */
  int avg_mode;              /* 2D: deskHPSDR's averaging kinds: 0 None, 1 Recursive, 2 Time window, 3 Log recursive */
  float grid_db;             /* 2D: dB between grid lines (deskHPSDR's panadapter step) */
  int preserve;              /* 2D: deskHPSDR's "Preserve Narrow Peaks" (max of 3 analyzer pixels) */
  float peak_rgb[3];         /* 2D: peak-hold line colour */
  float bg_alpha;            /* 2D: how much of the background picture shows (0: none) */
} droid_view;

void droid_gl_init(void);
void droid_gl_resize(int w, int h);
void droid_gl_draw(const droid_view *v);
void droid_gl_set_background(unsigned tex, int w, int h);

void droid_log(const char *fmt, ...) __attribute__((format(printf, 1, 2)));

#endif
