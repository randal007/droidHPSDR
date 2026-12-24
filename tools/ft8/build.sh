#!/bin/bash
# Builds tools/ft8/ft8_wav (the FT8 decoder over WAV files) for this PC into build-android/ft8/, and with
# --phone an arm64 one for the S26 (the NDK's clang, android 34) to time the decoder there:
#   adb push build-android/ft8/ft8_wav-arm64 /data/local/tmp/ && adb shell /data/local/tmp/ft8_wav-arm64 <wav>...
set -e
cd "$(dirname "$0")/../.."
Q=third_party/ft8-qmx
SRC=(android/native/apps/ft8/ft8_decode.c tools/ft8/ft8_wav.c android/native/apps/ft8/ft4_wsjtx.c
     $Q/components/ft8_lib/ft8/{message,text,constants,crc,encode,ldpc,osd,js8_tables}.c $Q/components/ft8_lib/fft/kiss_fft{,r}.c)
INC=(-Iandroid/native/apps/ft8 -I$Q/main -Iandroid/native/apps/ft8 -I$Q/components/ft8_lib)
FL=(-O2 -DFT8_DECODER_WSJTX -std=gnu11)
mkdir -p build-android/ft8
gcc "${FL[@]}" "${INC[@]}" "${SRC[@]}" -lm -lpthread -o build-android/ft8/ft8_wav
echo "built build-android/ft8/ft8_wav"
if [ "$1" = --tap ]; then
  # the way in, end to end (tools/ft8/tap_test.c): with the server's build flags, against the real receiver.h
  . build-android/host-test/flags.sh
  gcc $CF -O2 -DFT8_DECODER_WSJTX tools/ft8/tap_test.c tools/ft8/no_radio.c android/native/apps/ft8/ft8_{app,qso,tx}.c android/native/apps/common/{audio_wf,app_tap,app_tx}.c android/native/app/recorder.c "${SRC[@]:0:1}" "${SRC[@]:2}" \
    -lm -lpthread -o build-android/ft8/tap_test
  build-android/ft8/tap_test "$2"
  exit
fi
if [ "$1" = --qso ]; then
  # the QSO logic, the packing and the sound (tools/ft8/qso_test.c). ft8_tx.c is linked for its tones; the radio it
  # keys is the host test's (tools/host-test/ft8_test.py): here its functions do nothing
  . build-android/host-test/flags.sh
  gcc $CF -O2 -DFT8_DECODER_WSJTX tools/ft8/qso_test.c tools/ft8/no_radio.c android/native/apps/ft8/ft8_{qso,tx}.c android/native/apps/common/app_tx.c "${SRC[@]:0:1}" "${SRC[@]:2}" \
    -lm -lpthread -o build-android/ft8/qso_test
  build-android/ft8/qso_test
  exit
fi
if [ "$1" = --robot ]; then   # the radio simulator with FT8 stations that answer (tools/ft8/robot.c)
  gcc -w -D_GNU_SOURCE "${FL[@]}" "${INC[@]}" src/hpsdrsim.c src/newhpsdrsim.c tools/ft8/robot.c android/native/apps/ft8/ft8_qso.c "${SRC[@]:0:1}" "${SRC[@]:2}" \
    -Wl,--wrap=sendto -Wl,--wrap=recvfrom -lm -lpthread -o build-android/ft8/robotsim
  echo "built build-android/ft8/robotsim"
  exit
fi
if [ "$1" = --phone ]; then
  NDK=$(ls -d ~/Android/Sdk/ndk/* | sort -V | tail -1)
  "$NDK"/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android34-clang "${FL[@]}" "${INC[@]}" "${SRC[@]}" -lm \
    -o build-android/ft8/ft8_wav-arm64
  echo "built build-android/ft8/ft8_wav-arm64"
fi
