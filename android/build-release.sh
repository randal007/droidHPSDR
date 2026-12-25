#!/bin/bash
# Build the signed release APK of the droidHPSDR app.
#   android/build-release.sh        -> build-android/release/droidHPSDR-<version>.apk and .apk.sha256
# Needs the same as build-app.sh. The version is versionName in app/build.gradle.kts. Signed with the release key
# (~/.config/droidhpsdr-release, or DROIDHPSDR_KEYSTORE ... : see app/build.gradle.kts); without one, with the debug key.
set -e
cd "$(dirname "$0")"
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
if [ -z "$JAVA_HOME" ] || ! "$JAVA_HOME/bin/java" -version 2>&1 | grep -q '"21'; then
  JAVA_HOME=$(mise where java@temurin-21 2>/dev/null || ls -d "$HOME"/.local/share/mise/installs/java/temurin-21* | tail -1)
  export JAVA_HOME
fi
[ -f local.properties ] || echo "sdk.dir=$ANDROID_HOME" > local.properties
[ -z "$(git status --porcelain -- . ../src ../third_party ../wdsp-2.20 2>/dev/null)" ] ||
  echo "note: uncommitted changes; bug reports will name $(git rev-parse --short=8 HEAD) all the same" >&2
./gradlew --no-daemon -q assembleRelease
from=app/build/outputs/apk/release
version=$(sed -n 's/.*"versionName": "\([^"]*\)".*/\1/p' $from/output-metadata.json)
[ -n "$version" ] || { echo "no version in $from/output-metadata.json" >&2; exit 1; }
to=../build-android/release
apk=droidHPSDR-$version.apk
mkdir -p $to
cp $from/app-release.apk "$to/$apk"
cd $to
sha256sum "$apk" > "$apk.sha256"
certs=$("$ANDROID_HOME"/build-tools/37.0.0/apksigner verify --print-certs "$apk" 2>/dev/null) || { echo "$apk: signature not valid" >&2; exit 1; }
grep "certificate DN" <<< "$certs"   # whose key
echo "$PWD/$apk"
cat "$apk.sha256"
