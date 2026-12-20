#!/bin/bash
# FT8 pictures: render a round and put each caption under its picture (half size JPEG, for sending).
# Usage: ft8-captions.sh OUTDIR [1|2]   (round 2 needs ./ft8-maps.py run first: the map)
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}; round=${2:-1}
caps() {
  if [ "$round" = 1 ]; then cat <<'L'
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
  else cat <<'L'
G1|F1 tidied: List view (List / Map / Split switch bottom right)
G2|The same switched to Map: OpenX6100's map, the picked station boxed
G3|Split, OpenX6100's way: the map on top, its coloured list below
G4|OpenX6100's list view: waterfall strip, whole rows coloured
G5|F1 with the map: all decodes left, map and your QSO right
G6|Map with the list see-through over it
G7|F1's two lists, the map in the waterfall's place
G8|OpenX6100's list with a status column: slot clock, audio level, QSO
L
  fi
}
ids=$(caps | cut -d'|' -f1)
"$here/shoot.sh" "$out" $ids >/dev/null
caps | while IFS='|' read -r id t; do
  magick "$out/$id.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 \
    -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  $t" -quality 85 "$out/$id.jpg"
done
