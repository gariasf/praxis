#!/bin/zsh
# Captures house 300 and 1320 and town 59 and 300 at 2560x1440 with no
# contact term, form A and form B, each as display colour and as the HDR
# view, and crops each 2x beside the Cycles render of M6's closing gallery:
# captures.sh <output directory> <gallery directory, holding
# <scene>-frame-<n>-cycles.png>
set -euo pipefail
output=$1
gallery=$2
praxis=${0:A:h}/../../target/release/praxis
mkdir -p $output
typeset -A variants
variants=(
  neither ""
  a "PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=${A_RAYS:-64} PRAXIS_CONTACT_REACH=${A_REACH:-1.0}"
  b "PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=${B_SLICES:-9} PRAXIS_CONTACT_REACH=${B_REACH:-1.0}"
)
for variant in neither a b; do
  for scene frames in house 300,1320 town 59,300; do
    env ${=variants[$variant]} $praxis capture $scene $output/$scene-$variant.png 2560x1440 --frame $frames >/dev/null 2>&1
    env ${=variants[$variant]} $praxis capture $scene $output/$scene-$variant-hdr.png 2560x1440 --frame $frames --buffer hdr >/dev/null 2>&1
  done
done
# name, scene, frame, geometry
crops=(
  ball house 1320 320x200+620+760
  crate-foot house 1320 400x250+2000+980
  right-wall-foot house 1320 360x300+2200+820
  left-wall-foot house 300 400x250+0+880
  car-59 town 59 500x250+1700+960
  car-300 town 300 600x240+1650+960
)
for name scene frame geometry in $crops; do
  images=()
  for variant in neither a b; do
    magick $output/$scene-$variant-frame-$frame.png -crop $geometry +repage -filter point -resize 200% $output/crop-$name-$variant.png
    images+=$output/crop-$name-$variant.png
  done
  magick $gallery/$scene-frame-$frame-cycles.png -crop $geometry +repage -filter point -resize 200% $output/crop-$name-cycles.png
  magick $images $output/crop-$name-cycles.png +append $output/strip-$name.png
done
