#!/bin/zsh
# Each sky model's distance from Cycles in EV over named regions of world's
# frame 59, at each time of day captures.sh wrote.
# [MODELS="s1 s2 s3"] [TIMES="noon sunset twilight"] regions.sh <captures.sh's output directory>
set -uo pipefail
output=${1:A}
blender=${BLENDER:-/Applications/Blender.app/Contents/MacOS/Blender}
compare=${0:A:h}/../cycles-reference/compare.py
# name, reference, x, y, width, height
regions=(
  sky-high        cycles       1080   20 400 100
  sky-horizon     cycles       1080  240 400  40
  far-ground      cycles        620  312 400  14
  far-buildings   cycles       1080  340 400  60
  near-ground     cycles       1080 1200 400 160
)
for time in ${=TIMES:-noon sunset twilight}; do
  for model in ${=MODELS:-s1 s2 s3}; do
    for name reference x y width height in $regions; do
      figure=$($blender -b --factory-startup --python-exit-code 1 --python $compare -- \
        region $output/$time-$model-hdr.png $output/$time-$reference.exr $x $y $width $height 2>&1 | grep -iE "EV|clamp" | tail -1)
      echo "$time $model $name: $figure"
    done
  done
done
