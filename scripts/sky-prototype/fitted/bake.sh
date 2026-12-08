#!/bin/bash
# Builds bake.cpp against the Prague sky model's source and bakes the
# fitted model's table for each time of day world is captured at, as half
# floats, which PRAXIS_SKY_TABLE reads, with its sun's and sky's illuminance
# in <time>.lighting beside it:
# bake.sh <the model's src directory> <its ground-level dataset> <output directory>
# Neither the model's source nor its dataset nor the tables go into this
# repository.
set -euo pipefail
source_directory=$(cd "$1" && pwd)
dataset=$2
output=$3
here=$(cd "$(dirname "$0")" && pwd)
camera_height_metres=60
mkdir -p "$output"
sed -n '/^const Vector3 SPECTRAL_RESPONSE\[\]/,/^constexpr double SPECTRAL_RESPONSE_STEP/p' \
    "$source_directory/PragueSkyModelTest.h" > "$output/response.inc"
c++ -std=c++17 -O2 -I "$source_directory" -I "$output" -o "$output/bake" \
    "$here/bake.cpp" "$source_directory/PragueSkyModel.cpp"
# World's own sun stands 59.75 degrees up.
for time in noon:59.75 sunset:0 twilight:-4; do
    "$output/bake" "$dataset" "${time#*:}" "$camera_height_metres" "$output/${time%:*}.f32" "$output/${time%:*}.lighting"
    python3 -c 'import struct, sys; data = open(sys.argv[1], "rb").read(); count = len(data) // 4; open(sys.argv[2], "wb").write(struct.pack(f"<{count}e", *struct.unpack(f"<{count}f", data)))' \
        "$output/${time%:*}.f32" "$output/${time%:*}.bin"
done
