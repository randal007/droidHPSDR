/*
 * jni_bridge.c — the one bridge between the Kotlin app and the native core
 * (CLAUDE.md decision 3). Kotlin side: io.github.randal007.droidhpsdr.Native.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <jni.h>
#include <pthread.h>
#include <stdint.h>
#include <unistd.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <android/log.h>

#include "recorder.h"
#include "droid_app.h"
#include "remote_sound.h"
#include "remote_mic.h"
#include "engine_text.h"

void droid_log(const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  __android_log_vprint(ANDROID_LOG_INFO, "droidHPSDR", fmt, ap);
  va_end(ap);
}

/* Upstream prints its messages (t_print) to stdout/stderr, which an app
 * throws away; pipe both into logcat under the tag "deskHPSDR". */
static void *log_pump(void *arg) {
  int fd = (int)(intptr_t)arg;
  char buf[1024];
  size_t used = 0;
  for (;;) {
    ssize_t n = read(fd, buf + used, sizeof buf - 1 - used);
    if (n <= 0) break;
    used += (size_t)n;
    char *start = buf, *nl;
    while ((nl = memchr(start, '\n', used - (size_t)(start - buf))) != NULL) {
      *nl = 0;
      __android_log_write(ANDROID_LOG_INFO, "deskHPSDR", start);
      start = nl + 1;
    }
    used -= (size_t)(start - buf);
    memmove(buf, start, used);
    if (used == sizeof buf - 1) {
      buf[used] = 0;
      __android_log_write(ANDROID_LOG_INFO, "deskHPSDR", buf);
      used = 0;
    }
  }
  return NULL;
}

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *reserved) {
  (void)vm; (void)reserved;
  int p[2];
  if (pipe(p) == 0) {
    setvbuf(stdout, NULL, _IOLBF, 0);
    setvbuf(stderr, NULL, _IONBF, 0);
    dup2(p[1], 1);
    dup2(p[1], 2);
    pthread_t t;
    pthread_create(&t, NULL, log_pump, (void *)(intptr_t)p[0]);
    pthread_detach(t);
  }
  return JNI_VERSION_1_6;
}

#define FN(name) Java_io_github_randal007_droidhpsdr_Native_##name

JNIEXPORT jint JNICALL FN(wisdom)(JNIEnv *env, jobject self, jstring dir) {
  (void)self;
  const char *d = (*env)->GetStringUTFChars(env, dir, NULL);
  char path[512];
  snprintf(path, sizeof path, "%s/", d);   /* WDSP appends the file name directly */
  (*env)->ReleaseStringUTFChars(env, dir, d);
  return droid_wisdom(path);
}

JNIEXPORT jstring JNICALL FN(wisdomStatus)(JNIEnv *env, jobject self) {
  (void)self;
  const char *s = droid_wisdom_status();
  return (*env)->NewStringUTF(env, s ? s : "");
}

/* Returns "" when streaming, else why not. */
JNIEXPORT jstring JNICALL FN(start)(JNIEnv *env, jobject self, jlong freq, jint mode, jdouble lna, jboolean codec,
                                    jint sample_rate, jint pixels, jint fps, jstring ip, jstring props_dir) {
  (void)self;
  droid_start_opts o = { .freq = freq, .mode = mode, .lna_db = lna, .codec = codec, .sample_rate = sample_rate,
                         .pixels = pixels, .fps = fps };
  if (props_dir) {
    const char *s = (*env)->GetStringUTFChars(env, props_dir, NULL);
    snprintf(o.props_dir, sizeof o.props_dir, "%s", s);
    (*env)->ReleaseStringUTFChars(env, props_dir, s);
  }
  if (ip) {
    const char *s = (*env)->GetStringUTFChars(env, ip, NULL);
    snprintf(o.radio_ip, sizeof o.radio_ip, "%s", s);
    (*env)->ReleaseStringUTFChars(env, ip, s);
  }
  char msg[256] = "";
  int rc = droid_radio_start(&o, msg, sizeof msg);
  droid_log("start: %d %s", rc, msg);
  return (*env)->NewStringUTF(env, rc == 0 ? "" : msg);
}

/* the demo band: an IQ recording in place of the radio (playback.c); freq = the recording's centre */
JNIEXPORT jstring JNICALL FN(startPlayback)(JNIEnv *env, jobject self, jstring path, jlong freq, jint mode,
                                            jint pixels, jint fps, jstring props_dir) {
  (void)self;
  droid_start_opts o = { .freq = freq, .mode = mode, .lna_db = 0, .codec = 0, .sample_rate = 192000,
                         .pixels = pixels, .fps = fps };
  const char *s = (*env)->GetStringUTFChars(env, path, NULL);
  snprintf(o.playback, sizeof o.playback, "%s", s);
  (*env)->ReleaseStringUTFChars(env, path, s);
  s = (*env)->GetStringUTFChars(env, props_dir, NULL);
  snprintf(o.props_dir, sizeof o.props_dir, "%s", s);
  (*env)->ReleaseStringUTFChars(env, props_dir, s);
  char msg[256] = "";
  int rc = droid_radio_start(&o, msg, sizeof msg);
  droid_log("playback: %d %s", rc, msg);
  return (*env)->NewStringUTF(env, rc == 0 ? "" : msg);
}

