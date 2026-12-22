#!/bin/bash
# The world map (android/native/apps/common/map) on this PC: builds build-android/map/map_test and runs it: places,
# views, paths. The drawing's sums and gestures: cd android; ./gradlew mapTest
set -e
cd "$(dirname "$0")/../.."
T=third_party/openx6100-map M=android/native/apps/common/map O=build-android/map
SRC=(tools/map/map_test.cpp $M/world_map.cpp $T/{geo,callsign_place}.cpp)
FL=(-O2 -std=c++20 -Wall -I$M -I$T)
mkdir -p $O
g++ "${FL[@]}" "${SRC[@]}" -o $O/map_test
$O/map_test android/app/src/main/assets/map
