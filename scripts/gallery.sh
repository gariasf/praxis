#!/usr/bin/env bash
# The capture gallery for the visual audit: every Reference scene at
# 2560x1440 at the checked frames `praxis scenes` prints, `crowd` in both
# its shadow forms, written to
# target/tmp/gallery/<scene>-frame-<n>.png. Given an earlier gallery's
# directory, it also writes <scene>-frame-<n>-difference.png beside each
# image that directory holds too: the capture dimmed, with every pixel past
# the Goldens' tolerance in red. Prints one line per image; a failing
# capture prints the tail of its log, under target/tmp/gallery/logs/.
#
# With PRAXIS_BLENDER naming a Blender 5.2 executable, it first checks the
# Cycles reference's light units, sky and display transform, then writes
# <scene>-frame-<n>-cycles.png beside each image of a scene that
# `praxis export-scene` exports, rendered by scripts/cycles-reference/, and
# <scene>-frame-<n>-cycles-difference.png: the capture dimmed, red where
# praxis is brighter than Cycles and blue where it is darker, by the
# channel that differs most. Each Cycles line carries the two figures of
# the capture's distance from its render, the mean 8-bit difference and the
# linear-light RMSE, and a scene with a Cycles Baseline
# (bench/cycles/<scene>.json) is judged against it at the Goldens' frame:
# a figure past its Baseline by compare.py's tolerance prints a FAIL line
# and the gallery goes on, exiting 1 at the end. With
# PRAXIS_RECORD_CYCLES_BASELINES set, it records each exported scene's
# Baseline from this run instead.
#
# Cycles renders each scene with light bouncing off its diffuse lobes, not
# its glossy ones, as the Probes bounce it. With PRAXIS_BLENDER,
# each of the regions below prints a line with praxis's mean luminance there
# against Cycles', in EV, read from the frame's HDR view, beside the
# region's bound; one past its bound, over or under, prints a FAIL line,
# and the gallery goes on, exiting 1 at the end.
#
# PRAXIS_GALLERY_SCENES limits the run to the scenes it names, comma-separated,
# each as <scene> or one of its checked frames as <scene>@<frame>.
#
# Usage: [PRAXIS_BLENDER=<blender>] [PRAXIS_RECORD_CYCLES_BASELINES=1]
#        [PRAXIS_GALLERY_SCENES=<scene>[@<frame>],...]
#        scripts/gallery.sh [<earlier gallery directory>]
set -euo pipefail

against="${1:-}"
if [[ -n "$against" ]]; then
  [[ -d "$against" ]] || { echo "no gallery at $against" >&2; exit 1; }
  against="$(cd "$against" && pwd)"
fi
cd "$(dirname "$0")/.." || exit 1
gallery=target/tmp/gallery
logs="$gallery/logs"
size=2560x1440
failures=0
regions_judged=0
# <scene> <frame> <x> <y> <width> <height> <bound in EV> <name>, in pixels
# at $size. A change that brings a region nearer Cycles lowers its bound.
regions="\
town 59 340 640 28 50 1.05 wall-by-tree
town 59 116 520 50 220 0.50 inner-corner
town 59 200 620 48 120 0.30 shaded-wall-open
town 59 326 170 108 110 0.20 shaded-wall-ochre
town 59 1514 238 33 60 0.10 sunlit-wall-pink
town 59 878 240 28 70 0.10 sunlit-wall-cream
town 300 1880 1132 240 20 3.60 ground-under-car
town 500 1075 970 40 160 0.90 shaded-facade
house 1320 350 60 250 250 0.85 left-wall-upper
house 1320 560 440 120 130 1.70 left-wall-corner
house 1320 2100 640 250 80 0.90 wall-above-box
house 1320 2480 560 60 300 1.10 wall-right-of-box
house 1320 250 1050 300 150 0.80 floor-left
house 1320 1500 1050 350 200 0.90 floor-middle
house 1320 1520 40 800 360 0.50 room-b-sun-bounce
house 300 1480 80 440 440 0.50 room-a-lamp-lit
house 750 1619 966 104 39 0.50 yard-shaded"

[[ -z "$against" || "$against/" != "$(pwd)/$gallery/"* ]] ||
  { echo "copy the earlier gallery out of $gallery first" >&2; exit 1; }