JNIEXPORT void JNICALL FN(stop)(JNIEnv *env, jobject self) { (void)env; (void)self; droid_radio_stop(); }

JNIEXPORT void JNICALL FN(setFrequency)(JNIEnv *env, jobject self, jlong hz) {
  (void)env; (void)self;
  droid_set_frequency(hz);
}
JNIEXPORT void JNICALL FN(setMode)(JNIEnv *env, jobject self, jint mode) {
  (void)env; (void)self;
  droid_set_mode(mode);
}
JNIEXPORT void JNICALL FN(setFilter)(JNIEnv *env, jobject self, jint low, jint high) {
  (void)env; (void)self;
  droid_set_filter(low, high);
}
JNIEXPORT void JNICALL FN(setVolumeDb)(JNIEnv *env, jobject self, jdouble db) {
  (void)env; (void)self;
  droid_set_volume_db(db);
}
JNIEXPORT void JNICALL FN(setRowDelayMs)(JNIEnv *env, jobject self, jint ms) {
  (void)env; (void)self;
  droid_row_delay_us = ms * 1000;
}
JNIEXPORT void JNICALL FN(setZoom)(JNIEnv *env, jobject self, jint zoom) {
  (void)env; (void)self;
  droid_set_zoom(zoom);
}
JNIEXPORT void JNICALL FN(setDisplay)(JNIEnv *env, jobject self, jint fps, jint window, jint detector,
                                      jint fft_size) {
  (void)env; (void)self;
  droid_set_fps(fps);
  droid_set_window(window);
  droid_set_detector(detector);
  droid_set_pan_fft(fft_size);
}
JNIEXPORT void JNICALL FN(setPhoneAudio)(JNIEnv *env, jobject self, jboolean on) {
  (void)env; (void)self;
  droid_set_phone_audio(on);
}
JNIEXPORT void JNICALL FN(setLnaDb)(JNIEnv *env, jobject self, jdouble db) {
  (void)env; (void)self;
  droid_set_lna_db(db);
}

/* droid_status_values(): engine_text.h has the order */
JNIEXPORT void JNICALL FN(status)(JNIEnv *env, jobject self, jdoubleArray out) {
  (void)self;
  jdouble v[DROID_STATUS_N];
  droid_status_values(v);
  (*env)->SetDoubleArrayRegion(env, out, 0, DROID_STATUS_N, v);
}

/* ---- M4: deskHPSDR's VFO, band stack and memory calls ---- */
#define CALL1(name, fn, T) \
  JNIEXPORT void JNICALL FN(name)(JNIEnv *env, jobject self, T a) { (void)env; (void)self; fn(a); }
CALL1(filterPreset, droid_filter_preset, jint)
CALL1(band, droid_band, jint)
CALL1(bandstack, droid_bandstack, jint)
CALL1(vfoOp, droid_vfo_op, jint)
CALL1(ctun, droid_ctun, jboolean)
CALL1(lock, droid_lock, jboolean)
CALL1(step, droid_step, jint)
CALL1(agc, droid_agc, jint)
JNIEXPORT void JNICALL FN(rit)(JNIEnv *env, jobject self, jboolean on, jlong hz) {
  (void)env; (void)self;
  droid_rit(on, hz);
}
/* the Recorder (recorder.h) */
JNIEXPORT void JNICALL FN(recPlay)(JNIEnv *env, jobject self, jboolean on) { rec_play(on); atomic_store(&droid_speaker_mute, on); }
JNIEXPORT void JNICALL FN(recGain)(JNIEnv *env, jobject self, jfloat g) { rec_gain(g); }
JNIEXPORT void JNICALL FN(recOn)(JNIEnv *env, jobject self, jboolean on) { rec_on(on); }
JNIEXPORT jint JNICALL FN(recTake)(JNIEnv *env, jobject self, jshortArray to) {
  jshort *p = (*env)->GetShortArrayElements(env, to, NULL);
  if (!p) return 0;
  int n = rec_take(p, (*env)->GetArrayLength(env, to));
  (*env)->ReleaseShortArrayElements(env, to, p, 0);
  return n;
}
JNIEXPORT void JNICALL FN(memory)(JNIEnv *env, jobject self, jboolean store, jint slot) {
  (void)env; (void)self;
  droid_memory(store, slot);
}
JNIEXPORT void JNICALL FN(save)(JNIEnv *env, jobject self) { (void)env; (void)self; droid_save(); }

