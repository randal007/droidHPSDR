/*
 * tray.c — the server's icon in the desktop's tray (remote section 8e, docs/REMOTE-PLAN.md; Randal 2026-12-14).
 *
 * A StatusNotifierItem (the freedesktop/KDE tray protocol, which Omarchy's bar tray, KDE, GNOME's AppIndicator
 * extension and waybar all show) on the session bus, with libsystemd's sd-bus (Randal agreed to the dependency,
 * 2026-12-14). It lives in this process: the icon is there exactly while the server runs and goes with it, even
 * on a crash (the bus drops our name). Left click (Activate) and the menu's one item, "Open the settings page",
 * open http://127.0.0.1:<page port>/ (open_page: the desktop's environment, a place of its own for the browser).
 * No session bus (a Pi without a screen, the host tests): no
 * icon, and nothing else changes.
 *
 * The tray (StatusNotifierWatcher) may come later than us or start again (the shell restarted): we register at
 * the start and whenever the watcher's name gets a new owner.
 *
 * The menu is com.canonical.dbusmenu, layout version 1: item 0 (the root) holds item 1.
 *
 * GPL v3 or later, like the rest of droidHPSDR.
 */
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
#include <systemd/sd-bus.h>

#include "tray.h"

#define ITEM_PATH "/StatusNotifierItem"
#define MENU_PATH "/MenuBar"
#define WATCHER "org.kde.StatusNotifierWatcher"

static sd_bus *bus;
static char name[64];
static char url[64];
static char icon_dir[600];   /* where install.sh puts our icon: the tray finds it by name there too */
static int opened;           /* times the page was opened from here (the test) */

/* Open the page in the browser (code review, twice): not as our own child in the service's place, with our blocked
 * signals, our sockets and the environment from before the desktop was up (a server restart closed the browser; a
 * click after "Start by itself" could open nothing); and not through the desktop portal, which on this desktop
 * shows an "Open with" chooser and only tells the result later. So: the desktop's environment as the user's systemd
 * has it now (uwsm puts WAYLAND_DISPLAY and the rest there at login), and `systemd-run --user --scope xdg-open`, so
 * the browser gets a place of its own; from a clean child (signals unblocked, files closed). No user systemd on the
 * bus, or no systemd-run: plain xdg-open. A grandchild: nothing left for us to reap. */
static char **session_env(void) {
  char **env = NULL;
  if (sd_bus_get_property_strv(bus, "org.freedesktop.systemd1", "/org/freedesktop/systemd1",
                               "org.freedesktop.systemd1.Manager", "Environment", NULL, &env) < 0)
    return NULL;
  return env;
}

static void open_page(void) {
  opened++;
  char **env = session_env();   /* NULL: ours */
  pid_t p = fork();
  if (p == 0) {
    if (fork() == 0) {
      sigset_t none;
      sigemptyset(&none);
      sigprocmask(SIG_SETMASK, &none, NULL);   /* main.c blocks SIGINT/TERM/HUP outside ppoll: not for the browser */
      signal(SIGPIPE, SIG_DFL);
      int null = open("/dev/null", O_RDWR);
      if (null >= 0) { dup2(null, 0); dup2(null, 1); dup2(null, 2); }
      for (int fd = 3; fd < 1024; fd++) close(fd);   /* the radio's sockets, the phone's, the bus */
      setsid();
      if (env) {   /* the desktop's environment, PATH kept from ours if it has none */
        static char path[4096];
        const char *ours = getenv("PATH");
        snprintf(path, sizeof path, "PATH=%s", ours ? ours : "/usr/local/bin:/usr/bin:/bin");
        clearenv();
        putenv(path);   /* replaced below if the desktop has its own */
        for (char **e = env; *e; e++) putenv(*e);
      }
      /* the user's systemd answered: a scope of its own (systemd-run's status is xdg-open's, so it's never a reason
       * to open the page again); it didn't (no user manager): plain xdg-open */
      if (env) execlp("systemd-run", "systemd-run", "--user", "--scope", "--quiet", "--collect", "xdg-open", url, (char *)NULL);
      execlp("xdg-open", "xdg-open", url, (char *)NULL);   /* also when systemd-run isn't there */
      _exit(127);
    }
    _exit(0);
  }
  if (p > 0) waitpid(p, NULL, 0);
  if (env) {
    for (char **e = env; *e; e++) free(*e);
    free(env);
  }
}

