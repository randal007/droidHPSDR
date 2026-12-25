#!/bin/bash
# Auto att. on voice against WDSP's PureSignal, without a radio (ps_voice_test.c): builds and runs it on this PC.
set -e -o pipefail
cd "$(dirname "$0")/../.."
[ -f build-android/host-test/flags.sh ] || tools/host-test/build.sh >/dev/null
. build-android/host-test/flags.sh
D=$PWD/build-android/ps; mkdir -p "$D"
[ -f "$D/wdspWisdom01" ] || cp build-android/host-test/wdspWisdom01 "$D/" 2>/dev/null || true
gcc $CF -O2 tools/ps/ps_voice_test.c android/native/app/ps_voice_att.c \
  "${LIBS[0]}" "${LIBS[1]}" "${LIBS[2]}" -lfftw3 -lfftw3f -lstdc++ -lm -pthread -o "$D/ps_voice_test"
gcc $CF -O2 tools/ps/frame_test.c server/ps_frame.c -lcrypto -lm -o "$D/frame_test" && "$D/frame_test" tools/ps/frame.txt $FRAME_NEW   # AmpView for Remote
[ "$1" = frame ] && exit
cd "$D"; ./ps_voice_test
