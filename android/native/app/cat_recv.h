/*
 * cat_recv.h — included ahead of rigctl.c only (CMakeLists.txt): its recv()
 * goes through cat.c, which looks at how a connection starts. A macro, not
 * one of the -D renames: Android's recv() is an inline in its header, which
 * a rename would rename along.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#ifndef DROID_CAT_RECV_H
#define DROID_CAT_RECV_H
#include <sys/socket.h>
ssize_t droid_cat_recv(int fd, void *buf, size_t len, int flags);
#define recv(fd, buf, len, flags) droid_cat_recv(fd, buf, len, flags)
#endif
