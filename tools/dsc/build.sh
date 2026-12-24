#!/bin/bash
# Builds and runs the DSC receiver's test without a radio (dsc_test.c) on this PC. OUT: where to, SAN=address,undefined: with the checks.
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=${OUT:-$PWD/build-android/dsc}; mkdir -p "$D"
A=android/native/apps/dsc
gcc -std=gnu17 -O2 -g -Wall -Wextra -Wno-missing-field-initializers -D_GNU_SOURCE ${SAN:+-fsanitize=$SAN} -I$A -Itools/dsc tools/dsc/dsc_test.c $A/dsc_rx.c -lm -o "$D/dsc_test"
[ "$1" = -b ] || "$D/dsc_test" "$@"            # -b: only build
