#!/bin/bash
# Builds and runs the mode finder's test (finder_test.c) on this PC. build.sh [quick]; build.sh -b only builds;
# build.sh --band: also a minute of band for the radio simulator: APPIQ=build-android/finder/band.iq build-android/apps/bandsim (its middle: 14.080 MHz).
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=$PWD/build-android/finder; mkdir -p "$D"
K=third_party/ft8-qmx/components/ft8_lib
gcc -std=gnu17 -O3 -fopenmp-simd -g -Wall -Wextra -Wno-misleading-indentation -Wno-implicit-fallthrough ${SAN:+-fsanitize=$SAN} -Iandroid/native/apps/finder -I$K tools/finder/finder_test.c android/native/apps/finder/finder.c android/native/apps/finder/finder_wide.c $K/fft/kiss_fft.c -lm -o "$D/finder_test"
gcc -std=gnu17 -O3 -fopenmp-simd -g -Wall ${SAN:+-fsanitize=$SAN} -Iandroid/native/apps/finder -I$K tools/finder/rec.c android/native/apps/finder/finder.c android/native/apps/finder/finder_wide.c $K/fft/kiss_fft.c -lm -o "$D/rec"      # over a recording
if [ "$1" = --band ]; then [ -s "$D/band.iq" ] && [ "$D/band.iq" -nt tools/finder/finder_test.c ] || MAKE="$D/band.iq" "$D/finder_test"; exit; fi
[ "$1" = -b ] || "$D/finder_test" "$@" build-android/finder/voice.f32
