#!/bin/bash
# Put droidhpsdr-server on this computer for everyday use (remote section 8c), for this user only (no root):
#   ~/.local/bin/droidhpsdr-server, ~/.local/bin/droidhpsdr-server-open (the icon's script)
#   ~/.config/systemd/user/droidhpsdr-server.service   (started by the icon; "Start by itself" on the page enables it)
#   ~/.local/share/applications/droidhpsdr-server.desktop, the icon
# Run again after each build to update the program (the service is restarted if it runs; a phone connected is let go).
# --remove: take all of it away again (server.conf, the key and the radio's settings stay).
set -e -o pipefail
cd "$(dirname "$0")/.."
bin=$HOME/.local/bin
units=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user
apps=${XDG_DATA_HOME:-$HOME/.local/share}/applications
icons=${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps
if [ "$1" = --remove ]; then
  systemctl --user disable --now droidhpsdr-server.service 2>/dev/null || true
  rm -f "$bin/droidhpsdr-server" "$bin/droidhpsdr-server-open" "$units/droidhpsdr-server.service" \
        "$units/default.target.wants/droidhpsdr-server.service" "$apps/droidhpsdr-server.desktop" "$icons/droidhpsdr-server.svg"
  systemctl --user daemon-reload 2>/dev/null || true
  echo "removed (settings and key kept in ~/.config/droidhpsdr-server and ~/.local/share/droidhpsdr-server)"
  exit 0
fi
built=${OUT:-$PWD/build-android/host-test}/droidhpsdr-server
[ -x "$built" ] || server/build.sh
mkdir -p "$bin" "$units" "$apps" "$icons"
install -m 755 "$built" "$bin/droidhpsdr-server.new" && mv -f "$bin/droidhpsdr-server.new" "$bin/droidhpsdr-server"
install -m 755 server/droidhpsdr-server-open "$bin/droidhpsdr-server-open"
install -m 644 server/icon.svg "$icons/droidhpsdr-server.svg"
cat > "$units/droidhpsdr-server.service" <<UNIT
[Unit]
Description=droidHPSDR server (the HL2 from the phone, docs/REMOTE-PLAN.md)
After=network-online.target

[Service]
ExecStart=%h/.local/bin/droidhpsdr-server
Restart=on-failure
RestartSec=5
# SIGTERM: back to receive, the radio's settings saved, quit (about a second)
TimeoutStopSec=15

[Install]
WantedBy=default.target
UNIT
cat > "$apps/droidhpsdr-server.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=droidHPSDR server
Comment=The HL2 from the phone: the server's settings page
Exec=$bin/droidhpsdr-server-open
Icon=droidhpsdr-server
Terminal=false
Categories=HamRadio;Network;
DESK
systemctl --user daemon-reload 2>/dev/null || true
if systemctl --user -q is-active droidhpsdr-server.service 2>/dev/null; then
  systemctl --user restart droidhpsdr-server.service && echo "restarted the running server"
fi
echo "installed: open \"droidHPSDR server\" from the app launcher (it starts the server); \"Start by itself\" is on its page"
