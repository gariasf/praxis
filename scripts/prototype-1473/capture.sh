#!/bin/bash
# HDR views of the frames that hold scripts/gallery.sh's occluded regions, for each variant, three captures at a
# time, one frame a run as the gallery takes them.
# Usage: [FRAMES="town:59 house:1320"] [BUFFER=hdr] [BINARY=target/release/praxis]
#        scripts/prototype-1473/capture.sh <captures directory> <variant>=<PRAXIS_OCCLUSION options>...
set -eu
captures=$1
shift
frames=${FRAMES:-town:59 town:300 town:500 house:1320 house:300 house:750}
export BINARY=${BINARY:-target/release/praxis} BUFFER=${BUFFER:-hdr}
capture_frame() {
    local options=${1#*=} image=$2/${1%%=*} scene=${3%:*} frame=${3#*:} buffer=(--buffer "$BUFFER")
    [ "$BUFFER" = image ] && buffer=()
    PRAXIS_OCCLUSION=$options RUST_LOG=praxis=warn "$BINARY" capture "$scene" "$image/$scene-frame-$frame.png" \
        2560x1440 --frame "$frame" ${buffer[@]+"${buffer[@]}"} >"$image/$scene-$frame.log" 2>&1 ||
        { echo "FAIL $image $scene $frame"; tail -n 5 "$image/$scene-$frame.log"; exit 255; }
}
export -f capture_frame
for variant in "$@"; do
    mkdir -p "$captures/${variant%%=*}"
    for frame in $frames; do
        printf '%s\0%s\0%s\0' "$variant" "$captures" "$frame"
    done
done | xargs -0 -n 3 -P 3 bash -c 'capture_frame "$@"' _
