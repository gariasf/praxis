#!/bin/zsh
# The grain of each image over a box: the RMS, in 8-bit steps, of its grey
# minus that grey blurred over a few pixels, and the share of pixels more
# than one step off it: grain.sh <width>x<height>+<x>+<y> <png>...
box=$1
shift
for image in $@; do
  grey="-alpha off -crop $box +repage -colorspace Gray -depth 16"
  rms=$(magick \( $image ${=grey} \) \( $image ${=grey} -blur 0x2 \) -compose difference -composite -format '%[fx:standard_deviation*255] %[fx:mean*255]' info:)
  over=$(magick \( $image ${=grey} \) \( $image ${=grey} -blur 0x2 \) -compose difference -composite -threshold 0.4% -format '%[fx:mean*100]' info:)
  echo "${image:t} grain(rms-ish sd, mean abs) $rms  >1 step: ${over}%"
done
