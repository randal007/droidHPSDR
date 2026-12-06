/*
 * json-c/json.h — droidHPSDR compat shim, NOT json-c.
 *
 * rigctl.c uses json-c only for two UDP monitors (the RX200 wattmeter and an
 * LPF box) that droidHPSDR doesn't start: nothing parses, so nothing shows.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#ifndef DROID_COMPAT_JSON_H
#define DROID_COMPAT_JSON_H
typedef struct json_object json_object;
enum json_type { json_type_object };
static inline struct json_object *json_tokener_parse(const char *s) { (void)s; return 0; }
static inline int json_object_is_type(struct json_object *o, enum json_type t) { (void)o; (void)t; return 0; }
static inline int json_object_object_get_ex(struct json_object *o, const char *k, struct json_object **v) {
  (void)o; (void)k; (void)v;
  return 0;
}
static inline const char *json_object_get_string(struct json_object *o) { (void)o; return ""; }
static inline int json_object_put(struct json_object *o) { (void)o; return 0; }
#endif
