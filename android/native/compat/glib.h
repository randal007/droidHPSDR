/*
 * glib.h — droidHPSDR compat shim, NOT GLib.
 *
 * Just enough of GLib's API for the upstream deskHPSDR files that droidHPSDR
 * compiles unchanged (old_protocol.c, receiver.c, ...). Locks and threads
 * are plain pthreads. Main-loop calls (g_idle_add, timeouts) go to a small
 * queue that the host program drains on its own thread; see glib_compat.c.
 *
 * Every file in one build must include this same header: GMutex is embedded
 * by value in upstream structs, so all of them must agree on its size.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#ifndef DROID_COMPAT_GLIB_H
#define DROID_COMPAT_GLIB_H

#include <pthread.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <unistd.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef int gboolean;
typedef char gchar;
typedef unsigned char guchar;
typedef int gint;
typedef unsigned int guint;
typedef short gshort;
typedef unsigned short gushort;
typedef long glong;
typedef unsigned long gulong;
typedef int8_t gint8;
typedef uint8_t guint8;
typedef int16_t gint16;
typedef uint16_t guint16;
typedef int32_t gint32;
typedef uint32_t guint32;
typedef int64_t gint64;
typedef uint64_t guint64;
typedef float gfloat;
typedef double gdouble;
typedef size_t gsize;
typedef ssize_t gssize;
typedef void *gpointer;
typedef const void *gconstpointer;

#ifndef TRUE
#define TRUE 1
#endif
#ifndef FALSE
#define FALSE 0
#endif
#ifndef MIN
#define MIN(a, b) (((a) < (b)) ? (a) : (b))
#endif
#ifndef MAX
#define MAX(a, b) (((a) > (b)) ? (a) : (b))
#endif
#ifndef CLAMP
#define CLAMP(x, lo, hi) (((x) > (hi)) ? (hi) : (((x) < (lo)) ? (lo) : (x)))
#endif
#define G_N_ELEMENTS(arr) (sizeof(arr) / sizeof((arr)[0]))
#define G_GNUC_UNUSED __attribute__((unused))
#define G_GNUC_PRINTF(f, a) __attribute__((format(printf, f, a)))
#define G_LIKELY(x) __builtin_expect(!!(x), 1)
#define G_UNLIKELY(x) __builtin_expect(!!(x), 0)
#define GINT_TO_POINTER(i) ((gpointer)(intptr_t)(i))
#define GPOINTER_TO_INT(p) ((gint)(intptr_t)(p))
#define GUINT_TO_POINTER(u) ((gpointer)(uintptr_t)(u))
#define GPOINTER_TO_UINT(p) ((guint)(uintptr_t)(p))
#define G_SOURCE_REMOVE FALSE
#define G_SOURCE_CONTINUE TRUE
#define G_PRIORITY_HIGH -100
#define G_PRIORITY_DEFAULT 0
#define G_PRIORITY_HIGH_IDLE 100
#define G_PRIORITY_DEFAULT_IDLE 200
#define G_USEC_PER_SEC 1000000

typedef gboolean (*GSourceFunc)(gpointer user_data);
typedef gpointer (*GThreadFunc)(gpointer data);
typedef void (*GDestroyNotify)(gpointer data);

/* ---- memory ---- */
#define g_malloc(n) malloc(n)
#define g_malloc0(n) calloc(1, (n))
#define g_realloc(p, n) realloc((p), (n))
static inline void g_free(gpointer p) { free(p); }   /* a function: tci.c passes it on */
#define g_free_sized(p, n) free(p)
static inline gpointer g_malloc_n(gsize n, gsize size) { return malloc(n * size); }
static inline gpointer g_malloc0_n(gsize n, gsize size) { return calloc(n, size); }
#define g_new(type, n) ((type *)g_malloc_n((n), sizeof(type)))
#define g_new0(type, n) ((type *)g_malloc0_n((n), sizeof(type)))
static inline gchar *g_strdup(const gchar *s) { return s ? strdup(s) : NULL; }
/* GLib's NULL-safe strcmp (NULL sorts first); tci.c since deskHPSDR 70ad1f52 */
static inline int g_strcmp0(const char *a, const char *b) { return a == b ? 0 : !a ? -1 : !b ? 1 : strcmp(a, b); }
/* property.c: the backup file name */
__attribute__((format(printf, 1, 2))) static inline gchar *g_strdup_printf(const gchar *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  char *out = NULL;
  if (vasprintf(&out, fmt, ap) < 0) out = NULL;
  va_end(ap);
  return out;
}
gsize g_strlcpy(gchar *dest, const gchar *src, gsize dest_size);
gsize g_strlcat(gchar *dest, const gchar *src, gsize dest_size);
static inline gdouble g_ascii_strtod(const gchar *s, gchar **end) { return strtod(s, end); }   /* Android's C locale */

