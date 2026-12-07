#!/bin/bash
# The app's native side on this PC (no phone, no radio): builds it against
# deskHPSDR's radio simulator (src/hpsdrsim.c) and runs the CAT test.
# Needs gcc, fftw, and rnnoise + libspecbleach built for this PC
# (WLIBS, default: the desktop deskHPSDR's wdsp-libs folder) and libwebsockets (LWS, the same deskHPSDR's).
# The renames for rigctl.c / cw_engine.c are read from android/native/CMakeLists.txt.
set -e -o pipefail
cd "$(dirname "$0")/../.."
LWS=${LWS:-$HOME/Work/deskhpsdr/libwebsockets-5/build}
export WLIBS=${WLIBS:-$HOME/Work/deskhpsdr/wdsp-libs} OUT=${OUT:-$PWD/build-android/host-test}
mkdir -p "$OUT/o" "$OUT/w"
if [ ! -f "$OUT/libwdsp.a" ] || [ -n "$(find wdsp-2.11 -name '*.[ch]' -newer "$OUT/libwdsp.a" -print -quit)" ]; then
  srcs=$(printf 'print-sources:\n\t@echo $(SOURCES)\n' | make -s --no-print-directory -C wdsp-2.11 -f Makefile -f - print-sources 2>/dev/null | tail -1)
  printf '%s\n' $srcs | xargs -P"$(nproc)" -I{} sh -c 'gcc -O2 -w -fno-strict-aliasing -pthread -D_GNU_SOURCE -Iwdsp-2.11 -I"$WLIBS/include" -c wdsp-2.11/{} -o "$OUT/w/$(basename {} .c).o"'
  rm -f "$OUT/libwdsp.a"; ar rcs "$OUT/libwdsp.a" "$OUT"/w/*.o
fi
CF="-std=gnu17 -O1 -g -w -D_GNU_SOURCE -DAUDIO_RINGBUFFER -DMINIAUDIO -Itools/host-test/inc -Iandroid/native/compat -Iandroid/native/headless -Iandroid/native/app -Isrc -Iwdsp-2.11 -I$LWS/include -pthread"
renames() { grep -A2 "set_source_files_properties(\${UPSTREAM}/$1 PROPERTIES COMPILE_DEFINITIONS" android/native/CMakeLists.txt | grep -oE '[a-z_]+=droid_[a-z_]+' | sort -u | sed 's/^/-D/'; }
# all files at once, on every core
one() {
  case $1 in
    u:*) f=${1#u:}; x=; [ "$f" = rigctl ] && x="-include android/native/app/cat_recv.h"; [ "$f" = vfo ] && x="-include android/native/headless/xvtr_band.h"; [ "$f" = old_protocol ] && x="-include android/native/headless/xvtr_view.h"
         gcc $CF $(renames "$f.c") $x -c "src/$f.c" -o "$OUT/o/u_$f.o" ;;
    *) gcc $CF -c "$1" -o "$OUT/o/$(basename "$1" .c).o" ;;
  esac
}
export CF; export -f one renames
UP="old_protocol old_discovery discovered message nw_toolset band mode filter receiver vfo store property \
    appearance buffered_audio transmitter tx_off vox sintab rigctl cw_engine tci tci_audio rtty_engine midi2 \
    midi3 actions"
APP="compat/glib_compat headless/radio_state headless/stubs headless/net_target headless/n2adr headless/xvtr_band app/transmit \
     app/puresignal app/cw app/cat app/tci_app app/midi_app app/oc app/xvtr app/autogain app/demo app/dsp \
     app/radio_core app/display_bridge app/hl2 app/playback"
python3 tools/host-test/mkstubs.py > "$OUT/stub.c"
{ printf 'u:%s\n' $UP; printf 'android/native/%s.c\n' $APP; echo "$OUT/stub.c"; echo tools/host-test/main.c; echo sim; } |
  xargs -P"$(nproc)" -I{} bash -c 'if [ {} = sim ]; then gcc -O2 -w -D_GNU_SOURCE -o "$OUT/hpsdrsim" src/hpsdrsim.c src/newhpsdrsim.c -lm; else one {}; fi'
gcc -o "$OUT/cattest" "$OUT"/o/*.o "$OUT/libwdsp.a" "$WLIBS/lib/librnnoise.a" "$WLIBS/lib/libspecbleach.a" "$LWS/lib/libwebsockets.a" -lssl -lcrypto -lcap \
  -Wl,--wrap=old_protocol_audio_samples -lfftw3 -lfftw3f -lm -pthread
export WISDOM="$OUT/"
[ -f "$OUT/wdspWisdom01" ] || "$OUT/cattest" > /dev/null
# The tests, all at once: each in its own folder and its own private network (they use the same ports), with no root
# rights in it. One at a time, in full: JOBS=1. What a test printed: $OUT/t/<test>/log.
test1() {
  mkdir -p "$OUT/t/$1"; ln -sf "$OUT/cattest" "$OUT/hpsdrsim" "$OUT/t/$1/"
  unshare -rn bash -c 'ip link set lo up; ip link add v0 type veth peer name v1; ip addr add 192.168.77.1/24 dev v0; ip link set v0 up; ip link set v1 up
    exec setpriv --bounding-set=-all --inh-caps=-all timeout 400 python3 "tools/host-test/$0_test.py" "$1" 192.168.77.1' "$1" "$OUT/t/$1" > "$OUT/t/$1/log" 2>&1
  echo $? > "$OUT/t/$1/rc"
  [ "$JOBS" = 1 ] && cat "$OUT/t/$1/log" || { grep -E '^FAIL|Error' "$OUT/t/$1/log"; tail -1 "$OUT/t/$1/log"; }
  return "$(cat "$OUT/t/$1/rc")"
}
export -f test1; export JOBS=${JOBS:-$(nproc)}
printf '%s\n' ${TESTS:-cat tci midi oc tx xvtr} | xargs -P"$JOBS" -I{} bash -c 'test1 {}'
