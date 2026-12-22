#!/bin/bash
# The eye-candy map pictures (layouts26.js, WM1-WM12): WebGL in headless Chromium.
#   map-candy.sh OUTDIR [WM1 WM2 ...]          pictures (PNG + half-size JPEG with a caption)
#   FILM=1 map-candy.sh OUTDIR WM4            a 4 s loop of one, the pulses moving (mp4)
# Needs maps/nasa/ (not in git): day.jpg (NASA Blue Marble December, 5400x2700), night.jpg (NASA Black Marble 2016, 3 km,
# made 8100x4050), relief.jpg (Natural Earth SR_50M, made 8100x4050; all public domain), js8_map.bin (the app's assets).
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?outdir}; shift; mkdir -p "$out"
caps() { cat <<'L'
WM1|The Earth right now: day, night, city lights and the grey line
WM2|Dark relief: today's map with mountains, sea depth and a soft night side
WM3|City lights: NASA's night picture everywhere
WM4|A globe you turn with a finger; paths rise off it
WM5|The globe up close, turned to where the signals are
WM6|The map laid back: a column of light per station, as tall as its signal
WM7|Neon: glowing coastlines
WM8|Land as dots, lit by the sun
WM9|You in the middle: true headings and distances, the beam on the picked station
WM10|Where the band is open: warm where signals are strong
WM11|Heard grid squares lit up over the city lights (close in)
WM12|Natural colours, calm, with the night side
WM13|WM1's Earth at WM6's angle, a column of light per station
WM14|The same with glowing dots instead of columns
WM15|Laid back less: more of the world, easier to read
WM16|Laid back more: low over the ground, the horizon glowing
WM17|The same angle close in
WM18|(film) from flat to laid back
L
}
shot() { chromium --headless=new --use-angle=swiftshader --enable-unsafe-swiftshader --ignore-gpu-blocklist --hide-scrollbars --force-device-scale-factor=$3 --window-size=832,384 \
  --timeout=60000 --virtual-time-budget=20000 --allow-file-access-from-files --user-data-dir="$(mktemp -d)" --screenshot="$2" "file://$here/mock.html?l=$1" >/dev/null 2>"$2.log" || true; [ -s "$2" ] && rm -f "$2.log"; }
export -f shot; export here
ids=("$@"); [ ${#ids[@]} -eq 0 ] && ids=($(caps | cut -d'|' -f1))
if [ -n "$FILM" ]; then
  id=${ids[0]}; f=$(mktemp -d); seq 0 95 | xargs -P8 -I{} bash -c 'shot "'$id'&t=$(python3 -c "print({}/96)")" '$f'/$(printf %03d {}).png 1.875'
  ffmpeg -v error -y -framerate 24 -i "$f/%03d.png" -c:v libx264 -pix_fmt yuv420p -crf 20 "$out/$id.mp4"; rm -r "$f"; echo "$out/$id.mp4"; exit
fi
printf '%s\n' "${ids[@]}" | xargs -P4 -I{} bash -c "shot {} $out/{}.png 3.75"
for id in "${ids[@]}"; do t=$(caps | sed -n "s/^$id|//p")
  magick "$out/$id.png" -resize 1560x720 -background '#14181f' -gravity south -splice 0x56 -font Roboto-Medium -pointsize 30 -fill '#e9eef7' -annotate +0+12 "$id  ·  $t" -quality 88 "$out/$id.jpg"; echo "$out/$id.jpg"; done
