#!/bin/bash
# Builds and runs Hellschreiber's test without a radio (hell_test.c) on this PC.
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=$PWD/build-android/hell; mkdir -p "$D"
X=third_party/openx6100-text K=third_party/ft8-qmx/components/ft8_lib A=android/native/apps
gcc -std=gnu17 -O2 -g -Wall -Wextra -Wno-unknown-pragmas -Wno-unused-parameter -D_GNU_SOURCE ${SAN:+-fsanitize=$SAN} -I$A/text -I$A/text/standin -I$A/common -I$X -I$K tools/hell/hell_test.c $A/text/*.c \
  $X/{psk_rx,psk_spec,digi_txq,rtty_afc,olivia,olivia_demod,olivia_mod,olivia_resamp}.c $K/fft/kiss_fft.c -lm -pthread -o "$D/hell_test"
gcc -std=gnu17 -O2 -w -I$A/text tools/hell/fldigi_check.c -lm -o "$D/fldigi_check"
cd "$D"
[ "$1" = -b ] && exit 0             # -b: only build
if [ "$1" = fldigi ]; then          # against fldigi's way of sending and receiving, both ways
  T='CQ DE K1ABC PSE K' bad=0
  for k in feld slow fm105 fm245 hell80 x5 x9; do
    ./fldigi_check send $k f.f32 "$T"; r=$(./hell_test read $k f.f32 1500)
    ./hell_test make $k o.f32 1500 "$T" font 4; d=$(./fldigi_check draw $k o.f32 "$T")
    [[ "$r" == *"$T"* ]] && awk "BEGIN{exit !($d > 90)}" && s='ok  ' || { s=FAIL; bad=1; }
    echo "$s $k: what fldigi sends reads \"$r\"; on fldigi's paper $d % of our dots are right"
  done
  exit $bad
fi
./hell_test "$@"
