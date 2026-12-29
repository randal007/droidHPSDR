#!/bin/bash
# The APRS page, the pictures (layouts35.js) with a caption under each, half size: aprs-pictures.sh OUTDIR [ID ...]
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}; shift; mkdir -p "$out"; tmp=$(mktemp -d)
while IFS='|' read -r id t; do
  [ $# -eq 0 ] || [[ " $* " == *" $id "* ]] || continue
  chromium --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=3.75 --window-size=832,384 --virtual-time-budget=4000 --allow-file-access-from-files \
    --user-data-dir="$tmp/chromium" --screenshot="$tmp/shot.png" "file://$here/mock.html?l=$id" >/dev/null 2>&1 < /dev/null
  magick "$tmp/shot.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  $t" -quality 90 "$out/$id.jpg"
done <<'L'
AR1|Like JS8: waterfall on top, the packets under it
AR2|The chain: APRSdroid, modem, radio; you see what's missing
AR3|A map of who you heard, the list beside it
AR4|Big and simple: one large switch, the last station large
AR5|Like Winlink's link page: sent, waterfall, heard
AR6|The list; a tap shows everything in a packet
L
