#!/bin/bash
# Builds and runs SSTV's test without a radio (sstv_test.c) on this PC.   -b: only build it   quick: a part of it
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=$PWD/build-android/sstv${SAN:+-san}; mkdir -p "$D"
X=third_party/openx6100-sstv A=android/native/apps/sstv
for f in $X/*.c; do gcc -std=gnu17 -O2 -w -g -D_GNU_SOURCE ${LOUD:+-DSSTV_LOUD} ${SAN:+-fsanitize=$SAN} -include $A/standin/quiet.h -I$A/standin -c "$f" -o "$D/$(basename "$f" .c).o" & done; wait
gcc -std=gnu17 -O2 -g -Wall -D_GNU_SOURCE ${SAN:+-fsanitize=$SAN} -DSSTV_MODEL="$PWD/$X/sstv_dnn.bin" -I$A -I$X tools/sstv/sstv_test.c $A/sstv_{tx,rx,work}.c "$D"/*.o -lm -pthread -o "$D/sstv_test"
[ "$1" = -b ] || "$D/sstv_test" "$@"
