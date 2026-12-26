#!/bin/bash
# Every digital mode's drive on one page, the pictures (layouts32.js) with a caption under each, half size: drive-pictures.sh OUTDIR
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}; mkdir -p "$out"; tmp=$(mktemp -d)
while IFS='|' read -r id t; do
  chromium --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=3.75 --window-size=832,384 --virtual-time-budget=4000 --allow-file-access-from-files \
    --user-data-dir="$tmp/chromium" --screenshot="$tmp/shot.png" "file://$here/mock.html?l=$id" >/dev/null 2>&1 < /dev/null
  magick "$tmp/shot.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  $t" -quality 90 "$out/$id.jpg"
done <<'L'
DL1|A list: Auto or By hand, slider and TUNE for each mode
DL2|A mixing desk: a fader for each mode
DL3|Cards with big − and + buttons
DL4|Pick a mode at the left, set and test it at the right
DL5|Drag the bar itself; one tap goes back to Auto
DL6|A drive for each mode on each band
L
