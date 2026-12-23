#!/bin/bash
# Builds and runs the WSPR app's test without a radio (wspr_test.c) on this PC, and compares with WSJT-X's wsprd if it's here.
#   --band: the radio simulator with a WSPR band (band.c) into build-android/wspr/bandsim
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=$PWD/build-android/wspr; mkdir -p "$D"
X=third_party/openx6100-wspr; SRC=($X/wspr_{encode,demod,fano}.c $X/wsprd/{nhash,wsprd_utils}.c)
if [ "$1" = --band ]; then
  gcc -w -D_GNU_SOURCE -O2 -I$X src/hpsdrsim.c src/newhpsdrsim.c tools/wspr/band.c $X/wspr_encode.c -Wl,--wrap=sendto -Wl,--wrap=recvfrom -lm -pthread -o "$D/bandsim"
  echo "built $D/bandsim"
  exit
fi
[ -f build-android/host-test/flags.sh ] || tools/host-test/build.sh >/dev/null
. build-android/host-test/flags.sh
gcc $CF -O2 -DWSPR_TEST -Iandroid/native/apps/wspr -I$X tools/wspr/wspr_test.c android/native/apps/wspr/wspr_tx.c "${SRC[@]}" -lm -pthread -o "$D/wspr_test"
cd "$D"; ./wspr_test
if command -v wsprd >/dev/null; then
  for w in own band; do echo "wsprd, $w.wav:"; wsprd -f 14.0956 $w.wav | grep -v '<DecodeFinished>'; done
fi
