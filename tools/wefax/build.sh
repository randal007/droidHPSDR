#!/bin/bash
# Builds and runs WeFax's test without a radio (wefax_test.c) on this PC.   -b: only build it   quick: a part of it
set -e -o pipefail
cd "$(dirname "$0")/../.."
D=$PWD/build-android/wefax${SAN:+-san}; mkdir -p "$D"
X=third_party/openx6100-wefax A=android/native/apps/wefax
for f in $X/{decoder,wefax_pp}.c; do gcc -std=gnu17 -O2 -w -g -D_GNU_SOURCE ${LOUD:+-DWEFAX_LOUD} ${SAN:+-fsanitize=$SAN} -include $A/standin/quiet.h -c "$f" -o "$D/$(basename "$f" .c).o" & done; wait
gcc -std=gnu17 -O2 -g -Wall -Wextra -D_GNU_SOURCE ${SAN:+-fsanitize=$SAN} -DWEFAX_MODEL="$PWD/$X/wefax_pp.bin" -I$A -I$X tools/wefax/wefax_test.c $A/wefax_{rx,image}.c "$D"/{decoder,wefax_pp}.o -lm -pthread -o "$D/wefax_test"
case "$1" in
  -b) ;;
  ''|quick) # its five parts at once
    for i in 1 2 3 4 5; do "$D/wefax_test" "${1:-all}" $i > "$D/part$i.txt" 2>&1 & done; wait || true
    cat "$D"/part?.txt | grep -v "^WeFax:"
    awk '/^WeFax:/{split($2,a,"/");g+=a[1];n+=a[2];p++} END{print "WeFax: " g "/" n (p<5 ? ", and a part of it broke off" : ""); exit g!=n||p<5}' "$D"/part?.txt ;;
  *) "$D/wefax_test" "$@" ;;
esac
