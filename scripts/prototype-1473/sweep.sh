#!/bin/bash
# As capture.sh, faster: each scene's frames in one run, which leaves `town` 500 0.06 EV off its reading alone, so a
# sweep's variants are read against a sweep's own `off`. Two runs at a time.
# Usage: scripts/prototype-1473/sweep.sh <captures directory> <variant>=<PRAXIS_OCCLUSION options>...
set -eu
captures=$1
shift
export BINARY=${BINARY:-target/release/praxis}
capture_scene() {
    local options=${1#*=} directory=$2/${1%%=*} scene=$3 frames=$4
    PRAXIS_OCCLUSION=$options RUST_LOG=praxis=warn "$BINARY" capture "$scene" "$directory/$scene.png" 2560x1440 \
        --frame "$frames" --buffer hdr >"$directory/$scene.log" 2>&1 ||
        { echo "FAIL $directory $scene"; tail -n 5 "$directory/$scene.log"; exit 255; }
}
export -f capture_scene
for variant in "$@"; do
    mkdir -p "$captures/${variant%%=*}"
    printf '%s\0%s\0%s\0%s\0' "$variant" "$captures" town 59,300,500 "$variant" "$captures" house 300,750,1320
done | xargs -0 -n 4 -P 2 bash -c 'capture_scene "$@"' _
