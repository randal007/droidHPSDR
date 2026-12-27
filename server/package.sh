#!/bin/bash
# The Linux server as a download for other people's computers (x86_64, glibc 2.35 or newer: Ubuntu 22.04, Mint 21,
# Debian 12, Fedora 36 and later). Built in an Ubuntu 22.04 container (podman, no root), from this working tree.
# Result: build-android/release/droidhpsdr-server-<version>-linux-x86_64.tar.gz and its .sha256
#
#   server/package.sh            (JOBS=4: how many compilers at once)
#   podman rmi droidhpsdr-build ubuntu:22.04     afterwards, to get the build container's disk space back
#
# Built into the program: FFTW, Opus, rnnoise, libspecbleach, libwebsockets (no TLS: TCI is plain ws://), RADE, zlib,
# OpenSSL's libcrypto (link.c, mic_net.c: HMAC-SHA256; web.c: random numbers; libssl isn't needed at all) and
# libstdc++. The system's own: glibc and libsystemd (the tray icon). Nothing is tuned to the processor it's built on:
# plain x86-64, and FFTW and Opus pick their faster code when they run.
set -e -o pipefail
if [ "$1" != --inside ]; then
  # ---- on this PC: fetch the libraries' sources (once, into build-android/src) and run the container
  cd "$(dirname "$0")/.."
  version=$(sed -n 's/^#define SERVER_VERSION "\(.*\)"/\1/p' server/main.c)
  name=droidhpsdr-server-$version-linux-x86_64
  src=$PWD/build-android/src rel=$PWD/build-android/release
  mkdir -p "$src" "$rel"
  # the same versions as the phone's (android/deps)
  eval "$(grep -hoE '^(FFTW_VERSION|FFTW_MD5|LWS_COMMIT|OPUS_VERSION|OPUS_SHA256|RADE_COMMIT)=[^ ]+' android/deps/build-deps.sh android/deps/build-rade.sh)"
  RNNOISE_COMMIT=198132c1015e6b68ac1da13a63bdaf43e22d645c SPECBLEACH_COMMIT=52660fa1dbe41991cf420b9d60648f7563b9717e
  tarball() {   # file, address
    [ -f "$src/$1" ] || { echo "fetching $1"; curl -fsSL -o "$src/$1.part" "$2"; mv "$src/$1.part" "$src/$1"; }
  }
  repo() {   # folder, address, commit
    [ -d "$src/$1/.git" ] || { git init -q "$src/$1"; git -C "$src/$1" remote add origin "$2"; }
    git -C "$src/$1" cat-file -e "$3^{commit}" 2>/dev/null || { echo "fetching $1"; git -C "$src/$1" fetch -q --depth=1 origin "$3"; }
  }
  tarball "fftw-$FFTW_VERSION.tar.gz" "https://www.fftw.org/fftw-$FFTW_VERSION.tar.gz"
  echo "$FFTW_MD5  $src/fftw-$FFTW_VERSION.tar.gz" | md5sum -c --quiet
  tarball "opus-$OPUS_VERSION.tar.gz" "https://downloads.xiph.org/releases/opus/opus-$OPUS_VERSION.tar.gz"
  echo "$OPUS_SHA256  $src/opus-$OPUS_VERSION.tar.gz" | sha256sum -c --quiet
  repo libwebsockets https://libwebsockets.org/repo/libwebsockets "$LWS_COMMIT"
  repo rade_c https://github.com/freedv/rade_c "$RADE_COMMIT"
  repo rnnoise https://git.bzsax.de/dl1bz/rnnoise.git "$RNNOISE_COMMIT"
  repo libspecbleach https://git.bzsax.de/dl1bz/libspecbleach.git "$SPECBLEACH_COMMIT"
  model=$(git -C "$src/rnnoise" show "$RNNOISE_COMMIT:model_version")   # its sha256 is its name (checked by autogen.sh)
  tarball "rnnoise/rnnoise_data-$model.tar.gz" "https://media.xiph.org/rnnoise/models/rnnoise_data-$model.tar.gz"
  commit=$(git rev-parse --short=8 HEAD)   # "+": the server's sources have changed since
  [ -z "$(git status --porcelain -- server src android/native third_party wdsp-2.20 tools/host-test tools/winlink)" ] || commit=$commit+
  # Winlink's two parts: this PC's Rust and Go and the sources they fetched, read-only (both run on an older glibc than ours)
  rust=$(RUSTUP_TOOLCHAIN=stable rustc --print sysroot) go=$(go env GOROOT) mods=$(go env GOMODCACHE)
  RUSTUP_TOOLCHAIN=stable cargo fetch -q --locked --manifest-path android/native/apps/winlink/bridge/Cargo.toml
  (cd android/native/apps/winlink/mail && go mod download)
  for l in "$go/LICENSE" /usr/share/licenses/go/LICENSE /usr/share/doc/golang*/copyright; do [ ! -f "$l" ] || { cp "$l" "$src/go-LICENSE"; break; }; done
  [ -s "$src/go-LICENSE" ] || { echo "Go's own licence isn't on this PC" >&2; exit 1; }
  export FFTW_VERSION OPUS_VERSION LWS_COMMIT RADE_COMMIT RNNOISE_COMMIT SPECBLEACH_COMMIT
  podman build -q -t droidhpsdr-build - <<'IMAGE' >/dev/null
