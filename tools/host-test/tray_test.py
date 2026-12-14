"""Remote section 8e, the server's tray icon (server/tray.c), on this PC: a private session bus (dbus-daemon), a
stand-in tray (a StatusNotifierWatcher written here with Python's Gio), a stand-in xdg-open that writes down what
it was asked to open. The icon registers with the tray, again when the tray starts again, says who it is, its menu
holds "Open the settings page", that item and a left click open the page, and the icon goes with the server.
Run by tools/host-test/run.sh (TESTS=tray picks it)."""
import os, shutil, subprocess, sys, threading, time
import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib

S = sys.argv[1]
cfg, data, fake = S + '/cfg', S + '/data', S + '/fake'
for d in (cfg, data, fake): shutil.rmtree(d, ignore_errors=True)
os.makedirs(cfg + '/droidhpsdr-server'); os.makedirs(data + '/droidhpsdr-server'); os.makedirs(fake)
open(cfg + '/droidhpsdr-server/server.conf', 'w').write('radio_ip = 127.0.0.1\nport = 50100\n')
w = os.path.join(S, '..', '..', 'wdspWisdom01')   # made once by run.sh: else the first start plans for minutes
if os.path.exists(w): shutil.copy(w, data + '/droidhpsdr-server/')
OPENED = S + '/opened'
# stand-ins: systemd-run notes what it ran and runs it; xdg-open notes the page,
# its environment, its open files and its blocked signals
RUNS = S + '/runs'
open(fake + '/systemd-run', 'w').write(f'#!/bin/bash\necho "$@" >> {RUNS}\n'
                                       'while [[ $1 == -* ]]; do shift; done\nexec "$@"\n')
os.chmod(fake + '/systemd-run', 0o755)
if os.path.exists(RUNS): os.remove(RUNS)
open(fake + '/xdg-open', 'w').write(f'#!/bin/bash\necho "$1" >> {OPENED}\necho "$WAYLAND_DISPLAY" > {S}/xdg-env\nls /proc/$$/fd > {S}/xdg-fds\n'
                                    f'while read -r k v; do [ "$k" = SigBlk: ] && echo "$k $v" > {S}/xdg-sig; done < /proc/$$/status\nexit 3\n')   # an opener that reports a failure: never opened twice   # builtins: no child to wait for
os.chmod(fake + '/xdg-open', 0o755)
if os.path.exists(OPENED): os.remove(OPENED)

res = []
def ck(name, ok, info=''):
    res.append(bool(ok)); print(('PASS ' if ok else 'FAIL ') + name + (f'   [{info}]' if info != '' else ''), flush=True)
def until(cond, t):
    t0 = time.time()
    while time.time() - t0 < t:
        if cond(): return time.time() - t0
        time.sleep(0.03)
    return None
def opened(): return open(OPENED).read().split() if os.path.exists(OPENED) else []

# a bus of its own that can't start anything: the stock session config would start this desktop's real services
# (the portal, a file chooser...) when the server asks for one that this test hasn't stood in for
open(S + '/bus.conf', 'w').write(f'''<busconfig><type>session</type><listen>unix:dir={S}</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>''')
bus_d = subprocess.Popen(['dbus-daemon', '--config-file=' + S + '/bus.conf', '--nofork', '--print-address=1'],
                         stdout=subprocess.PIPE, text=True)
addr = bus_d.stdout.readline().strip()

conn = Gio.DBusConnection.new_for_address_sync(
    addr, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
loop = GLib.MainLoop()
threading.Thread(target=loop.run, daemon=True).start()

WATCHER = 'org.kde.StatusNotifierWatcher'
XML = f'''<node><interface name="{WATCHER}">
<method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method></interface></node>'''
registered = []
def on_call(c, sender, path, iface, method, params, inv):
    registered.append((sender, params.unpack()[0]))
    inv.return_value(None)
conn.register_object('/StatusNotifierWatcher', Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0], on_call, None, None)
def own(on):
    m = 'RequestName' if on else 'ReleaseName'
    p = GLib.Variant('(su)', (WATCHER, 0)) if on else GLib.Variant('(s)', (WATCHER,))
    conn.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', m, p, None, 0, 3000, None)
own(True)

# a stand-in user systemd: the desktop's environment as uwsm left it (the server reads it at each click)
SXML = """<node><interface name="org.freedesktop.systemd1.Manager"><property name="Environment" type="as" access="read"/>
</interface></node>"""
def on_sget(c, sender, path, iface, prop):
    return GLib.Variant('as', ['WAYLAND_DISPLAY=wayland-test', 'XDG_CURRENT_DESKTOP=Hyprland', 'PATH=' + fake + ':' + os.environ['PATH']])
conn.register_object('/org/freedesktop/systemd1', Gio.DBusNodeInfo.new_for_xml(SXML).interfaces[0], None, on_sget, None)
conn.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'RequestName',
               GLib.Variant('(su)', ('org.freedesktop.systemd1', 0)), None, 0, 3000, None)

def call(dest, path, iface, method, params, ret=None):
    return conn.call_sync(dest, path, iface, method, params, GLib.VariantType(ret) if ret else None, 0, 3000, None).unpack()
def prop(dest, path, iface, name):
    return call(dest, path, 'org.freedesktop.DBus.Properties', 'Get', GLib.Variant('(ss)', (iface, name)), '(v)')[0]