/* M6: ANT menu, RIT step, 60 m channels */
JNIEXPORT jint JNICALL FN(bandRxAnt)(JNIEnv *env, jobject self, jint band) { (void)env; (void)self; return droid_band_rx_ant(band); }
JNIEXPORT void JNICALL FN(setBandRxAnt)(JNIEnv *env, jobject self, jint band, jint ant) {
  (void)env; (void)self;
  droid_set_band_rx_ant(band, ant);
}
JNIEXPORT void JNICALL FN(ritStep)(JNIEnv *env, jobject self, jint hz) { (void)env; (void)self; droid_set_rit_step(hz); }
JNIEXPORT jstring JNICALL FN(channels60m)(JNIEnv *env, jobject self) {   /* "freq:width;..." */
  (void)self;
  char out[512];
  droid_text_channels60m(out, sizeof out);
  return (*env)->NewStringUTF(env, out);
}

/* M8: TCI (tci_app.c) */
JNIEXPORT void JNICALL FN(tciSet)(JNIEnv *env, jobject self, jint field, jdouble value) {
  (void)env; (void)self;
  droid_tci_set(field, value);
}
JNIEXPORT void JNICALL FN(tciGet)(JNIEnv *env, jobject self, jdoubleArray out) {
  (void)self;
  double o[TCIS_COUNT] = {0};
  droid_tci_get(o);
  if ((*env)->GetArrayLength(env, out) >= TCIS_COUNT) (*env)->SetDoubleArrayRegion(env, out, 0, TCIS_COUNT, o);
}

/* M8: CAT (cat.c) */
JNIEXPORT void JNICALL FN(catSet)(JNIEnv *env, jobject self, jint field, jdouble value) {
  (void)env; (void)self;
  droid_cat_set(field, value);
}
JNIEXPORT void JNICALL FN(catGet)(JNIEnv *env, jobject self, jdoubleArray out) {
  (void)self;
  double o[CATS_COUNT] = {0};
  droid_cat_get(o);
  if ((*env)->GetArrayLength(env, out) >= CATS_COUNT) (*env)->SetDoubleArrayRegion(env, out, 0, CATS_COUNT, o);
}

/* M8: transverter bands (xvtr.c) */
JNIEXPORT jboolean JNICALL FN(xvtrSet)(JNIEnv *env, jobject self, jint slot, jstring title, jlong min, jlong max, jlong lo,
                                       jlong error, jint gain, jboolean disable_pa, jdouble pa_cal) {
  (void)self;
  const char *s = (*env)->GetStringUTFChars(env, title, NULL);
  if (s == NULL) return JNI_FALSE;
  int ok = droid_xvtr_set(slot, s, min, max, lo, error, gain, disable_pa, pa_cal);
  (*env)->ReleaseStringUTFChars(env, title, s);
  return ok ? JNI_TRUE : JNI_FALSE;
}

/* M8: the OC outputs (oc.c) */
JNIEXPORT void JNICALL FN(ocSet)(JNIEnv *env, jobject self, jint field, jint band, jint value) { (void)env; (void)self; droid_oc_set(field, band, value); }

/* M8: MIDI (midi_app.c) */
JNIEXPORT void JNICALL FN(midiSet)(JNIEnv *env, jobject self, jint field, jdouble value) { (void)env; (void)self; droid_midi_set(field, value); }
JNIEXPORT void JNICALL FN(midiOpen)(JNIEnv *env, jobject self, jint slot) { (void)env; (void)self; droid_midi_open(slot); }
JNIEXPORT void JNICALL FN(midiGone)(JNIEnv *env, jobject self, jint slot) { (void)env; (void)self; droid_midi_gone(slot); }
JNIEXPORT void JNICALL FN(midiBytes)(JNIEnv *env, jobject self, jint slot, jbyteArray msg, jint offset, jint count, jlong nanos) {
  (void)self;
  unsigned char b[512];
  if (offset < 0 || count < 0 || offset > (*env)->GetArrayLength(env, msg) - count) return;
  for (int n; count > 0; offset += n, count -= n) {
    n = count < (int)sizeof b ? count : (int)sizeof b;
    (*env)->GetByteArrayRegion(env, msg, offset, n, (jbyte *)b);
    droid_midi_bytes(slot, b, n, nanos > 0 ? nanos / 1000 : droid_cwp_now());   /* System.nanoTime() is CLOCK_MONOTONIC */
  }
}
JNIEXPORT jint JNICALL FN(midiRefused)(JNIEnv *env, jobject self) { (void)env; (void)self; return droid_midi_refused(); }
JNIEXPORT jboolean JNICALL FN(midiAssign)(JNIEnv *env, jobject self, jintArray v) {
  (void)self;
  jint a[MIDI_ASSIGN];
  if ((*env)->GetArrayLength(env, v) != MIDI_ASSIGN) return JNI_FALSE;
  (*env)->GetIntArrayRegion(env, v, 0, MIDI_ASSIGN, a);
  return droid_midi_assign((const int *)a) ? JNI_TRUE : JNI_FALSE;
}
JNIEXPORT void JNICALL FN(midiDelete)(JNIEnv *env, jobject self, jint event, jint channel, jint note) {
  (void)env; (void)self;
  droid_midi_delete(event, channel, note);
}
JNIEXPORT void JNICALL FN(midiClear)(JNIEnv *env, jobject self) { (void)env; (void)self; droid_midi_clear(); }
static jstring long_text(JNIEnv *env, void (*fill)(char *, size_t)) {
  const size_t n = 65536;
  char *b = malloc(n);
  if (b == NULL) return (*env)->NewStringUTF(env, "");
  fill(b, n);
  jstring s = (*env)->NewStringUTF(env, b);
  free(b);
  return s;
}
JNIEXPORT jstring JNICALL FN(midiList)(JNIEnv *env, jobject self) { (void)self; return long_text(env, droid_midi_list); }
JNIEXPORT jstring JNICALL FN(spotsTake)(JNIEnv *env, jobject self) { (void)self; return long_text(env, droid_spots_take); }
JNIEXPORT jstring JNICALL FN(xvtrGet)(JNIEnv *env, jobject self) { (void)self; return long_text(env, droid_xvtr_get); }
JNIEXPORT jstring JNICALL FN(ocGet)(JNIEnv *env, jobject self) { (void)self; return long_text(env, droid_oc_get); }
JNIEXPORT jstring JNICALL FN(midiActions)(JNIEnv *env, jobject self) { (void)self; return long_text(env, droid_midi_actions); }
JNIEXPORT void JNICALL FN(midiLearn)(JNIEnv *env, jobject self, jboolean on) { (void)env; (void)self; droid_midi_learn(on); }
JNIEXPORT void JNICALL FN(midiLearned)(JNIEnv *env, jobject self, jintArray out) {
  (void)self;
  int o[MIDI_LEARNED];
  droid_midi_learned(o);
  if ((*env)->GetArrayLength(env, out) >= MIDI_LEARNED) (*env)->SetIntArrayRegion(env, out, 0, MIDI_LEARNED, (const jint *)o);
}

