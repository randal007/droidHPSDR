#!/bin/bash
# Hellschreiber, the pictures (layouts29.js) with a caption under each, half size: hell-pictures.sh OUTDIR. The paper: tools/hell/build.sh scene scene.js (build-android/hell) first
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}; mkdir -p "$out"; tmp=$(mktemp -d)
while IFS='|' read -r id t; do
  chromium --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=3.75 --window-size=832,384 --virtual-time-budget=4000 --allow-file-access-from-files \
    --user-data-dir="$tmp/chromium" --screenshot="$tmp/shot.png" "file://$here/mock.html?l=$id" >/dev/null 2>&1 < /dev/null
  magick "$tmp/shot.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  $t" -quality 90 "$out/$id.jpg"
done <<'L'
HE1|Like our PSK31 page: waterfall on top, the received paper below, your own lines in yellow
HE2|White paper, everything printed twice as on the real machines, only a thin waterfall
HE3|The phone also reads the letters and writes them small underneath: tap a callsign to answer it
HE4|Paper on the left, all Hell settings always open on the right
HE5|One big paper tape running through, the page so far in small below it
HE6|Like a chat: their strips on the left, yours on the right
L
