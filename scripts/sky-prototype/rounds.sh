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
# What each variant prices, from the bench's per-pass medians:
#   s1/s2/s3            sky_tables (and s2's sky_rebuild slice), the sky
#                       draw, A1 and P1 together
#   <model>-tables      the tables alone, no reader (lit_pass and
#                       probe_update as off's)
#   <model>-draw        + the sky draw: lit_pass less <model>-tables'
#   <model>-aerial      + A1: lit_pass less <model>-tables'
#   <model>-probes      + P1: probe_update less <model>-tables'
#   s2-rebuild          a slice of Bruneton's rebuild every frame
# A1 and P1 read the same volume and sky view whichever model fills them, so
# s1 alone prices them.
#   *-up                the camera turned to the sun and 15° up, so the sky
#                       fills most of the frame: the sky draw's worst case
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

read -r -a variants <<< "${VARIANTS:-main off s1 s1-tables s1-draw s1-aerial s1-probes s2 s2-tables s2-draw s2-rebuild s3 s3-tables s3-draw off-up s1-up s2-up s3-up}"

run_variant() {
    local name=$1 round=$2 output=$3
    local environment=("RUST_LOG=praxis=info") binary=$branch_binary directory=$checkout publish
    local model=${name%%-*} parts=${name#*-}
    [ "$model" = "$name" ] && parts=all
    case $model in
        main) binary=$main_binary; directory=$main_directory ;;
        off) ;;
        s1|s2|s3) environment+=(PRAXIS_SKY=$model PRAXIS_PRAGUE_DATASET=$dataset) ;;
        *) echo "unknown variant $name"; exit 1 ;;
    esac
    case $parts in
        all|up) ;;
        tables) environment+=(PRAXIS_SKY_PARTS=none) ;;
        draw|aerial|probes) environment+=(PRAXIS_SKY_PARTS=$parts) ;;
        rebuild) environment+=(PRAXIS_SKY_REBUILD=1) ;;
        *) echo "unknown variant $name"; exit 1 ;;
    esac
    [ "$parts" = up ] && environment+=(PRAXIS_CAMERA_YAW_TO_SUN=1 PRAXIS_CAMERA_PITCH=15)
    if [ "$model" = main ]; then
        publish=(--no-publish)
    else
        publish=(--experiment "1319-sky-$name-round-$round")
    fi
    mkdir -p "$output"
    (cd "$directory" && env "${environment[@]}" "$binary" bench "$output" --skip-aliasing "${publish[@]}" world) > "$output/log.txt" 2>&1
    grep -E "^world " "$output/log.txt" | grep -oE "gpu_us median=[0-9.]+|sky_tables=[0-9.]+|sky_rebuild=[0-9.]+|lit_pass=[0-9.]+|probe_update=[0-9.]+" | tr "\n" " "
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
