#!/bin/bash
# tools/rade/voice_test: RADE's voice on this PC, without a radio (see voice_test.c). Result: build-android/rade/voice_test
set -e
cd "$(dirname "$0")/../.."
android/deps/build-rade.sh pc
O=build-android/rade; R=build-android/pc-rade; A=android/native/apps/rade; T=third_party/freedv-text/pipeline
mkdir -p $O
for f in rade_text ldpc_decode ldpc_encode; do g++ -std=c++20 -O2 -w -I$A/standin/util -c $T/$f.cpp -o $O/$f.o; done
gcc -std=gnu17 -O2 -Wall -Wextra ${SAN:-} -D_GNU_SOURCE -I$A -I$T -I$R/include -o $O/voice_test tools/rade/voice_test.c $A/rade_voice.c $O/{rade_text,ldpc_decode,ldpc_encode}.o $R/rade.o -lstdc++ -lm -pthread
echo "built $O/voice_test"
