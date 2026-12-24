/*
 * wefax_jni.c — what the phone does itself with a chart it has kept (Kotlin's WefaxNative, Wefax.kt): straighten it, clean it.
 * GPL v3 or later.
 */
#include "wefax_app.h"

#include <jni.h>

#define FN(name) Java_io_github_randal007_droidhpsdr_WefaxNative_##name

/* how sure (0: no), shift, slant */
JNIEXPORT jdoubleArray JNICALL FN(straight)(JNIEnv *env, jobject self, jbyteArray g, jint rows, jboolean asked, jdouble slant) {
  (void)self;
  double d[3] = { 0, 0, slant };
  jbyte *p = (*env)->GetArrayLength(env, g) >= rows * WF_W ? (*env)->GetByteArrayElements(env, g, NULL) : NULL;
  if (p) { d[0] = wf_straight((const uint8_t *)p, rows, asked, &d[2], &d[1]); (*env)->ReleaseByteArrayElements(env, g, p, JNI_ABORT); }
  jdoubleArray a = (*env)->NewDoubleArray(env, 3);
  if (a) (*env)->SetDoubleArrayRegion(env, a, 0, 3, d);
  return a;
}
/* a picture w wide, cut into its lines, cleaned in place. false: it couldn't, or was stopped */
JNIEXPORT jboolean JNICALL FN(clean)(JNIEnv *env, jobject self, jbyteArray g, jint w, jint h, jint threads) {
  (void)self;
  if (w < 8 || h < 8 || (*env)->GetArrayLength(env, g) < w * h) return JNI_FALSE;
  jbyte *p = (*env)->GetByteArrayElements(env, g, NULL);
  if (!p) return JNI_FALSE;
  int r = wf_clean((uint8_t *)p, w, h, threads);
  (*env)->ReleaseByteArrayElements(env, g, p, r ? JNI_ABORT : 0);
  return r == 0;
}
JNIEXPORT jint JNICALL FN(cleaned)(JNIEnv *env, jobject self) { (void)env; (void)self; return wf_clean_part(); }
