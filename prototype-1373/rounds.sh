#!/bin/bash
# The Probe update's and the GPU frame's cost of each remedy on town and
# world: interleaved rounds of `praxis bench`, one run per variant per round,
# each variant an environment switch of one release build of this branch,
# the order turned every round. Run it in a checkout of this branch after
# `praxis fetch` and `praxis cook world`, on mains power, with nothing else
# on the GPU.
# Usage: [ROUNDS=3] [BACKENDS="vulkan dx12"] [PUBLISH=1] [QUIET_WAIT_SECONDS=300]
#        prototype-1373/rounds.sh <results directory> [<variant>...]
# A variant is `main` or remedies joined by `+`, as `entering_first+forward_pull`.
# PUBLISH=1 publishes each run as the Experiment `1373-<variant>`.
set -u

results=${1:?results directory}
shift
variants=("$@")
[ ${#variants[@]} -gt 0 ] || variants=(main entering_first warm_start tracking_window forward_pull entering_first+tracking_window entering_first+forward_pull)
rounds=${ROUNDS:-3}
backends=${BACKENDS:-default}
quiet_wait_seconds=${QUIET_WAIT_SECONDS:-300}

mkdir -p "$results"
git rev-parse HEAD > "$results/commit.txt"
cargo build --release || exit 1
binary=target/release/praxis
[ -f "$binary.exe" ] && binary="$binary.exe"
praxis="$results/praxis-1373${binary##*/praxis}"
cp "$binary" "$praxis"

wait_for_quiet_machine() {
    local waited_seconds=0
    while "$praxis" preflight 2>/dev/null | grep -Eq "^(warn|FAIL) +(gpu load|cpu load|processes|power)"; do
        if [ "$waited_seconds" -ge "$quiet_wait_seconds" ]; then
            echo "$(date +%T) machine still not quiet after ${waited_seconds}s"
            return
        fi
        sleep 5
        waited_seconds=$((waited_seconds + 5))
    done
}

for backend in $backends; do
    mkdir -p "$results/$backend"
    for round in $(seq 1 "$rounds"); do
        count=${#variants[@]}
        for index in $(seq 0 $((count - 1))); do
            variant=${variants[$(((index + round - 1) % count))]}
            environment=(RUST_LOG=praxis=info)
            [ "$backend" = default ] || environment+=("WGPU_BACKEND=$backend")
            for remedy in ${variant//+/ }; do
                [ "$remedy" = main ] || environment+=("PRAXIS_PROBE_$(echo "$remedy" | tr '[:lower:]' '[:upper:]')=1")
            done
            publishing=(--no-publish)
            [ "${PUBLISH:-0}" = 1 ] && publishing=(--experiment "1373-${variant//+/-}")
            output="$results/$backend/$variant-$round"
            wait_for_quiet_machine
            echo "$(date +%T) $backend round $round $variant"
            env "${environment[@]}" "$praxis" bench "$output" "${publishing[@]}" --skip-aliasing town world \
                > "$output.log" 2>&1 || echo "$(date +%T) failed: $output.log"
            "$praxis" report "$output" > "$output.md" 2>&1
        done
    done
done

rows='^([*][*]\w+[*][*] on|[|] (GPU frame|`probe_update`|`lit_pass`) [|])'
for report in "$results"/*/*.md; do
    echo "== ${report#"$results"/}"
    grep -E "$rows" "$report"
done
echo "$(date +%T) done: paste the rows above, and $results/commit.txt, on the ticket"
