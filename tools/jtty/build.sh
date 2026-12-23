#!/bin/bash
# Builds and runs JTTY's test without a radio (jtty_test.c) on this PC. quick: a shorter one; OX=1: OpenX6100's receiver without ours around it.
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=$PWD/build-android/jtty; mkdir -p "$D"
X=third_party/openx6100-jtty K=third_party/ft8-qmx/components/ft8_lib A=android/native/apps
CF="-std=gnu17 -O2 -g -Wall -Wno-unknown-pragmas -D_GNU_SOURCE ${SAN:+-fsanitize=$SAN} -I$A/jtty -I$A/common -I$X -I$K/fft"
one() { gcc $CF -c "$1" -o "$D/$2.o" "${@:3}"; }
[ -z "$OX" ] || R=x
one $X/jtty_rx.c rx$R ${R:+-DOX} $([ -n "$OX" ] || echo -Djtty_demod_search=jtty_hear_search -Djtty_demod_try=jtty_hear_try -Djtty_demod_ghost=jtty_hear_ghost)
gcc $CF tools/jtty/jtty_test.c $A/jtty/*.c "$D/rx$R.o" $X/jtty_{demod,fec,mod,pack,proto,source}.c $K/fft/kiss_fft.c -lm -pthread -o "$D/jtty_test$R"
[ "$1" = -b ] || "$D/jtty_test$R" "$@"   # -b: only build