/* ---- locks ---- */
typedef struct { pthread_mutex_t m; } GMutex;
typedef struct { pthread_mutex_t m; } GRecMutex;
typedef struct { pthread_cond_t c; } GCond;
void g_mutex_init(GMutex *mutex);
static inline void g_mutex_clear(GMutex *mutex) { pthread_mutex_destroy(&mutex->m); }
static inline void g_mutex_lock(GMutex *mutex) { pthread_mutex_lock(&mutex->m); }
static inline void g_mutex_unlock(GMutex *mutex) { pthread_mutex_unlock(&mutex->m); }
static inline gboolean g_mutex_trylock(GMutex *mutex) { return pthread_mutex_trylock(&mutex->m) == 0; }
void g_rec_mutex_init(GRecMutex *mutex);
static inline void g_rec_mutex_lock(GRecMutex *mutex) { pthread_mutex_lock(&mutex->m); }
static inline void g_rec_mutex_unlock(GRecMutex *mutex) { pthread_mutex_unlock(&mutex->m); }
static inline void g_cond_init(GCond *cond) { pthread_cond_init(&cond->c, NULL); }
static inline void g_cond_signal(GCond *cond) { pthread_cond_signal(&cond->c); }
static inline void g_cond_wait(GCond *cond, GMutex *mutex) { pthread_cond_wait(&cond->c, &mutex->m); }
static inline void g_cond_broadcast(GCond *cond) { pthread_cond_broadcast(&cond->c); }

/* ---- atomics (GLib's are full barriers; so are these) ---- */
#define g_atomic_int_inc(p) ((void)__atomic_add_fetch((p), 1, __ATOMIC_SEQ_CST))
#define g_atomic_int_dec_and_test(p) (__atomic_sub_fetch((p), 1, __ATOMIC_SEQ_CST) == 0)
#define g_atomic_int_get(p) __atomic_load_n((p), __ATOMIC_SEQ_CST)
#define g_atomic_int_set(p, v) __atomic_store_n((p), (v), __ATOMIC_SEQ_CST)
#define g_atomic_int_add(p, v) __atomic_fetch_add((p), (v), __ATOMIC_SEQ_CST)
#define g_atomic_int_exchange(p, v) __atomic_exchange_n((p), (v), __ATOMIC_SEQ_CST)
#define g_atomic_int_compare_and_exchange(p, o, n) \
  ({ __typeof__(*(p)) o_ = (o); __atomic_compare_exchange_n((p), &o_, (n), 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST); })

/* ---- threads ---- */
typedef struct _GThread GThread;
GThread *g_thread_new(const gchar *name, GThreadFunc func, gpointer data);
gpointer g_thread_join(GThread *thread);
void g_thread_exit(gpointer retval);
/* only compared with another g_thread_self() */
static inline GThread *g_thread_self(void) { return (GThread *)(uintptr_t)pthread_self(); }
static inline void g_usleep(gulong usec) { usleep(usec); }
gint64 g_get_monotonic_time(void);
gint64 g_get_real_time(void);

/* ---- lists and text (tci.c) ---- */
#define G_PI 3.14159265358979323846
typedef struct _GList GList;
struct _GList { gpointer data; GList *next, *prev; };
GList *g_list_append(GList *list, gpointer data);
GList *g_list_remove(GList *list, gconstpointer data);
GList *g_list_copy(GList *list);
void g_list_free(GList *list);
typedef struct { GList *head, *tail; guint length; } GQueue;
GQueue *g_queue_new(void);
void g_queue_free(GQueue *queue);
void g_queue_push_tail(GQueue *queue, gpointer data);
gpointer g_queue_pop_head(GQueue *queue);
static inline gboolean g_queue_is_empty(GQueue *queue) { return queue->head == NULL; }
static inline guint g_queue_get_length(GQueue *queue) { return queue->length; }
gpointer g_memdup2(gconstpointer mem, gsize size);
gchar *g_strrstr(const gchar *haystack, const gchar *needle);
static inline gint g_ascii_strcasecmp(const gchar *a, const gchar *b) { return strcasecmp(a, b); }
static inline gint g_ascii_strncasecmp(const gchar *a, const gchar *b, gsize n) { return strncasecmp(a, b, n); }
static inline gchar g_ascii_tolower(gchar c) { return c >= 'A' && c <= 'Z' ? (gchar)(c + 32) : c; }
static inline gint64 g_ascii_strtoll(const gchar *s, gchar **end, guint base) { return strtoll(s, end, (int)base); }
static inline gboolean g_ascii_isspace(gchar c) { return c == ' ' || (c >= '\t' && c <= '\r'); }
static inline gboolean g_str_has_prefix(const gchar *s, const gchar *prefix) { return strncmp(s, prefix, strlen(prefix)) == 0; }

