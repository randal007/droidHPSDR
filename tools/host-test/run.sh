#!/bin/bash
# The app's native side on this PC (no phone, no radio): builds it against
# deskHPSDR's radio simulator (src/hpsdrsim.c) and runs the CAT test.
# Needs gcc, fftw, and rnnoise + libspecbleach built for this PC
# (WLIBS, default: the desktop deskHPSDR's wdsp-libs folder) and libwebsockets (LWS, the same deskHPSDR's).
# The renames for rigctl.c / cw_engine.c are read from android/native/CMakeLists.txt.
set -e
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
for f in old_protocol old_discovery discovered message nw_toolset band mode filter receiver vfo store property appearance \
         buffered_audio transmitter tx_off vox sintab rigctl cw_engine tci tci_audio rtty_engine midi2 midi3 actions; do
  x=; [ $f = rigctl ] && x="-include android/native/app/cat_recv.h"
  gcc $CF $(renames $f.c) $x -c src/$f.c -o "$OUT/o/u_$f.o"
done
for f in compat/glib_compat headless/radio_state headless/stubs headless/net_target headless/n2adr app/transmit app/puresignal \
         app/cw app/cat app/tci_app app/midi_app app/oc app/autogain app/demo app/dsp app/radio_core app/display_bridge app/hl2 app/playback; do
  gcc $CF -c android/native/$f.c -o "$OUT/o/$(basename $f).o"
done
python3 tools/host-test/mkstubs.py > "$OUT/stub.c"
gcc $CF -c "$OUT/stub.c" -o "$OUT/o/stub.o"
gcc $CF -c tools/host-test/main.c -o "$OUT/o/main.o"
gcc -o "$OUT/cattest" "$OUT"/o/*.o "$OUT/libwdsp.a" "$WLIBS/lib/librnnoise.a" "$WLIBS/lib/libspecbleach.a" "$LWS/lib/libwebsockets.a" -lssl -lcrypto -lcap \
  -Wl,--wrap=old_protocol_audio_samples -lfftw3 -lfftw3f -lm -pthread
gcc -O2 -w -D_GNU_SOURCE -o "$OUT/hpsdrsim" src/hpsdrsim.c src/newhpsdrsim.c -lm
LAN=$(ip -4 -o route get 192.168.0.1 | grep -oE 'src [0-9.]+' | cut -d' ' -f2)
rc=0
for t in ${TESTS:-cat tci midi oc tx}; do timeout 400 python3 tools/host-test/${t}_test.py "$OUT" "$LAN" || rc=1; done
exit $rc
