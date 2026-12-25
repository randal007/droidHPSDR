#!/bin/bash
# FT8's settings, the pictures (layouts28.js) with a caption under each, half size: ft8-settings-pictures.sh OUTDIR
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}; mkdir -p "$out"; tmp=$(mktemp -d)
while IFS='|' read -r id t; do
  chromium --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=3.75 --window-size=832,384 --virtual-time-budget=4000 --allow-file-access-from-files \
    --user-data-dir="$tmp/chromium" --screenshot="$tmp/shot.png" "file://$here/mock.html?l=$id" >/dev/null 2>&1 < /dev/null
  magick "$tmp/shot.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  $t" -quality 90 "$out/$id.jpg"
done <<'L'
FA1|One settings page with tabs, full auto is the first
FA2|Everything about full auto at one look, with its own Start
FA3|A drawer at the side: the list stays in view, amber = next to be called
FA4|Sections on the left, big rows on the right
FA5|Full auto pops up from the bottom row, the rest behind the gear
FA6|Full auto as its own screen: now, done, next
L
