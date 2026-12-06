#pragma once
#include <stdio.h>
#include <stdarg.h>
enum { ANDROID_LOG_INFO = 4, ANDROID_LOG_WARN = 5, ANDROID_LOG_ERROR = 6 };
static inline int __android_log_vprint(int p, const char *t, const char *f, va_list a) { fprintf(stderr, "[%s] ", t); vfprintf(stderr, f, a); fputc('\n', stderr); return 0; }
static inline int __android_log_print(int p, const char *t, const char *f, ...) { va_list a; va_start(a, f); __android_log_vprint(p, t, f, a); va_end(a); return 0; }
static inline int __android_log_write(int p, const char *t, const char *s) { fprintf(stderr, "[%s] %s\n", t, s); return 0; }