/* M6: HL2 settings and setup */
JNIEXPORT void JNICALL FN(hl2Set)(JNIEnv *env, jobject self, jint field, jdouble value) {
  (void)env; (void)self;
  droid_hl2_set(field, value);
}
JNIEXPORT jstring JNICALL FN(hl2Info)(JNIEnv *env, jobject self) {   /* iob|pico|lpf|gateware */
  (void)self;
  char out[64];
  droid_text_hl2info(out, sizeof out);
  return (*env)->NewStringUTF(env, out);
}
/* the setup actions block up to a few seconds (UDP with retries): call them off the main thread.
 * They return "" when done, or the error text; hl2Flags returns the flags byte as text, or "!error". */
JNIEXPORT jstring JNICALL FN(hl2Reboot)(JNIEnv *env, jobject self) {
  (void)self;
  char e[256];
  droid_hl2_reboot(e, sizeof e);
  return (*env)->NewStringUTF(env, e);
}
JNIEXPORT jstring JNICALL FN(hl2Dhcp)(JNIEnv *env, jobject self) {
  (void)self;
  char e[256];
  droid_hl2_set_dhcp(e, sizeof e);
  return (*env)->NewStringUTF(env, e);
}
JNIEXPORT jstring JNICALL FN(hl2Mac)(JNIEnv *env, jobject self, jint a, jint b) {
  (void)self;
  char e[256];
  droid_hl2_set_mac(a, b, e, sizeof e);
  return (*env)->NewStringUTF(env, e);
}
JNIEXPORT jstring JNICALL FN(hl2Flags)(JNIEnv *env, jobject self) {
  (void)self;
  char e[256], out[260];
  int f;
  if (droid_hl2_read_flags(&f, e, sizeof e) == 0) snprintf(out, sizeof out, "%d", f);
  else snprintf(out, sizeof out, "!%s", e);
  return (*env)->NewStringUTF(env, out);
}

/* M5: receive DSP fields (dsp.c) */
JNIEXPORT void JNICALL FN(dspSet)(JNIEnv *env, jobject self, jint field, jdouble value) {
  (void)env; (void)self;
  droid_dsp_set(field, value);
}
JNIEXPORT jint JNICALL FN(dspGet)(JNIEnv *env, jobject self, jdoubleArray out) {
  (void)self;
  double v[128];
  int n = droid_dsp_count();
  if (n > 128) n = 128;
  droid_dsp_get(v);
  jsize len = (*env)->GetArrayLength(env, out);
  if (len < n) n = len;
  (*env)->SetDoubleArrayRegion(env, out, 0, n, v);
  return n;
}

