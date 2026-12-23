#!/bin/bash
# Builds and runs the keyboard modes' test without a radio (text_test.c) on this PC.
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=$PWD/build-android/text; mkdir -p "$D"
X=third_party/openx6100-text K=third_party/ft8-qmx/components/ft8_lib A=android/native/apps
gcc -std=gnu17 -O2 -g -Wall -Wno-unknown-pragmas -D_GNU_SOURCE ${SAN:+-fsanitize=$SAN} -I$A/text -I$A/text/standin -I$A/common -I$X -I$K tools/text/text_test.c $A/text/*.c \
  $X/{psk_rx,psk_spec,digi_txq,rtty_afc,olivia,olivia_demod,olivia_mod,olivia_resamp}.c $K/fft/kiss_fft.c -lm -pthread -o "$D/text_test"
[ "$1" = -b ] || "$D/text_test" "$@"   # -b: only build
