/* Hamlib's debug messages are printf-style with a va_list: formatted here and handed to Rust. */
#include <stdarg.h>
#include <stdio.h>

typedef int (*verityrf_vprintf_cb)(int level, void *arg, const char *fmt, va_list ap);
extern verityrf_vprintf_cb rig_set_debug_callback(verityrf_vprintf_cb cb, void *arg);
extern void verityrf_hamlib_log(int level, const char *msg);

static int verityrf_cb(int level, void *arg, const char *fmt, va_list ap)
{
    char buf[1024];
    (void)arg;
    vsnprintf(buf, sizeof buf, fmt, ap);
    verityrf_hamlib_log(level, buf);
    return 0;
}

void verityrf_hamlib_route_log(void)
{
    rig_set_debug_callback(verityrf_cb, 0);
}
