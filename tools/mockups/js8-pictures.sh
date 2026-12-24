#!/bin/bash
# The JS8 screen's pictures (layouts27.js) with a caption under each, half size, for sending: js8-pictures.sh OUTDIR [ID...]
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}; shift; mkdir -p "$out"
want=" $* "
while IFS='|' read -r id t; do
  [ "$want" = "  " ] || [[ "$want" == *" $id "* ]] || continue
  chromium --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=3.75 --window-size=832,384 --virtual-time-budget=4000 --allow-file-access-from-files \
    --user-data-dir="$out/.chromium" --screenshot="$out/$id.png" "file://$here/mock.html?l=$id" >/dev/null 2>&1 < /dev/null
  magick "$out/$id.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  ${t//%/%%}" -quality 90 "$out/$id.jpg"; rm "$out/$id.png"; echo "$out/$id.jpg"
done <<'L'
J1|Today's layout, the stations as a table you can read
J1a|15 % see-through: a hint of the waterfall behind everything
J1b|30 % see-through
J1c|45 % see-through
J1d|60 % see-through
J1e|75 % see-through: nearly the full waterfall
J1f|Full waterfall, with a dark strip behind the words only
J2|Like JS8Call on the PC: band, messages and stations side by side
J3|Messenger: big words, one conversation, waterfall on the side
J4|The waterfall is the screen: tap a station right on it
J5|The map is the screen, the conversation beside it
J6|A card for each station: signal, distance and its last message
L
rm -rf "$out/.chromium"
