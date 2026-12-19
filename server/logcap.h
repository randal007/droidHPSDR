/* logcap.h — the server keeps its own last output for the phone's bug report (logcap.c). GPL v3 or later. */
#ifndef LOGCAP_H
#define LOGCAP_H
#include <stddef.h>
void logcap_start(void);                 /* from here on, stdout and stderr also go into memory */
size_t logcap_get(char *out, size_t n);  /* the newest of it, whole lines, at most n-1 bytes; returns the length */
#endif
