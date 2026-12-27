#!/bin/bash
# Winlink's modem (VerityRF in our bridge): builds it for this PC, or for the phone with "android"; "test" links two of them to each other,
# "station" makes the radio simulator with a station in it. The mail part (Pat, apps/winlink/mail): "mail" for this PC, "mail-android" for the phone;
# it needs Go 1.26, and fetches Pat's sources the first time (go.sum has their checksums).
# Needs Rust (rustup; for the phone: rustup target add aarch64-linux-android). Nothing is sent anywhere: the test runs without a network.
set -e
root=$(cd "$(dirname "$0")/../.." && pwd); out=$root/build-android/winlink; mkdir -p "$out"
export RUSTFLAGS=-Awarnings VERITYRF_NO_HAMLIB=1 CARGO_TARGET_DIR=$out/cargo RUSTUP_TOOLCHAIN=${RUSTUP_TOOLCHAIN:-stable}
ndk=$(ls -d "${ANDROID_HOME:-$HOME/Android/Sdk}"/ndk/*/toolchains/llvm/prebuilt/linux-x86_64/bin 2>/dev/null | tail -1)
case "$1" in mail*)
  cd "$root/android/native/apps/winlink/mail"; export GOFLAGS=-mod=readonly GOTOOLCHAIN=local
  if [ "$1" = mail ]; then CGO_ENABLED=0 nice go build -trimpath -ldflags "-s -w" -o "$out/droidhpsdr-mail" .
  else   # with C: Android's own way to look up names. The name: only lib*.so is put on the phone where it may be run
    mkdir -p "$out/jni/arm64-v8a"
    GOOS=android GOARCH=arm64 CGO_ENABLED=1 CC=$ndk/aarch64-linux-android31-clang nice go build -trimpath -ldflags "-s -w -extldflags=-Wl,-z,max-page-size=16384" -o "$out/jni/arm64-v8a/libdroidmail.so" .
  fi; exit;;
esac
cd "$root/android/native/apps/winlink/bridge"
if [ "$1" = android ]; then
  export CC_aarch64_linux_android=$ndk/aarch64-linux-android31-clang AR_aarch64_linux_android=$ndk/llvm-ar CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$ndk/aarch64-linux-android31-clang
  cargo build -q --release --locked --target aarch64-linux-android; exit
fi
nice cargo build -q --release --locked
if [ "$1" = station ]; then "$root/tools/winlink/build.sh" mail   # and the mail part; a radio with a station in it, for tools/host-test/winlink_test.py
  gcc -w -D_GNU_SOURCE -O2 -I. "$root"/src/hpsdrsim.c "$root"/src/newhpsdrsim.c "$root/tools/winlink/station.c" "$out/cargo/release/libdroid_verity.a" -Wl,--wrap=sendto -Wl,--wrap=recvfrom -lm -pthread -ldl -lz -o "$out/stationsim"
fi
[ "$1" = test ] || exit 0
gcc -O2 -Wall -Wno-stringop-overflow -Wno-misleading-indentation -I. -o "$out/two" "$root/tools/winlink/two.c" "$out/cargo/release/libdroid_verity.a" -lm -lpthread -ldl -lz
timeout 260 unshare -rn bash -c "ip link set lo up; '$out/two' ${2:-60} ${3:-512} ${4:-20} ${5:-30000} ${2:-60} 2300 300 2700"