FROM docker.io/library/ubuntu:22.04
RUN apt-get -q update && DEBIAN_FRONTEND=noninteractive apt-get -qy install --no-install-recommends \
      gcc g++ make cmake autoconf automake libtool pkg-config meson ninja-build python3 git file \
      libssl-dev zlib1g-dev libsystemd-dev && apt-get clean
IMAGE
  # everything is there: no network inside, this tree read-only; the archive is made inside too
  podman run --rm --network=none --security-opt label=disable -v "$PWD:/repo:ro" -v "$rel:/out" \
    -v "$rust:/rust:ro" -v "$go:/go:ro" -v "$mods:/gomods:ro" -v "${CARGO_HOME:-$HOME/.cargo}/registry:/crates:ro" \
    -e NAME="$name" -e VERSION="$version" -e COMMIT="$commit" -e JOBS="${JOBS:-4}" -e FFTW_VERSION -e OPUS_VERSION \
    -e LWS_COMMIT -e RADE_COMMIT -e RNNOISE_COMMIT -e SPECBLEACH_COMMIT droidhpsdr-build bash /repo/server/package.sh --inside
  echo "$rel/$name.tar.gz: $(( $(stat -c %s "$rel/$name.tar.gz") / 1048576 )) MB, built from $commit"
  exit 0
fi

# ---- in the container (thrown away at the end)
export HOME=/root
git config --global --add safe.directory '*'
D=/deps S=/repo/build-android/src P=/package/$NAME
mkdir -p /build /src $D/lib $D/include
if [ "$JOBS" -lt "$(nproc)" ]; then taskset -pc 0-$((JOBS - 1)) $$ >/dev/null; fi   # nproc says JOBS from here on
step() { echo "=== $*"; }
quiet() { "$@" >/tmp/log 2>&1 || { tail -40 /tmp/log; echo "FAILED: $*" >&2; exit 1; }; }
unpack() { mkdir -p "/src/$1"; git -C "$S/$1" archive "$2" | tar -x -C "/src/$1"; }   # the files of that commit, nothing else

step "FFTW $FFTW_VERSION"
tar -xzf "$S/fftw-$FFTW_VERSION.tar.gz" -C /src
for prec in double float; do   # AVX and AVX2 are used only on a processor that has them (asked when it runs)
  mkdir "/src/fftw-$prec"; cd "/src/fftw-$prec"
  quiet "/src/fftw-$FFTW_VERSION/configure" --disable-shared --enable-static --disable-fortran --disable-doc --with-pic \
    --enable-sse2 --enable-avx --enable-avx2 $([ $prec = double ] || echo --enable-float) --prefix=$D CFLAGS=-O3
  quiet make -j"$(nproc)"; quiet make install
done
step "Opus $OPUS_VERSION"
tar -xzf "$S/opus-$OPUS_VERSION.tar.gz" -C /src
quiet cmake -S "/src/opus-$OPUS_VERSION" -B /src/opus-build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_POSITION_INDEPENDENT_CODE=ON \
  -DBUILD_SHARED_LIBS=OFF -DOPUS_BUILD_TESTING=OFF -DOPUS_BUILD_PROGRAMS=OFF -DCMAKE_INSTALL_PREFIX=$D -DCMAKE_INSTALL_LIBDIR=lib
