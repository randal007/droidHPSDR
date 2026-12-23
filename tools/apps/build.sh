#!/bin/bash
# The radio simulator that plays a sound file as a USB signal (band.c), for the newer apps: build-android/apps/bandsim
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=$PWD/build-android/apps; mkdir -p "$D"
gcc -w -D_GNU_SOURCE -O2 src/hpsdrsim.c src/newhpsdrsim.c tools/apps/band.c -Wl,--wrap=sendto -Wl,--wrap=recvfrom -lm -pthread -o "$D/bandsim"