/* ---- org.kde.StatusNotifierItem ---- */

static int item_activate(sd_bus_message *m, void *u, sd_bus_error *e) {
  open_page();
  return sd_bus_reply_method_return(m, NULL);
}
static int item_nothing(sd_bus_message *m, void *u, sd_bus_error *e) { return sd_bus_reply_method_return(m, NULL); }

static int prop_str(sd_bus *b, const char *path, const char *iface, const char *prop, sd_bus_message *r, void *u,
                    sd_bus_error *e) {
  const char *v = "";
  if (!strcmp(prop, "Category")) v = "ApplicationStatus";
  else if (!strcmp(prop, "Id")) v = "droidhpsdr-server";
  else if (!strcmp(prop, "Title")) v = "droidHPSDR server";
  else if (!strcmp(prop, "Status")) v = "Active";
  else if (!strcmp(prop, "IconName")) v = "droidhpsdr-server";
  else if (!strcmp(prop, "IconThemePath")) v = icon_dir;
  return sd_bus_message_append(r, "s", v);
}
static int prop_menu(sd_bus *b, const char *path, const char *iface, const char *prop, sd_bus_message *r, void *u,
                     sd_bus_error *e) {
  return sd_bus_message_append(r, "o", MENU_PATH);
}
static int prop_false(sd_bus *b, const char *path, const char *iface, const char *prop, sd_bus_message *r, void *u,
                      sd_bus_error *e) {
  return sd_bus_message_append(r, "b", 0);
}
static int prop_pixmap(sd_bus *b, const char *path, const char *iface, const char *prop, sd_bus_message *r, void *u,
                       sd_bus_error *e) {
  return sd_bus_message_append(r, "a(iiay)", 0);   /* the icon goes by name */
}
static int prop_tooltip(sd_bus *b, const char *path, const char *iface, const char *prop, sd_bus_message *r, void *u,
                        sd_bus_error *e) {
  int k = sd_bus_message_open_container(r, 'r', "sa(iiay)ss");
  if (k >= 0) k = sd_bus_message_append(r, "sa(iiay)ss", "", 0, "droidHPSDR server", "Click: the settings page");
  if (k >= 0) k = sd_bus_message_close_container(r);
  return k;
}