quiet cmake --build /src/opus-build; quiet cmake --install /src/opus-build
step "rnnoise"
unpack rnnoise "$RNNOISE_COMMIT"
cp "$S"/rnnoise/rnnoise_data-*.tar.gz /src/rnnoise/
cd /src/rnnoise
quiet ./autogen.sh
quiet ./configure --disable-shared --enable-static --with-pic --disable-examples --disable-doc --prefix=$D CFLAGS=-O2
quiet make -j"$(nproc)"; quiet make install
step "libspecbleach"
unpack libspecbleach "$SPECBLEACH_COMMIT"
quiet env PKG_CONFIG_PATH=$D/lib/pkgconfig meson setup /src/specbleach-build /src/libspecbleach --buildtype=release --prefix=$D --libdir=lib \
  -Ddefault_library=static -Db_staticpic=true
quiet meson compile -C /src/specbleach-build; quiet meson install -C /src/specbleach-build
step "libwebsockets"
unpack libwebsockets "$LWS_COMMIT"
quiet cmake -S /src/libwebsockets -B /src/lws-build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=$D/lws -DLWS_WITH_STATIC=ON \
  -DLWS_WITH_SHARED=OFF -DLWS_WITH_SSL=OFF -DLWS_ROLE_QUIC=OFF -DLWS_WITH_HTTP3=OFF -DLWS_WITHOUT_TESTAPPS=ON -DLWS_WITHOUT_TEST_SERVER=ON \
  -DLWS_WITHOUT_TEST_CLIENT=ON -DLWS_WITHOUT_TEST_PING=ON
quiet cmake --build /src/lws-build; quiet cmake --install /src/lws-build

step "the server"
cd /repo
tar -c server src wdsp-2.20 android/native android/deps third_party tools/host-test tools/winlink | tar -x -C /build
mkdir -p /build/build-android/src
cp -r "$S/rade_c" /build/build-android/src/
cp "$S/opus-$OPUS_VERSION.tar.gz" /build/build-android/src/
# only the .a of these beside ours, so the linker takes them from here and not the system's .so
cp /usr/lib/x86_64-linux-gnu/lib{z,crypto}.a "$(gcc -print-file-name=libstdc++.a)" $D/lib/
cd /build
mkdir -p /cargo && cp -r /crates /cargo/registry        # cargo writes beside them
export PATH=/rust/bin:/go/bin:$PATH CARGO_HOME=/cargo CARGO_NET_OFFLINE=true GOROOT=/go GOMODCACHE=/gomods GOPROXY=off GOFLAGS=-mod=readonly GOCACHE=/tmp/go
export CPATH=$D/include LIBRARY_PATH=$D/lib LWS=$D/lws WLIBS=$D LWS_NEEDS= OUT=/build/out
LDFLAGS="-static-libgcc -Wl,--as-needed -s" server/build.sh >/tmp/server.log 2>&1 || { tail -40 /tmp/server.log; exit 1; }
bin=$OUT/droidhpsdr-server

