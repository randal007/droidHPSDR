#!/bin/bash
# droidhpsdr-server for this PC (docs/REMOTE-PLAN.md): the app's native core, compiled by
# tools/host-test/build.sh (shared with the host tests), plus server/main.c.
# Result: build-android/host-test/droidhpsdr-server (OUT= to put it elsewhere).
set -e -o pipefail
cd "$(dirname "$0")/.."
export OUT=${OUT:-$PWD/build-android/host-test}
tools/host-test/build.sh
. "$OUT/flags.sh"
for f in main p1_wrap; do gcc ${CF/ -w / } -Wall -Wextra -Wno-unused-parameter -c server/$f.c -o "$OUT/server-$f.o"; done
# p1_wrap.c watches upstream's protocol socket (the radio's data packets, the stop packet)
gcc -o "$OUT/droidhpsdr-server" "$OUT"/o/*.o "$OUT/server-main.o" "$OUT/server-p1_wrap.o" "${LIBS[@]}" \
  -Wl,--wrap=recvfrom,--wrap=sendto
echo "built $OUT/droidhpsdr-server"
