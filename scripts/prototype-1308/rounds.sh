#!/bin/bash
# What forcing the depth test ahead of the lit pass's fragment stages does to town's GPU frame and gate: interleaved
# rounds of `praxis bench town`, the order turned every round, from one release build of this branch. Run it in a
# checkout of this branch after `praxis fetch` and `praxis cook town`, on mains power, with nothing else on the GPU.
# Usage: [ROUNDS=3] [BACKENDS="vulkan dx12"] [PUBLISH=1] scripts/prototype-1308/rounds.sh <results directory>
# PUBLISH=1 publishes each run on the adapter's default backend as the Experiment `1308-<variant>`.
set -u

results=${1:?results directory}
rounds=${ROUNDS:-3}
backends=${BACKENDS:-default}
# <variant>:<PRAXIS_EARLY_DEPTH>
variants=(main: thin:thin both:both)

suffix=
[ "${OS:-}" = Windows_NT ] && suffix=.exe
mkdir -p "$results"
cargo build --release || exit 1
cp "target/release/praxis$suffix" "$results/praxis$suffix"
git rev-parse HEAD > "$results/commit.txt"
[ "${BUILD_ONLY:-0}" = 1 ] && exit 0

bench() { # <backend> <output> <PRAXIS_EARLY_DEPTH> <bench options>...
    local backend=$1 output=$2 early_depth=$3
    shift 3
    local environment=(RUST_LOG=praxis=info)
    [ -n "$early_depth" ] && environment+=("PRAXIS_EARLY_DEPTH=$early_depth")
    [ "$backend" = default ] || environment+=("WGPU_BACKEND=$backend")
    env "${environment[@]}" "$results/praxis$suffix" bench "$output" "$@" --skip-aliasing town > "$output.log" 2>&1
}

for backend in $backends; do
    mkdir -p "$results/$backend"
    echo "$(date +%T) $backend warm-up, discarded"
    bench "$backend" "$results/warm-up-$backend" "" --no-publish || { tail "$results/warm-up-$backend.log"; exit 1; }
    for round in $(seq 1 "$rounds"); do
        for index in 0 1 2; do
            place=$(((index + round - 1) % 3))
            [ $((round % 2)) -eq 0 ] && place=$((2 - place))
            variant=${variants[$place]%%:*}
            output="$results/$backend/$variant-$round"
            publishing=(--no-publish)
            [ "${PUBLISH:-0}" = 1 ] && [ "$backend" = default ] && publishing=(--experiment "1308-$variant")
            echo "$(date +%T) $backend round $round $variant"
            rm -rf "$output" "$output.md"
            if bench "$backend" "$output" "${variants[$place]#*:}" "${publishing[@]}"; then
                "$results/praxis$suffix" report "$output" > "$output.md" 2>&1
            else
                echo "$(date +%T) failed: $output.log"
            fi
        done
    done
done
python3 scripts/prototype-1308/costs.py "$results" || python scripts/prototype-1308/costs.py "$results"
