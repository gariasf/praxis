#!/bin/zsh
# Each variant's mean luminance over a box against Cycles', in EV, from the
# HDR view captures.sh writes: regions.sh <captures directory> <gallery
# directory, holding cycles/<scene>-frame-<n>/cycles.exr>
set -uo pipefail
captures=$1
gallery=$2
compare=${0:A:h}/../cycles-reference/compare.py
blender=${PRAXIS_BLENDER:-/Applications/Blender.app/Contents/MacOS/Blender}
# label, scene, frame, x, y, width, height
regions=(
  whole house 300 0 0 2560 1440
  left-wall-foot house 300 60 1000 200 100
  left-wall house 300 300 600 200 200
  floor-right-of-door house 300 1370 972 40 14
  whole house 1320 0 0 2560 1440
  right-wall-foot house 1320 2300 900 200 200
  window-wall-below-a-metre house 1320 1700 500 300 200
  under-ball house 1320 760 870 40 20
  open-boards house 1320 980 920 40 40
  whole town 59 0 0 2560 1440
  whole town 300 0 0 2560 1440
)
for label scene frame x y width height in $regions; do
  for variant in ${=VARIANTS:-neither rays-64 rays-16 rays-4 depth-9 depth-3}; do
    result=$($blender -b --factory-startup --python-exit-code 1 --python $compare -- region \
      $captures/$scene-$variant-hdr-frame-$frame.png $gallery/cycles/$scene-frame-$frame/cycles.exr \
      $x $y $width $height 2>&1 | grep -E " EV" | tail -1)
    echo "$scene $frame $label $variant: $result"
  done
done