/* M7: transmit fields (transmit.c, droid_app.h TX_* / TXS_*) */
JNIEXPORT void JNICALL FN(txSet)(JNIEnv *env, jobject self, jint field, jdouble value) {
  (void)env; (void)self;
  droid_tx_set(field, value);
}
JNIEXPORT jint JNICALL FN(txGet)(JNIEnv *env, jobject self, jdoubleArray out) {
  (void)self;
  double v[TX_COUNT];
  droid_tx_get(v);
  jsize n = (*env)->GetArrayLength(env, out);
  if (n > TX_COUNT) n = TX_COUNT;
  (*env)->SetDoubleArrayRegion(env, out, 0, n, v);
  return n;
}
/* M7 step 4: PureSignal's AmpView data (puresignal.c, PSD_* offsets) */
JNIEXPORT jint JNICALL FN(psDisp)(JNIEnv *env, jobject self, jfloatArray out) {
  (void)self;
  static float v[PSD_COUNT];
  static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
  jsize n = (*env)->GetArrayLength(env, out);
  if (n < PSD_COUNT) return 0;
  pthread_mutex_lock(&lock);
  int r = droid_ps_disp(v, PSD_COUNT);
  if (r > 0) (*env)->SetFloatArrayRegion(env, out, 0, r, v);
  pthread_mutex_unlock(&lock);
  return r;
}
JNIEXPORT void JNICALL FN(micRoute)(JNIEnv *env, jobject self, jint device, jboolean bluetooth) {
  (void)env; (void)self;
  droid_mic_route(device, bluetooth);
}

/* Lists as text, one entry per line, fields split by '|'. */
static jstring text(JNIEnv *env, const char *s) { return (*env)->NewStringUTF(env, s); }

JNIEXPORT jstring JNICALL FN(filters)(JNIEnv *env, jobject self, jint mode) {
  (void)self;
  char out[1024];
  droid_text_filters(mode, out, sizeof out);
  return text(env, out);
}

JNIEXPORT jstring JNICALL FN(bands)(JNIEnv *env, jobject self) {
  (void)self;
  char out[4096];
  droid_text_bands(out, sizeof out);
  return text(env, out);
}

/* first line: current entry; then freq|mode|filter */
JNIEXPORT jstring JNICALL FN(bandstackEntries)(JNIEnv *env, jobject self, jint band) {
  (void)self;
  char out[1024];
  droid_text_bandstack(band, out, sizeof out);
  return text(env, out);
}

JNIEXPORT jstring JNICALL FN(memories)(JNIEnv *env, jobject self) {
  (void)self;
  char out[1024];
  droid_text_memories(out, sizeof out);
  return text(env, out);
}

/* out = [f0, dB0, f1, dB1, ...]; returns how many peaks */
JNIEXPORT jint JNICALL FN(peaks)(JNIEnv *env, jobject self, jdouble view_lo, jdouble view_hi, jdouble pb_lo,
                                 jdouble pb_hi, jint num, jint divider, jboolean hide_noise, jdouble percentile,
                                 jdoubleArray out) {
  (void)self;
  double f[32];
  float d[32];
  int n = droid_peaks(view_lo, view_hi, pb_lo, pb_hi, num, divider, hide_noise, percentile, f, d);
  jdouble v[64];
  for (int i = 0; i < n; i++) {
    v[2 * i] = f[i];
    v[2 * i + 1] = d[i];
  }
  if (n > 0) (*env)->SetDoubleArrayRegion(env, out, 0, 2 * n, v);
  return n;
}

/* Remote: a waterfall row from the server (RemoteEngine.kt), into the same queue the renderer drains */
JNIEXPORT void JNICALL FN(rowsPush)(JNIEnv *env, jobject self, jfloatArray db, jint width, jdouble fmin, jdouble hzpp) {
  (void)self;
  static float b[DROID_ROW_MAX];   /* only RemoteEngine's row thread calls */
  jsize n = (*env)->GetArrayLength(env, db);
  if (width > n) width = n;
  if (width > DROID_ROW_MAX) width = DROID_ROW_MAX;
  if (width <= 0) return;
  (*env)->GetFloatArrayRegion(env, db, 0, width, b);
  droid_rows_push(b, 0.0f, width, fmin, hzpp, fmin + width * hzpp / 2);
}

/* Remote: a TX spectrum row from the server (RemoteEngine.kt): drawn as in Direct (gl_render.c) */
JNIEXPORT void JNICALL FN(txRowPush)(JNIEnv *env, jobject self, jfloatArray db, jint width, jdouble fmin, jdouble hzpp) {
  (void)self;
  static float b[DROID_ROW_MAX];   /* only RemoteEngine's row thread calls */
  jsize n = (*env)->GetArrayLength(env, db);
  if (width > n) width = n;
  if (width > DROID_ROW_MAX) width = DROID_ROW_MAX;
  if (width <= 0) return;
  (*env)->GetFloatArrayRegion(env, db, 0, width, b);
  droid_tx_row_push(b, width, fmin, hzpp);
}

JNIEXPORT void JNICALL FN(setRemoteOnAir)(JNIEnv *env, jobject self, jboolean on) {
  (void)env; (void)self;
  droid_tx_set_remote_on_air(on);
}

JNIEXPORT void JNICALL FN(remoteSound)(JNIEnv *env, jobject self, jboolean on) {
  (void)env; (void)self;
  droid_remote_sound(on);
}

