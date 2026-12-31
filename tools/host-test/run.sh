#!/bin/bash
# The app's native side on this PC (no phone, no radio), against deskHPSDR's radio simulator
# (src/hpsdrsim.c): build.sh compiles it, this links the test program and runs the tests.
set -e -o pipefail
cd "$(dirname "$0")/../.."
export OUT=${OUT:-$PWD/build-android/host-test}
server/build.sh >/dev/null   # compiles the core (tools/host-test/build.sh) and links droidhpsdr-server (the remote test)
# the remote test also runs the phone's RemoteEngine.kt on the PC: its compiled classes and their classpath
if [[ " ${TESTS:-remote} " == *" remote "* || " $TESTS " == *" cwnet "* ]]; then
  [ -n "$JAVA_HOME" ] || export JAVA_HOME=$(mise where java@temurin-21 2>/dev/null || ls -d "$HOME"/.local/share/mise/installs/java/temurin-21* | tail -1)
  (cd android && ./gradlew -q remoteTestClasspath)
fi
. "$OUT/flags.sh"
gcc $CF -c tools/host-test/main.c -o "$OUT/main.o"
for f in app tx; do gcc $CF -DWSPR_TEST -c android/native/apps/wspr/wspr_$f.c -o "$OUT/wspr_test_$f.o"; done   # with main.c's clock
gcc -o "$OUT/cattest" $(ls "$OUT"/o/*.o | grep -v '/wspr_[a-z]*\.o$') "$OUT"/wspr_test_{app,tx}.o "$OUT/main.o" "${LIBS[@]}" -Wl,--wrap=old_protocol_iq_audio_samples -Wl,--wrap=audio_get_next_mic_sample
tools/ft8/build.sh --robot >/dev/null 2>&1   # the radio simulator with FT8 stations that answer
tools/wspr/build.sh --band >/dev/null      # ...and with a WSPR band
tools/rade/build.sh >/dev/null; tools/winlink/build.sh station; tools/apps/build.sh; tools/text/build.sh -b 2>/dev/null; tools/hell/build.sh -b 2>/dev/null; tools/sstv/build.sh -b 2>/dev/null; tools/jtty/build.sh -b; tools/dsc/build.sh -b; tools/wefax/build.sh -b; tools/navtex/build.sh -b; tools/cwread/build.sh -b; tools/finder/build.sh --band   # ...and one that plays a sound file, for the newer apps
gcc -shared -fPIC -O2 -o "$OUT/ep2_tap.so" tools/host-test/ep2_tap.c -ldl   # the transmitted signal, for cwnet
gcc -O2 -Iandroid/native/app tools/host-test/sound_test.c android/native/app/remote_sound.c android/native/app/recorder.c -lopus -lm -pthread -o "$OUT/soundtest"
export WISDOM="$OUT/"
[ -f "$OUT/wdspWisdom01" ] || "$OUT/cattest" > /dev/null
# The tests, all at once: each in its own folder and its own private network (they use the same ports), with no root
# rights in it. One at a time, in full: JOBS=1. What a test printed: $OUT/t/<test>/log.
test1() {
  mkdir -p "$OUT/t/$1"; ln -sf "$OUT/cattest" "$OUT/hpsdrsim" "$OUT/droidhpsdr-server" "$OUT/soundtest" "$OUT/t/$1/"
  unshare -rn bash -c 'ip link set lo up; ip link add v0 type veth peer name v1; ip addr add 192.168.77.1/24 dev v0; ip link set v0 up; ip link set v1 up
    unset DBUS_SESSION_BUS_ADDRESS; export XDG_RUNTIME_DIR="$1"   # no tray icons from the tests on the real bar
    exec setpriv --bounding-set=-all --inh-caps=-all timeout 560 python3 "tools/host-test/$0_test.py" "$1" 192.168.77.1' "$1" "$OUT/t/$1" > "$OUT/t/$1/log" 2>&1
  echo $? > "$OUT/t/$1/rc"
  [ "$JOBS" = 1 ] && cat "$OUT/t/$1/log" || { grep -E '^FAIL|Error' "$OUT/t/$1/log"; tail -1 "$OUT/t/$1/log"; }
  return "$(cat "$OUT/t/$1/rc")"
}
export -f test1; export JOBS=${JOBS:-$(nproc)}
printf '%s\n' ${TESTS:-cat tci midi oc tx ft8 ft8qso ft4qso ft2qso js8 wspr text hell sstv jtty wefax navtex dsc cw rade winlink wlnoise wlmail aprs cwbuf cwnet finder scroll xvtr remote ps sound txsafe voice page tray} | xargs -P"$JOBS" -I{} bash -c 'test1 {}'
