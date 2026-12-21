#!/bin/bash
# The world map (android/native/apps/common/map) on this PC: builds build-android/map/map_test and runs it: places,
# views, paths, and three views drawn (build-android/map/*.ppm) with their times. --phone also builds an arm64 one:
#   adb push build-android/map/map_test-arm64 android/app/src/main/assets/map/{js8_map.bin,cty.dat} /data/local/tmp/
#   adb shell "cd /data/local/tmp && ./map_test-arm64 . /data/local/tmp"
set -e
cd "$(dirname "$0")/../.."
T=third_party/openx6100-map M=android/native/apps/common/map O=build-android/map
SRC=(tools/map/map_test.cpp $M/world_map.cpp $T/{map_render,geo,callsign_place}.cpp)
FL=(-O2 -std=c++20 -Wall -I$M -I$T)
mkdir -p $O
g++ "${FL[@]}" "${SRC[@]}" -o $O/map_test
$O/map_test android/app/src/main/assets/map $O
if [ "$1" = --phone ]; then
  NDK=$(ls -d ~/Android/Sdk/ndk/* | sort -V | tail -1)
  "$NDK"/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android34-clang++ "${FL[@]}" -static-libstdc++ "${SRC[@]}" -o $O/map_test-arm64
  echo "built $O/map_test-arm64"
fi
