/*
 * finder_app.h: the mode finder in the running radio. It gets everything the receiver hears, before the filter, and names the
 * modes in it with finder.c, on a thread of its own. It sends nothing anywhere. GPL v3 or later.
 */
#pragma once
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
/* any thread; both return at once */
void droid_finder_on(int v);
/* what's there now, by frequency, a line each: name \t kind \t sure (1, or 0: a guess) \t lowest Hz \t highest Hz \t where to go, Hz.
 * kind: "8/250" of Olivia, "16" of MFSK, "45/170" of RTTY ("45/170r": the mark is the lower tone), else empty */
void droid_finder_text(char *out, size_t n);
#ifdef __cplusplus
}
#endif
