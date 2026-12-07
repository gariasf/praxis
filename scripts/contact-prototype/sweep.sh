#!/bin/zsh
# Captures house 1320 with the rays form over ray counts and reaches, and
# crops room B's ball and crate foot at 2x: sweep.sh <output directory>
set -euo pipefail
output=$1
praxis=${0:A:h}/../../target/release/praxis
mkdir -p $output
for reach in ${=REACHES:-0.25 0.5 1.0}; do
  for rays in ${=RAY_COUNTS:-4 8 16 32 64}; do
    name=rays-$rays-reach-$reach
    PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=$rays PRAXIS_CONTACT_REACH=$reach \
      $praxis capture house $output/$name.png 2560x1440 --frame 1320 >/dev/null 2>&1
    magick $output/$name.png -crop 320x200+620+760 +repage -filter point -resize 200% $output/ball-$name.png
    magick $output/$name.png -crop 400x250+2000+980 +repage -filter point -resize 200% $output/crate-$name.png
  done
done
