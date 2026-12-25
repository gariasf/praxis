#!/bin/bash
# `praxis stability` on each occlusion form, one run at a time.
# Usage: [MOTION_PATHS="town-street world-street"] [BINARY=...] scripts/prototype-1473/stability.sh <output directory> <variant>=<PRAXIS_OCCLUSION options>...
set -eu -o pipefail
output_directory=$1
shift
mkdir -p "$output_directory"
for variant in "$@"; do
    for motion_path in ${MOTION_PATHS:-town-street world-street}; do
        PRAXIS_OCCLUSION=${variant#*=} RUST_LOG=praxis=warn "${BINARY:-target/release/praxis}" \
            stability "$motion_path" > "$output_directory/${variant%%=*}-$motion_path.md"
        echo "$(date +%T) ${variant%%=*} $motion_path"
    done
done
