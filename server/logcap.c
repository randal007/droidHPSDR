/*
 * logcap.c — the server's own last output (48 KB), for the phone's bug report (Randal, 2026-12-19: in Remote a
 * report brings the server's log too; link.c's "serverLog").
 *
 * stdout and stderr go into a pipe; a thread passes everything on to where they went before (the journal, a
 * terminal: nothing changes there) and keeps the newest 48 KB. Works the same with or without systemd. The
 * phone takes addresses and the pairing key out before anything is sent (Report.kt).
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "logcap.h"

#define KEEP (48 * 1024)
static char ring[KEEP];
static size_t head, used;   /* next byte to write; bytes held */
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static int out_fd = -1, pipe_r = -1;
static pthread_t th;

static void *pass_on(void *arg) {
  (void)arg;
  char b[4096];
  ssize_t n;
  /* EINTR: a signal can still land here (review 2026-12-19); ending would leave the pipe unread */
  while ((n = read(pipe_r, b, sizeof b)) > 0 || (n < 0 && errno == EINTR)) {
    if (n < 0) continue;
    for (ssize_t o = 0; o < n;) {   /* first where it always went */
      ssize_t w = write(out_fd, b + o, (size_t)(n - o));
      if (w < 0 && errno == EINTR) continue;
      if (w <= 0) break;
      o += w;
    }
    pthread_mutex_lock(&lock);
    for (ssize_t i = 0; i < n; i++) { ring[head] = b[i]; head = (head + 1) % KEEP; }
    used = used + (size_t)n > KEEP ? KEEP : used + (size_t)n;
    pthread_mutex_unlock(&lock);
  }
  return NULL;
}

/* at exit: the last lines still reach the journal ("stopped, settings saved") */
static void stop(void) {
  fflush(stdout);
  fflush(stderr);
  dup2(out_fd, STDOUT_FILENO);   /* the pipe's last writers go: the thread reads to the end */
  dup2(out_fd, STDERR_FILENO);
  pthread_join(th, NULL);
}

void logcap_start(void) {
  int p[2];
  fflush(stdout);
  fflush(stderr);
  if (out_fd >= 0 || pipe(p) != 0) return;
  out_fd = dup(STDOUT_FILENO);
  if (out_fd < 0) { close(p[0]); close(p[1]); return; }
  pipe_r = p[0];
  /* the thread takes no signals: main.c's SIGINT/SIGTERM/SIGHUP go to the main loop, which blocks them later */
  sigset_t all, was;
  sigfillset(&all);
  pthread_sigmask(SIG_SETMASK, &all, &was);
  int bad = pthread_create(&th, NULL, pass_on, NULL);
  pthread_sigmask(SIG_SETMASK, &was, NULL);
  if (bad) { close(p[0]); close(p[1]); close(out_fd); out_fd = -1; return; }
  dup2(p[1], STDOUT_FILENO);
  dup2(p[1], STDERR_FILENO);
  close(p[1]);
  setvbuf(stdout, NULL, _IOLBF, 0);   /* a pipe now: line by line, as before */
  setvbuf(stderr, NULL, _IONBF, 0);
  atexit(stop);
}

size_t logcap_get(char *out, size_t n) {
  if (n == 0) return 0;
  pthread_mutex_lock(&lock);
  size_t take = used < n - 1 ? used : n - 1;
  size_t from = (head + KEEP - take) % KEEP;
  for (size_t i = 0; i < take; i++) out[i] = ring[(from + i) % KEEP];
  pthread_mutex_unlock(&lock);
  out[take] = 0;
  /* whole lines: drop a first line cut by the ring or by n */
  if (take == used && used < KEEP) return take;
  char *nl = memchr(out, '\n', take);
  if (!nl) return take;
  size_t skip = (size_t)(nl + 1 - out);
  memmove(out, nl + 1, take - skip + 1);
  return take - skip;
}