/* ---- a queue between threads (rigctl.c's replies) ---- */
typedef struct _GAsyncQueue GAsyncQueue;
GAsyncQueue *g_async_queue_new(void);
void g_async_queue_push(GAsyncQueue *queue, gpointer data);
gpointer g_async_queue_try_pop(GAsyncQueue *queue);
gpointer g_async_queue_timeout_pop(GAsyncQueue *queue, guint64 timeout_us);
gint g_async_queue_length(GAsyncQueue *queue);

/* ---- starting another program (rigctl.c's rigctld): never on Android, always fails ---- */
typedef pid_t GPid;
typedef struct { gint code; gchar *message; } GError;
enum { G_SPAWN_DEFAULT = 0, G_SPAWN_DO_NOT_REAP_CHILD = 2, G_SPAWN_SEARCH_PATH = 4, G_SPAWN_CHILD_INHERITS_STDIN = 32,
       G_SPAWN_CLOEXEC_PIPES = 256 };
static inline gboolean g_spawn_async(const gchar *dir, gchar **argv, gchar **env, int flags, gpointer setup, gpointer data,
                                     GPid *pid, GError **error) {
  (void)dir; (void)argv; (void)env; (void)flags; (void)setup; (void)data; (void)pid; (void)error;
  return FALSE;
}
static inline gboolean g_spawn_sync(const gchar *dir, gchar **argv, gchar **env, int flags, gpointer setup, gpointer data,
                                    gchar **out, gchar **err, gint *status, GError **error) {
  (void)dir; (void)argv; (void)env; (void)flags; (void)setup; (void)data; (void)out; (void)err; (void)status; (void)error;
  return FALSE;
}
static inline void g_error_free(GError *error) { (void)error; }

/* ---- main loop (queued to the host program, see glib_compat.c) ---- */
typedef struct _GMainContext GMainContext;
typedef struct _GSource GSource;
guint g_idle_add(GSourceFunc function, gpointer data);
guint g_idle_add_full(gint priority, GSourceFunc function, gpointer data, GDestroyNotify notify);
guint g_timeout_add(guint interval_ms, GSourceFunc function, gpointer data);
guint g_timeout_add_full(gint priority, guint interval_ms, GSourceFunc function, gpointer data,
                         GDestroyNotify notify);
gboolean g_source_remove(guint tag);
GSource *g_main_current_source(void);
guint g_source_get_id(GSource *source);
gboolean g_main_context_iteration(GMainContext *context, gboolean may_block);

/* ---- objects (only used on GUI widgets, which droidHPSDR never creates) ---- */
typedef struct _GObject GObject;
typedef struct _GTypeInstance GTypeInstance;
typedef void (*GWeakNotify)(gpointer data, GObject *where_the_object_was);
#define G_OBJECT(o) ((GObject *)(o))
static inline void g_object_weak_ref(GObject *o, GWeakNotify n, gpointer d) { (void)o; (void)n; (void)d; }
static inline gpointer g_object_ref(gpointer o) { return o; }
static inline void g_object_unref(gpointer o) { (void)o; }
#define G_OBJECT_TYPE_NAME(o) "GObject"

/* ---- printing ---- */
void g_print(const gchar *format, ...) G_GNUC_PRINTF(1, 2);

/* GString, as property.c uses it (reading the props file line by line). */
typedef struct { gchar *str; gsize len; gsize allocated_len; } GString;
static inline GString *g_string_new(const gchar *init) {
  GString *s = (GString *)malloc(sizeof *s);
  s->len = init ? strlen(init) : 0;
  s->allocated_len = s->len + 64;
  s->str = (gchar *)malloc(s->allocated_len);
  if (s->len) memcpy(s->str, init, s->len);
  s->str[s->len] = 0;
  return s;
}
static inline GString *g_string_append_c(GString *s, gchar c) {
  if (s->len + 2 > s->allocated_len) {
    s->allocated_len *= 2;
    s->str = (gchar *)realloc(s->str, s->allocated_len);
  }
  s->str[s->len++] = c;
  s->str[s->len] = 0;
  return s;
}
static inline GString *g_string_append(GString *s, const gchar *t) {
  while (*t) g_string_append_c(s, *t++);
  return s;
}
static inline GString *g_string_truncate(GString *s, gsize len) {
  if (len < s->len) { s->len = len; s->str[len] = 0; }
  return s;
}
static inline gchar *g_string_free(GString *s, gboolean free_segment) {
  gchar *r = free_segment ? (free(s->str), (gchar *)NULL) : s->str;
  free(s);
  return r;
}

/* One-time initialisation (buffered_audio.c). enter() returns TRUE to the
 * one caller that must initialise, holding a lock until leave(). */
gboolean g_once_init_enter(volatile void *location);
void g_once_init_leave(volatile void *location, gsize result);

/* Hook for the host program: runs queued g_idle_add/g_timeout_add callbacks
 * that are due. Call it regularly from one thread (the "UI" thread). */
void droid_compat_run_pending(void);
int droid_compat_free_sources(void);   /* how many more callbacks fit */

#ifdef __cplusplus
}
#endif
#endif