def has_owner(n):
    return call('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'NameHasOwner', GLib.Variant('(s)', (n,)), '(b)')[0]

env = dict(os.environ, XDG_CONFIG_HOME=cfg, XDG_DATA_HOME=data, DROIDHPSDR_TEST='1', DBUS_SESSION_BUS_ADDRESS=addr,
           PATH=fake + ':' + os.environ['PATH'])
log = open(S + '/server-tray.log', 'w')
srv = subprocess.Popen([S + '/droidhpsdr-server'], env=env, stdin=subprocess.PIPE, stdout=log, stderr=subprocess.STDOUT,
                       text=True, cwd=S)
try:
    ok = until(lambda: registered, 10)
    name = registered[0][1] if registered else ''
    ck('the icon registers with the tray', ok is not None and name == f'org.kde.StatusNotifierItem-{srv.pid}-1', registered)
    ck('the server says so', 'the tray icon is offered' in open(S + '/server-tray.log').read())
    until(lambda: 'FFT plans' in open(S + '/server-tray.log').read(), 10); time.sleep(0.5)   # its loop running
    ITEM = ('/StatusNotifierItem', 'org.kde.StatusNotifierItem')
    p = {k: prop(name, *ITEM, k) for k in ('Id', 'Title', 'IconName', 'Status', 'Category', 'Menu', 'ItemIsMenu')}
    ck('who it is: droidHPSDR server, its icon by name, a menu', p['Id'] == 'droidhpsdr-server' and p['Title'] == 'droidHPSDR server'
       and p['IconName'] == 'droidhpsdr-server' and p['Status'] == 'Active' and p['Menu'] == '/MenuBar' and not p['ItemIsMenu'], p)
    ck('...it looks for the icon where install.sh puts it',
       prop(name, *ITEM, 'IconThemePath') == data + '/icons/hicolor/scalable/apps')
    tip = prop(name, *ITEM, 'ToolTip')
    ck('...a tooltip', tip[2] == 'droidHPSDR server', tip)

    rev, lay = call(name, '/MenuBar', 'com.canonical.dbusmenu', 'GetLayout', GLib.Variant('(iias)', (0, -1, [])), '(u(ia{sv}av))')
    kids = lay[2]
    ck('the menu: one item, "Open the settings page"', lay[0] == 0 and lay[1].get('children-display') == 'submenu'
       and len(kids) == 1 and kids[0][0] == 1 and kids[0][1].get('label') == 'Open the settings page', lay)
    ck('...the menu\'s version', prop(name, '/MenuBar', 'com.canonical.dbusmenu', 'Version') == 3)
    ck('...about to show: nothing changes', call(name, '/MenuBar', 'com.canonical.dbusmenu', 'AboutToShow', GLib.Variant('(i)', (0,)), '(b)') == (False,))

    call(name, '/MenuBar', 'com.canonical.dbusmenu', 'Event', GLib.Variant('(isvu)', (1, 'clicked', GLib.Variant('s', ''), 0)))
    ok = until(lambda: opened() == ['http://127.0.0.1:50101/'], 3)
    runs = open(RUNS).read() if os.path.exists(RUNS) else ''
    ck('the menu item clicked: the page opens, in a place of its own (systemd-run --user --scope)',
       ok is not None and runs.startswith('--user --scope') and 'xdg-open http://127.0.0.1:50101/' in runs, (opened(), runs))
    time.sleep(0.3)
    ck('...with the desktop\'s environment as the user\'s systemd has it now', open(S + '/xdg-env').read().strip() == 'wayland-test')
    call(name, *ITEM, 'Activate', GLib.Variant('(ii)', (0, 0)))
    ck('a left click: the page opens', until(lambda: len(opened()) == 2, 3) is not None, opened())
    call(name, '/MenuBar', 'com.canonical.dbusmenu', 'EventGroup',
         GLib.Variant('(a(isvu))', ([(1, 'hovered', GLib.Variant('s', ''), 0), (1, 'clicked', GLib.Variant('s', ''), 0)],)), '(ai)')
    ck('...as a group of events too (hovered does nothing)', until(lambda: len(opened()) == 3, 3) is not None, opened())
    time.sleep(0.5)
    ck('...each click opens it once (also when the opener reports a failure)', len(opened()) == 3, opened())
    conn.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'ReleaseName',
                   GLib.Variant('(s)', ('org.freedesktop.systemd1',)), None, 0, 3000, None)
    n_runs = len(open(RUNS).read().splitlines())
    call(name, *ITEM, 'Activate', GLib.Variant('(ii)', (0, 0)))
    ck('no user systemd on the bus: plain xdg-open', until(lambda: len(opened()) == 4, 3) is not None
       and len(open(RUNS).read().splitlines()) == n_runs, opened())
    time.sleep(0.3)
    fds = sorted(int(x) for x in open(S + '/xdg-fds').read().split())
    blk = open(S + '/xdg-sig').read().split()[1]
    ck('...started clean: none of the server\'s files, no signals blocked', max(f for f in fds if f != 255) <= 3 and int(blk, 16) == 0, (fds, blk))

    n = len(registered)
    own(False); time.sleep(0.3); own(True)
    ck('the tray starts again (the shell restarted): the icon registers again', until(lambda: len(registered) > n, 3) is not None, registered)

    srv.stdin.write('quit\n'); srv.stdin.flush(); srv.wait(15)
    ck('the server quits: the icon goes with it', srv.returncode == 0 and not has_owner(name), srv.returncode)
finally:
    if srv.poll() is None: srv.kill()
    loop.quit()
    bus_d.kill()
print(f'TRAY: {sum(res)}/{len(res)}' + (' passed' if all(res) else ''))
sys.exit(0 if all(res) else 1)
