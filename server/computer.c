/*
 * computer.c — the server's computer (remote section 8c, docs/REMOTE-PLAN.md): start by itself, stay awake.
 *
 * Start by itself: server/install.sh puts a systemd user service in $XDG_CONFIG_HOME/systemd/user. "On" is its link in
 * default.target.wants, which is all `systemctl --user enable` does for it (WantedBy=default.target): made or removed
 * here directly, so it needs no user bus, and it counts from the next login.
 *
 * Stay awake (server.conf stay_awake, on unless 0): while a phone is connected, systemd-inhibit holds off sleep
 * and the idle actions (screen lock, suspend), running `cat` on a pipe from us. When the phone goes we close the
 * pipe; when the server dies, even by kill -9, the kernel closes it: either way cat ends, then systemd-inhibit,
 * and the hold with it. Never one left behind.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "computer.h"

#define UNIT "droidhpsdr-server.service"

int computer_stay_awake = 1;

static char unit_path[600], wants_dir[600], link_path[700];

void computer_init(const char *config_home) {
  snprintf(unit_path, sizeof unit_path, "%s/systemd/user/" UNIT, config_home);
  snprintf(wants_dir, sizeof wants_dir, "%s/systemd/user/default.target.wants", config_home);
  snprintf(link_path, sizeof link_path, "%s/" UNIT, wants_dir);
}

int computer_autostart(void) {
  struct stat st;
  if (stat(unit_path, &st) != 0) return -1;   /* not installed (server/install.sh) */
  return lstat(link_path, &st) == 0;
}

int computer_set_autostart(int on, char *err, size_t n) {
  if (computer_autostart() < 0) { snprintf(err, n, "not installed: run server/install.sh first"); return -1; }
  if (on) {
    mkdir(wants_dir, 0755);
    unlink(link_path);
    if (symlink(unit_path, link_path) != 0) { snprintf(err, n, "can't make %s: %s", link_path, strerror(errno)); return -1; }
  } else if (unlink(link_path) != 0 && errno != ENOENT) {
    snprintf(err, n, "can't remove %s: %s", link_path, strerror(errno));
    return -1;
  }
  return 0;
}

/* ---- stay awake ---- */

static pid_t holder = -1;   /* systemd-inhibit */
static int pipe_w = -1;     /* closing it lets go */
static int failed;          /* it couldn't hold (no systemd-inhibit, no logind): said once per phone */

static void let_go(void) {
  if (pipe_w >= 0) { close(pipe_w); pipe_w = -1; }
}

static void hold(void) {
  int p[2];
  if (pipe2(p, O_CLOEXEC) != 0) return;
  pid_t pid = fork();
  if (pid == 0) {
    prctl(PR_SET_PDEATHSIG, SIGTERM);   /* and the pipe: belt and braces */
    dup2(p[0], 0);
    int null = open("/dev/null", O_WRONLY);
    if (null >= 0) { dup2(null, 1); dup2(null, 2); }
    execlp("systemd-inhibit", "systemd-inhibit", "--what=sleep:idle", "--who=DroidHPSDR server",
           "--why=A phone is connected (remote operation)", "--mode=block", "cat", (char *)NULL);
    _exit(127);
  }
  close(p[0]);
  if (pid < 0) { close(p[1]); return; }
  holder = pid;
  pipe_w = p[1];
}

int computer_tick(int phone) {
  if (holder > 0) {   /* ended by itself (it couldn't hold), or after let_go() */
    int st;
    if (waitpid(holder, &st, WNOHANG) == holder) {
      holder = -1;
      if (pipe_w >= 0) {   /* we didn't ask it to end */
        let_go();
        failed = 1;
        return -1;
      }
    }
  }
  int want = phone && computer_stay_awake;
  if (want && holder < 0 && !failed) hold();
  if (!want && pipe_w >= 0) let_go();
  if (!phone) failed = 0;   /* the next phone tries again */
  return 0;
}

int computer_awake_held(void) { return holder > 0 && pipe_w >= 0; }

void computer_quit(void) {
  let_go();
  if (holder > 0) waitpid(holder, NULL, 0);
  holder = -1;
}
