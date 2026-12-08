#!/bin/bash
# Interleaved bench rounds of the contact term's forms against main's
# binary on house and town (rays-64, the slowest, on house alone), each
# form's round published as an Experiment's records:
# [ROUNDS=3] [VARIANTS="main depth-3 ...", by default every form the M4 Pro ran] [MAIN_DIRECTORY=<checkout of the merge base, built>]
# [QUIET_WAIT_SECONDS=600] scripts/contact-prototype/rounds.sh <results directory>
# Runs as it is on the M4 Pro (Metal) and the RTX 2070 SUPER (Vulkan, Git
# Bash); with no MAIN_DIRECTORY it makes and builds one beside this checkout.
set -u

results=${1:?results directory}
mkdir -p "$results"
results=$(cd "$results" && pwd)
checkout=$(cd "$(dirname "$0")/../.." && pwd)
rounds=${ROUNDS:-3}
quiet_wait_seconds=${QUIET_WAIT_SECONDS:-600}
scenes=(house town)
executable=praxis
[ -f "$checkout/target/release/praxis.exe" ] && executable=praxis.exe
branch_binary=$checkout/target/release/$executable

main_directory=${MAIN_DIRECTORY:-$checkout/../praxis-1279-base}
if [ ! -x "$main_directory/target/release/$executable" ]; then
    base=$(git -C "$checkout" merge-base HEAD origin/main)
    [ -d "$main_directory" ] || git -C "$checkout" worktree add --detach "$main_directory" "$base"
    (cd "$main_directory" && cargo build --release && "target/release/$executable" cook house && "target/release/$executable" cook town) || exit 1
fi
main_directory=$(cd "$main_directory" && pwd)
main_binary=$main_directory/target/release/$executable
(cd "$checkout" && cargo build --release && "$branch_binary" cook house && "$branch_binary" cook town) || exit 1

read -r -a variants <<< "${VARIANTS:-main depth-3 depth-3-dispatches-0 depth-3-dispatches-1 depth-3-dispatches-2 depth-3-stride-2 depth-9 depth-9-stride-2 depth-3-separable depth-9-separable depth-3-stride-2-separable depth-9-stride-2-separable depth-9-stride-2-separable-dispatches-2 depth-9-stride-2-separable-dispatches-3 rays-4 rays-16 rays-16-stride-2 rays-16-any-hit rays-64 rays-64-stride-2 rays-64-stride-2-separable}"

run_variant() {
    local name=$1 round=$2 output=$3
    shift 3
    local environment=("RUST_LOG=praxis=info") binary=$branch_binary directory=$checkout publish
    case $name in
        main) binary=$main_binary; directory=$main_directory ;;
        rays-4) environment+=(PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=4 PRAXIS_CONTACT_REACH=1.0) ;;
        rays-16) environment+=(PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=16 PRAXIS_CONTACT_REACH=1.0 PRAXIS_CONTACT_FILTER_RADIUS=4) ;;
        rays-64) environment+=(PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=64 PRAXIS_CONTACT_REACH=1.0) ;;
        depth-3) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5) ;;
        depth-9) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=9 PRAXIS_CONTACT_REACH=0.5) ;;
        depth-3-dispatches-0) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_DISPATCHES=0) ;;
        depth-3-dispatches-1) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_DISPATCHES=1) ;;
        depth-3-dispatches-2) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_DISPATCHES=2) ;;
        depth-3-radius-1) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_FILTER_RADIUS=1) ;;
        depth-3-stride-2) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_STRIDE=2) ;;
        depth-9-stride-2) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=9 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_STRIDE=2) ;;
        rays-16-any-hit) environment+=(PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=16 PRAXIS_CONTACT_REACH=1.0 PRAXIS_CONTACT_FILTER_RADIUS=4 PRAXIS_CONTACT_ANY_HIT=1) ;;
        rays-16-stride-2) environment+=(PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=16 PRAXIS_CONTACT_REACH=1.0 PRAXIS_CONTACT_STRIDE=2) ;;
        rays-64-stride-2) environment+=(PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=64 PRAXIS_CONTACT_REACH=1.0 PRAXIS_CONTACT_STRIDE=2) ;;
        depth-3-separable) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_SEPARABLE=1) ;;
        depth-9-separable) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=9 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_SEPARABLE=1) ;;
        depth-3-stride-2-separable) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=3 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_STRIDE=2 PRAXIS_CONTACT_SEPARABLE=1) ;;
        depth-9-stride-2-separable) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=9 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_STRIDE=2 PRAXIS_CONTACT_SEPARABLE=1) ;;
        depth-9-stride-2-separable-dispatches-2) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=9 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_STRIDE=2 PRAXIS_CONTACT_SEPARABLE=1 PRAXIS_CONTACT_DISPATCHES=2) ;;
        depth-9-stride-2-separable-dispatches-3) environment+=(PRAXIS_CONTACT=depth PRAXIS_CONTACT_SLICES=9 PRAXIS_CONTACT_REACH=0.5 PRAXIS_CONTACT_STRIDE=2 PRAXIS_CONTACT_SEPARABLE=1 PRAXIS_CONTACT_DISPATCHES=3) ;;
        rays-64-stride-2-separable) environment+=(PRAXIS_CONTACT=rays PRAXIS_CONTACT_RAYS=64 PRAXIS_CONTACT_REACH=1.0 PRAXIS_CONTACT_STRIDE=2 PRAXIS_CONTACT_SEPARABLE=1) ;;
        *) echo "unknown variant $name"; exit 1 ;;
    esac
    if [ "$name" = main ]; then
        publish=(--no-publish)
    else
        publish=(--experiment "1279-contact-$name-round-$round")
    fi
    mkdir -p "$output"
    (cd "$directory" && env "${environment[@]}" "$binary" bench "$output" --skip-aliasing "${publish[@]}" "$@") > "$output/log.txt" 2>&1
    grep -E "^(house|town) " "$output/log.txt" | grep -oE "^[a-z]+|gpu_us median=[0-9.]+|gate_us median=[0-9.]+|contact_pass=[0-9.]+|lit_pass=[0-9.]+" | tr "\n" " "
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
        if [[ "$name" == rays-64* ]]; then
            run_variant "$name" "$round" "$results/round-$round/$name" house
        else
            run_variant "$name" "$round" "$results/round-$round/$name" "${scenes[@]}"
        fi
    done
done
echo "$(date +%T) rounds done"
