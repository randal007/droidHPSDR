#!/usr/bin/env bash
#
# Cross-compile WDSP and everything it links against for Android arm64-v8a.
#
#   FFTW 3.3.11 (double + float)  ->  libfftw3.a, libfftw3f.a
#   rnnoise   (DL1BZ's fork)      ->  librnnoise.a     (WDSP rnnr.c, NR3)
#   libspecbleach (DL1BZ's fork)  ->  libspecbleach.a  (WDSP sbnr.c, NR4)
#   libwebsockets (TCI)                        ->  libwebsockets.a
#   libopus 1.6.1 (remote sound, REMOTE-PLAN section 4) ->  libopus.a
#   RADE, FreeDV's digital voice (build-rade.sh)  ->  rade.o
#   WDSP (wdsp-2.20 from upstream deskHPSDR, as its Makefile builds since 2026-12-15)  ->  libwdsp.a
#
# Same libraries and versions upstream's build-fftw.sh and update_libs.sh use,
# built with the NDK instead of the host compiler. Nothing in wdsp-*/ is
# edited: WDSP is compiled out of tree from the source list in its Makefile.
#
# Output:  build-android/arm64-v8a/{fftw-double,fftw-float,wdsp-libs,wdsp}
# Sources: build-android/src
#
# Usage:   android/deps/build-deps.sh [all|fftw|rnnoise|specbleach|lws|opus|rade|wdsp|smoke]

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
NDK="${ANDROID_NDK_HOME:-$HOME/Android/Sdk/ndk/27.3.13750724}"
API=31
ABI=arm64-v8a
TRIPLE=aarch64-linux-android
WDSP_DIR="$REPO/wdsp-2.20"
FFTW_VERSION=3.3.11
FFTW_MD5=40ec8d0447d03b8f01f8c90aa77bd16f   # fftw.org/fftw-3.3.11.tar.gz.md5sum
# TCI (tci.c). deskHPSDR clones the newest; pinned here so a build doesn't change by itself. MIT licence.
LWS_COMMIT=74631a5338e24407bc828d943840e3388a2fd4e7
# The remote sound (Randal, 2026-12-06 and 12-13: the one audio library allowed). BSD licence.
OPUS_VERSION=1.6.1
OPUS_SHA256=6ffcb593207be92584df15b32466ed64bbec99109f007c82205f0194572411a1   # downloads.xiph.org SHA256SUMS.txt

SRC="$REPO/build-android/src"
OUT="$REPO/build-android/$ABI"
TC="$NDK/toolchains/llvm/prebuilt/linux-x86_64"
CC="$TC/bin/${TRIPLE}${API}-clang"
AR="$TC/bin/llvm-ar"
RANLIB="$TC/bin/llvm-ranlib"
STRIP="$TC/bin/llvm-strip"
JOBS="$(nproc)"
MAP="-ffile-prefix-map=$REPO/="   # no folders of this PC in the libraries (__FILE__)

[[ -x "$CC" ]] || { echo "NDK compiler not found: $CC" >&2; exit 1; }
mkdir -p "$SRC" "$OUT"

log() { printf '\n=== %s ===\n' "$*"; }

build_fftw() {
  local tarball="$SRC/fftw-$FFTW_VERSION.tar.gz"
  if [[ ! -f "$tarball" ]]; then
    log "Downloading FFTW $FFTW_VERSION"
    curl -fsSL -o "$tarball.part" "https://www.fftw.org/fftw-$FFTW_VERSION.tar.gz"
    mv "$tarball.part" "$tarball"
  fi
  echo "$FFTW_MD5  $tarball" | md5sum -c --quiet
  [[ -d "$SRC/fftw-$FFTW_VERSION" ]] || tar -xzf "$tarball" -C "$SRC"

  local prec extra
  for prec in double float; do
    log "FFTW $FFTW_VERSION $prec"
    extra=(--enable-neon)
    [[ $prec == float ]] && extra+=(--enable-float)
    rm -rf "$SRC/fftw-build-$prec" "$OUT/fftw-$prec"
    mkdir -p "$SRC/fftw-build-$prec"
    (
      cd "$SRC/fftw-build-$prec"
      CC="$CC" AR="$AR" RANLIB="$RANLIB" STRIP="$STRIP" CFLAGS="-O3 -fPIC $MAP" \
        "$SRC/fftw-$FFTW_VERSION/configure" --host=$TRIPLE \
        --disable-shared --enable-static --disable-fortran --with-pic \
        "${extra[@]}" --prefix="$OUT/fftw-$prec" >configure.log
      make -j"$JOBS" >make.log
      make install >install.log
    )
  done
}

