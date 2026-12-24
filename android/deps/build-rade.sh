#!/usr/bin/env bash
#
# RADE, the digital voice of FreeDV (V1 and V2), as one object file for the app and the server:
# freedv/rade_c (BSD 2-Clause) with the Opus it brings (BSD 3-Clause; patched by rade_c's own build).
# The app has another Opus of its own (the remote sound): everything but rade_*() is made private here, so neither
# can take the other's functions. Nothing in their sources is edited.
#
# Result: build-android/arm64-v8a/rade/{rade.o,include} (android) or build-android/pc-rade/{rade.o,include} (pc)
# Usage:  android/deps/build-rade.sh android|pc        (RADE_REPO=: another place to fetch rade_c from)

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
RADE_COMMIT=9d7a950dd6139d3a054a57a98aa19fae52471f6c   # v2.0.0, API 2.5
OPUS_SHA256=6ffcb593207be92584df15b32466ed64bbec99109f007c82205f0194572411a1   # opus 1.6.1, as in build-deps.sh
SRC="$REPO/build-android/src"
FOR="${1:?android or pc}"
case "$FOR" in
  android)
    NDK="${ANDROID_NDK_HOME:-$HOME/Android/Sdk/ndk/27.3.13750724}"
    TC="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
    OUT="$REPO/build-android/arm64-v8a/rade"
    LD="$TC/ld.lld"; OBJCOPY="$TC/llvm-objcopy"; NM="$TC/llvm-nm"
    export PATH="$TC:$PATH"      # Opus's configure looks for the NDK's ar and ranlib
    ARGS=(-DCMAKE_TOOLCHAIN_FILE="$NDK/build/cmake/android.toolchain.cmake" -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=31
          -DCMAKE_C_COMPILER_TARGET=aarch64-linux-android31) ;;
  pc)
    OUT="$REPO/build-android/pc-rade"
    LD=ld; OBJCOPY=objcopy; NM=nm; ARGS=() ;;
  *) echo "usage: $0 android|pc" >&2; exit 1 ;;
esac

STAMP="$RADE_COMMIT $(sha256sum "${BASH_SOURCE[0]}" | cut -c1-16)"
[[ -f "$OUT/rade.o" && "$(cat "$OUT/stamp" 2>/dev/null)" == "$STAMP" ]] && exit 0

mkdir -p "$SRC"
d="$SRC/rade_c"
if [[ ! -d "$d/.git" ]]; then
  git init -q "$d"
  git -C "$d" remote add origin https://github.com/freedv/rade_c
fi
git -C "$d" cat-file -e "$RADE_COMMIT^{commit}" 2>/dev/null || git -C "$d" fetch -q --depth=1 "${RADE_REPO:-origin}" "$RADE_COMMIT"
git -C "$d" checkout -q --detach "$RADE_COMMIT"
tarball="$SRC/opus-1.6.1.tar.gz"
if [[ ! -f "$tarball" ]]; then
  curl -fsSL -o "$tarball.part" https://downloads.xiph.org/releases/opus/opus-1.6.1.tar.gz
  mv "$tarball.part" "$tarball"
fi

B="$SRC/rade-build-$FOR"
rm -rf "$B" "$OUT"
mkdir -p "$B" "$OUT/include"
echo "=== RADE (${RADE_COMMIT:0:9}) for $FOR ==="
cmake -S "$d" -B "$B" -G "Unix Makefiles" -DCMAKE_BUILD_TYPE=Release -DOPUS_URL="$tarball" -DOPUS_URL_HASH="SHA256=$OPUS_SHA256" \
  "${ARGS[@]}" >"$SRC/rade-$FOR-cmake.log" 2>&1 || { tail -20 "$SRC/rade-$FOR-cmake.log"; exit 1; }
cmake --build "$B" --target rade_internal -j"${JOBS:-$(nproc)}" >"$SRC/rade-$FOR-build.log" 2>&1 || { tail -30 "$SRC/rade-$FOR-build.log"; exit 1; }
opus="$(find "$B" -path '*/.libs/libopus.a' | head -1)"
"$LD" -r -o "$B/all.o" --whole-archive "$B/src/librade_internal.a" --no-whole-archive "$opus"
# it writes to stderr at every start, which is every over here: its prints go to rade_voice.c, which keeps quiet
"$OBJCOPY" --strip-debug --redefine-sym fprintf=rv_quiet --redefine-sym __fprintf_chk=rv_quiet_chk --redefine-sym fputc=rv_quiet_c "$B/all.o" "$B/quiet.o"
"$OBJCOPY" --wildcard --keep-global-symbol='rade_*' "$B/quiet.o" "$OUT/rade.o"
cp "$d/src/rade_api.h" "$d/src/rade_speech.h" "$OUT/include/"
[[ -z "$("$NM" -g --defined-only "$OUT/rade.o" | grep -v ' rade_' || true)" ]] || { echo "rade.o shows more than rade_*" >&2; rm "$OUT/rade.o"; exit 1; }
rm -rf "$B"
echo "$STAMP" >"$OUT/stamp"
echo "$OUT/rade.o: $(( $(stat -c %s "$OUT/rade.o") / 1048576 )) MB"
