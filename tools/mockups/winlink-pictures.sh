#!/bin/bash
# The Winlink app, the pictures (layouts33.js, layouts34.js) with a caption under each, half size: winlink-pictures.sh OUTDIR [ID ...]
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}; shift; mkdir -p "$out"; tmp=$(mktemp -d)
while IFS='|' read -r id t; do
  [ $# -eq 0 ] || [[ " $* " == *" $id "* ]] || continue
  chromium --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=3.75 --window-size=832,384 --virtual-time-budget=4000 --allow-file-access-from-files \
    --user-data-dir="$tmp/chromium" --screenshot="$tmp/shot.png" "file://$here/mock.html?l=$id" >/dev/null 2>&1 < /dev/null
  magick "$tmp/shot.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  $t" -quality 90 "$out/$id.jpg"
done <<'L'
WL1|A mail program: folders, list, message
WL2|Like JS8: waterfall, mail and gateways on one page
WL3|A map: tap a gateway, call it
WL4|One big button; it picks the gateway for you
WL5|While it's linked: what goes and comes, and how fast
WL6|Like text messages: one thread for each person
WL7|Waterfall clear across the top, the link under it
WL8|Link at the left, a tall clear waterfall beside it
WL9|Nearly all waterfall, the link in one strip at the bottom
WL10|WL1's mail list stays, waterfall and link beside it
WL11|JS8's page: what's swapped at the left, message and speed at the right
WL12|JS8's page: the link line by line, speed under it
WL13|JS8's page with a taller clear waterfall
WL14|Three columns: messages, last message, speed
WL15|The speed graph right across, under the waterfall
WL16|JS8's page with your inbox and a line to write in
WL17|JS8's page with VerityRF's own readings: signal lights, levels, S/N curve
WL21|Cockpit: real dials, warning lights over the screen
WL22|Two stations: you at the left, them at the right, the talk between
WL23|One line of time: everything lined up from a minute ago to now
WL24|One big dial: constellation in the middle, speed and S/N around it
WL25|Coloured tiles: a tap makes one big
WL26|Waterfall from top to bottom, figures at both sides
L
