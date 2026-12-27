#!/bin/bash
# Put droidhpsdr-server on this computer for everyday use (remote section 8c), for this user only (no root):
#   ~/.local/bin/droidhpsdr-server, ~/.local/bin/droidhpsdr-server-open (the icon's script), ~/.local/bin/droidhpsdr-mail (Winlink's mail part)
#   ~/.config/systemd/user/droidhpsdr-server.service   (started by the icon; "Start by itself" on the page enables it)
#   ~/.local/share/applications/droidhpsdr-server.desktop, the icon
# Run again after each build to update the program (the service is restarted if it runs; a phone connected is let go).
# The download (server/package.sh) has this same script with the program beside it: then that one is installed, nothing built.
# --remove: take all of it away again (server.conf, the key and the radio's settings stay).
set -e -o pipefail
cd "$(dirname "$0")"
[ "$(id -u)" != 0 ] || { echo "Run this as yourself, without sudo: the server is installed for one user." >&2; exit 1; }
bin=$HOME/.local/bin
units=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user
apps=${XDG_DATA_HOME:-$HOME/.local/share}/applications
icons=${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps
if [ "$1" = --remove ]; then
  systemctl --user disable --now droidhpsdr-server.service 2>/dev/null || true
  rm -f "$bin/droidhpsdr-server" "$bin/droidhpsdr-server-open" "$bin/droidhpsdr-mail" "$units/droidhpsdr-server.service" \
        "$units/default.target.wants/droidhpsdr-server.service" "$apps/droidhpsdr-server.desktop" "$icons/droidhpsdr-server.svg"
  systemctl --user daemon-reload 2>/dev/null || true
  echo "removed (settings and key kept in ~/.config/droidhpsdr-server and ~/.local/share/droidhpsdr-server)"
  exit 0
fi
if [ -f droidhpsdr-server ]; then   # the download
  built=$PWD/droidhpsdr-server
  if ! why=$("$built" --version 2>&1); then
    echo "The server doesn't run on this computer, so nothing was installed. It said:" >&2
    echo "$why" >&2
    echo "It needs a 64-bit Intel or AMD computer and a Linux from 2022 or newer, with systemd." >&2
    exit 1
  fi
else
  built=${OUT:-$PWD/../build-android/host-test}/droidhpsdr-server
  [ -x "$built" ] || ./build.sh
fi
mkdir -p "$bin" "$units" "$apps" "$icons"
install -m 755 "$built" "$bin/droidhpsdr-server.new" && mv -f "$bin/droidhpsdr-server.new" "$bin/droidhpsdr-server"
mail=$(dirname "$built")/droidhpsdr-mail   # Winlink's
[ ! -f "$mail" ] || { install -m 755 "$mail" "$bin/droidhpsdr-mail.new" && mv -f "$bin/droidhpsdr-mail.new" "$bin/droidhpsdr-mail"; }
install -m 755 droidhpsdr-server-open "$bin/droidhpsdr-server-open"
install -m 644 icon.svg "$icons/droidhpsdr-server.svg"
cat > "$units/droidhpsdr-server.service" <<UNIT
[Unit]
Description=DroidHPSDR server (the HL2 from the phone)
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
Name=DroidHPSDR server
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
echo "installed: open \"DroidHPSDR server\" from the app launcher (it starts the server); \"Start by itself\" is on its page"
command -v qrencode >/dev/null || echo "One thing is missing: the program \"qrencode\", which draws the QR code the phone scans.
Install it with your package manager, for example:  sudo apt install qrencode   (Fedora: sudo dnf install qrencode, Arch: sudo pacman -S qrencode)"
