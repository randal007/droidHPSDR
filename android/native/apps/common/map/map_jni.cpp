/*
 * map_jni.cpp — the world map (world_map.h) for Kotlin's MapNative (WorldMap.kt).
 * GPL v3 or later.
 */
#include "world_map.h"

#include <jni.h>

#define FN(name) Java_io_github_randal007_droidhpsdr_MapNative_##name

static std::string str(JNIEnv *env, jstring s) {
  const char *c = s ? env->GetStringUTFChars(s, nullptr) : nullptr;
  std::string out = c ? c : "";
  if (c) env->ReleaseStringUTFChars(s, c);
  return out;
}

static jdoubleArray doubles(JNIEnv *env, const double *d, size_t n) {
  jdoubleArray a = env->NewDoubleArray((jsize)n);
  if (a) env->SetDoubleArrayRegion(a, 0, (jsize)n, d);
  return a;
}

static jdoubleArray view(JNIEnv *env, const droidmap::View &v) {
  const double d[3] = {v.lon, v.merc, v.px};
  return doubles(env, d, 3);
}

extern "C" {

JNIEXPORT jboolean JNICALL FN(load)(JNIEnv *env, jobject, jbyteArray cty) {
  std::string c((size_t)env->GetArrayLength(cty), '\0');
  env->GetByteArrayRegion(cty, 0, (jsize)c.size(), reinterpret_cast<jbyte *>(&c[0]));
  return droidmap::load(c);
}

/* lat \t lon \t merc \t approx \t continent \t where; "" if it can't be placed */
JNIEXPORT jstring JNICALL FN(place)(JNIEnv *env, jobject, jstring call, jstring grid) {
  droidmap::Place p;
  if (!droidmap::place(str(env, call), str(env, grid), p)) return env->NewStringUTF("");
  std::string s = std::to_string(p.lat) + "\t" + std::to_string(p.lon) + "\t" + std::to_string(p.merc) + "\t" +
                  (p.approx ? "1" : "0") + "\t" + p.continent + "\t" + p.where;
  return env->NewStringUTF(s.c_str());
}

JNIEXPORT jstring JNICALL FN(continent)(JNIEnv *env, jobject, jstring call, jstring grid) {
  return env->NewStringUTF(droidmap::continent(str(env, call), str(env, grid)).c_str());
}

JNIEXPORT jstring JNICALL FN(country)(JNIEnv *env, jobject, jstring call) {
  return env->NewStringUTF(droidmap::country(str(env, call)).c_str());
}

/* pts: lat, lon pairs; gives lon, merc, px */
JNIEXPORT jdoubleArray JNICALL FN(fit)(JNIEnv *env, jobject, jdouble lat, jdouble lon, jdoubleArray pts, jint w, jint h) {
  std::vector<double> p((size_t)env->GetArrayLength(pts));
  env->GetDoubleArrayRegion(pts, 0, (jsize)p.size(), p.data());
  return view(env, droidmap::fit(lat, lon, p, w, h));
}

JNIEXPORT jdoubleArray JNICALL FN(world)(JNIEnv *env, jobject, jdouble lon, jint w, jint h) {
  return view(env, droidmap::world(lon, w, h));
}

JNIEXPORT jdoubleArray JNICALL FN(path)(JNIEnv *env, jobject, jdouble lat1, jdouble lon1, jdouble lat2, jdouble lon2, jint n) {
  auto p = droidmap::path(lat1, lon1, lat2, lon2, n);
  return doubles(env, p.data(), p.size());
}

/* km, degrees */
JNIEXPORT jdoubleArray JNICALL FN(distance)(JNIEnv *env, jobject, jdouble lat1, jdouble lon1, jdouble lat2, jdouble lon2) {
  const double d[2] = {droidmap::distanceKm(lat1, lon1, lat2, lon2), droidmap::bearing(lat1, lon1, lat2, lon2)};
  return doubles(env, d, 2);
}

}  // extern "C"
