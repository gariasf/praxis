#!/bin/bash
# Interleaved bench rounds of the sky prototype's models and readers on
# world at 1440p against main's binary, each round of a branch variant
# published as an Experiment's records:
# [ROUNDS=3] [VARIANTS="main off s1 ...", by default every variant below]
# [MAIN_DIRECTORY=<checkout of the merge base, built>] [QUIET_WAIT_SECONDS=600]
# [PRAXIS_PRAGUE_DATASET=<SkyModelDatasetGround.dat>, fetched beside the
# checkout when unset] scripts/sky-prototype/rounds.sh <results directory>
# Runs as it is on the M4 Pro (Metal) and the RTX 2070 SUPER (Vulkan, Git
# Bash); with no MAIN_DIRECTORY it makes and builds one beside this checkout.
#
# What each variant prices, from the bench's per-pass medians (summary.py):
#   off, off-up, main   no sky on the branch, the camera level or turned up;
#                       main's binary, no sky: the prototype's own overhead
#   s1, s2, s3          everything: each table stage as its own pass
#                       (sky_transmittance, sky_multiple_scattering,
#                       sky_view, sky_aerial_perspective, sky_lighting), the
#                       whole frame, and the GPU memory the model adds; s2's
#                       first rebuild ends in the bench's warm-up
#   s1-tables           the tables, no reader: the lit pass and the Probe
#                       update the readers' variants are measured against
#   <model>-<reader>-x8 one reader, run eight times a frame, so its cost is
#                       an eighth of the difference: draw (s1, the sky view
#                       per pixel, as s3's; s2, Bruneton's table per pixel),
#                       aerial (A1) and probes (P1), which read the same
#                       volume and sky view whichever model fills them
#   s2-rebuild          a slice of Bruneton's rebuild every frame, without
#                       end: the slices' median, p95 and maximum
#   s2-whole            the whole rebuild every frame, in one pass
#   s1-up, s2-up        the camera turned to the sun and 15 degrees up, so
#                       the sky fills most of the frame, against off-up
set -u

results=${1:?results directory}
mkdir -p "$results"
results=$(cd "$results" && pwd)
checkout=$(cd "$(dirname "$0")/../.." && pwd)
rounds=${ROUNDS:-3}
quiet_wait_seconds=${QUIET_WAIT_SECONDS:-600}
executable=praxis
[ -f "$checkout/target/release/praxis.exe" ] && executable=praxis.exe
branch_binary=$checkout/target/release/$executable

dataset=${PRAXIS_PRAGUE_DATASET:-$checkout/../prague-sky-model/SkyModelDatasetGround.dat}
if [ ! -f "$dataset" ]; then
    # The Prague model's ground dataset, from the link its README gives; it
    # is never committed.
    mkdir -p "$(dirname "$dataset")"
    curl -sSL -o "$dataset" \
        "https://drive.usercontent.google.com/download?id=1IflyFZTJxC_N298yXq_2GK4ycIsVJZk6&export=download&confirm=t" || exit 1
fi
dataset=$(cd "$(dirname "$dataset")" && pwd)/$(basename "$dataset")

main_directory=${MAIN_DIRECTORY:-$checkout/../praxis-1319-base}
if [ ! -x "$main_directory/target/release/$executable" ]; then
    base=$(git -C "$checkout" merge-base HEAD origin/main)
    [ -d "$main_directory" ] || git -C "$checkout" worktree add --detach "$main_directory" "$base"
    (cd "$main_directory" && cargo build --release && "target/release/$executable" cook world) || exit 1
fi
main_directory=$(cd "$main_directory" && pwd)
main_binary=$main_directory/target/release/$executable
(cd "$checkout" && cargo build --release && "$branch_binary" cook world) || exit 1

read -r -a variants <<< "${VARIANTS:-main off off-up s1 s2 s3 s1-tables s1-draw-x8 s2-draw-x8 s1-aerial-x8 s1-probes-x8 s2-rebuild s2-whole s1-up s2-up}"

run_variant() {
    local name=$1 round=$2 output=$3
    local environment=("RUST_LOG=praxis=info") binary=$branch_binary directory=$checkout publish
    # <model>[-<part>[-x<repeats>]]
    local model=${name%%-*} rest="" part="" repeats=""
    [ "$model" != "$name" ] && rest=${name#*-}
    part=${rest%%-*}
    [ "$part" != "$rest" ] && repeats=${rest#*-}
    case $model in
        main) binary=$main_binary; directory=$main_directory ;;
        off) ;;
        s1|s2|s3) environment+=(PRAXIS_SKY=$model PRAXIS_PRAGUE_DATASET=$dataset) ;;
        *) echo "unknown variant $name"; exit 1 ;;
    esac
    case $part in
        "") ;;
        up) environment+=(PRAXIS_CAMERA_YAW_TO_SUN=1 PRAXIS_CAMERA_PITCH=15) ;;
        tables) environment+=(PRAXIS_SKY_PARTS=none) ;;
        draw|aerial|probes) environment+=(PRAXIS_SKY_PARTS=$part) ;;
        rebuild) environment+=(PRAXIS_SKY_REBUILD=1) ;;
        whole) environment+=(PRAXIS_SKY_REBUILD=whole) ;;
        *) echo "unknown variant $name"; exit 1 ;;
    esac
    case $repeats in
        "") ;;
        x[0-9]*) environment+=(PRAXIS_SKY_REPEATS=${repeats#x}) ;;
        *) echo "unknown variant $name"; exit 1 ;;
    esac
    if [ "$model" = main ]; then
        publish=(--no-publish)
    else
        publish=(--experiment "1319-sky-$name-round-$round")
    fi
    mkdir -p "$output"
    if ! (cd "$directory" && env "${environment[@]}" "$binary" bench "$output" --skip-aliasing "${publish[@]}" world) > "$output/log.txt" 2>&1; then
        echo "bench failed: $output/log.txt"
        return
    fi
    grep -E "^world " "$output/log.txt" | grep -oE "gpu_us median=[0-9.]+|sky_[a-z_]+=[0-9.]+|lit_pass=[0-9.]+|probe_update=[0-9.]+|tonemapping_pass=[0-9.]+" | tr "\n" " "
    echo
}

wait_for_quiet_machine() {
    local waited_seconds=0
    while true; do
        if command -v pmset >/dev/null && ! pmset -g batt | grep -q "AC Power"; then
            echo "$(date +%T) on battery: stopped"
            exit 1
        fi
        if ! "$branch_binary" preflight 2>/dev/null | grep -Eq "^warn +(gpu load|cpu load|processes)"; then
            return
        fi
        if [ "$waited_seconds" -ge "$quiet_wait_seconds" ]; then
            echo "$(date +%T) machine still not quiet after ${waited_seconds}s: running anyway"
            return
        fi
        sleep 10
        waited_seconds=$((waited_seconds + 10))
    done
}

count=${#variants[@]}
for round in $(seq 1 "$rounds"); do
    for position in $(seq 0 $((count - 1))); do
        if [ $((round % 2)) -eq 0 ]; then
            index=$(((count - 1 - position + round) % count))
        else
            index=$(((position + round - 1) % count))
        fi
        name=${variants[$index]}
        wait_for_quiet_machine
        echo -n "$(date +%T) round $round $name: "
        run_variant "$name" "$round" "$results/round-$round/$name"
    done
done
echo "$(date +%T) rounds done"
