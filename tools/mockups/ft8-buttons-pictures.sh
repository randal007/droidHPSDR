#!/bin/bash
# FT8's buttons, the pictures (layouts30.js) with a caption under each, half size: ft8-buttons-pictures.sh OUTDIR
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}; mkdir -p "$out"; tmp=$(mktemp -d)
while IFS='|' read -r id t; do
  chromium --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=3.75 --window-size=832,384 --virtual-time-budget=4000 --allow-file-access-from-files \
    --user-data-dir="$tmp/chromium" --screenshot="$tmp/shot.png" "file://$here/mock.html?l=$id" >/dev/null 2>&1 < /dev/null
  magick "$tmp/shot.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  $t" -quality 90 "$out/$id.jpg"
done <<'L'
FB1|Words stay: "CQ only" sits over the list it filters, "Band" is the blue tag on top
FB2|Icons for List, Map and Split
FB3|One "View" button that opens a small list
FB4|The views as icons on top, where the decode count was
FB5|A column of big view buttons at the right edge
FB6|Tabs over the list; the bottom row is only for transmitting
L
