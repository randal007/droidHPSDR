#!/bin/bash
# FT8 round 1: render F1-F10 and put each caption under its picture (half size JPEG, for sending).
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}
"$here/shoot.sh" "$out" F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 >/dev/null
while IFS='|' read -r id t; do
  magick "$out/$id.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 \
    -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  $t" -quality 85 "$out/$id.jpg"
done <<'L'
F1|Like WSJT-X: all decodes left, your frequency and your QSO right
F2|One big list for a finger: filters on top, tap a CQ to answer
F3|The list see-through over the whole waterfall (the X6100 look)
F4|Callsigns written on the waterfall: tap one to call it
F5|Cards of the stations calling CQ, your QSO beside them
F6|Radar: who you hear, by direction and distance from CN89
F7|The QSO as a chat; the CQ callers on the left
F8|Two columns: the even (:00 :30) and the odd (:15 :45) slots
F9|The radio's own screen stays; FT8 slides up from below
F10|List, plus a status panel: slot clock, audio level, bands
L
