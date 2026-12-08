#!/bin/bash
# The sky prototype's views of world, frame 1500, the camera turned to the
# sun's azimuth and 18° up, at noon (the scene's own sun, 59.76° up), sunset
# (0°) and mid civil twilight (-3°): for each sky model the exposed
# luminance (`hdr-log`) and the displayed frame, and Cycles' path-traced
# atmosphere of the same view, exported with the camera, the sun and the
# exposure the captures take; then each model's error against Cycles in EV
# over regions.txt's named rectangles of the 2560x1440 view, into
# ev-errors.txt:
# [SIZE=2560x1440] [SAMPLES=256] [MODELS="s1 s2 s3", empty for Cycles alone]
# [ELEVATIONS="59.76 0 -3"] [PRAXIS_BLENDER=<blender>]
# [PRAXIS_PRAGUE_DATASET=<dataset>] [CYCLES=0, no Cycles]
# scripts/sky-prototype/captures.sh <output directory>
# Run from a release build's checkout with world cooked. regions.txt's
# rectangles: the sky 20-26 degrees up across the frame, and 3-8 degrees up
# toward the sun and 26-36 degrees aside of it; the ground 2.4-8 km out and
# ~200 m out; the nearest buildings.
set -u

output=${1:?output directory}
mkdir -p "$output"
output=$(cd "$output" && pwd)
checkout=$(cd "$(dirname "$0")/../.." && pwd)
size=${SIZE:-2560x1440}
samples=${SAMPLES:-256}
read -r -a models <<< "${MODELS-s1 s2 s3}"
read -r -a elevations <<< "${ELEVATIONS:-59.76 0 -3}"
blender=${PRAXIS_BLENDER:-blender}
executable=praxis
[ -f "$checkout/target/release/praxis.exe" ] && executable=praxis.exe
binary=$checkout/target/release/$executable
frame=1500
# Each frame waits for its Chunks and, with s2, for Bruneton's first build.
view=(PRAXIS_CAMERA_YAW_TO_SUN=1 PRAXIS_CAMERA_PITCH=18 RUST_LOG=praxis=info)

cd "$checkout" || exit 1
# Each view's exposure, so the sky stays in fp16's normal range.
exposure() {
    case $1 in
        -*) echo 9 ;;
        0) echo 11 ;;
        *) echo 15 ;;
    esac
}

for elevation in "${elevations[@]}"; do
    name=sun-$elevation
    sun=(PRAXIS_SUN_ELEVATION=$elevation PRAXIS_EV100=$(exposure "$elevation"))
    # Bash 3.2 takes an empty array's expansion for an unset variable.
    for model in ${models[@]+"${models[@]}"}; do
        sky=(PRAXIS_SKY=$model)
        echo "$(date +%T) $name $model"
        env "${view[@]}" "${sun[@]}" "${sky[@]}" "$binary" capture world "$output/$name-$model-hdr-log.png" "$size" \
            --frame "$frame" --buffer hdr-log > "$output/$name-$model-hdr-log.log" 2>&1 || exit 1
        env "${view[@]}" "${sun[@]}" "${sky[@]}" "$binary" capture world "$output/$name-$model.png" "$size" \
            --frame "$frame" > "$output/$name-$model.log" 2>&1 || exit 1
    done
    if [ "${CYCLES:-1}" = 1 ] && [ ! -f "$output/$name-cycles.exr" ]; then
        echo "$(date +%T) $name cycles"
        env "${view[@]}" "${sun[@]}" "$binary" export-scene world "$output/$name-export" --frame "$frame" \
            > "$output/$name-export.log" 2>&1 || exit 1
        start=$(date +%s)
        "$blender" -b --factory-startup --python-exit-code 1 --python scripts/sky-prototype/cycles_sky.py -- \
            "$output/$name-export" "$output/$name-cycles.exr" "$size" "$samples" \
            --sun-elevation "$elevation" > "$output/$name-cycles.log" 2>&1 || exit 1
        echo "cycles seconds $(($(date +%s) - start))" >> "$output/$name-cycles.log"
    fi
done
echo "$(date +%T) captures done"

read -r -a regions <<< "$(tr '\n' ' ' < scripts/sky-prototype/regions.txt)"
for elevation in "${elevations[@]}"; do
    name=sun-$elevation
    [ -f "$output/$name-cycles.exr" ] || continue
    for model in s1 s2 s3; do
        [ -f "$output/$name-$model-hdr-log.png" ] || continue
        "$blender" -b --factory-startup --python-exit-code 1 --python scripts/sky-prototype/ev_regions.py -- \
            "$output/$name-$model-hdr-log.png" "$output/$name-cycles.exr" "${regions[@]}" 2> /dev/null \
            | grep '^{' | sed "s/^{/{\"sun\": \"$elevation\", \"model\": \"$model\", /"
    done
done > "$output/ev-errors.txt"
echo "$(date +%T) errors in $output/ev-errors.txt"
