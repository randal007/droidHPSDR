#!/bin/bash
# Builds and runs the JS8 engine's test (js8_test.cpp) on this PC, about 6 minutes; V=1 prints every event.
#   --standin: the stand-ins for Boost against Boost; --band: a JS8 band for the radio simulator
set -e -o pipefail
cd "$(dirname "$0")/../.."
OUT=$PWD/build-android/host-test
tools/host-test/build.sh >/dev/null
. "$OUT/flags.sh"
D=$PWD/build-android/js8; rm -rf "$D"; mkdir -p "$D"
JX=third_party/openx6100-js8; JC=third_party/js8core
if [ "$1" = --band ]; then   # the radio simulator with a JS8 band to look at (band.cpp)
  for f in hpsdrsim newhpsdrsim; do gcc -w -D_GNU_SOURCE -O2 -c src/$f.c -o "$D/$f.o"; done
  g++ -std=c++20 -O2 -w -I$JC/include -I$JC -I$JX -Iandroid/native/apps/js8 tools/js8/band.cpp $JX/testsignal.cpp "$D"/{hpsdrsim,newhpsdrsim}.o "$OUT"/o/j[cx]_*.o "$OUT"/o/js8_port.o \
    $(printf '%s\n' "${LIBS[@]}" | grep wrap=fftwf) -Wl,--wrap=sendto -Wl,--wrap=recvfrom -lfftw3f -lm -pthread -o "$D/bandsim"
  echo "built $D/bandsim"
  exit
fi
if [ "$1" = --standin ]; then   # the decoder with our stand-ins for Boost against Boost itself (this PC has it): the same?
  for v in ours boost; do
    mkdir -p "$D/$v"; F="-std=c++20 -O2 -w -DNDEBUG -I$JC/include -I$JC -I$JX"; [ $v = ours ] && F="-Iandroid/native/apps/js8/standin $F"
    g++ $F -c $JC/src/decoder/legacy_decoder.cpp -o "$D/$v/jc_legacy_decoder.o"
    g++ $F tools/js8/standin_test.cpp $JX/testsignal.cpp "$D/$v/jc_legacy_decoder.o" $(ls "$OUT"/o/jc_*.o | grep -v legacy) "$OUT"/o/jx_*.o "$OUT"/o/js8_port.o \
      $(printf '%s\n' "${LIBS[@]}" | grep wrap=fftwf) -lfftw3f -pthread -o "$D/$v/test"
    "$D/$v/test" > "$D/$v.txt" &
  done
  wait
  n=$(grep -c SNR "$D/boost.txt"); [ "$n" -gt 20 ] || { echo "FAIL only $n decodes"; exit 1; }
  diff "$D/ours.txt" "$D/boost.txt" && echo "PASS the same with our stand-ins: $n decodes"
  exit
fi
g++ -std=c++20 -O2 -g -w -I$JC/include -I$JC -I$JX -Iandroid/native/apps/js8 -Iandroid/native/apps/common tools/js8/js8_test.cpp \
  "$OUT"/o/j[cx]_*.o "$OUT"/o/js8_{app,key,port,store}.o $(printf '%s\n' "${LIBS[@]}" | grep wrap=fftwf) -lfftw3f -pthread -o "$D/js8_test"
"$D/js8_test" "$D"