build_rnnoise() {
  log "rnnoise"
  local d="$SRC/rnnoise"
  [[ -d "$d" ]] || git clone -q --depth=1 https://git.bzsax.de/dl1bz/rnnoise.git "$d"
  # autogen.sh fetches the model with wget, which this desktop lacks.
  local shim="$SRC/.wget-shim"
  mkdir -p "$shim"
  printf '#!/bin/sh\nexec curl -fsSL -O "$@"\n' >"$shim/wget"
  chmod +x "$shim/wget"
  (
    cd "$d"
    [[ -x configure ]] || PATH="$shim:$PATH" ./autogen.sh >autogen.log
    [[ -f Makefile ]] && make distclean >/dev/null || true
    CC="$CC" AR="$AR" RANLIB="$RANLIB" STRIP="$STRIP" CFLAGS="-O2 -fPIC" \
      ./configure --host=$TRIPLE --disable-shared --enable-static \
      --disable-examples --disable-doc --prefix="$OUT/wdsp-libs" >configure.log
    make -j"$JOBS" >make.log
    make install >install.log
  )
}

build_specbleach() {
  log "libspecbleach"
  local d="$SRC/libspecbleach"
  [[ -d "$d" ]] || git clone -q --depth=1 https://git.bzsax.de/dl1bz/libspecbleach.git "$d"
  local cross="$SRC/android-$ABI.meson"
  cat >"$cross" <<EOF
[binaries]
c = '$CC'
ar = '$AR'
strip = '$STRIP'
pkg-config = 'pkg-config'

[properties]
pkg_config_libdir = '$OUT/fftw-float/lib/pkgconfig'

[host_machine]
system = 'android'
cpu_family = 'aarch64'
cpu = 'armv8-a'
endian = 'little'
EOF
  rm -rf "$d/build-android"
  (
    cd "$d"
    meson setup build-android --cross-file "$cross" --buildtype=release \
      --prefix="$OUT/wdsp-libs" --libdir=lib -Ddefault_library=static \
      -Db_staticpic=true >"$SRC/specbleach-setup.log"
    meson compile -C build-android >"$SRC/specbleach-compile.log"
    meson install -C build-android >"$SRC/specbleach-install.log"
  )
}

build_lws() {
  log "libwebsockets (${LWS_COMMIT:0:9})"
  local d="$SRC/libwebsockets"
  if [[ ! -d "$d/.git" ]]; then
    git init -q "$d"
    git -C "$d" remote add origin "${LWS_REPO:-https://libwebsockets.org/repo/libwebsockets}"
  fi
  git -C "$d" cat-file -e "$LWS_COMMIT^{commit}" 2>/dev/null || git -C "$d" fetch -q --depth=1 origin "$LWS_COMMIT"
  git -C "$d" checkout -q --detach "$LWS_COMMIT"
  local cm; cm="$(ls -d "$HOME"/Android/Sdk/cmake/*/bin | tail -1)"
  rm -rf "$SRC/lws-build" "$OUT/lws"
  # deskHPSDR's options (build-libwebsockets.sh) without TLS: TCI is plain ws://
  "$cm/cmake" -S "$d" -B "$SRC/lws-build" -G Ninja -DCMAKE_MAKE_PROGRAM="$cm/ninja" \
    -DCMAKE_TOOLCHAIN_FILE="$NDK/build/cmake/android.toolchain.cmake" -DANDROID_ABI=$ABI -DANDROID_PLATFORM=$API \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$OUT/lws" \
    -DLWS_WITH_STATIC=ON -DLWS_WITH_SHARED=OFF -DLWS_WITH_SSL=OFF -DLWS_ROLE_QUIC=OFF -DLWS_WITH_HTTP3=OFF \
    -DLWS_WITHOUT_TESTAPPS=ON -DLWS_WITHOUT_TEST_SERVER=ON -DLWS_WITHOUT_TEST_CLIENT=ON \
    -DLWS_WITHOUT_TEST_PING=ON >"$SRC/lws-configure.log"
  "$cm/cmake" --build "$SRC/lws-build" >"$SRC/lws-build.log"
  "$cm/cmake" --install "$SRC/lws-build" >"$SRC/lws-install.log"
}

build_opus() {
  local tarball="$SRC/opus-$OPUS_VERSION.tar.gz"
  if [[ ! -f "$tarball" ]]; then
    log "Downloading opus $OPUS_VERSION"
    curl -fsSL -o "$tarball.part" "https://downloads.xiph.org/releases/opus/opus-$OPUS_VERSION.tar.gz"
    mv "$tarball.part" "$tarball"
  fi
  echo "$OPUS_SHA256  $tarball" | sha256sum -c --quiet
  [[ -d "$SRC/opus-$OPUS_VERSION" ]] || tar -xzf "$tarball" -C "$SRC"
  log "opus $OPUS_VERSION"
  rm -rf "$SRC/opus-build" "$OUT/opus"
  cmake -S "$SRC/opus-$OPUS_VERSION" -B "$SRC/opus-build" -G Ninja -DCMAKE_C_FLAGS="$MAP" \
    -DCMAKE_TOOLCHAIN_FILE="$NDK/build/cmake/android.toolchain.cmake" -DANDROID_ABI=$ABI -DANDROID_PLATFORM=$API \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_POSITION_INDEPENDENT_CODE=ON -DBUILD_SHARED_LIBS=OFF \
    -DOPUS_BUILD_TESTING=OFF -DOPUS_BUILD_PROGRAMS=OFF -DCMAKE_INSTALL_PREFIX="$OUT/opus" >"$SRC/opus-cmake.log"
  cmake --build "$SRC/opus-build" >"$SRC/opus-build.log"
  cmake --install "$SRC/opus-build" >"$SRC/opus-install.log"
}