static const sd_bus_vtable item_vtable[] = {
  SD_BUS_VTABLE_START(0),
  SD_BUS_PROPERTY("Category", "s", prop_str, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("Id", "s", prop_str, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("Title", "s", prop_str, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("Status", "s", prop_str, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("IconName", "s", prop_str, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("IconThemePath", "s", prop_str, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("IconPixmap", "a(iiay)", prop_pixmap, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("ToolTip", "(sa(iiay)ss)", prop_tooltip, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("ItemIsMenu", "b", prop_false, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("Menu", "o", prop_menu, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_METHOD("Activate", "ii", "", item_activate, 0),
  SD_BUS_METHOD("SecondaryActivate", "ii", "", item_activate, 0),
  SD_BUS_METHOD("ContextMenu", "ii", "", item_nothing, 0),   /* the tray shows the Menu itself */
  SD_BUS_METHOD("Scroll", "is", "", item_nothing, 0),
  SD_BUS_SIGNAL("NewIcon", "", 0),
  SD_BUS_SIGNAL("NewToolTip", "", 0),
  SD_BUS_SIGNAL("NewStatus", "s", 0),
  SD_BUS_VTABLE_END
};

/* ---- com.canonical.dbusmenu: one item ---- */

/* one item's properties, a{sv} */
static int item_props(sd_bus_message *r, int id) {
  int k = sd_bus_message_open_container(r, 'a', "{sv}");
  if (k < 0) return k;
  if (id == 0) k = sd_bus_message_append(r, "{sv}", "children-display", "s", "submenu");
  else k = sd_bus_message_append(r, "{sv}{sv}", "label", "s", "Open the settings page", "enabled", "b", 1);
  if (k < 0) return k;
  return sd_bus_message_close_container(r);
}

/* (ia{sv}av): the item and, for the root, its child as a variant of the same */
static int layout(sd_bus_message *r, int id, int depth) {
  int k = sd_bus_message_open_container(r, 'r', "ia{sv}av");
  if (k >= 0) k = sd_bus_message_append(r, "i", id);
  if (k >= 0) k = item_props(r, id);
  if (k >= 0) k = sd_bus_message_open_container(r, 'a', "v");
  if (k >= 0 && id == 0 && depth != 0) {
    k = sd_bus_message_open_container(r, 'v', "(ia{sv}av)");
    if (k >= 0) k = layout(r, 1, depth - 1);
    if (k >= 0) k = sd_bus_message_close_container(r);
  }
  if (k >= 0) k = sd_bus_message_close_container(r);
  if (k >= 0) k = sd_bus_message_close_container(r);
  return k;
}

static int menu_get_layout(sd_bus_message *m, void *u, sd_bus_error *e) {
  int parent, depth;
  int k = sd_bus_message_read(m, "ii", &parent, &depth);
  if (k < 0) return k;
  if (parent != 0 && parent != 1) return sd_bus_error_set(e, "com.canonical.dbusmenu.Error", "no such item");
  sd_bus_message *r;
  k = sd_bus_message_new_method_return(m, &r);
  if (k < 0) return k;
  k = sd_bus_message_append(r, "u", 1u);
  if (k >= 0) k = layout(r, parent, depth);
  if (k >= 0) k = sd_bus_send(NULL, r, NULL);
  sd_bus_message_unref(r);
  return k;
}

static int menu_group_props(sd_bus_message *m, void *u, sd_bus_error *e) {
  sd_bus_message *r;
  int k = sd_bus_message_new_method_return(m, &r);
  if (k < 0) return k;
  k = sd_bus_message_open_container(r, 'a', "(ia{sv})");
  for (int id = 0; k >= 0 && id <= 1; id++) {
    k = sd_bus_message_open_container(r, 'r', "ia{sv}");
    if (k >= 0) k = sd_bus_message_append(r, "i", id);
    if (k >= 0) k = item_props(r, id);
    if (k >= 0) k = sd_bus_message_close_container(r);
  }
  if (k >= 0) k = sd_bus_message_close_container(r);
  if (k >= 0) k = sd_bus_send(NULL, r, NULL);
  sd_bus_message_unref(r);
  return k;
}

static int menu_get_property(sd_bus_message *m, void *u, sd_bus_error *e) {
  int id;
  const char *prop;
  int k = sd_bus_message_read(m, "is", &id, &prop);
  if (k < 0) return k;
  if (id == 1 && !strcmp(prop, "label")) return sd_bus_reply_method_return(m, "v", "s", "Open the settings page");
  return sd_bus_error_set(e, "com.canonical.dbusmenu.Error", "no such property");
}

static void event(int id, const char *what) {
  if (id == 1 && !strcmp(what, "clicked")) open_page();
}

static int menu_event(sd_bus_message *m, void *u, sd_bus_error *e) {
  int id;
  const char *what;
  int k = sd_bus_message_read(m, "is", &id, &what);
  if (k < 0) return k;
  event(id, what);
  return sd_bus_reply_method_return(m, NULL);
}

static int menu_event_group(sd_bus_message *m, void *u, sd_bus_error *e) {
  int k = sd_bus_message_enter_container(m, 'a', "(isvu)");
  while (k > 0 && (k = sd_bus_message_enter_container(m, 'r', "isvu")) > 0) {
    int id;
    const char *what;
    if ((k = sd_bus_message_read(m, "is", &id, &what)) < 0) break;
    if ((k = sd_bus_message_skip(m, "vu")) < 0) break;
    event(id, what);
    if ((k = sd_bus_message_exit_container(m)) < 0) break;
    k = 1;
  }
  if (k < 0) return k;
  return sd_bus_reply_method_return(m, "ai", 0);
}

static int menu_about_to_show(sd_bus_message *m, void *u, sd_bus_error *e) { return sd_bus_reply_method_return(m, "b", 0); }
static int menu_about_to_show_group(sd_bus_message *m, void *u, sd_bus_error *e) {
  return sd_bus_reply_method_return(m, "aiai", 0, 0);
}

static int mprop_version(sd_bus *b, const char *path, const char *iface, const char *prop, sd_bus_message *r, void *u,
                         sd_bus_error *e) {
  return sd_bus_message_append(r, "u", 3u);
}
static int mprop_str(sd_bus *b, const char *path, const char *iface, const char *prop, sd_bus_message *r, void *u,
                     sd_bus_error *e) {
  return sd_bus_message_append(r, "s", !strcmp(prop, "TextDirection") ? "ltr" : "normal");
}
static int mprop_paths(sd_bus *b, const char *path, const char *iface, const char *prop, sd_bus_message *r, void *u,
                       sd_bus_error *e) {
  return sd_bus_message_append(r, "as", 0);
}

static const sd_bus_vtable menu_vtable[] = {
  SD_BUS_VTABLE_START(0),
  SD_BUS_PROPERTY("Version", "u", mprop_version, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("TextDirection", "s", mprop_str, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("Status", "s", mprop_str, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_PROPERTY("IconThemePath", "as", mprop_paths, 0, SD_BUS_VTABLE_PROPERTY_CONST),
  SD_BUS_METHOD("GetLayout", "iias", "u(ia{sv}av)", menu_get_layout, 0),
  SD_BUS_METHOD("GetGroupProperties", "aias", "a(ia{sv})", menu_group_props, 0),
  SD_BUS_METHOD("GetProperty", "is", "v", menu_get_property, 0),
  SD_BUS_METHOD("Event", "isvu", "", menu_event, 0),
  SD_BUS_METHOD("EventGroup", "a(isvu)", "ai", menu_event_group, 0),
  SD_BUS_METHOD("AboutToShow", "i", "b", menu_about_to_show, 0),
  SD_BUS_METHOD("AboutToShowGroup", "ai", "aiai", menu_about_to_show_group, 0),
  SD_BUS_SIGNAL("ItemsPropertiesUpdated", "a(ia{sv})a(ias)", 0),
  SD_BUS_SIGNAL("LayoutUpdated", "ui", 0),
  SD_BUS_SIGNAL("ItemActivationRequested", "iu", 0),
  SD_BUS_VTABLE_END
};

/* ---- registering with the tray ---- */

static void register_item(void) {
  /* no reply awaited: a tray that isn't there yet registers us when it comes (below) */
  sd_bus_call_method_async(bus, NULL, WATCHER, "/StatusNotifierWatcher", WATCHER, "RegisterStatusNotifierItem",
                           NULL, NULL, "s", name);
}

static int watcher_changed(sd_bus_message *m, void *u, sd_bus_error *e) {
  const char *n, *old, *now;
  if (sd_bus_message_read(m, "sss", &n, &old, &now) >= 0 && now && now[0]) register_item();
  return 0;
}

int tray_init(int page_port) {
  if (sd_bus_open_user(&bus) < 0) { bus = NULL; return -1; }
  snprintf(url, sizeof url, "http://127.0.0.1:%d/", page_port);
  const char *x = getenv("XDG_DATA_HOME"), *home = getenv("HOME");
  if (x && x[0] == '/') snprintf(icon_dir, sizeof icon_dir, "%s/icons/hicolor/scalable/apps", x);
  else snprintf(icon_dir, sizeof icon_dir, "%s/.local/share/icons/hicolor/scalable/apps", home ? home : "");
  snprintf(name, sizeof name, "org.kde.StatusNotifierItem-%d-1", (int)getpid());
  if (sd_bus_add_object_vtable(bus, NULL, ITEM_PATH, "org.kde.StatusNotifierItem", item_vtable, NULL) < 0 ||
      sd_bus_add_object_vtable(bus, NULL, MENU_PATH, "com.canonical.dbusmenu", menu_vtable, NULL) < 0 ||
      sd_bus_request_name(bus, name, 0) < 0 ||
      sd_bus_add_match(bus, NULL, "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',"
                       "arg0='" WATCHER "'", watcher_changed, NULL) < 0) {
    bus = sd_bus_flush_close_unref(bus);
    return -1;
  }
  register_item();
  return 0;
}

int tray_fd(void) { return bus ? sd_bus_get_fd(bus) : -1; }

void tray_io(void) {
  if (!bus) return;
  int k = 0;
  for (int i = 0; i < 64 && (k = sd_bus_process(bus, NULL)) > 0; i++) {}
  if (k < 0 && k != -EINTR) {   /* the session bus went away (logged out): no icon from now on */
    bus = sd_bus_flush_close_unref(bus);
  }
}

int tray_opened(void) { return opened; }

void tray_quit(void) {
  if (bus) bus = sd_bus_flush_close_unref(bus);
}
