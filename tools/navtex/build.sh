#!/bin/bash
# Builds and runs NAVTEX's test without a radio (navtex_test.c) on this PC. quick: a shorter one. -b: only build.
# OX=<OpenX6100's src/navtex>: its receiver beside ours in the tables.
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=$PWD/build-android/navtex; mkdir -p "$D"
A=android/native/apps
gcc -std=gnu17 -O2 -g -Wall -Wextra -Wno-missing-field-initializers -D_GNU_SOURCE -DNAVTEX_MONO=sim_mono ${SAN:+-fsanitize=$SAN} -I$A/navtex -I$A/common ${OX:+-DOX -I"$OX"} tools/navtex/navtex_test.c $A/navtex/*.c ${OX:+"$OX/sitorb.c"} -lm -o "$D/navtex_test${OX:+x}"
[ "$1" = -b ] || "$D/navtex_test${OX:+x}" "$@"