build_rade() { "$REPO/android/deps/build-rade.sh" android; }

build_wdsp() {
  log "WDSP ($(basename "$WDSP_DIR"))"
  local obj="$OUT/wdsp/obj"
  rm -rf "$OUT/wdsp"
  mkdir -p "$obj"
  # The source list comes from WDSP's own Makefile, so it follows upstream.
  local sources
  sources="$(printf 'print-sources:\n\t@echo $(SOURCES)\n' |
    make -s --no-print-directory -C "$WDSP_DIR" -f Makefile -f - print-sources 2>/dev/null |
    tail -1)"
  [[ -n "$sources" ]] || { echo "could not read SOURCES from $WDSP_DIR/Makefile" >&2; exit 1; }
  # Same flags as wdsp-2.20/Makefile, minus -mcpu=native (that is the build host).
  export CC OBJ="$obj" WDSP_DIR
  export WDSP_CFLAGS="$MAP -O2 -std=gnu11 -fPIC -fno-strict-aliasing -pthread -D_GNU_SOURCE \
-Wno-parentheses -Wcast-align -I$WDSP_DIR -I$OUT/wdsp-libs/include \
-I$OUT/fftw-double/include"
  # shellcheck disable=SC2016
  printf '%s\n' $sources | xargs -P"$JOBS" -I{} sh -c \
    'log="$OBJ/$(basename {} .c).log"; $CC $WDSP_CFLAGS -c -o "$OBJ/$(basename {} .c).o" "$WDSP_DIR/{}" 2>"$log"; rc=$?; cat "$log" >>"$OBJ/../warnings.log"; [ $rc -eq 0 ] || { echo "FAILED: {}"; tail -n 30 "$log"; exit 255; }; rm -f "$log"'
  "$AR" rcs "$OUT/wdsp/libwdsp.a" "$obj"/*.o
  "$RANLIB" "$OUT/wdsp/libwdsp.a"
  basename "$WDSP_DIR" > "$OUT/wdsp/WDSP_DIR"   # CMakeLists.txt refuses a library from another WDSP
  echo "$(ls "$obj" | wc -l) objects, warnings in $OUT/wdsp/warnings.log"
}

build_smoke() {
  log "wdsp-smoke (test program, see android/deps/wdsp-smoke.c)"
  "$CC" -O2 -Wall -I"$WDSP_DIR" -I"$OUT/fftw-double/include" \
    -o "$OUT/wdsp-smoke" "$REPO/android/deps/wdsp-smoke.c" \
    "$OUT/wdsp/libwdsp.a" "$OUT/wdsp-libs/lib/librnnoise.a" \
    "$OUT/wdsp-libs/lib/libspecbleach.a" "$OUT/fftw-double/lib/libfftw3.a" \
    "$OUT/fftw-float/lib/libfftw3f.a" -lm -pthread
  echo "$OUT/wdsp-smoke"
  echo "run: adb push $OUT/wdsp-smoke /data/local/tmp/ && adb shell /data/local/tmp/wdsp-smoke"
}

summary() {
  log "Result"
  local f
  for f in fftw-double/lib/libfftw3.a fftw-float/lib/libfftw3f.a \
           wdsp-libs/lib/librnnoise.a wdsp-libs/lib/libspecbleach.a lws/lib/libwebsockets.a opus/lib/libopus.a rade/rade.o wdsp/libwdsp.a; do
    if [[ -f "$OUT/$f" ]]; then
      printf '%-34s %6s KB  %s\n' "$f" "$(( $(stat -c %s "$OUT/$f") / 1024 ))" \
        "$("$TC/bin/llvm-readelf" -h "$OUT/$f" | grep -m1 Machine | sed 's/ *Machine: *//')"
    else
      printf '%-34s MISSING\n' "$f"
    fi
  done
}

case "${1:-all}" in
  all)        build_fftw; build_rnnoise; build_specbleach; build_lws; build_opus; build_rade; build_wdsp; build_smoke; summary ;;
  fftw)       build_fftw ;;
  rnnoise)    build_rnnoise ;;
  opus)       build_opus ;;
  rade)       build_rade ;;
  specbleach) build_specbleach ;;
  lws)        build_lws; summary ;;
  wdsp)       build_wdsp; summary ;;
  smoke)      build_smoke ;;
  *)          echo "usage: $0 [all|fftw|rnnoise|specbleach|lws|opus|rade|wdsp|smoke]" >&2; exit 1 ;;
esac