step "checks"
[ -x "$OUT/droidhpsdr-mail" ] || { echo "no mail part" >&2; exit 1; }
"$bin" --version
needs=$(readelf -d "$bin" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p')
echo "needs from the system:" $needs
extra=$(grep -vE '^(libc|libm|libsystemd|ld-linux-x86-64)\.so\.' <<<"$needs" || true)
[ -z "$extra" ] || { echo "it needs a library that isn't everywhere: $extra" >&2; exit 1; }
echo "glibc $(objdump -T "$bin" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1 | cut -c7-) or newer"
# nothing of the maker's: home folders, a callsign, private addresses (one is the example in radio_ip's message)
private=$(strings -n 6 "$bin" "$OUT/droidhpsdr-mail" | grep -E '/home/|VE7NHW|\b(10|192\.168|172\.(1[6-9]|2[0-9]|3[01])|100\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7]))\.[0-9]+\.[0-9]+' | grep -v -e 'like 192.168.1.20' -e 'placeholder="192.168.1.100:4532' || true)
[ -z "$private" ] || { echo "private things in the program: $private" >&2; exit 1; }

step "the package"
mkdir -p "$P/licenses"
install -m 755 "$bin" "$OUT/droidhpsdr-mail" server/install.sh server/droidhpsdr-server-open "$P/"
install -m 644 server/icon.svg /repo/COPYING "$P/"
sed "s/@VERSION@/$VERSION/g" server/package/README.txt > "$P/README.txt"
sed "s/@VERSION@/$VERSION/g; s/@COMMIT@/${COMMIT%+}/g; s/@FFTW@/$FFTW_VERSION/g; s/@OPUS@/$OPUS_VERSION/g; s/@LWS@/$LWS_COMMIT/g; s/@RADE@/$RADE_COMMIT/g; s/@RNNOISE@/$RNNOISE_COMMIT/g; s/@SPECBLEACH@/$SPECBLEACH_COMMIT/g" \
  server/package/NOTICES.txt > "$P/NOTICES.txt"
lic() { install -m 644 "$1" "$P/licenses/$2.txt"; }
lic "/src/fftw-$FFTW_VERSION/COPYRIGHT" fftw
lic "/src/fftw-$FFTW_VERSION/COPYING" GPL-2
lic "/src/opus-$OPUS_VERSION/COPYING" opus
lic /src/rnnoise/COPYING rnnoise
lic /src/libspecbleach/LICENSE libspecbleach
lic /src/libwebsockets/LICENSE libwebsockets
lic build-android/src/rade_c/LICENSE rade
lic /usr/share/doc/libssl-dev/copyright openssl
lic /usr/share/doc/zlib1g-dev/copyright zlib
lic /usr/share/doc/gcc-12-base/copyright libstdc++
lic third_party/openx6100-js8/LICENSE LGPL-2.1
lic third_party/js8core/vendor/Eigen/COPYING.MPL2 eigen-MPL-2.0
lic third_party/js8core/vendor/CRCpp/LICENSE crcpp
lic third_party/ft8-qmx/components/ft8_lib/LICENSE ft8_lib
lic third_party/freedv-text/LICENSE freedv-text
lic third_party/deepcw-engine/LICENSE deepcw-engine
lic third_party/modern-cw-decoder/LICENSE modern-cw-decoder
lic third_party/verityrf/LICENSE verityrf-GPL-3
lic third_party/pat-vara/LICENSE pat-vara
# what the two are made of: every Rust crate's and Go module's own licence, one file each
{ cd android/native/apps/winlink/bridge
  cargo tree --offline --locked -e normal --target x86_64-unknown-linux-gnu --prefix none -f '{p}|{l}' | sort -u | while IFS='|' read -r c l; do
    set -- $c; d=$(ls -d /cargo/registry/src/*/"$1-${2#v}" 2>/dev/null | head -1 || true); [ -n "$d" ] || continue
    printf '\n==== %s %s (%s)\n\n' "$1" "$2" "$l"; cat "$d"/LICENSE* "$d"/COPYING* "$d"/license* 2>/dev/null || true; done; } > "$P/licenses/winlink-modem-parts.txt"
{ cd /build/android/native/apps/winlink/mail
  go list -deps -f '{{with .Module}}{{if .Dir}}{{.Path}} {{.Version}}|{{.Dir}}{{end}}{{end}}' . | sort -u | while IFS='|' read -r m d; do
    case $d in /gomods/*) printf '\n==== %s\n\n' "$m"; cat "$d"/LICENSE* "$d"/COPYING* "$d"/License* 2>/dev/null || true ;; esac; done; printf '\n==== Go itself\n\n'; cat "$S/go-LICENSE"; } > "$P/licenses/winlink-mail-parts.txt"
install -m 644 /rust/share/doc/rust/COPYRIGHT-library.html "$P/licenses/rust-library.html"
cd /build
grep -c ==== "$P"/licenses/winlink-*-parts.txt
tar -C /package --owner=0 --group=0 --numeric-owner --sort=name -czf "/out/$NAME.tar.gz" "$NAME"
cd /out
sha256sum "$NAME.tar.gz" | tee "$NAME.tar.gz.sha256"