[[ -z "${PRAXIS_RECORD_CYCLES_BASELINES:-}" || -n "${PRAXIS_BLENDER:-}" ]] ||
  { echo "PRAXIS_RECORD_CYCLES_BASELINES needs PRAXIS_BLENDER: Cycles Baselines come from its renders" >&2; exit 1; }
cargo build --release --quiet
scenes="$(target/release/praxis scenes)"

selection="${PRAXIS_GALLERY_SCENES:-}"
# selected <scene> <frame>: whether this run captures the frame.
selected() {
  [[ -z "$selection" || ",$selection," == *",$1,"* || ",$selection," == *",$1@$2,"* ]]
}
for entry in ${selection//,/ }; do
  frame="${entry#*@}"
  frames="$(sed -n "s/^${entry%%@*} //p" <<<"$scenes")"
  [[ -n "$frames" && ( "$entry" != *@* || " $frames " == *" $frame "* ) ]] ||
    { echo "PRAXIS_GALLERY_SCENES names no checked frame: $entry" >&2; exit 1; }
done
rm -rf "$gallery"
mkdir -p "$logs"

# run_blender <log> <script> <argument>...: a Cycles reference script, its
# output appended to <log>; blender is the same, exiting on a failure after
# printing the log's tail.
run_blender() {
  local log="$1" script="$2"
  shift 2
  "$PRAXIS_BLENDER" -b --factory-startup --python-exit-code 1 \
    --python "scripts/cycles-reference/$script" -- "$@" >>"$log" 2>&1
}
blender() {
  if ! run_blender "$@"; then
    printf 'FAIL  %s  full log: %s\n' "$2" "$1"
    tail -n 20 "$1"
    exit 1
  fi
}

if [[ -n "${PRAXIS_BLENDER:-}" ]]; then
  blender "$logs/calibrate.log" calibrate.py
  # The check itself: point lights built in the wrong unit must fail it.
  if "$PRAXIS_BLENDER" -b --factory-startup --python-exit-code 1 --python     scripts/cycles-reference/calibrate.py -- --wrong-unit >>"$logs/calibrate.log" 2>&1; then
    printf 'FAIL  calibrate.py  passed point lights in the wrong unit: %s
' "$logs/calibrate.log"
    exit 1
  fi
  blender "$logs/calibrate.log" compare.py ramp
  printf 'ok    %-34s light units, sky and display transform\n' cycles-reference
fi

# reference <image name> <scene> <frame>: the Cycles render of a capture,
# and its difference from it.
reference() {
  local scene="$2" frame="$3" name="$1-frame-$3"
  local export="$gallery/cycles/$name" log="$logs/$name-cycles.log"
  if ! target/release/praxis export-scene "$scene" "$export" --frame "$frame" >"$log" 2>&1; then
    printf 'FAIL  %s  full log: %s\n' "$name-cycles.png" "$log"
    tail -n 20 "$log"
    exit 1
  fi
  blender "$log" render.py "$export" "$export/cycles.exr" "$size" --diffuse-bounces
  # The scene's Cycles Baseline, judged or recorded at the Goldens' frame.
  local baseline_path="bench/cycles/$scene.json" baseline=()
  if [[ "$frame" == "$golden_frame" ]]; then
    if [[ -n "${PRAXIS_RECORD_CYCLES_BASELINES:-}" ]]; then
      baseline=(--baseline "$scene" "$frame" "$baseline_path" --record)
    elif [[ -f "$baseline_path" ]]; then
      baseline=(--baseline "$scene" "$frame" "$baseline_path")
    fi
  fi
  if ! run_blender "$log" compare.py compare "$gallery/$name.png" "$export/cycles.exr" \
    "$gallery/$name-cycles.png" "$gallery/$name-cycles-difference.png" \
    ${baseline[@]+"${baseline[@]}"}; then
    if grep -q '^FAIL  .*Baseline' "$log"; then
      printf 'FAIL  %-34s %s\n' "$name-cycles.png" "$(grep '^FAIL  .*Baseline' "$log" | sed 's/^FAIL *//')"
      failures=$((failures + 1))
      return
    fi
    printf 'FAIL  compare.py  full log: %s\n' "$log"
    tail -n 20 "$log"
    exit 1
  fi
  printf 'ok    %-34s %s\n' "$name-cycles.png" "$(grep '^ok ' "$log" | tail -n 1 | sed 's/^ok *//')"
}

# judge_regions <scene> <frame>: the regions in that frame against its
# Cycles render.
judge_regions() {
  local scene="$1" frame="$2" name="$1-frame-$2"
  local hdr="$gallery/cycles/$name/praxis-hdr.png"
  local region_scene region_frame x y width height bound_ev region_name log
  while read -r region_scene region_frame x y width height bound_ev region_name <&4; do
    [[ "$region_scene" == "$scene" && "$region_frame" == "$frame" ]] || continue
    regions_judged=$((regions_judged + 1))
    log="$logs/$name-$region_name.log"
    if [[ ! -f "$hdr" ]] && ! target/release/praxis capture "$scene" "$hdr" "$size" \
      --frame "$frame" --buffer hdr >>"$log" 2>&1; then
      printf 'FAIL  %s  full log: %s\n' "$hdr" "$log"
      tail -n 20 "$log"
      exit 1
    fi
    if run_blender "$log" compare.py region "$hdr" "$gallery/cycles/$name/cycles.exr" \
      "$x" "$y" "$width" "$height" "$bound_ev"; then
      printf 'ok    %-34s %s\n' "$name $region_name" "$(grep '^ok ' "$log" | tail -n 1 | sed 's/^ok *//')"
    elif grep -q '^FAIL ' "$log"; then
      printf 'FAIL  %-34s %s\n' "$name $region_name" "$(grep '^FAIL ' "$log" | tail -n 1 | sed 's/^FAIL *//')"
      failures=$((failures + 1))
    else
      printf 'FAIL  compare.py  full log: %s\n' "$log"
      tail -n 20 "$log"
      exit 1
    fi
  done 4<<<"$regions"
}

# capture <image name> <scene> <frame> [<capture flag>...]
capture() {
  local name="$1" scene="$2" frame="$3"
  shift 3
  local image="$name-frame-$frame.png"
  local log="$logs/$name-frame-$frame.log"
  if ! target/release/praxis capture "$scene" "$gallery/$image" "$size" \
    --frame "$frame" "$@" >"$log" 2>&1; then
    printf 'FAIL  %s  full log: %s\n' "$image" "$log"
    tail -n 20 "$log"
    exit 1
  fi
  if [[ -z "$against" ]]; then
    printf 'ok    %s\n' "$image"
  elif [[ ! -f "$against/$image" ]]; then
    printf 'ok    %-34s no earlier image\n' "$image"
  else
    local difference
    difference="$(RUST_LOG=error target/release/praxis difference "$against/$image" \
      "$gallery/$image" "$gallery/${image%.png}-difference.png" 2>&1)" ||
      { printf 'FAIL  %s  %s\n' "$image" "$difference"; exit 1; }
    printf 'ok    %-34s %s\n' "$image" "$difference"
  fi
  # export-scene refuses crowd, whose figures the GPU bends.
  if [[ -n "${PRAXIS_BLENDER:-}" && "$scene" != crowd ]]; then
    reference "$name" "$scene" "$frame"
    judge_regions "$scene" "$frame"
  fi
}

# Read on fd 3, so no capture or Blender run reads the list from stdin.
while read -r scene frames <&3; do
  golden_frame="${frames%% *}"
  for frame in $frames; do
    selected "$scene" "$frame" || continue
    if [[ "$scene" == crowd ]]; then
      for form in proxies refit; do
        capture "crowd-$form" crowd "$frame" --crowd-form "$form"
      done
    else
      capture "$scene" "$scene" "$frame"
    fi
  done
done 3<<<"$scenes"
region_count=0
while read -r scene frame _; do
  ! selected "$scene" "$frame" || region_count=$((region_count + 1))
done <<<"$regions"
if [[ -n "${PRAXIS_BLENDER:-}" && "$regions_judged" -ne "$region_count" ]]; then
  printf 'FAIL  regions: judged %s of %s; a region names a frame the gallery did not capture\n' \
    "$regions_judged" "$region_count"
  failures=$((failures + 1))
fi
[[ "$failures" -eq 0 ]] || exit 1
