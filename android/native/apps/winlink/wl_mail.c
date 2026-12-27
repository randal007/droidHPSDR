/*
 * wl_mail.c: see wl_mail.h. Its files are in "winlink" in the settings' folder (where this program works): the mail that waits to be sent, what came until the phone
 * has it, the list of stations. The program: libdroidmail.so beside our own library on the phone (only what comes with an app may be run
 * there, and only under such a name), droidhpsdr-mail beside the server on a computer (DROID_MAIL=: another, for the tests).
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE                            /* pipe2 */
#endif
#include "wl_mail.h"

#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static pid_t pid;
static int to = -1, from = -1;
static char *buf;                              /* what it said, until the line is whole */
static size_t have, cap;
static char trouble[500];                      /* said at the next poll */

static void where(char *b, size_t n) {
  const char *e = getenv("DROID_MAIL");
  if (e) { snprintf(b, n, "%s", e); return; }
  char p[400] = "";
#ifdef __ANDROID__
  Dl_info i;
  if (dladdr((void *)where, &i) && i.dli_fname) snprintf(p, sizeof p, "%s", i.dli_fname);
  const char *name = "libdroidmail.so";
#else
  ssize_t k = readlink("/proc/self/exe", p, sizeof p - 1);
  p[k > 0 ? k : 0] = 0;
  const char *name = "droidhpsdr-mail";
#endif
  char *s = strrchr(p, '/');
  if (s) s[1] = 0;
  snprintf(b, n, "%s%s", p, name);
}

static int start(void) {
  char exe[500], cwd[400], dir[420], home[430], data[440], conf[440], state[440], root[200], adata[200];
  int in[2], out[2];
  where(exe, sizeof exe);
  if (access(exe, X_OK) != 0) { snprintf(trouble, sizeof trouble, "the mail part isn't there: %s", exe); return 0; }
  if (!getcwd(cwd, sizeof cwd)) return 0;
  snprintf(dir, sizeof dir, "%s/winlink", cwd);
  mkdir(dir, 0700);
  /* everything it writes stays in there: nothing of a Pat this computer's user may have is read or touched */
  snprintf(home, sizeof home, "HOME=%s", dir);
  snprintf(data, sizeof data, "XDG_DATA_HOME=%s", dir);
  snprintf(conf, sizeof conf, "XDG_CONFIG_HOME=%s", dir);
  snprintf(state, sizeof state, "XDG_STATE_HOME=%s", dir);
  snprintf(root, sizeof root, "ANDROID_ROOT=%s", getenv("ANDROID_ROOT") ? getenv("ANDROID_ROOT") : "/system");
  snprintf(adata, sizeof adata, "ANDROID_DATA=%s", getenv("ANDROID_DATA") ? getenv("ANDROID_DATA") : "/data");
  char *env[] = { home, data, conf, state, root, adata, NULL }, *arg[] = { exe, NULL };
  if (pipe2(in, O_CLOEXEC)) return 0;
  if (pipe2(out, O_CLOEXEC)) { close(in[0]); close(in[1]); return 0; }
  int most = (int)sysconf(_SC_OPEN_MAX);
  if (most < 0 || most > 65536) most = 65536;
  pid_t me = getpid();
  pid = fork();
  if (pid == 0) {                              /* only plain system calls from here on: the other threads aren't there */
    dup2(in[0], 0);
    dup2(out[1], 1);
    int n = open("/dev/null", O_WRONLY);
    if (n >= 0) dup2(n, 2);
    for (int f = 3; f < most; f++) syscall(SYS_close, f);   /* the radio's and the phone's connections aren't its (not close(): Android's ends a program that closes what another part of it holds) */
    sigset_t none;
    sigemptyset(&none);
    sigprocmask(SIG_SETMASK, &none, NULL);
    signal(SIGPIPE, SIG_DFL);
    umask(077);
    prctl(PR_SET_PDEATHSIG, SIGKILL);
    if (getppid() != me || chdir(dir)) _exit(1);
    execve(exe, arg, env);
    _exit(1);
  }
  close(in[0]);
  close(out[1]);
  if (pid < 0) { pid = 0; close(in[1]); close(out[0]); snprintf(trouble, sizeof trouble, "the mail part couldn't start: %s", strerror(errno)); return 0; }
  to = in[1];
  from = out[0];
  fcntl(to, F_SETFL, O_NONBLOCK);
  fcntl(from, F_SETFL, O_NONBLOCK);
  have = 0;
  return 1;
}

void wl_mail_stop(void) {
  if (to >= 0) close(to);                      /* it ends when nobody is there any more */
  if (from >= 0) close(from);
  to = from = -1;
  have = 0;
  if (!pid) return;
  for (int i = 0; i < 100; i++) {
    if (waitpid(pid, NULL, WNOHANG) != 0) { pid = 0; return; }
    nanosleep(&(struct timespec){ 0, 5000000 }, NULL);
  }
  kill(pid, SIGKILL);
  waitpid(pid, NULL, 0);
  pid = 0;
}

static void lost(const char *why) {
  wl_mail_stop();
  snprintf(trouble, sizeof trouble, "%s", why);
}

void wl_mail_say(const char *line) {
  if (!pid && !start()) return;
  size_t n = strlen(line), done = 0;
  for (int nl = 0; nl < 2; nl++) {
    const char *p = nl ? "\n" : line;
    for (done = 0, n = nl ? 1 : n; done < n; ) {
      ssize_t k = write(to, p + done, n - done);
      if (k > 0) { done += (size_t)k; continue; }
      if (k < 0 && errno == EINTR) continue;
      struct pollfd f = { to, POLLOUT, 0 };
      if (k < 0 && errno == EAGAIN && poll(&f, 1, 3000) == 1 && !(f.revents & POLLERR)) continue;
      lost("the mail part stopped");
      return;
    }
  }
}

void wl_mail_poll(void (*got)(const char *line)) {
  while (from >= 0) {
    if (have + 65536 > cap) {
      char *b = realloc(buf, cap + (cap > 65536 ? cap : 131072));
      if (!b || cap > 64u << 20) { if (b) buf = b; lost("the mail part said too much"); break; }
      buf = b;
      cap += cap > 65536 ? cap : 131072;
    }
    ssize_t k = read(from, buf + have, cap - have - 1);
    if (k < 0 && errno == EINTR) continue;
    if (k < 0) break;                          /* nothing more now */
    if (k == 0) { lost("the mail part stopped"); break; }
    char *p = buf, *e = buf + have;            /* what was there has no line's end in it */
    have += (size_t)k;
    while ((e = memchr(e, '\n', have - (size_t)(e - buf)))) { *e = 0; if (*p) got(p); p = ++e; }
    have -= (size_t)(p - buf);
    memmove(buf, p, have);
  }
  if (trouble[0]) {
    char b[600];
    snprintf(b, sizeof b, "{\"k\":\"gone\",\"text\":\"%s\"}", trouble);
    trouble[0] = 0;
    got(b);
  }
}