JNIEXPORT void JNICALL FN(remoteReserve)(JNIEnv *env, jobject self, jint ms) {
  (void)env; (void)self;
  rs_set_reserve(ms);
}

JNIEXPORT void JNICALL FN(remoteMonitor)(JNIEnv *env, jobject self, jboolean on) {
  (void)env; (void)self;
  rs_monitor(on);
}

JNIEXPORT void JNICALL FN(remoteSoundPacket)(JNIEnv *env, jobject self, jlong seq, jbyteArray data, jint off, jint len) {
  (void)self;
  uint8_t b[1500];
  if (len <= 0 || len > (jint)sizeof b || off < 0 || off + len > (*env)->GetArrayLength(env, data)) return;
  (*env)->GetByteArrayRegion(env, data, off, len, (jbyte *)b);
  droid_remote_sound_packet((uint32_t)seq, b, len);
}

/* link 8: the phone silent during an over with the HL2+ jack as the mic (a hand mic beside it would hear the band;
 * MON to headphones still plays, as with the phone's mic) */
JNIEXPORT void JNICALL FN(remoteMute)(JNIEnv *env, jobject self, jboolean on) {
  (void)env; (void)self;
  rs_mute(on);
}

/* remote voice (7d): the mic on or off; the next Opus packet into buf (its length, 0 none yet, -1 stopped) */
JNIEXPORT jboolean JNICALL FN(remoteMic)(JNIEnv *env, jobject self, jboolean on) {
  (void)env; (void)self;
  if (on) rs_mute(1);   /* the speaker must not play the band into the open mic: silent before it opens */
  int ok = droid_remote_mic(on);
  if (!on) rs_mute(0);
  return ok ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jint JNICALL FN(remoteMicNext)(JNIEnv *env, jobject self, jbyteArray buf, jint timeoutMs) {
  (void)self;
  uint8_t b[400];
  int n = droid_remote_mic_next(b, (int)sizeof b, timeoutMs);
  if (n > 0) {
    if (n > (*env)->GetArrayLength(env, buf)) return 0;
    (*env)->SetByteArrayRegion(env, buf, 0, n, (const jbyte *)b);
  }
  return n;
}

JNIEXPORT void JNICALL FN(demoStart)(JNIEnv *env, jobject self) { (void)env; (void)self; droid_demo_start(); }
JNIEXPORT void JNICALL FN(demoStop)(JNIEnv *env, jobject self) { (void)env; (void)self; droid_demo_stop(); }
JNIEXPORT void JNICALL FN(demoSetFrequency)(JNIEnv *env, jobject self, jlong hz) {
  (void)env; (void)self;
  droid_demo_set_frequency(hz);
}
JNIEXPORT void JNICALL FN(demoSetFps)(JNIEnv *env, jobject self, jint fps) {
  (void)env; (void)self;
  droid_demo_set_fps(fps);
}

JNIEXPORT void JNICALL FN(glInit)(JNIEnv *env, jobject self) { (void)env; (void)self; droid_gl_init(); }
JNIEXPORT void JNICALL FN(glResize)(JNIEnv *env, jobject self, jint w, jint h) {
  (void)env; (void)self;
  droid_gl_resize(w, h);
}
JNIEXPORT void JNICALL FN(glSetBackground)(JNIEnv *env, jobject self, jint tex, jint w, jint h) {
  (void)env; (void)self;
  droid_gl_set_background((unsigned)tex, w, h);
}
JNIEXPORT void JNICALL FN(glDraw)(JNIEnv *env, jobject self, jdouble lo, jdouble hi, jdouble split, jint style,
                                  jfloat floor_db, jfloat range_db, jfloat wf_lo, jfloat wf_hi, jboolean flat,
                                  jfloat pan_lo, jfloat pan_hi, jint wf_theme, jint depth_rows, jboolean peak_hold,
                                  jfloat hold_s, jfloat drop_db_s, jint avg_rows, jint avg_mode, jfloat grid_db,
                                  jboolean preserve, jint peak_argb, jfloat bg_alpha) {
  (void)env; (void)self;
  droid_view v = { .view_lo = lo, .view_hi = hi, .split = split, .style = style, .floor_db = floor_db,
                   .range_db = range_db, .wf_lo = wf_lo, .wf_hi = wf_hi, .flat = flat, .pan_lo = pan_lo,
                   .pan_hi = pan_hi, .wf_theme = wf_theme, .depth_rows = depth_rows, .peak_hold = peak_hold,
                   .peak_hold_s = hold_s, .peak_drop_db_s = drop_db_s, .avg_rows = avg_rows,
                   .avg_mode = avg_mode, .grid_db = grid_db, .preserve = preserve, .bg_alpha = bg_alpha,
                   .peak_rgb = { ((peak_argb >> 16) & 255) / 255.0f, ((peak_argb >> 8) & 255) / 255.0f,
                                 (peak_argb & 255) / 255.0f } };
  droid_gl_draw(&v);
}

/* PureSignal only over USB Ethernet, and the link check (netcheck.c). Phone-only: never on the remote engine. */
JNIEXPORT void JNICALL FN(setPsLink)(JNIEnv *env, jobject self, jboolean ethernet, jstring dir) {
  (void)self;
  const char *d = dir ? (*env)->GetStringUTFChars(env, dir, NULL) : NULL;
  droid_netcheck_set_link(ethernet, d);
  if (d) (*env)->ReleaseStringUTFChars(env, dir, d);
}
JNIEXPORT void JNICALL FN(netCheckReset)(JNIEnv *env, jobject self) { (void)env; (void)self; droid_netcheck_reset(); }
JNIEXPORT void JNICALL FN(setNetBoost)(JNIEnv *env, jobject self, jboolean on) { (void)env; (void)self; droid_netcheck_set_boost(on); }
JNIEXPORT void JNICALL FN(netCheckForget)(JNIEnv *env, jobject self) { (void)env; (void)self; droid_netcheck_forget(); }
JNIEXPORT void JNICALL FN(netCheckLinkLost)(JNIEnv *env, jobject self) { (void)env; (void)self; droid_netcheck_link_lost(); }
JNIEXPORT void JNICALL FN(netCheck)(JNIEnv *env, jobject self, jdoubleArray out) {
  (void)self;
  double o[NC_COUNT] = {0};
  droid_netcheck_get(o);
  if ((*env)->GetArrayLength(env, out) >= NC_COUNT) (*env)->SetDoubleArrayRegion(env, out, 0, NC_COUNT, o);
}

/* ---- the apps (docs/APPS-PLAN.md): FT8's decoder and the shared audio waterfall ---- */
#include "ft8_app.h"
#include "audio_wf.h"
#include "ft8_tx.h"
#include "js8_app.h"
#include "wspr_app.h"

/* the JS8 app (apps/js8/js8_app.h): commands and events as text */
JNIEXPORT void JNICALL FN(js8Dir)(JNIEnv *env, jobject self, jstring dir) {
  (void)self;
  const char *d = (*env)->GetStringUTFChars(env, dir, NULL);
  if (!d) return;
  droid_js8_dir(d);
  (*env)->ReleaseStringUTFChars(env, dir, d);
}
JNIEXPORT void JNICALL FN(js8On)(JNIEnv *env, jobject self, jboolean on) { (void)env; (void)self; droid_js8_on(on); }
static void app_cmd(JNIEnv *env, jbyteArray cmd, void (*to)(const char *)) {   /* UTF-8 bytes: Java's own strings aren't */
  jsize n = (*env)->GetArrayLength(env, cmd);
  char *b = malloc((size_t)n + 1);
  if (!b) return;
  (*env)->GetByteArrayRegion(env, cmd, 0, n, (jbyte *)b);
  b[n] = 0;
  to(b);
  free(b);
}
static jbyteArray app_events(JNIEnv *env, char *t) {
  jsize n = t ? (jsize)strlen(t) : 0;
  jbyteArray a = (*env)->NewByteArray(env, n);
  if (a && n) (*env)->SetByteArrayRegion(env, a, 0, n, (const jbyte *)t);
  free(t);
  return a;
}
JNIEXPORT void JNICALL FN(js8Cmd)(JNIEnv *env, jobject self, jbyteArray cmd) { (void)self; app_cmd(env, cmd, droid_js8_cmd); }
JNIEXPORT jbyteArray JNICALL FN(js8Events)(JNIEnv *env, jobject self) { (void)self; return app_events(env, droid_js8_take()); }

/* the WSPR app (apps/wspr/wspr_app.h), the same way */
JNIEXPORT void JNICALL FN(wsprOn)(JNIEnv *env, jobject self, jboolean on) { (void)env; (void)self; droid_wspr_on(on); }
JNIEXPORT void JNICALL FN(wsprCmd)(JNIEnv *env, jobject self, jbyteArray cmd) { (void)self; app_cmd(env, cmd, droid_wspr_cmd); }
JNIEXPORT jbyteArray JNICALL FN(wsprEvents)(JNIEnv *env, jobject self) { (void)self; return app_events(env, droid_wspr_take()); }

/* the newer apps (apps/common/apps.h), by their id; NULL and off: whichever is open */
#include "apps.h"
#include "rade_mode.h"
#include "finder_app.h"
JNIEXPORT void JNICALL FN(appOn)(JNIEnv *env, jobject self, jstring id, jboolean on) {
  (void)self;
  const char *a = id ? (*env)->GetStringUTFChars(env, id, NULL) : NULL;
  droid_app_on(a, on);
  if (a) (*env)->ReleaseStringUTFChars(env, id, a);
}
JNIEXPORT void JNICALL FN(appCmd)(JNIEnv *env, jobject self, jstring id, jbyteArray cmd) {
  (void)self;
  const char *a = (*env)->GetStringUTFChars(env, id, NULL);
  jsize n = (*env)->GetArrayLength(env, cmd);
  char *b = malloc((size_t)n + 1);
  if (a && b) {
    (*env)->GetByteArrayRegion(env, cmd, 0, n, (jbyte *)b);
    b[n] = 0;
    droid_app_cmd(a, b);
  }
  free(b);
  if (a) (*env)->ReleaseStringUTFChars(env, id, a);
}
JNIEXPORT jbyteArray JNICALL FN(appEvents)(JNIEnv *env, jobject self, jstring id) {
  (void)self;
  const char *a = (*env)->GetStringUTFChars(env, id, NULL);
  char *t = a ? droid_app_take(a) : NULL;
  if (a) (*env)->ReleaseStringUTFChars(env, id, a);
  return app_events(env, t);
}

JNIEXPORT void JNICALL FN(ft8Cmd)(JNIEnv *env, jobject self, jstring cmd) {
  (void)self;
  const char *c = (*env)->GetStringUTFChars(env, cmd, NULL);
  if (!c) return;
  droid_ft8_cmd(c);
  (*env)->ReleaseStringUTFChars(env, cmd, c);
}
JNIEXPORT jstring JNICALL FN(ft8TxState)(JNIEnv *env, jobject self) {
  (void)self;
  char b[256];
  droid_ft8_tx_state(b, sizeof b);
  return (*env)->NewStringUTF(env, b);
}
JNIEXPORT void JNICALL FN(ft8On)(JNIEnv *env, jobject self, jboolean on) { (void)env; (void)self; droid_ft8_on(on); }
JNIEXPORT void JNICALL FN(ft8Settings)(JNIEnv *env, jobject self, jint depth, jint fmin, jint fmax, jint rx, jstring my,
                                       jstring his, jstring grid) {
  (void)self;
  const char *m = (*env)->GetStringUTFChars(env, my, NULL), *h = (*env)->GetStringUTFChars(env, his, NULL),
             *g = (*env)->GetStringUTFChars(env, grid, NULL);
  droid_ft8_settings(depth, fmin, fmax, rx, m, h, g);
  (*env)->ReleaseStringUTFChars(env, my, m);
  (*env)->ReleaseStringUTFChars(env, his, h);
  (*env)->ReleaseStringUTFChars(env, grid, g);
}
/* the decodes since the last call (one screen takes them) */
JNIEXPORT jstring JNICALL FN(ft8Take)(JNIEnv *env, jobject self) {
  (void)self;
  static uint64_t last;
  static char buf[65536];
  last = droid_ft8_lines(last, buf, sizeof buf);
  return (*env)->NewStringUTF(env, buf);
}
JNIEXPORT jstring JNICALL FN(ft8Status)(JNIEnv *env, jobject self) {
  (void)self;
  char b[128];
  droid_ft8_status(b, sizeof b);
  return (*env)->NewStringUTF(env, b);
}
JNIEXPORT void JNICALL FN(finderOn)(JNIEnv *env, jobject self, jboolean on) { (void)env; (void)self; droid_finder_on(on); }
JNIEXPORT jstring JNICALL FN(finderList)(JNIEnv *env, jobject self) { (void)self; return long_text(env, droid_finder_text); }
JNIEXPORT void JNICALL FN(radeCmd)(JNIEnv *env, jobject self, jstring cmd) {
  (void)self;
  const char *c = (*env)->GetStringUTFChars(env, cmd, NULL);
  if (c) droid_rade_cmd(c);
  if (c) (*env)->ReleaseStringUTFChars(env, cmd, c);
}
JNIEXPORT jstring JNICALL FN(radeState)(JNIEnv *env, jobject self) {
  (void)self;
  char b[128];
  droid_rade_state(b, sizeof b);
  return (*env)->NewStringUTF(env, b);
}
JNIEXPORT void JNICALL FN(phoneBeep)(JNIEnv *env, jobject self, jint n) {
  (void)env; (void)self;
  droid_phone_beep(n);
}
JNIEXPORT void JNICALL FN(cwSideReady)(JNIEnv *env, jobject self, jint hz, jint level) { (void)env; (void)self; droid_cw_side_ready(hz, level); }
JNIEXPORT void JNICALL FN(cwSideKey)(JNIEnv *env, jobject self, jboolean down) { (void)env; (void)self; droid_cw_side_key(down); }
JNIEXPORT void JNICALL FN(cwSideClose)(JNIEnv *env, jobject self) { (void)env; (void)self; droid_cw_side_close(); }
/* the audio waterfall's rows since the last call */
JNIEXPORT jbyteArray JNICALL FN(awfTake)(JNIEnv *env, jobject self) {
  (void)self;
  static uint64_t last;
  static uint8_t buf[AWF_KEEP * AWF_PACKED];
  int n = awf_pack(&last, buf, sizeof buf);
  jbyteArray a = (*env)->NewByteArray(env, n);
  if (a && n) (*env)->SetByteArrayRegion(env, a, 0, n, (const jbyte *)buf);
  return a;
}
