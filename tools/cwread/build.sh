#!/bin/bash
# Builds and runs the CW reader's test without a radio (cw_test.c) on this PC. "quick": fewer overs; -v: what was sent and read; a word: only the
# tests with it in their name. OX=1: OpenX6100's decoder instead, to compare (its source tree in OXSRC, liquid-dsp in LIQUID, both only read).
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=${OUT:-$PWD/build-android/cwread}; mkdir -p "$D"
K=third_party/ft8-qmx/components/ft8_lib A=android/native/apps/cwread T=tools/cwread
M="-DCW_NARROW=$PWD/third_party/deepcw-engine/model_narrow.onnx -DCW_MODERN=$PWD/third_party/modern-cw-decoder/model.onnx"
F="-O3 -g -Wall -Wextra -Wno-array-bounds -D_GNU_SOURCE ${SAN:+-fsanitize=$SAN} -I$A -I$K"
if [ -n "$OX" ]; then
  OXSRC=${OXSRC:-$HOME/Work/x6100/wt-tp12/src} LIQUID=${LIQUID:-$HOME/Work/x6100/x6100_gui/tools/js8_ui_harness/deps}
  gcc -std=gnu17 $F -DTHEIRS -c $T/cw_test.c -o "$D/ox_test.o"
  gcc -std=gnu17 $F -c $A/cw_code.c -o "$D/ox_code.o"
  g++ -std=c++20 -O3 -w -I"$OXSRC/cw_decoder" -I"$LIQUID/include" $T/theirs.cpp "$OXSRC"/cw_decoder/{time_classifier,morse_decoder,cw_receiver}.cpp "$D"/ox_{test,code}.o "$LIQUID/lib/libliquid.a" -lfftw3f -lm -o "$D/ox_test"
  [ "$1" = -b ] || "$D/ox_test" "$@"; exit
fi
R="$A/cw_find.c $A/cw_read.c $A/cw_ear.c $A/cw_net.c $A/cw_code.c $K/fft/kiss_fft.c $K/fft/kiss_fftr.c"
gcc -std=gnu17 $F $M $T/net_test.c $A/cw_net.c -lm -pthread -o "$D/net_test"
gcc -std=gnu17 $F $M $T/cw_test.c $T/ours.c $R -lm -pthread -o "$D/cw_test"
[ "$1" = -b ] && exit   # only build
"$D/net_test" third_party/modern-cw-decoder
"$D/cw_test" "$@"
