#!/bin/bash
# The digital modes' power, the pictures (layouts31.js) with a caption under each, half size: power-pictures.sh OUTDIR
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}; mkdir -p "$out"; tmp=$(mktemp -d)
while IFS='|' read -r id t; do
  chromium --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=3.75 --window-size=832,384 --virtual-time-budget=4000 --allow-file-access-from-files \
    --user-data-dir="$tmp/chromium" --screenshot="$tmp/shot.png" "file://$here/mock.html?l=$id" >/dev/null 2>&1 < /dev/null
  magick "$tmp/shot.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  $t" -quality 90 "$out/$id.jpg"
done <<'L'
PL1|Tap "Drive" in the red line: a small box, Automatic or By hand
PL2|Drive always on top, one tap back to Auto
PL3|A tall slider at the right edge while you send
PL4|The red line grows while you send and holds the slider
PL5|One page with every mode's own drive
PL6|A big power bar, average and peak, with the drive under it, and a 5 s test
L
