#!/usr/bin/env bash
# Visual regression shots: every zoom band, the weathers and the times of day,
# rendered with `--screenshot` (headless under xvfb-run with Mesa's software
# Vulkan). Usage: tools/shots.sh [out_dir] [name-filter]
# Compare a run against the last accepted set by eye or with an image diff.
set -u
OUT=${1:-shots}
ONLY=${2:-}
BIN=${BIN:-target/release/ridgeline-game}
mkdir -p "$OUT"
shot() {
  local name=$1; shift
  [[ -n "$ONLY" && "$name" != *"$ONLY"* ]] && return
  echo "== $name"
  xvfb-run -a -s "-screen 0 1600x900x24" "$BIN" --screenshot "$OUT/$name.png" --frames "${FRAMES:-40}" "$@" > "$OUT/$name.log" 2>&1 \
    || echo "   failed: see $OUT/$name.log"
}
# Bands: figures, blocks, map (near and whole island).
shot band_figures        --cam-dist 60
shot band_table          --cam-dist 280
shot band_blocks         --cam-dist 1000 --cam-pitch 0.6
shot band_map            --look 4608,3840 --cam-dist 3500 --cam-pitch 0.95
shot band_map_island     --look 6144,6144 --cam-dist 11000 --cam-pitch 1.25
# Places: the walled city, a village in its fields, a port, the mountains.
shot place_city          --look 1280,6912 --cam-dist 900
shot place_village       --look 4608,3840 --cam-dist 260 --cam-pitch 0.5
shot place_port          --look 1792,8448 --cam-dist 600 --cam-pitch 0.45
shot place_mountains     --look 6144,6144 --cam-dist 2200 --cam-pitch 0.3
# Weather.
shot weather_rain        --weather rain --cam-dist 200
shot weather_snow        --weather snow --cam-dist 400 --advance 3600
shot weather_fog         --weather fog --cam-dist 300
shot weather_storm       --weather storm --cam-dist 300
# Time of day.
shot time_dawn           --time 6.2 --cam-dist 300
shot time_dusk           --time 19.6 --cam-dist 300
shot time_night          --time 23 --cam-dist 300
shot time_night_village  --time 22 --look 4608,3840 --cam-dist 140 --cam-pitch 0.4
shot place_village_close --look 4608,3840 --cam-dist 70 --cam-pitch 0.35
shot time_night_map      --time 23 --look 4608,3840 --cam-dist 3500 --cam-pitch 0.95
