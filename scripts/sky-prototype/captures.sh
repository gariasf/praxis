#!/bin/zsh
# Captures world's frame 59 at 2560x1440 under each sky model at noon (the
# scene's own sun), sunset and civil twilight, as display colour and as the
# HDR view, and renders each time of day in Cycles under Blender's sky:
# [MODELS="s1 s2 s3"] [TIMES="noon sunset twilight"] [SAMPLES=256] captures.sh <output directory> <directory of the fitted model's tables, <time>.bin>
set -euo pipefail
output=${1:A}
tables=${2:A}
checkout=${0:A:h}/../..
praxis=$checkout/target/release/praxis
blender=${BLENDER:-/Applications/Blender.app/Contents/MacOS/Blender}
frame=59
size=2560x1440
mkdir -p $output
typeset -A sun_elevations exposures
sun_elevations=(noon "" sunset 0 twilight -4)
exposures=(noon 15 sunset 11 twilight 6)
for time in ${=TIMES:-noon sunset twilight}; do
  environment=(PRAXIS_SKY_EV100=$exposures[$time])
  [ -n "$sun_elevations[$time]" ] && environment+=(PRAXIS_SKY_SUN_ELEVATION=$sun_elevations[$time])
  for model in ${=MODELS:-s1 s2 s3}; do
    [ -f $output/$time-$model-hdr.png ] && continue
    env $environment PRAXIS_SKY=$model PRAXIS_SKY_TABLE=$tables/$time.bin $praxis capture world $output/$time-$model.png $size --frame $frame
    env $environment PRAXIS_SKY=$model PRAXIS_SKY_TABLE=$tables/$time.bin $praxis capture world $output/$time-$model-hdr.png $size --frame $frame --buffer hdr
  done
  [ -f $output/$time-cycles.exr ] && continue
  env $environment PRAXIS_SKY=s1 $praxis export-scene world $output/$time-export --frame $frame
  $blender -b --factory-startup --python-exit-code 1 --python ${0:A:h}/cycles.py -- \
    $output/$time-export $output/$time-cycles.exr $size ${SAMPLES:-256}
done
