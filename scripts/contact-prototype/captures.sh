#!/bin/zsh
# Captures house 300 and 1320 and town 59 and 300 at 2560x1440 with no
# contact term, form A and form B, each as display colour and as the HDR
# view, and crops each 2x beside the Cycles render of M6's closing gallery:
# [VARIANTS="neither depth-9-stride-2-separable ..."] captures.sh <output
# directory> <gallery directory, holding <scene>-frame-<n>-cycles.png>
set -euo pipefail
output=$1
gallery=$2
praxis=${0:A:h}/../../target/release/praxis
mkdir -p $output
typeset -A variants
variants=(
  neither ""
  rays-64 "PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=64 PRAXIS_CONTACT_REACH=1.0"
  rays-16 "PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=16 PRAXIS_CONTACT_REACH=1.0 PRAXIS_CONTACT_FILTER_RADIUS=4"
  rays-4 "PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=4 PRAXIS_CONTACT_REACH=1.0"
  depth-9 "PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=9 PRAXIS_CONTACT_REACH=0.5"
  depth-3 "PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5"
  depth-3-stride-2 "PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_STRIDE=2"
  depth-9-stride-2 "PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=9 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_STRIDE=2"
  depth-3-separable "PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_SEPARABLE=1"
  depth-9-separable "PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=9 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_SEPARABLE=1"
  depth-3-stride-2-separable "PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_STRIDE=2 PRAXIS_CONTACT_SEPARABLE=1"
  depth-9-stride-2-separable "PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=9 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_STRIDE=2 PRAXIS_CONTACT_SEPARABLE=1"
  rays-16-any-hit "PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=16 PRAXIS_CONTACT_REACH=1.0 PRAXIS_CONTACT_FILTER_RADIUS=4 PRAXIS_CONTACT_ANY_HIT=1"
  rays-16-stride-2 "PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=16 PRAXIS_CONTACT_REACH=1.0 PRAXIS_CONTACT_STRIDE=2"
  rays-64-stride-2 "PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=64 PRAXIS_CONTACT_REACH=1.0 PRAXIS_CONTACT_STRIDE=2"
  rays-64-stride-2-separable "PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=64 PRAXIS_CONTACT_REACH=1.0 PRAXIS_CONTACT_STRIDE=2 PRAXIS_CONTACT_SEPARABLE=1"
)
order=(${=VARIANTS:-neither rays-64 rays-16 rays-4 depth-9 depth-3})
for variant in $order; do
  for scene frames in house 300,1320 town 59,300; do
    [ -f $output/$scene-$variant-hdr-frame-${frames%%,*}.png ] && continue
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
  label=(-font ${LABEL_FONT:-/System/Library/Fonts/Supplemental/Arial.ttf} -gravity north -background black -fill white -pointsize 22 -splice 0x30 -annotate +0+4)
  for variant in $order; do
    magick $output/$scene-$variant-frame-$frame.png -alpha off -crop $geometry +repage -filter point -resize 200% \
      $label $variant $output/crop-$name-$variant.png
    images+=$output/crop-$name-$variant.png
  done
  magick $gallery/$scene-frame-$frame-cycles.png -alpha off -crop $geometry +repage -filter point -resize 200% \
    $label cycles $output/crop-$name-cycles.png
  magick $images $output/crop-$name-cycles.png +append $output/strip-$name.png
done
