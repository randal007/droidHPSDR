#!/bin/bash
# A lab for looking at an app in Remote with a simulated radio: a network of its own (nothing reaches the LAN: the simulator answers
# discovery like a radio) with the radio simulator, droidhpsdr-server and the virtual phone (run.sh). It never touches the installed server.
#   tools/emulator/lab.sh start [band.f32 [dB]]   runs it (in the background; Ctrl+C or kill ends all of it). The band: 48 kHz mono float, tools/apps/band.c;
#     or FILE.iq [middle, Hz]: a whole band of I and Q (tools/finder/build.sh --band)
#     SIMAPP=build-android/winlink/stationsim (whole path) start: another simulator; tools/winlink/lab_station.py is the station in it
#   ... band FILE [dB]      another band    ... server      the server again, newly built    ... install   the app, newly built
#   ... app COLUMN ROW      starts the app fresh and opens an app's card (columns 1-4, rows 1-4 as in the Apps box)
#   ... adb ...             adb in the lab   ... shot FILE.jpg   a picture, 1560 wide; screen taps are in 3120x1440
#   ... log                 the server's log
# The first time only: in the app, Remote, 192.168.77.1 port 50100 and the key: droidhpsdr-server --show-key with the lab's config.
R=$(cd "$(dirname "$0")/../.." && pwd); L=${DROID_LAB:-$HOME/.cache/droidhpsdr-lab}; ADB=${EMULATOR_SDK:-$HOME/Android/emulator-sdk}/platform-tools/adb
in_lab() { nsenter -t "$(cat "$L/pid")" -U -n --preserve-credentials "$@"; }
a() { in_lab "$ADB" -s emulator-5580 "$@"; }
sim() { cp -f "${SIMAPP:-$R/build-android/apps/bandsim}" "$L/sim-app"; cd "$L"; case $1 in *.iq) export APPIQ=$1 APPIQ_HZ=${2:-14080000} ;; esac; APPBAND=$1 APPBAND_DB=${2:-15} setsid ./sim-app -hermeslite2 > sim.log 2>&1 < /dev/null & echo $! > "$L/simpid"; }
srv() { cp -f "$R/build-android/host-test/droidhpsdr-server" "$L/srv-app"; cp -f "$R/build-android/host-test/droidhpsdr-mail" "$L/" 2>/dev/null; cd "$L"; unset DBUS_SESSION_BUS_ADDRESS
  XDG_DATA_HOME=$L/data XDG_CONFIG_HOME=$L/conf XDG_RUNTIME_DIR=$L setsid ./srv-app --config "$L/server.conf" > server.log 2>&1 < /dev/null & echo $! > "$L/srvpid"; }
stop() { kill "$(cat "$L/$1")" 2>/dev/null; sleep 1; }
case $1 in
  start) mkdir -p "$L"; exec unshare -rn "$0" inside "$2" "$3" ;;
  inside) ip link set lo up; ip link add v0 type veth peer name v1; ip addr add 192.168.77.1/24 dev v0; ip link set v0 up; ip link set v1 up
    echo $$ > "$L/pid"; printf 'radio_ip = 192.168.77.1\nreceive_only = 0\n' > "$L/server.conf"
    trap 'kill $(cat "$L/simpid" "$L/srvpid") $E 2>/dev/null; exit' INT TERM EXIT
    (sim "$2" "$3"); sleep 2; (srv); "$R/tools/emulator/run.sh" > "$L/emu.log" 2>&1 & E=$!; wait $E ;;
  _sim) sim "$2" "$3" ;;
  _srv) srv ;;
  band) stop simpid; in_lab "$0" _sim "$(realpath "$2")" "$3" ;;
  server) stop srvpid; in_lab "$0" _srv ;;
  install) a install -r "$R/android/app/build/outputs/apk/debug/app-debug.apk" ;;
  adb) shift; a "$@" ;;
  shot) a exec-out screencap -p > "$L/shot.png"; magick "$L/shot.png" -resize 1560x "$2" ;;
  log) tail -n "${2:-30}" "$L/server.log" ;;
  app) X=(0 500 1180 1880 2600); Y=(0 400 640 880 1130)
    a shell am force-stop io.github.randal007.droidhpsdr; sleep 1; a shell am start -n io.github.randal007.droidhpsdr/.MainActivity > /dev/null; sleep "${WAIT:-10}"
    a shell input tap 3000 120; sleep 1.2; a shell input tap 2612 282; sleep 1.5; a shell input tap "${X[$2]}" "${Y[$3]}" ;;
  *) sed -n 2,13p "$0" ;;
esac
