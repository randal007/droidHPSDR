#!/bin/bash
# droidhpsdr-server for this PC (docs/REMOTE-PLAN.md): the app's native core, compiled by
# tools/host-test/build.sh (shared with the host tests), plus server/main.c.
# Result: build-android/host-test/droidhpsdr-server (OUT= to put it elsewhere; LDFLAGS= for the linker).
# The download for other people's computers is made by server/package.sh, which runs this in a container.
set -e -o pipefail
cd "$(dirname "$0")/.."
export OUT=${OUT:-$PWD/build-android/host-test}
tools/host-test/build.sh
. "$OUT/flags.sh"
# --version's commit; "+" when what the server is made of has changed since (COMMIT= where there's no git)
if [ -z "$COMMIT" ]; then
  COMMIT=$(git rev-parse --short=8 HEAD 2>/dev/null || echo unknown)
  [ -z "$(git status --porcelain -- server src android/native third_party wdsp-2.20 tools/host-test tools/winlink 2>/dev/null)" ] || COMMIT=$COMMIT+
fi
CF="$CF -DSERVER_COMMIT=\"$COMMIT\""
for f in main p1_wrap link rows audio_net mic_net key_net web computer tray logcap ps_frame; do gcc ${CF/ -w / } -Wall -Wextra -Wno-unused-parameter -c server/$f.c -o "$OUT/server-$f.o"; done
# the phone's mic jitter buffer is the phone's own receive one (remote_sound.c core, no Android in it)
gcc ${CF/ -w / } -Wall -Wextra -c android/native/app/remote_sound.c -o "$OUT/server-remote_sound.o"
# p1_wrap.c: stop our side without sending the radio a stop (when another program took it)
gcc -o "$OUT/droidhpsdr-server" "$OUT"/o/*.o "$OUT/server-main.o" "$OUT/server-p1_wrap.o" "$OUT/server-link.o" "$OUT/server-rows.o" "$OUT/server-audio_net.o" "$OUT/server-mic_net.o" "$OUT/server-key_net.o" "$OUT/server-web.o" "$OUT/server-computer.o" "$OUT/server-tray.o" "$OUT/server-logcap.o" "$OUT/server-ps_frame.o" "$OUT/server-remote_sound.o" "${LIBS[@]}" -lz -lopus -lcrypto -lsystemd ${LDFLAGS:-} \
  -Wl,--wrap=sendto -Wl,--wrap=cw_audio_write
tools/winlink/build.sh mail   # Winlink's mail part, a program of its own: beside the server (Go: nothing to do when nothing changed)
cp -u build-android/winlink/droidhpsdr-mail "$OUT/"
echo "built $OUT/droidhpsdr-server"
