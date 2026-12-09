#!/bin/bash
# droidhpsdr-server for this PC (docs/REMOTE-PLAN.md): the app's native core, compiled by
# tools/host-test/build.sh (shared with the host tests), plus server/main.c.
# Result: build-android/host-test/droidhpsdr-server (OUT= to put it elsewhere).
set -e -o pipefail
cd "$(dirname "$0")/.."
export OUT=${OUT:-$PWD/build-android/host-test}
tools/host-test/build.sh
. "$OUT/flags.sh"
gcc ${CF/ -w / } -Wall -Wextra -Wno-unused-parameter -c server/main.c -o "$OUT/server-main.o"
gcc -o "$OUT/droidhpsdr-server" "$OUT"/o/*.o "$OUT/server-main.o" "${LIBS[@]}"
echo "built $OUT/droidhpsdr-server"
